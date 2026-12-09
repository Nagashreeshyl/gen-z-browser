//! Tabs (with no tab bar), the floating glass command bar, tab switching, the video
//! home page and per-site zoom.
//!
//! `Browser` is an Objective-C class written in Rust. It has to be one, because AppKit
//! and WebKit call back into it: menu shortcuts call its action methods, the text field
//! tells it about typing and Return/Escape, and WebKit reports page loads and popups.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSApplication,
    NSAutoresizingMaskOptions, NSColor, NSControl, NSControlTextEditingDelegate, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSFocusRingType, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSImage, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode,
    NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSTextAlignment, NSTextField,
    NSTextFieldDelegate, NSTextView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowOrderingMode,
};
use objc2_foundation::{
    NSBundle, NSData, NSError, NSMutableURLRequest, NSNotification, NSObject, NSObjectProtocol,
    NSOperationQueue, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest, NSURLResponse,
    NSURLSession, NSURLSessionConfiguration,
};
use objc2_quartz_core::kCACornerCurveContinuous;
use objc2_web_kit::{
    WKFindConfiguration, WKFindResult, WKNavigation, WKNavigationAction, WKNavigationDelegate,
    WKUIDelegate, WKWebView, WKWebViewConfiguration, WKWindowFeatures,
};

use crate::config::Config;
use crate::home::{self, Source};
use crate::input;
use crate::tabs::{self, Mru, TabId};
use crate::zoom::{self, Zooms};

/// What the command bar is open for.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Cmd+T: open what's typed in a new tab (the home page shows behind the bar).
    NewTab,
    /// Cmd+L: edit the current tab's URL.
    EditUrl,
    /// Cmd+F: find text in the page. Return = next match, Shift+Return = previous.
    Find,
    /// Cmd+E: pick a tab from a filtered list.
    Switch,
}

// Sizes, in points.
/// Rows shown at once in the tab switcher. Cmd+1…9 match these numbers.
const ROWS: usize = 9;
const ROW_HEIGHT: f64 = 38.0;
const BAR_HEIGHT: f64 = 58.0;
const BAR_WIDTH: f64 = 640.0;
const RADIUS: f64 = 20.0;
const ROW_RADIUS: f64 = 10.0;
/// Virtual key codes (the same on every keyboard layout).
const KEY_TAB: u16 = 48;
const KEY_RETURN: u16 = 36;
/// The home page's origin. It isn't fetched; it only gives the page a stable web address
/// so YouTube's player accepts being embedded in it.
const HOME_ORIGIN: &str = "https://home.genz.local/";

/// One switcher row: a rounded highlight with the tab number, title and site.
struct Row {
    view: Retained<NSView>,
    number: Retained<NSTextField>,
    title: Retained<NSTextField>,
    host: Retained<NSTextField>,
}

struct Tab {
    id: TabId,
    view: Retained<WKWebView>,
}

