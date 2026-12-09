//! Milestone 2: tabs (with no tab bar) and the floating command bar.
//!
//! `Browser` is an Objective-C class written in Rust. It has to be one, because AppKit
//! and WebKit call back into it: menu shortcuts call its action methods, the text field
//! tells it when Return/Escape is pressed, and WebKit asks it to open popup windows.

use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSColor, NSControl, NSControlTextEditingDelegate,
    NSEventModifierFlags, NSFocusRingType, NSFont, NSTextField, NSTextFieldDelegate, NSTextView,
    NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState,
    NSVisualEffectView, NSWindow, NSWindowOrderingMode,
};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
use objc2_quartz_core::kCACornerCurveContinuous;
use objc2_web_kit::{
    WKFindConfiguration, WKFindResult, WKNavigationAction, WKUIDelegate, WKWebView,
    WKWebViewConfiguration, WKWindowFeatures,
};

use crate::config::Config;
use crate::input;

/// What the command bar is open for.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Cmd+T: open what's typed in a new tab.
    NewTab,
    /// Cmd+L: edit the current tab's URL.
    EditUrl,
    /// Cmd+F: find text in the page. Return = next match, Shift+Return = previous.
    Find,
}

pub struct Ivars {
    window: Retained<NSWindow>,
    /// The window's content view: holds the visible tab's web view, with the bar on top.
    root: Retained<NSView>,
    bar: Retained<NSVisualEffectView>,
    field: Retained<NSTextField>,
    /// Every tab is one WKWebView. Dropping it from this list ends its page.
    tabs: RefCell<Vec<Retained<WKWebView>>>,
    current: Cell<Option<usize>>,
    mode: Cell<Mode>,
    /// Text last searched with Cmd+F, kept so Cmd+F again starts from it.
    last_find: RefCell<String>,
    search: String,
    /// One configuration shared by all tabs, so they share cookies and logins.
    web_config: Retained<WKWebViewConfiguration>,
}

define_class!(
    // unsafe: we promise NSObject is the real superclass, and that the class follows
    // the main-thread-only rule we declare (it holds views, which are main-thread only).
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "GenZBrowser"]
    #[ivars = Ivars]
    pub struct Browser;

    // Action methods. Menu items call these through their selector, e.g. Cmd+T sends
    // `newTab:` to this object. unsafe (each): we promise the Rust signature matches
    // the Objective-C one, `- (void)name:(id)sender`.
    impl Browser {
        #[unsafe(method(newTab:))]
        fn new_tab_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::NewTab);
        }

        #[unsafe(method(editURL:))]
        fn edit_url_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::EditUrl);
        }

        #[unsafe(method(findInPage:))]
        fn find_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Find);
        }

        #[unsafe(method(closeTab:))]
        fn close_tab_action(&self, _sender: Option<&AnyObject>) {
            self.close_tab();
        }

        // unsafe (the calls inside): WebKit's binding marks these navigation calls unsafe
        // because they return an optional WKNavigation we ignore. Safe on the main thread.
        #[unsafe(method(back:))]
        fn back_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.current_tab() { unsafe { w.goBack() }; }
        }

        #[unsafe(method(forward:))]
        fn forward_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.current_tab() { unsafe { w.goForward() }; }
        }

        #[unsafe(method(reloadPage:))]
        fn reload_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.current_tab() { unsafe { w.reload() }; }
        }
    }

    unsafe impl NSObjectProtocol for Browser {}

    // The text field asks its delegate what to do with special keys. AppKit turns
    // Return into the `insertNewline:` command and Escape into `cancelOperation:`.
    // unsafe: we promise to implement the protocol's methods with the right signatures.
    unsafe impl NSControlTextEditingDelegate for Browser {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            let ours = command == sel!(insertNewline:) || command == sel!(cancelOperation:);
            if command == sel!(insertNewline:) {
                self.submit();
            } else if command == sel!(cancelOperation:) {
                self.close_bar();
            }
            ours // false: let the text field handle it itself (arrows, delete…)
        }
    }

    unsafe impl NSTextFieldDelegate for Browser {}

    // WKUIDelegate: WebKit asks this when a page opens a new window (a target="_blank"
    // link or window.open). Without it, those links silently do nothing.
    unsafe impl WKUIDelegate for Browser {
        #[unsafe(method(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
        fn create_web_view(
            &self,
            _opener: &WKWebView,
            config: &WKWebViewConfiguration, // WebKit requires the new view to use this one
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> *mut WKWebView {
            // WebKit loads the page into the view we return, so we don't load anything.
            // Objective-C methods named like this hand back an "autoreleased" object: the
            // caller takes its own reference before the autorelease pool frees ours.
            Retained::autorelease_return(self.add_tab(config))
        }
    }
);

