//! Tabs (with no tab bar), the floating command bar, and tab switching.
//!
//! `Browser` is an Objective-C class written in Rust. It has to be one, because AppKit
//! and WebKit call back into it: menu shortcuts call its action methods, the text field
//! tells it about typing and Return/Escape, and WebKit asks it to open popup windows.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSAutoresizingMaskOptions, NSColor, NSControl, NSControlTextEditingDelegate,
    NSEvent, NSEventMask, NSEventModifierFlags, NSEventType, NSFocusRingType, NSFont,
    NSLineBreakMode, NSMenuItem, NSTextField, NSTextFieldDelegate, NSTextView, NSView,
    NSVisualEffectBlendingMode, NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView,
    NSWindow, NSWindowOrderingMode,
};
use objc2_foundation::{
    NSNotification, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
    NSURLRequest,
};
use objc2_quartz_core::kCACornerCurveContinuous;
use objc2_web_kit::{
    WKFindConfiguration, WKFindResult, WKNavigationAction, WKUIDelegate, WKWebView,
    WKWebViewConfiguration, WKWindowFeatures,
};

use crate::config::Config;
use crate::input;
use crate::tabs::{self, Mru, TabId};

/// What the command bar is open for.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Cmd+T: open what's typed in a new tab.
    NewTab,
    /// Cmd+L: edit the current tab's URL.
    EditUrl,
    /// Cmd+F: find text in the page. Return = next match, Shift+Return = previous.
    Find,
    /// Cmd+E: pick a tab from a filtered list.
    Switch,
}

/// Rows shown at once in the tab switcher. Cmd+1…9 match these numbers.
const ROWS: usize = 9;
const ROW_HEIGHT: f64 = 34.0;
const BAR_HEIGHT: f64 = 60.0;
/// Virtual key codes (the same on every keyboard layout).
const KEY_TAB: u16 = 48;
const KEY_RETURN: u16 = 36;

struct Tab {
    id: TabId,
    view: Retained<WKWebView>,
}

pub struct Ivars {
    window: Retained<NSWindow>,
    /// The window's content view: holds the visible tab's web view, with the bar on top.
    root: Retained<NSView>,
    bar: Retained<NSVisualEffectView>,
    field: Retained<NSTextField>,
    /// Switcher rows, reused: their text changes, they're never recreated.
    rows: Vec<Retained<NSTextField>>,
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