pub struct Ivars {
    window: Retained<NSWindow>,
    /// The window's content view: holds the visible page, with the bar on top.
    root: Retained<NSView>,
    /// The bar's outer view: it carries the drop shadow, which a clipped view can't.
    bar: Retained<NSView>,
    /// The glass itself, clipped to the squircle; everything in the bar sits inside it.
    glass: Retained<NSVisualEffectView>,
    icon: Retained<NSImageView>,
    field: Retained<NSTextField>,
    /// The hairline between the field and the switcher list.
    divider: Retained<NSView>,
    /// Switcher rows, reused: their text changes, they're never recreated.
    rows: Vec<Row>,
    /// Tabs in the order they were opened (= switcher order). Dropping a WKWebView
    /// from this list ends its page.
    tabs: RefCell<Vec<Tab>>,
    current: Cell<Option<TabId>>,
    next_id: Cell<TabId>,
    mru: RefCell<Mru>,
    /// While Ctrl is held after Ctrl+Tab: how many steps back in MRU order we are.
    cycle: Cell<Option<isize>>,
    /// Switcher: positions (in `tabs`) matching the filter, and which one is selected.
    results: RefCell<Vec<usize>>,
    selected: Cell<usize>,
    mode: Cell<Mode>,
    /// Text last searched with Cmd+F, kept so Cmd+F again starts from it.
    last_find: RefCell<String>,
    search: String,
    /// Slash commands: name → URL template with `{q}`.
    slash: BTreeMap<String, String>,
    /// The home page's web view. It exists only while the home page is on screen, so
    /// its video costs nothing the rest of the time.
    home: RefCell<Option<Retained<WKWebView>>>,
    /// The home video, already resolved to a YouTube or file link.
    home_video: RefCell<Option<String>>,
    zooms: RefCell<Zooms>,
    /// Fetches wallpaper pages to find their video. Its callbacks run on the main thread.
    session: Retained<NSURLSession>,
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
            if self.current_view().is_some() {
                self.open_bar(Mode::EditUrl);
            }
        }

        #[unsafe(method(findInPage:))]
        fn find_action(&self, _sender: Option<&AnyObject>) {
            if self.current_view().is_some() {
                self.open_bar(Mode::Find);
            }
        }

        #[unsafe(method(switchTab:))]
        fn switch_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Switch);
        }

        /// Cmd+1…9: the menu item's tag holds the number.
        #[unsafe(method(selectTab:))]
        fn select_tab_action(&self, sender: Option<&NSMenuItem>) {
            let Some(n) = sender.map(|item| item.tag() as usize) else { return };
            let id = self.ivars().tabs.borrow().get(n.wrapping_sub(1)).map(|t| t.id);
            if let Some(id) = id {
                self.hide_bar();
                self.show(id);
            }
        }

        #[unsafe(method(closeTab:))]
        fn close_tab_action(&self, _sender: Option<&AnyObject>) {
            self.close_tab();
        }

        // unsafe (the calls inside): WebKit's binding marks these navigation calls unsafe
        // because they return an optional WKNavigation we ignore. Safe on the main thread.
        #[unsafe(method(back:))]
        fn back_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.current_view() { unsafe { w.goBack() }; }
        }

        #[unsafe(method(forward:))]
        fn forward_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.current_view() { unsafe { w.goForward() }; }
        }

        #[unsafe(method(reloadPage:))]
        fn reload_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.current_view() { unsafe { w.reload() }; }
        }

        #[unsafe(method(zoomIn:))]
        fn zoom_in_action(&self, _sender: Option<&AnyObject>) {
            self.zoom_by(Some(true));
        }

        #[unsafe(method(zoomOut:))]
        fn zoom_out_action(&self, _sender: Option<&AnyObject>) {
            self.zoom_by(Some(false));
        }

        #[unsafe(method(zoomReset:))]
        fn zoom_reset_action(&self, _sender: Option<&AnyObject>) {
            self.zoom_by(None);
        }
    }

    unsafe impl NSObjectProtocol for Browser {}

    // The text field reports to its delegate. unsafe: we promise to implement the
    // protocol's methods with the right signatures.
    unsafe impl NSControlTextEditingDelegate for Browser {
        // AppKit turns special keys into commands: Return = `insertNewline:`,
        // Escape = `cancelOperation:`, arrows = `moveUp:`/`moveDown:`. Cmd+Return has no
        // command of its own and arrives as `noop:`, so we check the key itself.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            let switching = self.ivars().mode.get() == Mode::Switch;
            let event = NSApplication::sharedApplication(self.mtm()).currentEvent();
            let cmd_return = event.is_some_and(|e| {
                e.r#type() == NSEventType::KeyDown
                    && e.keyCode() == KEY_RETURN
                    && e.modifierFlags().contains(NSEventModifierFlags::Command)
            });
            if command == sel!(insertNewline:) || cmd_return {
                self.submit(cmd_return);
                true
            } else if command == sel!(cancelOperation:) {
                self.hide_bar();
                true
            } else if switching && command == sel!(moveDown:) {
                self.move_selection(1);
                true
            } else if switching && command == sel!(moveUp:) {
                self.move_selection(-1);
                true
            } else {
                false // not ours: let the text field handle it (left/right, delete…)
            }
        }

        /// Called after every keystroke that changes the text.
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _note: &NSNotification) {
            if self.ivars().mode.get() == Mode::Switch {
                self.refresh_switcher(false);
            }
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

    // WKNavigationDelegate: WebKit reports page-load progress here.
    unsafe impl WKNavigationDelegate for Browser {
        /// "Commit" = the new page's address is final and its content starts arriving:
        /// the right moment to apply that site's remembered zoom.
        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            let zoom = self.ivars().zooms.borrow().get(&current_url(Some(view.retain())));
            // unsafe: a plain property setter, marked unsafe by the binding.
            unsafe { view.setPageZoom(zoom) };
        }
    }
);