impl Browser {
    pub fn new(window: &NSWindow, cfg: &Config) -> Retained<Self> {
        let mtm = window.mtm();
        let frame = window.frame();
        let root = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, frame.size));

        // NSVisualEffectView: the macOS blur material used by Spotlight and menus.
        // It blurs whatever is behind it (here, the page).
        let bar = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
        bar.setMaterial(NSVisualEffectMaterial::HUDWindow); // the dark, near-black material
        bar.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow); // blur our page, not the desktop
        bar.setState(NSVisualEffectState::Active); // blur even when the window isn't focused
        // A view's "layer" is its Core Animation drawing surface. Rounding its corners with
        // the continuous curve (cornerCurve) gives the squircle shape of macOS icons.
        bar.setWantsLayer(true);
        if let Some(layer) = bar.layer() {
            layer.setCornerRadius(18.0);
            // unsafe: reading an Apple-provided global string constant; it always exists.
            layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
            layer.setMasksToBounds(true);
        }
        bar.setHidden(true);

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
        field.setBezeled(false); // no box around the text: the bar itself is the box
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        field.setFont(Some(&NSFont::systemFontOfSize(22.0)));
        field.setTextColor(Some(&NSColor::whiteColor()));
        if let Some(cell) = field.cell() {
            cell.setScrollable(true); // long URLs scroll sideways instead of wrapping
        }
        bar.addSubview(&field);
        root.addSubview(&bar);

        let this = Self::alloc(mtm).set_ivars(Ivars {
            window: window.retain(),
            root,
            bar,
            field,
            tabs: RefCell::new(Vec::new()),
            current: Cell::new(None),
            mode: Cell::new(Mode::NewTab),
            last_find: RefCell::new(String::new()),
            search: input::search_template(&cfg.search).to_string(),
            // unsafe: plain constructor, marked unsafe by the binding; main thread only.
            web_config: unsafe { WKWebViewConfiguration::new(mtm) },
        });
        // unsafe: calling NSObject's `init` on our freshly allocated object, as every
        // Objective-C object must be initialized once before use.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // Delegates are weak references in AppKit: the field doesn't keep `this` alive.
        // main() keeps it alive for the life of the app.
        // unsafe: the delegate is a weak reference, so we must keep `this` alive ourselves.
        unsafe { this.ivars().field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        window.setContentView(Some(&this.ivars().root));

        let first = this.add_tab(&this.ivars().web_config);
        load(&first, &cfg.home_url);
        this.show(0);
        this
    }

    fn current_tab(&self) -> Option<Retained<WKWebView>> {
        let i = self.ivars().current.get()?;
        self.ivars().tabs.borrow().get(i).cloned()
    }

    /// Makes a new tab and puts it in front.
    fn add_tab(&self, config: &WKWebViewConfiguration) -> Retained<WKWebView> {
        let iv = self.ivars();
        // unsafe: WKWebView's initializer is marked unsafe in the binding; we pass a valid
        // frame and configuration on the main thread, which is all it requires.
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(self.mtm()), iv.root.bounds(), config)
        };
        // Width and height follow the window if it ever resizes.
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // unsafe: sets a weak delegate reference; `self` lives as long as the app.
        unsafe { view.setUIDelegate(Some(ProtocolObject::from_ref(self))) };
        let index = {
            let mut tabs = iv.tabs.borrow_mut();
            tabs.push(view.clone());
            tabs.len() - 1
        };
        self.show(index);
        view
    }

    /// Puts tab `index` on screen. Only the visible tab is in the view tree.
    fn show(&self, index: usize) {
        let iv = self.ivars();
        if let Some(old) = self.current_tab() {
            old.removeFromSuperview();
        }
        let view = iv.tabs.borrow()[index].clone();
        view.setFrame(iv.root.bounds());
        // Below the bar, so the bar stays on top of every page.
        iv.root.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(&iv.bar));
        iv.current.set(Some(index));
        if iv.bar.isHidden() {
            iv.window.makeFirstResponder(Some(&view));
        }
    }

    fn close_tab(&self) {
        let iv = self.ivars();
        let Some(i) = iv.current.get() else { return };
        // Removing the view and dropping the last reference destroys the web view,
        // which ends its page and frees that memory.
        let closed = iv.tabs.borrow_mut().remove(i);
        closed.removeFromSuperview();
        iv.current.set(None);
        let left = iv.tabs.borrow().len();
        if left == 0 {
            self.open_bar(Mode::NewTab); // no new-tab page: an empty browser is just the bar
        } else {
            // shortcut: goes to the tab before; milestone 3 switches to most-recently-used.
            self.show(i.saturating_sub(1).min(left - 1));
            if iv.mode.get() != Mode::NewTab {
                self.close_bar();
            }
        }
    }

    fn open_bar(&self, mode: Mode) {
        let iv = self.ivars();
        iv.mode.set(mode);
        let (text, placeholder) = match mode {
            Mode::NewTab => (String::new(), "Search or enter address"),
            Mode::EditUrl => (current_url(self.current_tab()), "Search or enter address"),
            Mode::Find => (iv.last_find.borrow().clone(), "Find in page"),
        };
        iv.field.setStringValue(&NSString::from_str(&text));
        iv.field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
        iv.field.setTextColor(Some(&NSColor::whiteColor()));

        // Command bar sits in the upper middle; find sits near the top, out of the way
        // of the matches it highlights.
        let area = iv.root.bounds().size;
        let width = (area.width - 80.0).min(680.0);
        let height = 60.0;
        let y = match mode {
            Mode::Find => area.height - height - 40.0,
            _ => area.height * 0.62,
        };
        iv.bar.setFrame(NSRect::new(
            NSPoint::new(((area.width - width) / 2.0).round(), y.round()),
            NSSize::new(width, height),
        ));
        // NSTextField centres nothing vertically, so place it by hand inside the bar.
        iv.field.setFrame(NSRect::new(NSPoint::new(20.0, 15.0), NSSize::new(width - 40.0, 30.0)));
        iv.bar.setHidden(false);
        // Typing now goes to the field; becoming first responder selects its text,
        // so typing over a URL replaces it.
        iv.window.makeFirstResponder(Some(&iv.field));
    }

    fn close_bar(&self) {
        let iv = self.ivars();
        if iv.tabs.borrow().is_empty() {
            return; // nothing to go back to
        }
        iv.bar.setHidden(true);
        if let Some(view) = self.current_tab() {
            iv.window.makeFirstResponder(Some(&view));
        }
    }

    /// Return pressed in the bar.
    fn submit(&self) {
        let iv = self.ivars();
        let text = iv.field.stringValue().to_string();
        if iv.mode.get() == Mode::Find {
            let shift = NSApplication::sharedApplication(self.mtm())
                .currentEvent()
                .is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift));
            self.find(&text, shift);
            return; // stay open so Return finds the next match
        }
        let Some(url) = input::resolve(&text, &iv.search) else { return };
        let view = match (iv.mode.get(), self.current_tab()) {
            (Mode::EditUrl, Some(view)) => view,
            _ => self.add_tab(&iv.web_config),
        };
        load(&view, &url);
        self.close_bar();
    }

    fn find(&self, text: &str, backwards: bool) {
        let iv = self.ivars();
        *iv.last_find.borrow_mut() = text.to_string();
        let Some(view) = self.current_tab() else { return };
        if text.is_empty() {
            return;
        }
        // unsafe: creating the config and setting plain properties; marked unsafe by the binding.
        let config = unsafe { WKFindConfiguration::new(self.mtm()) };
        unsafe {
            config.setBackwards(backwards);
            config.setWraps(true); // after the last match, start again from the top
        }
        let field = iv.field.clone();
        // A "block" is an Objective-C closure. WebKit calls it later with the result;
        // we turn the text red when there's no match.
        let done = RcBlock::new(move |result: NonNull<WKFindResult>| {
            // unsafe: WebKit passes a valid, non-null result object for the duration of the call.
            let found = unsafe { result.as_ref().matchFound() };
            let color = if found { NSColor::whiteColor() } else { NSColor::systemRedColor() };
            field.setTextColor(Some(&color));
        });
        // unsafe: WebKit's binding marks this unsafe; the string, configuration and block
        // are all valid, and the block keeps what it captured alive until it runs.
        unsafe { view.findString_withConfiguration_completionHandler(&NSString::from_str(text), Some(&config), &done) };
    }
}

fn load(view: &WKWebView, url: &str) {
    match NSURL::URLWithString(&NSString::from_str(url)) {
        // unsafe: loadRequest is marked unsafe only because it returns an optional
        // navigation object we ignore. The request is a valid NSURLRequest.
        Some(url) => unsafe {
            view.loadRequest(&NSURLRequest::requestWithURL(&url));
        },
        None => eprintln!("genz: not a valid URL: {url}"),
    }
}

fn current_url(view: Option<Retained<WKWebView>>) -> String {
    // unsafe: reading the URL property; marked unsafe by the binding, fine on the main thread.
    view.and_then(|v| unsafe { v.URL() })
        .and_then(|u| u.absoluteString())
        .map(|s| s.to_string())
        .unwrap_or_default()
}