        // Switcher rows: plain non-editable labels. The selected one gets a light background.
        let rows: Vec<_> = (0..ROWS)
            .map(|_| {
                let row = NSTextField::labelWithString(&NSString::new(), mtm);
                row.setFont(Some(&NSFont::systemFontOfSize(15.0)));
                row.setTextColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.85)));
                row.setLineBreakMode(NSLineBreakMode::ByTruncatingTail); // "Long title…"
                row.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.12)));
                row.setHidden(true);
                bar.addSubview(&row);
                row
            })
            .collect();
        root.addSubview(&bar);

        let this = Self::alloc(mtm).set_ivars(Ivars {
            window: window.retain(),
            root,
            bar,
            field,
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
            // unsafe: plain constructor, marked unsafe by the binding; main thread only.
            web_config: unsafe { WKWebViewConfiguration::new(mtm) },
        });
        // unsafe: calling NSObject's `init` on our freshly allocated object, as every
        // Objective-C object must be initialized once before use.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // unsafe: the delegate is a weak reference, so we must keep `this` alive ourselves.
        // main() keeps it alive for the life of the app.
        unsafe { this.ivars().field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        window.setContentView(Some(&this.ivars().root));

        let first = this.add_tab(&this.ivars().web_config);
        load(&first, &cfg.home_url);
        this
    }

    /// Ctrl+Tab needs to know when Ctrl is released, which no menu shortcut can tell us.
    /// A "local monitor" sees every key event in our app before any view does (so a web
    /// page can't swallow Ctrl+Tab). Returning null from it drops the event.
    pub fn install_key_monitor(this: &Retained<Self>) -> Option<Retained<AnyObject>> {
        let browser = this.clone();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // unsafe: AppKit passes a valid event that lives at least for this call.
            let e = unsafe { event.as_ref() };
            let flags = e.modifierFlags();
            let ctrl = flags.contains(NSEventModifierFlags::Control);
            match e.r#type() {
                NSEventType::KeyDown if ctrl && e.keyCode() == KEY_TAB => {
                    browser.cycle_step(flags.contains(NSEventModifierFlags::Shift));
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

    fn view_of(&self, id: TabId) -> Option<Retained<WKWebView>> {
        self.ivars().tabs.borrow().iter().find(|t| t.id == id).map(|t| t.view.clone())
    }

    fn current_view(&self) -> Option<Retained<WKWebView>> {
        self.view_of(self.ivars().current.get()?)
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
    /// Only the visible tab is in the view tree.
    fn display(&self, id: TabId) {
        let iv = self.ivars();
        let Some(view) = self.view_of(id) else { return };
        if let Some(old) = self.current_view() {
            old.removeFromSuperview();
        }
        view.setFrame(iv.root.bounds());
        // Below the bar, so the bar stays on top of every page.
        iv.root.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, Some(&iv.bar));
        iv.current.set(Some(id));
        if iv.bar.isHidden() {
            iv.window.makeFirstResponder(Some(&view));
        }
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
        match next {
            None => self.open_bar(Mode::NewTab), // no new-tab page: an empty browser is just the bar
            Some(next) => {
                self.show(next);
                if iv.mode.get() != Mode::NewTab {
                    self.hide_bar();
                }
            }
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

    fn open_bar(&self, mode: Mode) {
        let iv = self.ivars();
        iv.mode.set(mode);
        let (text, placeholder) = match mode {
            Mode::NewTab => (String::new(), "Search, enter address, or / for commands"),
            Mode::EditUrl => (current_url(self.current_view()), "Search, enter address, or / for commands"),
            Mode::Find => (iv.last_find.borrow().clone(), "Find in page"),
            Mode::Switch => (String::new(), "Switch to tab"),
        };
        iv.field.setStringValue(&NSString::from_str(&text));
        iv.field.setPlaceholderString(Some(&NSString::from_str(placeholder)));
        iv.field.setTextColor(Some(&NSColor::whiteColor()));
        for row in &iv.rows {
            row.setHidden(true);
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
        let width = (area.width - 80.0).min(680.0);
        let list = if rows > 0 { rows as f64 * ROW_HEIGHT + 10.0 } else { 0.0 };
        let height = BAR_HEIGHT + list;
        // The bar's top edge stays put as it grows. Find sits near the top, out of the
        // way of the matches it highlights; the others sit in the upper middle.
        let top = match iv.mode.get() {
            Mode::Find => area.height - 40.0,
            _ => area.height * 0.62 + BAR_HEIGHT,
        };
        iv.bar.setFrame(NSRect::new(
            NSPoint::new(((area.width - width) / 2.0).round(), (top - height).round()),
            NSSize::new(width, height),
        ));
        // AppKit's y axis points up, so "top of the bar" is the largest y.
        iv.field.setFrame(NSRect::new(NSPoint::new(20.0, height - 45.0), NSSize::new(width - 40.0, 30.0)));
        for (i, row) in iv.rows.iter().enumerate() {
            let y = height - BAR_HEIGHT - (i as f64 + 1.0) * ROW_HEIGHT;
            row.setFrame(NSRect::new(NSPoint::new(10.0, y), NSSize::new(width - 20.0, ROW_HEIGHT - 4.0)));
        }
    }

    /// Re-filters the switcher list. `first_open` preselects the previous tab, so
    /// Cmd+E then Return flips between your last two tabs.
    fn refresh_switcher(&self, first_open: bool) {
        let iv = self.ivars();
        let items: Vec<(String, String)> = iv
            .tabs
            .borrow()
            .iter()
            .map(|t| (title(&t.view), current_url(Some(t.view.clone()))))
            .collect();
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

    fn move_selection(&self, delta: isize) {
        let iv = self.ivars();
        let count = iv.results.borrow().len() as isize;
        if count == 0 {
            return;
        }
        iv.selected.set((iv.selected.get() as isize + delta).rem_euclid(count) as usize);
        let items: Vec<(String, String)> = iv
            .tabs
            .borrow()
            .iter()
            .map(|t| (title(&t.view), current_url(Some(t.view.clone()))))
            .collect();
        self.draw_rows(&items);
    }

    fn draw_rows(&self, items: &[(String, String)]) {
        let iv = self.ivars();
        let results = iv.results.borrow();
        let selected = iv.selected.get();
        // Scroll the 9-row window so the selection is always visible.
        let start = selected.saturating_sub(ROWS - 1);
        let current = iv.tabs.borrow().iter().position(|t| Some(t.id) == iv.current.get());
        let shown = results.len().min(ROWS);
        self.layout_bar(shown);
        for (i, row) in iv.rows.iter().enumerate() {
            let Some(&pos) = results.get(start + i) else {
                row.setHidden(true);
                continue;
            };
            let (title, url) = &items[pos];
            // Number = position among all tabs, so it matches Cmd+1…9. • marks the current tab.
            let mark = if Some(pos) == current { "•" } else { " " };
            let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or("");
            let text = format!(" {}{mark}  {}   —   {host}", pos + 1, if title.is_empty() { url } else { title });
            row.setStringValue(&NSString::from_str(&text));
            row.setDrawsBackground(start + i == selected);
            row.setHidden(false);
        }
    }

    fn hide_bar(&self) {
        let iv = self.ivars();
        if iv.tabs.borrow().is_empty() {
            return; // nothing to go back to
        }
        iv.bar.setHidden(true);
        if let Some(view) = self.current_view() {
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
                    self.hide_bar();
                    self.show(id);
                }
            }
            mode => {
                let Some(url) = input::resolve(&text, &iv.search, &iv.slash) else { return };
                // Cmd+L + Return replaces the current page; Cmd+T, or Cmd+Return anywhere,
                // opens a new tab.
                let view = match (mode, self.current_view()) {
                    (Mode::EditUrl, Some(view)) if !new_tab => view,
                    _ => self.add_tab(&iv.web_config),
                };
                load(&view, &url);
                self.hide_bar();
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

fn title(view: &WKWebView) -> String {
    // unsafe: reading the page title property; marked unsafe by the binding.
    unsafe { view.title() }.map(|s| s.to_string()).unwrap_or_default()
}