impl Browser {
    pub fn new(window: &NSWindow, cfg: &Config) -> Retained<Self> {
        let mtm = window.mtm();
        let frame = window.frame();
        let root = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, frame.size));

        // The bar's outer view only draws a soft shadow under the glass.
        let bar = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        bar.setWantsLayer(true);
        if let Some(layer) = bar.layer() {
            layer.setShadowColor(Some(&NSColor::blackColor().CGColor()));
            layer.setShadowOpacity(0.5);
            layer.setShadowRadius(30.0);
            // Core Animation's y axis points up here, so a negative offset drops the shadow.
            layer.setShadowOffset(objc2_foundation::NSSize::new(0.0, -14.0));
        }
        // Dark appearance: the blur and every control inside render in Dark Mode, whatever
        // the system setting, so the bar is always black glass with white text.
        // unsafe: reading an Apple-provided global constant; it always exists.
        bar.setAppearance(NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua }).as_deref());
        bar.setHidden(true);

        // NSVisualEffectView: the macOS blur material used by Spotlight and menus.
        // It blurs whatever is behind it (here, the page).
        let glass = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
        glass.setMaterial(NSVisualEffectMaterial::HUDWindow); // the darkest system glass
        glass.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow); // blur our page, not the desktop
        glass.setState(NSVisualEffectState::Active); // blur even when the window isn't focused
        glass.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        // A view's "layer" is its Core Animation drawing surface. Rounding its corners with
        // the continuous curve (cornerCurve) gives the squircle shape of macOS icons.
        glass.setWantsLayer(true);
        if let Some(layer) = glass.layer() {
            layer.setCornerRadius(RADIUS);
            // unsafe: reading an Apple-provided global string constant; it always exists.
            layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
            layer.setMasksToBounds(true);
            layer.setBorderWidth(1.0);
            layer.setBorderColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.14).CGColor()));
        }
        bar.addSubview(&glass);

        // A black wash under the content keeps white text readable over white pages,
        // where the blur alone turns light grey.
        let tint = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        tint.setWantsLayer(true);
        if let Some(layer) = tint.layer() {
            layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.0, 0.42).CGColor()));
        }
        tint.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        glass.addSubview(&tint);

        // NSImageView showing an SF Symbol: Apple's own icon set, drawn in the system font's
        // stroke, so it matches the text. The symbol changes with the bar's mode.
        let icon = NSImageView::initWithFrame(NSImageView::alloc(mtm), NSRect::ZERO);
        icon.setContentTintColor(Some(&secondary()));
        glass.addSubview(&icon);

        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), NSRect::ZERO);
        field.setBezeled(false); // no box around the text: the bar itself is the box
        field.setDrawsBackground(false);
        field.setFocusRingType(NSFocusRingType::None);
        // unsafe: reading an Apple-provided global font-weight constant.
        field.setFont(Some(&NSFont::systemFontOfSize_weight(20.0, unsafe { NSFontWeightRegular })));
        field.setTextColor(Some(&primary()));
        if let Some(cell) = field.cell() {
            cell.setScrollable(true); // long URLs scroll sideways instead of wrapping
        }
        glass.addSubview(&field);

        let divider = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
        divider.setWantsLayer(true);
        if let Some(layer) = divider.layer() {
            layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.1).CGColor()));
        }
        glass.addSubview(&divider);

        let rows: Vec<Row> = (0..ROWS).map(|_| make_row(&glass)).collect();
        root.addSubview(&bar);

        // NSURLSession is macOS's HTTP client. Giving it the main queue means its
        // callbacks run on the main thread, where they may touch views.
        // unsafe: the binding marks this constructor unsafe; we pass no delegate.
        let session = unsafe {
            NSURLSession::sessionWithConfiguration_delegate_delegateQueue(
                &NSURLSessionConfiguration::defaultSessionConfiguration(),
                None,
                Some(&NSOperationQueue::mainQueue()),
            )
        };

        // unsafe: plain constructor and property setter, marked unsafe by the binding.
        let web_config = unsafe { WKWebViewConfiguration::new(mtm) };
        // Sites decide what to serve from the "user agent", the browser's name tag. A bare
        // WKWebView's tag lacks Safari's version, so some sites treat it as an old or
        // embedded browser and break (Google sign-in refuses it). Adding Safari's own
        // version makes them serve exactly what Safari gets.
        unsafe { web_config.setApplicationNameForUserAgent(Some(&NSString::from_str(&safari_user_agent()))) };

        let saved_video = std::fs::read_to_string(home::saved_path()).ok().map(|s| s.trim().to_string());

        let this = Self::alloc(mtm).set_ivars(Ivars {
            window: window.retain(),
            root,
            bar,
            glass,
            icon,
            field,
            divider,
            rows,
            tabs: RefCell::new(Vec::new()),
            current: Cell::new(None),
            next_id: Cell::new(1),
            mru: RefCell::new(Mru::default()),
            cycle: Cell::new(None),
            results: RefCell::new(Vec::new()),
            selected: Cell::new(0),
            mode: Cell::new(Mode::NewTab),
            last_find: RefCell::new(String::new()),
            search: input::search_template(&cfg.search).to_string(),
            slash: cfg.slash_commands(),
            home: RefCell::new(None),
            home_video: RefCell::new(saved_video.filter(|s| !s.is_empty())),
            zooms: RefCell::new(Zooms::load(cfg.default_zoom)),
            session,
            web_config,
        });
        // unsafe: calling NSObject's `init` on our freshly allocated object, as every
        // Objective-C object must be initialized once before use.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // unsafe: the delegate is a weak reference, so we must keep `this` alive ourselves.
        // main() keeps it alive for the life of the app.
        unsafe { this.ivars().field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        window.setContentView(Some(&this.ivars().root));
        this.show_home(); // launch opens on the home page
        this
    }

    /// Key handling that has to happen before any view sees the key. A "local monitor"
    /// sees every key event in our app first; returning null from it drops the event.
    /// - Ctrl+Tab: menu shortcuts can't tell when Ctrl is released, the monitor can.
    /// - Cmd+V on the home page: sets the home video from the clipboard.
    pub fn install_key_monitor(this: &Retained<Self>) -> Option<Retained<AnyObject>> {
        let browser = this.clone();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // unsafe: AppKit passes a valid event that lives at least for this call.
            let e = unsafe { event.as_ref() };
            let flags = e.modifierFlags();
            let ctrl = flags.contains(NSEventModifierFlags::Control);
            let cmd = flags.contains(NSEventModifierFlags::Command);
            match e.r#type() {
                NSEventType::KeyDown if ctrl && e.keyCode() == KEY_TAB => {
                    browser.cycle_step(flags.contains(NSEventModifierFlags::Shift));
                    std::ptr::null_mut()
                }
                NSEventType::KeyDown
                    if cmd
                        && browser.home_on_screen()
                        && browser.ivars().bar.isHidden()
                        && e.charactersIgnoringModifiers().is_some_and(|c| c.to_string() == "v") =>
                {
                    browser.paste_home_video();
                    std::ptr::null_mut()
                }
                NSEventType::FlagsChanged if !ctrl => {
                    browser.cycle_end();
                    event.as_ptr()
                }
                _ => event.as_ptr(),
            }
        });
        // unsafe: the binding marks this unsafe; the block is valid and AppKit keeps its
        // own reference to it. The returned token must stay alive to keep the monitor.
        unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown | NSEventMask::FlagsChanged,
                &handler,
            )
        }
    }

    // ---------- tabs ----------

    fn view_of(&self, id: TabId) -> Option<Retained<WKWebView>> {
        self.ivars().tabs.borrow().iter().find(|t| t.id == id).map(|t| t.view.clone())
    }

    fn current_view(&self) -> Option<Retained<WKWebView>> {
        self.view_of(self.ivars().current.get()?)
    }

    fn make_web_view(&self, config: &WKWebViewConfiguration) -> Retained<WKWebView> {
        // unsafe: WKWebView's initializer is marked unsafe in the binding; we pass a valid
        // frame and configuration on the main thread, which is all it requires.
        let view = unsafe {
            WKWebView::initWithFrame_configuration(WKWebView::alloc(self.mtm()), self.ivars().root.bounds(), config)
        };
        // Width and height follow the window if it ever resizes.
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        view
    }

    /// Makes a new tab and puts it in front.
    fn add_tab(&self, config: &WKWebViewConfiguration) -> Retained<WKWebView> {
        let iv = self.ivars();
        let view = self.make_web_view(config);
        // unsafe: both delegates are weak references; `self` lives as long as the app.
        unsafe {
            view.setUIDelegate(Some(ProtocolObject::from_ref(self)));
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
        }
        let id = iv.next_id.get();
        iv.next_id.set(id + 1);
        iv.tabs.borrow_mut().push(Tab { id, view: view.clone() });
        self.show(id);
        view
    }

    /// Puts tab `id` on screen and makes it the most recently used.
    fn show(&self, id: TabId) {
        self.display(id);
        self.ivars().mru.borrow_mut().touch(id);
    }

    /// Puts tab `id` on screen without changing MRU order (used while Ctrl+Tab cycles).
    /// Only the visible page is in the view tree.
    fn display(&self, id: TabId) {
        let iv = self.ivars();
        let Some(view) = self.view_of(id) else { return };
        self.drop_home();
        if let Some(old) = self.current_view() {
            old.removeFromSuperview();
        }
        self.put_on_screen(&view);
        iv.current.set(Some(id));
        if iv.bar.isHidden() {
            iv.window.makeFirstResponder(Some(&view));
        }
    }

    fn put_on_screen(&self, view: &NSView) {
        let iv = self.ivars();
        view.setFrame(iv.root.bounds());
        // Below the bar, so the bar stays on top of every page.
        iv.root.addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Below, Some(&iv.bar));
    }

    fn close_tab(&self) {
        let iv = self.ivars();
        let Some(id) = iv.current.get() else { return };
        // Removing the view and dropping the last reference destroys the web view,
        // which ends its page and frees that memory.
        if let Some(view) = self.current_view() {
            view.removeFromSuperview();
        }
        iv.tabs.borrow_mut().retain(|t| t.id != id);
        iv.mru.borrow_mut().remove(id);
        iv.current.set(None);
        let next = iv.mru.borrow().back(0); // the tab you used before this one
        self.hide_bar();
        match next {
            Some(next) => self.show(next),
            None => self.show_home(), // nothing open: back to the home page
        }
    }

    /// Ctrl+Tab (or Ctrl+Shift+Tab) pressed: step one tab back (or forward) in MRU order.
    fn cycle_step(&self, forward: bool) {
        let iv = self.ivars();
        let step = iv.cycle.get().unwrap_or(0) + if forward { -1 } else { 1 };
        iv.cycle.set(Some(step));
        let target = iv.mru.borrow().back(step);
        if let Some(id) = target {
            self.hide_bar();
            self.display(id);
        }
    }

    /// Ctrl released: the tab on screen becomes the most recently used.
    fn cycle_end(&self) {
        let iv = self.ivars();
        if iv.cycle.take().is_some()
            && let Some(id) = iv.current.get()
        {
            iv.mru.borrow_mut().touch(id);
        }
    }

    /// Cmd+= / Cmd+- (`Some(in)`) or Cmd+0 (`None`), remembered for the current site.
    fn zoom_by(&self, direction: Option<bool>) {
        if self.home_on_screen() {
            return;
        }
        let Some(view) = self.current_view() else { return };
        let url = current_url(Some(view.clone()));
        // unsafe: plain property getter/setter, marked unsafe by the binding.
        let now = unsafe { view.pageZoom() };
        let next = match direction {
            Some(in_) => zoom::step(now, in_),
            None => 1.0,
        };
        unsafe { view.setPageZoom(next) };
        self.ivars().zooms.borrow_mut().set(&url, next);
    }

    // ---------- home page ----------

    fn home_on_screen(&self) -> bool {
        self.ivars().home.borrow().is_some()
    }

    /// Shows the home page in place of the current tab (which stays open behind it).
    fn show_home(&self) {
        let iv = self.ivars();
        if self.home_on_screen() {
            return;
        }
        if let Some(old) = self.current_view() {
            old.removeFromSuperview();
        }
        let view = self.make_web_view(&iv.web_config);
        let html = home::html(iv.home_video.borrow().as_deref());
        let base = NSURL::URLWithString(&NSString::from_str(HOME_ORIGIN));
        // unsafe: loads our own HTML string; marked unsafe by the binding only because it
        // returns a navigation object we ignore.
        unsafe { view.loadHTMLString_baseURL(&NSString::from_str(&html), base.as_deref()) };
        self.put_on_screen(&view);
        if iv.bar.isHidden() {
            iv.window.makeFirstResponder(Some(&view));
        }
        *iv.home.borrow_mut() = Some(view);
    }

    /// Removes the home page and destroys its web view (and its video).
    fn drop_home(&self) {
        if let Some(home) = self.ivars().home.borrow_mut().take() {
            home.removeFromSuperview();
        }
    }

    /// Shows a short message on the home page. `stay` keeps it until replaced.
    fn home_status(&self, text: &str, stay: bool) {
        let Some(home) = self.ivars().home.borrow().clone() else { return };
        let script = format!("window.genzStatus({}, {stay})", home::js_string(text));
        // unsafe: runs our own script in our own page; no completion handler needed.
        unsafe { home.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None) };
    }

    /// Cmd+V on the home page: the clipboard's link becomes the home video.
    fn paste_home_video(&self) {
        let pasted = NSPasteboard::generalPasteboard()
            // unsafe: reading an Apple-provided global constant.
            .stringForType(unsafe { NSPasteboardTypeString })
            .map(|s| s.to_string())
            .unwrap_or_default();
        match home::classify(&pasted) {
            None => self.home_status("Copy a video link first, then press ⌘V.", false),
            Some(Source::YouTube(_) | Source::File(_)) => self.set_home_video(pasted.trim()),
            Some(Source::Page(page)) => {
                self.home_status("Finding the video on that page…", true);
                self.fetch_page_video(&page);
            }
        }
    }

    /// Downloads a wallpaper page and looks for its video file.
    fn fetch_page_video(&self, page: &str) {
        let Some(url) = NSURL::URLWithString(&NSString::from_str(page)) else {
            self.home_status("That link doesn't look right.", false);
            return;
        };
        // unsafe: `requestWithURL:` exists on NSMutableURLRequest (inherited from
        // NSURLRequest) and returns a new mutable request.
        let request: Retained<NSMutableURLRequest> =
            unsafe { msg_send![NSMutableURLRequest::class(), requestWithURL: &*url] };
        request.setTimeoutInterval(15.0);
        // Some wallpaper sites refuse requests that don't look like a browser.
        request.setValue_forHTTPHeaderField(
            Some(&NSString::from_str(&format!(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) {}",
                safari_user_agent()
            ))),
            &NSString::from_str("User-Agent"),
        );
        let browser = self.retain();
        let page = page.to_string();
        // The block runs later, on the main thread (the session's queue), with the page.
        let done = RcBlock::new(move |data: *mut NSData, _response: *mut NSURLResponse, error: *mut NSError| {
            // unsafe: NSURLSession passes either null or a valid object for each argument.
            let data = unsafe { data.as_ref() };
            let found = match (data, error.is_null()) {
                (Some(data), true) => home::video_in_page(&String::from_utf8_lossy(&data.to_vec()), &page),
                _ => None,
            };
            match found {
                Some(video) => browser.set_home_video(&video),
                None if error.is_null() => {
                    browser.home_status("No video on that page. Try the video's own link.", false);
                }
                None => browser.home_status("Couldn't reach that page. Check the link or your connection.", false),
            }
        });
        // unsafe: the binding marks this unsafe; the request and block are valid, and the
        // task keeps the block alive until it has run.
        let task = unsafe { self.ivars().session.dataTaskWithRequest_completionHandler(&request, &done) };
        task.resume();
    }

    /// Saves `video` (a YouTube or file link) and reloads the home page with it.
    fn set_home_video(&self, video: &str) {
        let iv = self.ivars();
        let path = home::saved_path();
        let saved = std::fs::create_dir_all(path.parent().unwrap_or(&path)).and_then(|()| std::fs::write(&path, video));
        if let Err(e) = saved {
            eprintln!("genz: couldn't save the home video: {e}");
        }
        *iv.home_video.borrow_mut() = Some(video.to_string());
        if self.home_on_screen() {
            self.drop_home();
            self.show_home();
        }
    }

    // ---------- command bar ----------

    fn open_bar(&self, mode: Mode) {
        let iv = self.ivars();
        iv.mode.set(mode);
        let (text, placeholder, symbol) = match mode {
            Mode::NewTab => (String::new(), "Search, enter address, or type / for commands", "magnifyingglass"),
            Mode::EditUrl => (current_url(self.current_view()), "Search, enter address, or type / for commands", "globe"),
            Mode::Find => (iv.last_find.borrow().clone(), "Find in page", "text.magnifyingglass"),
            Mode::Switch => (String::new(), "Switch to tab", "square.on.square"),
        };
        if mode == Mode::NewTab {
            self.show_home(); // a new tab starts from the home page
        }
        iv.field.setStringValue(&NSString::from_str(&text));
        iv.field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
        iv.field.setTextColor(Some(&primary()));
        iv.icon.setImage(symbol_image(symbol).as_deref());
        for row in &iv.rows {
            row.view.setHidden(true);
        }
        self.layout_bar(0);
        iv.bar.setHidden(false);
        // Typing now goes to the field; becoming first responder selects its text,
        // so typing over a URL replaces it.
        iv.window.makeFirstResponder(Some(&*iv.field));
        if mode == Mode::Switch {
            self.refresh_switcher(true);
        }
    }

    /// Sizes the bar for `rows` switcher rows below the text field.
    fn layout_bar(&self, rows: usize) {
        let iv = self.ivars();
        let area = iv.root.bounds().size;
        let width = (area.width - 80.0).min(BAR_WIDTH);
        let list = if rows > 0 { rows as f64 * ROW_HEIGHT + 16.0 } else { 0.0 };
        let height = BAR_HEIGHT + list;
        // The bar's top edge stays put as it grows. Find sits near the top, out of the
        // way of the matches it highlights; the others sit a little above the middle.
        let top = match iv.mode.get() {
            Mode::Find => area.height - 48.0,
            _ => (area.height * 0.66).round(),
        };
        iv.bar.setFrame(NSRect::new(
            NSPoint::new(((area.width - width) / 2.0).round(), (top - height).round()),
            NSSize::new(width, height),
        ));
        iv.glass.setFrame(NSRect::new(NSPoint::ZERO, NSSize::new(width, height)));
        // AppKit's y axis points up, so "top of the bar" is the largest y.
        let field_y = height - BAR_HEIGHT;
        iv.icon.setFrame(NSRect::new(NSPoint::new(20.0, field_y + 19.0), NSSize::new(22.0, 20.0)));
        iv.field.setFrame(NSRect::new(NSPoint::new(54.0, field_y + 16.0), NSSize::new(width - 74.0, 26.0)));
        iv.divider.setHidden(rows == 0);
        iv.divider.setFrame(NSRect::new(NSPoint::new(0.0, field_y), NSSize::new(width, 1.0)));
        for (i, row) in iv.rows.iter().enumerate() {
            let y = field_y - 8.0 - (i as f64 + 1.0) * ROW_HEIGHT;
            row.view.setFrame(NSRect::new(NSPoint::new(8.0, y), NSSize::new(width - 16.0, ROW_HEIGHT)));
            let w = width - 16.0;
            row.number.setFrame(NSRect::new(NSPoint::new(12.0, 10.0), NSSize::new(22.0, 18.0)));
            row.host.setFrame(NSRect::new(NSPoint::new(w - 196.0, 10.0), NSSize::new(184.0, 18.0)));
            row.title.setFrame(NSRect::new(NSPoint::new(46.0, 9.0), NSSize::new(w - 46.0 - 210.0, 20.0)));
        }
    }

    /// Re-filters the switcher list. `first_open` preselects the previous tab, so
    /// Cmd+E then Return flips between your last two tabs.
    fn refresh_switcher(&self, first_open: bool) {
        let iv = self.ivars();
        let items = self.tab_items();
        let query = iv.field.stringValue().to_string();
        let results = tabs::filter(&items, &query);
        let previous = iv.mru.borrow().back(1);
        let selected = if first_open {
            let pos = iv.tabs.borrow().iter().position(|t| Some(t.id) == previous);
            pos.and_then(|p| results.iter().position(|&r| r == p)).unwrap_or(0)
        } else {
            0
        };
        *iv.results.borrow_mut() = results;
        iv.selected.set(selected);
        self.draw_rows(&items);
    }

    fn tab_items(&self) -> Vec<(String, String)> {
        self.ivars()
            .tabs
            .borrow()
            .iter()
            .map(|t| (title(&t.view), current_url(Some(t.view.clone()))))
            .collect()
    }

    fn move_selection(&self, delta: isize) {
        let iv = self.ivars();
        let count = iv.results.borrow().len() as isize;
        if count == 0 {
            return;
        }
        iv.selected.set((iv.selected.get() as isize + delta).rem_euclid(count) as usize);
        self.draw_rows(&self.tab_items());
    }

    fn draw_rows(&self, items: &[(String, String)]) {
        let iv = self.ivars();
        let results = iv.results.borrow();
        let selected = iv.selected.get();
        // Scroll the 9-row window so the selection is always visible.
        let start = selected.saturating_sub(ROWS - 1);
        let current = iv.tabs.borrow().iter().position(|t| Some(t.id) == iv.current.get());
        self.layout_bar(results.len().min(ROWS));
        for (i, row) in iv.rows.iter().enumerate() {
            let Some(&pos) = results.get(start + i) else {
                row.view.setHidden(true);
                continue;
            };
            let (title, url) = &items[pos];
            let host = zoom::site(url).unwrap_or_default();
            // The number is the tab's position among all tabs, so it matches Cmd+1…9.
            row.number.setStringValue(&NSString::from_str(&(pos + 1).to_string()));
            // The current tab's number is white; the others are grey.
            let color = if Some(pos) == current { primary() } else { tertiary() };
            row.number.setTextColor(Some(&color));
            row.title.setStringValue(&NSString::from_str(if title.is_empty() { url } else { title }));
            row.host.setStringValue(&NSString::from_str(&host));
            let highlight = if start + i == selected {
                NSColor::colorWithWhite_alpha(1.0, 0.12)
            } else {
                NSColor::clearColor()
            };
            if let Some(layer) = row.view.layer() {
                layer.setBackgroundColor(Some(&highlight.CGColor()));
            }
            row.view.setHidden(false);
        }
    }

    /// Esc, or after the bar did its job: hide it and give the keys back to the page.
    fn hide_bar(&self) {
        let iv = self.ivars();
        iv.bar.setHidden(true);
        // Cmd+T showed the home page over the current tab; Esc goes back to that tab.
        if iv.mode.get() == Mode::NewTab
            && self.home_on_screen()
            && let Some(id) = iv.current.get()
        {
            self.display(id);
        }
        let front = iv.home.borrow().clone().or_else(|| self.current_view());
        if let Some(view) = front {
            iv.window.makeFirstResponder(Some(&view));
        }
    }

    /// Return pressed in the bar. `new_tab` = Cmd+Return.
    fn submit(&self, new_tab: bool) {
        let iv = self.ivars();
        let text = iv.field.stringValue().to_string();
        match iv.mode.get() {
            Mode::Find => {
                let shift = NSApplication::sharedApplication(self.mtm())
                    .currentEvent()
                    .is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift));
                self.find(&text, shift); // the bar stays open so Return finds the next match
            }
            Mode::Switch => {
                let pos = iv.results.borrow().get(iv.selected.get()).copied();
                let id = pos.and_then(|p| iv.tabs.borrow().get(p).map(|t| t.id));
                if let Some(id) = id {
                    iv.bar.setHidden(true);
                    self.show(id);
                }
            }
            mode => {
                let Some(url) = input::resolve(&text, &iv.search, &iv.slash) else { return };
                // Cmd+L + Return replaces the current page; Cmd+T, or Cmd+Return anywhere,
                // opens a new tab.
                iv.bar.setHidden(true);
                let view = match (mode, self.current_view()) {
                    (Mode::EditUrl, Some(view)) if !new_tab => view,
                    _ => self.add_tab(&iv.web_config),
                };
                load(&view, &url);
                iv.window.makeFirstResponder(Some(&view));
            }
        }
    }

    fn find(&self, text: &str, backwards: bool) {
        let iv = self.ivars();
        *iv.last_find.borrow_mut() = text.to_string();
        let Some(view) = self.current_view() else { return };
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
            let color = if found { primary() } else { NSColor::systemRedColor() };
            field.setTextColor(Some(&color));
        });
        // unsafe: WebKit's binding marks this unsafe; the string, configuration and block
        // are all valid, and the block keeps what it captured alive until it runs.
        unsafe { view.findString_withConfiguration_completionHandler(&NSString::from_str(text), Some(&config), &done) };
    }
}

// ---------- helpers ----------

/// The palette: Apple's own label greys on black.
fn primary() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.96, 0.96, 0.97, 1.0) // #f5f5f7
}

fn secondary() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.63, 0.63, 0.65, 1.0) // #a1a1a6
}

fn tertiary() -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(0.43, 0.43, 0.45, 1.0) // #6e6e73
}

fn label(mtm: objc2::MainThreadMarker, size: f64, medium: bool, color: &NSColor) -> Retained<NSTextField> {
    let label = NSTextField::labelWithString(&NSString::new(), mtm);
    // unsafe: reading Apple-provided global font-weight constants.
    let weight = unsafe { if medium { NSFontWeightMedium } else { NSFontWeightRegular } };
    label.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
    label.setTextColor(Some(color));
    label.setLineBreakMode(NSLineBreakMode::ByTruncatingTail); // "Long title…"
    label
}

fn make_row(parent: &NSView) -> Row {
    let mtm = parent.mtm();
    let view = NSView::initWithFrame(NSView::alloc(mtm), NSRect::ZERO);
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setCornerRadius(ROW_RADIUS);
        // unsafe: reading an Apple-provided global string constant.
        layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
    }
    let number = label(mtm, 13.0, true, &tertiary());
    number.setAlignment(NSTextAlignment::Right);
    let title = label(mtm, 15.0, false, &primary());
    let host = label(mtm, 13.0, false, &secondary());
    host.setAlignment(NSTextAlignment::Right);
    view.addSubview(&number);
    view.addSubview(&title);
    view.addSubview(&host);
    view.setHidden(true);
    parent.addSubview(&view);
    Row { view, number, title, host }
}

/// An SF Symbol at the bar's icon size.
fn symbol_image(name: &str) -> Option<Retained<NSImage>> {
    let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str(name), None)?;
    // unsafe: reading an Apple-provided global font-weight constant.
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(17.0, unsafe { NSFontWeightRegular });
    image.imageWithSymbolConfiguration(&config)
}

/// "Version/26.2 Safari/605.1.15", using the version of the Safari on this Mac so the
/// browser always claims to be exactly the Safari whose engine it runs.
fn safari_user_agent() -> String {
    let version = NSBundle::bundleWithPath(&NSString::from_str("/Applications/Safari.app"))
        .and_then(|b| b.objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString")))
        .and_then(|v| v.downcast::<NSString>().ok())
        .map(|v| v.to_string())
        .unwrap_or_else(|| "26.0".to_string());
    format!("Version/{version} Safari/605.1.15")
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

fn title(view: &WKWebView) -> String {
    // unsafe: reading the page title property; marked unsafe by the binding.
    unsafe { view.title() }.map(|s| s.to_string()).unwrap_or_default()
}
