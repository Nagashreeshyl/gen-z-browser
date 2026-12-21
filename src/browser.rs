//! Tabs (with no tab bar), the floating glass command bar and its lists, the video home
//! page, private tabs, downloads and page tools (zoom, reader, picture in picture).
//!
//! `Browser` is an Objective-C class written in Rust. It has to be one, because AppKit
//! and WebKit call back into it: menu shortcuts call its action methods, the text field
//! tells it about typing and Return/Escape, and WebKit reports page loads, popups and
//! downloads.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject, Sel};
use objc2::{ClassType, DefinedClass, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameDarkAqua, NSApplication,
    NSAutoresizingMaskOptions, NSColor, NSControl, NSControlTextEditingDelegate, NSEvent,
    NSEventMask, NSEventModifierFlags, NSEventType, NSFocusRingType, NSFont, NSFontWeightMedium,
    NSFontWeightRegular, NSImage, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode,
    NSMenuItem, NSPasteboard, NSPasteboardTypeString, NSTextAlignment, NSTextField,
    NSTextFieldDelegate, NSTextView, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowOrderingMode, NSWorkspace,
};
use objc2_foundation::{
    NSArray, NSBundle, NSData, NSDictionary, NSError, NSHTTPURLResponse, NSMutableURLRequest, NSNotification,
    NSObject, NSObjectProtocol, NSOperationQueue, NSProgressReporting, NSRect, NSSize, NSPoint,
    NSString, NSURL, NSURLRequest, NSUUID, NSURLResponse, NSURLSession, NSURLSessionConfiguration,
};
use objc2_local_authentication::{LAContext, LAPolicy};
use objc2_quartz_core::kCACornerCurveContinuous;
use objc2_web_kit::{
    WKDownload, WKDownloadDelegate, WKFindConfiguration, WKFindResult, WKNavigation,
    WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate, WKNavigationResponse,
    WKNavigationResponsePolicy, WKNavigationType, WKScriptMessage, WKScriptMessageHandler, WKUIDelegate,
    WKMediaCaptureType, WKPermissionDecision, WKSecurityOrigin, WKFrameInfo,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKContentWorld, WKWebView, WKWebViewConfiguration, WKWebsiteDataStore, WKWindowFeatures,
};

use crate::config::Config;
use crate::home::{self, Source};
use crate::import;
use crate::input;
use crate::keys::{self, Shortcut};
use crate::store::{self, Bookmarks, Entry, History};
use crate::tabs::{self, Mru, TabId};
use crate::terminal::{self, Terminal};
use crate::accounts;
use crate::memory;
use crate::passwords;
use crate::zoom::{self, Zooms};

/// What the command bar is open for.
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    /// Cmd+T: open what's typed in a new tab (the home page shows behind the bar).
    NewTab,
    /// Cmd+Shift+N: the same, in a new private tab.
    NewPrivate,
    /// Cmd+L: edit the current tab's URL.
    EditUrl,
    /// Cmd+F: find text in the page. Return = next match, Shift+Return = previous.
    Find,
    /// Cmd+E: pick a tab from a filtered list.
    Switch,
    /// Cmd+K: run any action by name.
    Palette,
    Bookmarks,
    History,
    Downloads,
    /// Pick a browser (or an exported file) to import bookmarks from.
    Import,
    /// ⌘⇧L: pick a saved account to sign in with.
    Accounts,
    /// You just signed in somewhere: save that password?
    SavePassword,
    /// A site asks for the camera or microphone (video calls such as Google Meet).
    Media,
    /// Split screen's empty side: pick an open tab, or type an address, to show there.
    SplitPick,
    /// ⌘⇧S: pick a space.
    Spaces,
    /// ⌘⇧M: every tab and terminal in every space, by memory.
    Memory,
    /// Loaded extensions, and a row to add one.
    Extensions,
}

/// What choosing a list row does.
#[derive(Clone)]
enum Pick {
    Tab(TabId),
    Url(String),
    /// An index into `keys::ACTIONS`.
    Action(usize),
    /// An index into the downloads list.
    Download(usize),
    /// An index into `import::detect()`, or None for "From a bookmarks file…".
    Import(Option<usize>),
    /// A saved account's email.
    Account(String),
    /// A website login saved by the password manager.
    Login(passwords::Login),
    /// Save the offered password (true) or not.
    SavePassword(bool),
    /// Let the asking site use the camera/microphone (true) or not.
    Media(bool),
    /// An index into the spaces list.
    Space(usize),
    /// The space picker's "Create space" row.
    NewSpace(String),
    /// The memory popup's first row: put every background tab to sleep.
    SleepAll,
    /// Open an extension's settings page (an index into `extensions::list()`).
    Extension(usize),
    /// The extensions list's "Add extension" row.
    AddExtension,
}

/// One row of the bar's list: a short lead (tab number), a title, a right-hand note.
struct Item {
    lead: String,
    title: String,
    trail: String,
    /// None = an information row (such as "No bookmarks yet") that can't be chosen.
    pick: Option<Pick>,
}

// Sizes, in points.
/// Rows shown at once. Cmd+1…9 match the switcher's numbers.
const ROWS: usize = 9;
const ROW_HEIGHT: f64 = 38.0;
const BAR_HEIGHT: f64 = 58.0;
const BAR_WIDTH: f64 = 640.0;
const RADIUS: f64 = 20.0;
const ROW_RADIUS: f64 = 10.0;
/// Virtual key codes (the same on every keyboard layout).
const KEY_TAB: u16 = 48;
const KEY_RETURN: u16 = 36;
const KEY_ESCAPE: u16 = 53;
/// The home page's origin. It isn't fetched; it only gives the page a stable web address
/// so YouTube's player accepts being embedded in it.
const HOME_ORIGIN: &str = "https://home.genz.local/";
/// The origin of our own full-screen pages (the welcome tour, settings). Only pages at
/// this address, loaded by us, may send messages to the app.
const PANEL_HOST: &str = "app.genz.local";
const WELCOME_HTML: &str = include_str!("welcome.html");
const SETTINGS_HTML: &str = include_str!("settings.html");
const READER_JS: &str = include_str!("reader.js");
const FILL_JS: &str = include_str!("fill.js");
const CAPTURE_JS: &str = include_str!("capture.js");
const PIP_JS: &str = include_str!("pip.js");
const HINTS_JS: &str = include_str!("hints.js");
/// The terminal page and the xterm.js files it's assembled from (see term_page).
const TERM_HTML: &str = include_str!("term/term.html");
const XTERM_JS: &str = include_str!("term/xterm.js");
const XTERM_CSS: &str = include_str!("term/xterm.css");
const FIT_JS: &str = include_str!("term/addon-fit.js");
/// Terminal pages load at this address. Only a page here, in a terminal tab, may type
/// into a shell.
const TERM_HOST: &str = "terminal.genz.local";


/// A space that isn't in front. Its tabs have no web views, so they use no memory;
/// the tab you were on reloads when you come back, the others when you open them.
#[derive(Default)]
struct Away {
    tabs: Vec<Tab>,
    mru: Mru,
    current: Option<TabId>,
}

/// A camera/microphone question: the site's host, what it wants, WebKit's callback.
type MediaAsk = (String, isize, RcBlock<dyn Fn(WKPermissionDecision)>);

/// A sign-in that went to a new page between the email step and the password step:
/// the fill runs again when that page loads (for 20 seconds, on the same site).
struct PendingFill {
    view: Retained<WKWebView>,
    site: String,
    user: String,
    password: String,
    until: Instant,
}

/// A tab. Its web view exists only while the tab is loaded: tabs restored from the last
/// session have just an address and title until you open them, so they cost no memory.
struct Tab {
    id: TabId,
    view: RefCell<Option<Retained<WKWebView>>>,
    url: RefCell<String>,
    title: RefCell<String>,
    /// Private tabs keep no history or cookies and are never saved.
    private: bool,
    /// A private tab you left: covered until Touch ID (or your password) opens it.
    locked: Cell<bool>,
    /// A terminal tab's shell, once started. It keeps running while the tab is off
    /// screen; closing the tab ends it.
    term: RefCell<Option<Terminal>>,
    /// When you last looked at this tab: it goes to sleep after the idle time.
    seen: Cell<Instant>,
    /// The memory warning was dismissed at this many MB: quiet until it doubles.
    warned_at: Cell<Option<u64>>,
    /// Pinned tabs come first in the switcher and never go to sleep on their own.
    pinned: Cell<bool>,
}

#[derive(Clone, Copy, PartialEq)]
enum DownloadState {
    Running,
    Done,
    Failed,
}

struct Download {
    task: Retained<WKDownload>,
    name: String,
    path: Option<PathBuf>,
    state: Cell<DownloadState>,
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
    /// The hairline between the field and the list.
    divider: Retained<NSView>,
    /// List rows, reused: their text changes, they're never recreated.
    rows: Vec<Row>,
    /// A small glass pill at the bottom for short messages ("Bookmarked").
    toast: Retained<NSVisualEffectView>,
    toast_label: Retained<NSTextField>,
    /// Covers a locked private tab.
    lock_screen: Retained<NSView>,
    /// Tabs in the order they were opened (= switcher order).
    tabs: RefCell<Vec<Tab>>,
    current: Cell<Option<TabId>>,
    next_id: Cell<TabId>,
    mru: RefCell<Mru>,
    /// Split screen: the tabs on the left and right. `current` is the side you're on.
    split: Cell<Option<(TabId, TabId)>>,
    /// Splitting, waiting for a tab for the empty side: Some(true) = the right side.
    pending_split: Cell<Option<bool>>,
    /// A site waiting to hear if it may use the camera/microphone: its host, what it
    /// wants, and WebKit's answer callback.
    media_ask: RefCell<Option<MediaAsk>>,
    /// Sites you allowed this launch (host, what): they don't ask again until you quit.
    media_ok: RefCell<Vec<(String, isize)>>,
    /// A two-step sign-in waiting for its password page.
    pending_fill: RefCell<Option<PendingFill>>,
    /// Until then, don't offer to save a password: Gen Z itself just filled it.
    quiet_until: Cell<Instant>,
    /// A login just sent from a page, waiting for "Save password?".
    offer: RefCell<Option<(passwords::Login, String)>>,
    /// While Ctrl is held after Ctrl+Tab: how many steps back in MRU order we are.
    cycle: Cell<Option<isize>>,
    /// The bar's list and which row is selected (None = nothing picked yet: Return
    /// opens what's typed).
    items: RefCell<Vec<Item>>,
    selected: Cell<Option<usize>>,
    mode: Cell<Mode>,
    /// Text last searched with Cmd+F, kept so Cmd+F again starts from it.
    last_find: RefCell<String>,
    search: RefCell<String>,
    /// Slash commands: name → URL template with `{q}`.
    slash: BTreeMap<String, String>,
    bindings: RefCell<BTreeMap<&'static str, Option<Shortcut>>>,
    bookmarks: RefCell<Bookmarks>,
    history: RefCell<History>,
    downloads: RefCell<Vec<Download>>,
    /// The home page's web view. It exists only while the home page is on screen, so
    /// its video costs nothing the rest of the time.
    home: RefCell<Option<Retained<WKWebView>>>,
    /// The home video, already resolved to a YouTube or file link.
    home_video: RefCell<Option<String>>,
    zooms: RefCell<Zooms>,
    /// The full-screen page on top (welcome tour or settings): the frosted glass behind
    /// it, and its web view. Both exist only while it's open.
    panel: RefCell<Option<(Retained<NSVisualEffectView>, Retained<WKWebView>)>>,
    /// Settings is waiting for new keys for this action ("global" = the global hotkey).
    recording: RefCell<Option<String>>,
    /// Fetches wallpaper pages to find their video. Its callbacks run on the main thread.
    session: Retained<NSURLSession>,
    /// The base configuration: it holds the scripts, ad blocking and message handlers
    /// every normal tab gets. Tabs themselves use their space's copy of it.
    web_config: Retained<WKWebViewConfiguration>,
    /// The spaces (see spaces.rs), in Ctrl+1, Ctrl+2, Ctrl+3 order.
    spaces: RefCell<Vec<crate::spaces::Space>>,
    /// Which space is in front: an index into `spaces`.
    space: Cell<usize>,
    /// Each space's tabs while it isn't in front (the one in front has an empty entry;
    /// its tabs are in `tabs`, `mru` and `current`).
    away: RefCell<Vec<Away>>,
    /// Each space's configuration: a copy of `web_config` with the space's cookie store.
    space_configs: RefCell<Vec<Retained<WKWebViewConfiguration>>>,
    /// The bottom-right label with the space's name; clicking it opens the space picker.
    space_badge: Retained<NSVisualEffectView>,
    space_badge_text: Retained<NSTextField>,
    /// A space whose ⌘⌫ was pressed once: the second press deletes it.
    delete_space: Cell<Option<usize>>,
    /// Terminal tabs' configuration. Only it has the `genzTerm` message handler, which
    /// types into a shell, so no web page can ever reach that handler.
    term_config: Retained<WKWebViewConfiguration>,
    /// Background tabs go to sleep after this long.
    idle_limit: Cell<Duration>,
    /// Warn when a background tab passes this many MB (None = never).
    alert_mb: Cell<Option<u64>>,
    /// Sites never put to sleep.
    never_sleep: Vec<String>,
    /// A thin line along the top in the space's accent colour (hidden for Personal).
    space_line: Retained<NSView>,
    /// Tabs you closed, newest last, for ⌘⇧T.
    closed: RefCell<Vec<Entry>>,
}

/// One list row: a rounded highlight with a lead, title and right-hand note.
struct Row {
    view: Retained<NSView>,
    lead: Retained<NSTextField>,
    title: Retained<NSTextField>,
    trail: Retained<NSTextField>,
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
            // ⌘T again while the new-tab bar is open closes it.
            let iv = self.ivars();
            if !iv.bar.isHidden() && iv.mode.get() == Mode::NewTab {
                self.hide_bar();
            } else {
                self.open_bar(Mode::NewTab);
            }
        }

        #[unsafe(method(newPrivateTab:))]
        fn new_private_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::NewPrivate);
        }

        #[unsafe(method(editURL:))]
        fn edit_url_action(&self, _sender: Option<&AnyObject>) {
            if self.page().is_some() {
                self.open_bar(Mode::EditUrl);
            }
        }

        #[unsafe(method(findInPage:))]
        fn find_action(&self, _sender: Option<&AnyObject>) {
            if self.page().is_some() {
                self.open_bar(Mode::Find);
            }
        }

        #[unsafe(method(switchTab:))]
        fn switch_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Switch);
        }

        #[unsafe(method(commandPalette:))]
        fn palette_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Palette);
        }

        #[unsafe(method(showBookmarks:))]
        fn bookmarks_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Bookmarks);
        }

        #[unsafe(method(showHistory:))]
        fn history_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::History);
        }

        #[unsafe(method(showDownloads:))]
        fn downloads_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Downloads);
        }

        #[unsafe(method(splitRight:))]
        fn split_right_action(&self, _sender: Option<&AnyObject>) {
            self.split_to(true);
        }

        #[unsafe(method(splitLeft:))]
        fn split_left_action(&self, _sender: Option<&AnyObject>) {
            self.split_to(false);
        }

        #[unsafe(method(splitClose:))]
        fn split_close_action(&self, _sender: Option<&AnyObject>) {
            self.split_close();
        }

        #[unsafe(method(quickSignIn:))]
        fn quick_sign_in_action(&self, _sender: Option<&AnyObject>) {
            self.quick_sign_in();
        }

        #[unsafe(method(openSettings:))]
        fn settings_action(&self, _sender: Option<&AnyObject>) {
            self.show_settings();
        }

        #[unsafe(method(showTour:))]
        fn tour_action(&self, _sender: Option<&AnyObject>) {
            self.show_tour();
        }

        #[unsafe(method(importBookmarks:))]
        fn import_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Import);
        }

        #[unsafe(method(addBookmark:))]
        fn add_bookmark_action(&self, _sender: Option<&AnyObject>) {
            self.toggle_bookmark();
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

        #[unsafe(method(linkHints:))]
        fn link_hints_action(&self, _sender: Option<&AnyObject>) {
            self.link_hints("open");
        }

        #[unsafe(method(linkHintsCopy:))]
        fn link_hints_copy_action(&self, _sender: Option<&AnyObject>) {
            self.link_hints("copy");
        }

        #[unsafe(method(copyURL:))]
        fn copy_url_action(&self, _sender: Option<&AnyObject>) {
            let Some(view) = self.page() else { return };
            let url = url_of(&view);
            if url.is_empty() || self.is_terminal(&view) {
                return;
            }
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            // unsafe: NSPasteboardTypeString is a constant AppKit defines.
            board.setString_forType(&NSString::from_str(&url), unsafe { NSPasteboardTypeString });
            self.toast("Address copied");
        }

        #[unsafe(method(togglePin:))]
        fn toggle_pin_action(&self, _sender: Option<&AnyObject>) {
            let iv = self.ivars();
            let Some(i) = iv.current.get().filter(|_| !self.home_on_screen()).and_then(|id| self.tab_index(id)) else {
                return;
            };
            // Pinned tabs sit together at the front, so they're tabs 1, 2, … in the switcher.
            let mut tabs = iv.tabs.borrow_mut();
            let tab = tabs.remove(i);
            let pin = !tab.pinned.get();
            tab.pinned.set(pin);
            let at = tabs.iter().take_while(|t| t.pinned.get()).count();
            tabs.insert(at, tab);
            drop(tabs);
            self.save_session();
            self.toast(if pin { "Pinned: first in ⌘E, never put to sleep" } else { "Unpinned" });
        }

        #[unsafe(method(reopenTab:))]
        fn reopen_tab_action(&self, _sender: Option<&AnyObject>) {
            let Some(entry) = self.ivars().closed.borrow_mut().pop() else {
                self.toast("No closed tabs to bring back");
                return;
            };
            self.hide_bar();
            let id = self.push_tab(None, entry, false);
            self.show(id); // display() loads it (or starts a terminal in its folder)
        }

        #[unsafe(method(showMemory:))]
        fn show_memory_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Memory);
        }

        #[unsafe(method(sleepTab:))]
        fn sleep_tab_action(&self, _sender: Option<&AnyObject>) {
            if let Some(id) = self.ivars().current.get().filter(|_| !self.home_on_screen()) {
                self.sleep_tab(id);
                self.toast("Tab is asleep. It reloads when you open it");
            }
        }

        #[unsafe(method(newTerminal:))]
        fn new_terminal_action(&self, _sender: Option<&AnyObject>) {
            self.new_terminal();
        }

        /// WebKit asks for the key that protects encryption keys sites store (WhatsApp
        /// Web keeps its keys this way). These two methods aren't in Apple's public
        /// headers (WKUIDelegatePrivate); WebKit only calls them if they exist, and without
        /// them it reads its own Keychain item, which asked again after every update.
        #[unsafe(method(_webCryptoMasterKeyForWebView:))]
        fn web_crypto_key(&self, _view: &WKWebView) -> *mut NSData {
            crate::vault::web_crypto_key()
                .map_or(std::ptr::null_mut(), |k| Retained::autorelease_return(NSData::with_bytes(&k)))
        }

        #[unsafe(method(_webCryptoMasterKeyForWebView:completionHandler:))]
        fn web_crypto_key_async(&self, _view: &WKWebView, done: &block2::DynBlock<dyn Fn(*mut NSData)>) {
            let data = crate::vault::web_crypto_key().map(|k| NSData::with_bytes(&k));
            done.call((data.as_ref().map_or(std::ptr::null_mut(), |d| Retained::as_ptr(d).cast_mut()),));
        }

        /// Sent from a terminal's reading thread (through performSelectorOnMainThread)
        /// when its shell printed something.
        #[unsafe(method(terminalOutput:))]
        fn terminal_output_action(&self, _sender: Option<&AnyObject>) {
            self.terminal_output();
        }

        #[unsafe(method(spacePersonal:))]
        fn space_personal_action(&self, _sender: Option<&AnyObject>) {
            self.switch_space(0);
        }

        #[unsafe(method(spaceWork:))]
        fn space_work_action(&self, _sender: Option<&AnyObject>) {
            self.switch_space(1);
        }

        #[unsafe(method(spaceDev:))]
        fn space_dev_action(&self, _sender: Option<&AnyObject>) {
            self.switch_space(2);
        }

        #[unsafe(method(showExtensions:))]
        fn show_extensions_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Extensions);
        }

        #[unsafe(method(showSpaces:))]
        fn show_spaces_action(&self, _sender: Option<&AnyObject>) {
            self.open_bar(Mode::Spaces);
        }

        #[unsafe(method(closeTab:))]
        fn close_tab_action(&self, _sender: Option<&AnyObject>) {
            self.close_tab();
        }

        // unsafe (the calls inside): WebKit's binding marks these navigation calls unsafe
        // because they return an optional WKNavigation we ignore. Safe on the main thread.
        #[unsafe(method(back:))]
        fn back_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.page() { unsafe { w.goBack() }; }
        }

        #[unsafe(method(forward:))]
        fn forward_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.page() { unsafe { w.goForward() }; }
        }

        #[unsafe(method(reloadPage:))]
        fn reload_action(&self, _sender: Option<&AnyObject>) {
            if let Some(w) = self.page() { unsafe { w.reload() }; }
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

        #[unsafe(method(readerMode:))]
        fn reader_action(&self, _sender: Option<&AnyObject>) {
            self.reader();
        }

        #[unsafe(method(pictureInPicture:))]
        fn pip_action(&self, _sender: Option<&AnyObject>) {
            self.picture_in_picture();
        }

        /// Called by `performSelector:withObject:afterDelay:` a moment after a toast.
        #[unsafe(method(hideToast:))]
        fn hide_toast(&self, _sender: Option<&AnyObject>) {
            self.ivars().toast.setHidden(true);
        }
    }

    unsafe impl NSObjectProtocol for Browser {}

    // The text field reports to its delegate. unsafe: we promise to implement the
    // protocol's methods with the right signatures.
    unsafe impl NSControlTextEditingDelegate for Browser {
        // AppKit turns special keys into commands: Return = `insertNewline:`,
        // Escape = `cancelOperation:`, arrows = `moveUp:`/`moveDown:`,
        // Cmd+Backspace = `deleteToBeginningOfLine:`. Cmd+Return has no command of its
        // own and arrives as `noop:`, so we check the key itself.
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            let mode = self.ivars().mode.get();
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
            } else if mode != Mode::Find && command == sel!(moveDown:) {
                self.move_selection(1);
                true
            } else if mode != Mode::Find && command == sel!(moveUp:) {
                self.move_selection(-1);
                true
            } else if mode == Mode::Memory && command == sel!(deleteToBeginningOfLine:) {
                let iv = self.ivars();
                let pick = iv.selected.get().and_then(|i| iv.items.borrow().get(i)?.pick.clone());
                if let Some(Pick::Tab(id)) = pick {
                    self.close_by_id(id);
                    self.refresh_list(false);
                }
                true
            } else if mode == Mode::Spaces && command == sel!(deleteToBeginningOfLine:) {
                let iv = self.ivars();
                let pick = iv.selected.get().and_then(|i| iv.items.borrow().get(i)?.pick.clone());
                if let Some(Pick::Space(i)) = pick {
                    self.delete_space(i);
                }
                true
            } else if mode == Mode::Bookmarks && command == sel!(deleteToBeginningOfLine:) {
                self.delete_selected_bookmark();
                true
            } else {
                false // not ours: let the text field handle it (left/right, delete…)
            }
        }

        /// Called after every keystroke that changes the text.
        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _note: &NSNotification) {
            if self.ivars().mode.get() != Mode::Find {
                self.refresh_list(false);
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
            opener: &WKWebView,
            config: &WKWebViewConfiguration, // WebKit requires the new view to use this one
            _action: &WKNavigationAction,
            _features: &WKWindowFeatures,
        ) -> *mut WKWebView {
            // A terminal page never opens windows: the new one would get its handler.
            if self.is_terminal(opener) {
                return std::ptr::null_mut();
            }
            // A popup from a private tab uses the private tab's storage, so it's private too.
            // unsafe: plain property getters, marked unsafe by the binding.
            let private = unsafe { !config.websiteDataStore().isPersistent() };
            // WebKit loads the page into the view we return, so we don't load anything.
            // Objective-C methods named like this hand back an "autoreleased" object: the
            // caller takes its own reference before the autorelease pool frees ours.
            Retained::autorelease_return(self.add_tab(config, private))
        }

        /// A page called getUserMedia (camera/microphone). Without this WebKit refuses,
        /// so video calls couldn't start. Gen Z asks you in the bar, once per site per launch.
        #[unsafe(method(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:))]
        fn media_permission(
            &self,
            _view: &WKWebView,
            origin: &WKSecurityOrigin,
            _frame: &WKFrameInfo,
            kind: WKMediaCaptureType,
            decide: &block2::DynBlock<dyn Fn(WKPermissionDecision)>,
        ) {
            // unsafe: plain property getter.
            let host = unsafe { origin.host() }.to_string();
            let iv = self.ivars();
            if iv.media_ok.borrow().contains(&(host.clone(), kind.0)) {
                decide.call((WKPermissionDecision::Grant,));
                return;
            }
            // A second ask while one is open: refuse the older one.
            if let Some((_, _, old)) = iv.media_ask.borrow_mut().take() {
                old.call((WKPermissionDecision::Deny,));
            }
            *iv.media_ask.borrow_mut() = Some((host, kind.0, decide.copy()));
            self.open_bar(Mode::Media);
        }
    }

    // WKNavigationDelegate: WebKit reports page-load progress here and asks what to do
    // with each link and response.
    unsafe impl WKNavigationDelegate for Browser {
        /// Before following a link. Cmd+click opens it in a new tab; links marked as
        /// downloads become downloads.
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_action(
            &self,
            view: &WKWebView,
            action: &WKNavigationAction,
            decide: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // A terminal page stays a terminal page: a link in it opens in a new tab.
            if self.is_terminal(view) {
                // unsafe: plain property getters on a valid object.
                let url = unsafe { action.request().URL() };
                let ours = url.as_ref().and_then(|u| u.host()).is_some_and(|h| h.to_string() == TERM_HOST);
                if !ours && let Some(url) = url.and_then(|u| u.absoluteString()) {
                    let config = self.config();
                    self.load_new(&self.add_tab(&config, false), &url.to_string());
                }
                decide.call((if ours { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
                return;
            }
            // Our own pages may never navigate away: a link in them opens in a new tab,
            // so no web page can ever load where the app's message channel is.
            if self.is_panel(view) {
                // unsafe: plain property getters on a valid object.
                let url = unsafe { action.request().URL() };
                let ours = url.as_ref().and_then(|u| u.host()).is_some_and(|h| h.to_string() == PANEL_HOST);
                if !ours && let Some(url) = url.and_then(|u| u.absoluteString()) {
                    self.close_panel();
                    let config = self.config();
                    self.load_new(&self.add_tab(&config, false), &url.to_string());
                }
                decide.call((if ours { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel },));
                return;
            }
            // unsafe: plain property getters on a valid object, marked unsafe by the binding.
            let (download, cmd_click, url) = unsafe {
                (
                    action.shouldPerformDownload(),
                    action.navigationType() == WKNavigationType::LinkActivated
                        && action.modifierFlags().contains(NSEventModifierFlags::Command),
                    action.request().URL().and_then(|u| u.absoluteString()).map(|s| s.to_string()),
                )
            };
            let policy = if download {
                WKNavigationActionPolicy::Download
            } else if let (true, Some(url)) = (cmd_click, url) {
                let config = self.config();
                let view = self.add_tab(&config, false);
                self.load_new(&view, &url);
                WKNavigationActionPolicy::Cancel
            } else {
                WKNavigationActionPolicy::Allow
            };
            decide.call((policy,));
        }

        /// After the server answers. Anything WebKit can't show (a zip, a dmg) or that the
        /// server marks as an attachment is downloaded instead of shown.
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn decide_response(
            &self,
            _view: &WKWebView,
            response: &WKNavigationResponse,
            decide: &block2::DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
        ) {
            // unsafe: plain property getters on valid objects.
            let showable = unsafe { response.canShowMIMEType() };
            // WebKit can hand over no response at all (seen while a page is closing), which
            // the binding's getter would panic on, so ask for it as an optional object.
            // unsafe: `response` is a plain getter returning an object or nil.
            let raw: Option<Retained<objc2_foundation::NSURLResponse>> = unsafe { msg_send![response, response] };
            let attachment = raw
                .and_then(|r| r.downcast::<NSHTTPURLResponse>().ok())
                .and_then(|r| r.valueForHTTPHeaderField(&NSString::from_str("Content-Disposition")))
                .is_some_and(|v| v.to_string().trim_start().to_lowercase().starts_with("attachment"));
            let policy = if !showable || attachment {
                WKNavigationResponsePolicy::Download
            } else {
                WKNavigationResponsePolicy::Allow
            };
            decide.call((policy,));
        }

        #[unsafe(method(webView:navigationAction:didBecomeDownload:))]
        fn action_download(&self, _view: &WKWebView, _action: &WKNavigationAction, task: &WKDownload) {
            self.start_download(task);
        }

        #[unsafe(method(webView:navigationResponse:didBecomeDownload:))]
        fn response_download(&self, view: &WKWebView, _response: &WKNavigationResponse, task: &WKDownload) {
            self.start_download(task);
            // A tab opened only to download a file would stay blank: close it.
            // (Its back/forward list is empty when no page ever showed in it.)
            // unsafe: plain property getters on a valid web view.
            let never_showed = unsafe { view.backForwardList().currentItem().is_none() };
            if never_showed && self.page().is_some_and(|p| std::ptr::eq(&*p, view)) {
                self.close_tab();
            }
        }

        /// "Commit" = the new page's address is final and its content starts arriving:
        /// the right moment to apply that site's remembered zoom.
        #[unsafe(method(webView:didCommitNavigation:))]
        fn did_commit(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            let zoom = self.ivars().zooms.borrow().get(&url_of(view));
            // unsafe: a plain property setter, marked unsafe by the binding.
            unsafe { view.setPageZoom(zoom) };
        }

        /// The page finished loading: remember it in history and in the saved session.
        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, view: &WKWebView, _navigation: Option<&WKNavigation>) {
            self.page_loaded(view);
        }
    }

    // WKScriptMessageHandler: messages from our own pages (`webkit.messageHandlers.genz`).
    unsafe impl WKScriptMessageHandler for Browser {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn message(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            // unsafe: a plain getter.
            let name = unsafe { message.name() }.to_string();
            if name == "genzPassword" {
                self.password_message(message);
            } else if name == "genzTerm" {
                self.terminal_message(message);
            } else {
                self.panel_message(message);
            }
        }
    }

    // WKDownloadDelegate: a download asks where to save, then reports how it ended.
    unsafe impl WKDownloadDelegate for Browser {
        #[unsafe(method(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:))]
        fn download_destination(
            &self,
            task: &WKDownload,
            _response: &NSURLResponse,
            name: &NSString,
            reply: &block2::DynBlock<dyn Fn(*mut NSURL)>,
        ) {
            let folder = PathBuf::from(std::env::var("HOME").unwrap_or_default()).join("Downloads");
            let path = store::unique_path(&folder, &name.to_string(), |p| p.exists());
            let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
            if let Some(d) = self.ivars().downloads.borrow_mut().iter_mut().find(|d| same(&d.task, task)) {
                d.name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                d.path = Some(path);
            }
            reply.call((Retained::as_ptr(&url) as *mut NSURL,));
        }

        #[unsafe(method(downloadDidFinish:))]
        fn download_finished(&self, task: &WKDownload) {
            self.download_ended(task, DownloadState::Done);
        }

        #[unsafe(method(download:didFailWithError:resumeData:))]
        fn download_failed(&self, task: &WKDownload, _error: &NSError, _resume: Option<&NSData>) {
            self.download_ended(task, DownloadState::Failed);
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
            layer.setShadowOffset(NSSize::new(0.0, -14.0));
        }
        // Dark appearance: the blur and every control inside render in Dark Mode, whatever
        // the system setting, so the bar is always black glass with white text.
        bar.setAppearance(dark().as_deref());
        bar.setHidden(true);

        let glass = glass_view(mtm, RADIUS);
        glass.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        bar.addSubview(&glass);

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

        // The toast: a small glass pill with one line of text.
        let toast = glass_view(mtm, 18.0);
        toast.setAppearance(dark().as_deref());
        let toast_label = label(mtm, 14.0, true, &primary());
        toast_label.setAlignment(NSTextAlignment::Center);
        toast.addSubview(&toast_label);
        toast.setHidden(true);

        // The lock screen: solid black, so nothing of the private page shows through.
        let lock_screen = lock_view(mtm, root.bounds());

        root.addSubview(&lock_screen);
        root.addSubview(&bar);
        root.addSubview(&toast);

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

        let saved_video = std::fs::read_to_string(home::saved_path()).ok().map(|s| s.trim().to_string());

        // The space colour line, above the pages (added after them).
        let space_line = {
            let size = root.bounds().size;
            let line = NSView::initWithFrame(
                NSView::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, size.height - 2.0), NSSize::new(size.width, 2.0)),
            );
            line.setWantsLayer(true);
            line.setAutoresizingMask(
                NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewMinYMargin,
            );
            root.addSubview(&line);
            line
        };
        // The space badge: a small glass pill in the bottom-right corner.
        let space_badge = glass_view(mtm, 12.0);
        space_badge.setAppearance(dark().as_deref());
        space_badge.setAutoresizingMask(NSAutoresizingMaskOptions::ViewMinXMargin | NSAutoresizingMaskOptions::ViewMaxYMargin);
        let space_badge_text = label(mtm, 12.0, true, &secondary());
        space_badge_text.setAlignment(NSTextAlignment::Center);
        space_badge.addSubview(&space_badge_text);
        root.addSubview(&space_badge);
        let all_spaces = crate::spaces::load();
        let base = make_config(mtm, false);
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window: window.retain(),
            root,
            bar,
            glass,
            icon,
            field,
            divider,
            rows,
            toast,
            toast_label,
            lock_screen,
            tabs: RefCell::new(Vec::new()),
            current: Cell::new(None),
            next_id: Cell::new(1),
            mru: RefCell::new(Mru::default()),
            cycle: Cell::new(None),
            items: RefCell::new(Vec::new()),
            selected: Cell::new(None),
            mode: Cell::new(Mode::NewTab),
            last_find: RefCell::new(String::new()),
            search: RefCell::new(input::search_template(&cfg.search).to_string()),
            slash: cfg.slash_commands(),
            bindings: RefCell::new(keys::bindings(&cfg.keys)),
            bookmarks: RefCell::new(Bookmarks::load()),
            history: RefCell::new(History::load()),
            downloads: RefCell::new(Vec::new()),
            home: RefCell::new(None),
            home_video: RefCell::new(saved_video.filter(|s| !s.is_empty())),
            panel: RefCell::new(None),
            split: Cell::new(None),
            pending_split: Cell::new(None),
            offer: RefCell::new(None),
            pending_fill: RefCell::new(None),
            media_ask: RefCell::new(None),
            media_ok: RefCell::new(Vec::new()),
            quiet_until: Cell::new(Instant::now()),
            recording: RefCell::new(None),
            zooms: RefCell::new(Zooms::load(cfg.default_zoom)),
            session,
            space_configs: RefCell::new(all_spaces.iter().map(|sp| space_config(&base, &sp.store)).collect()),
            web_config: base,
            space: Cell::new(0),
            away: RefCell::new(all_spaces.iter().map(|_| Away::default()).collect()),
            spaces: RefCell::new(all_spaces),
            space_badge,
            space_badge_text,
            delete_space: Cell::new(None),
            // GENZ_IDLE_SECONDS shortens the idle time, only so tests don't wait 5 minutes.
            idle_limit: Cell::new(
                std::env::var("GENZ_IDLE_SECONDS")
                    .ok()
                    .and_then(|s| s.parse().ok())
                    .map(Duration::from_secs)
                    .unwrap_or_else(|| memory::idle_limit(cfg.idle_minutes)),
            ),
            alert_mb: Cell::new(cfg.memory_alert.then_some(cfg.memory_alert_mb)),
            never_sleep: cfg.never_suspend.clone(),
            closed: RefCell::new(Vec::new()),
            space_line,
            term_config: {
                // unsafe: a plain constructor and setter. Terminal pages keep nothing on disk.
                unsafe {
                    let config = WKWebViewConfiguration::new(mtm);
                    config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
                    config
                }
            },
        });
        // unsafe: calling NSObject's `init` on our freshly allocated object, as every
        // Objective-C object must be initialized once before use.
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        // unsafe: the delegate is a weak reference, so we must keep `this` alive ourselves.
        // main() keeps it alive for the life of the app.
        unsafe { this.ivars().field.setDelegate(Some(ProtocolObject::from_ref(&*this))) };
        window.setContentView(Some(&this.ivars().root));
        // The password manager hears about sign-ins from normal tabs (not private ones).
        // unsafe: a plain getter, then registers `this` for "genzPassword" messages from
        // our own script world only, so page scripts can't post them.
        unsafe {
            let controller = this.ivars().web_config.userContentController();
            add_capture_script(&controller);
            controller.addScriptMessageHandler_contentWorld_name(
                ProtocolObject::from_ref(&*this),
                &WKContentWorld::defaultClientWorld(mtm),
                &NSString::from_str("genzPassword"),
            );
        }
        // unsafe: a plain getter, then registers `this` for terminal pages' messages.
        unsafe {
            this.ivars().term_config.userContentController().addScriptMessageHandler_name(
                ProtocolObject::from_ref(&*this),
                &NSString::from_str("genzTerm"),
            );
        }
        this.restore_session();
        // Once a minute: put idle background tabs to sleep and check for heavy ones.
        // A timer that fires once a minute costs nothing measurable.
        let target = this.retain();
        let tick = RcBlock::new(move |_timer: NonNull<objc2_foundation::NSTimer>| target.memory_tick());
        // unsafe: the run loop keeps the timer (and the block) alive for the app's life.
        let _ = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(60.0, true, &tick) };
        // Extensions (uBlock Origin Lite and any you added) load in the background.
        crate::extensions::start(mtm, crate::config::load().adblock);
        this.show_home(); // launch opens on the home page; the restored tabs wait behind it
        this
    }

    /// The global hotkey: from another app, bring Gen Z forward with the command bar
    /// open; pressed again while it's open, hide Gen Z and go back.
    pub fn summon(&self) {
        let iv = self.ivars();
        let app = NSApplication::sharedApplication(self.mtm());
        if app.isActive() && !iv.bar.isHidden() {
            self.hide_bar();
            app.hide(None);
            return;
        }
        app.unhide(None);
        #[allow(deprecated)] // `activate` won't take focus from the app in front
        app.activateIgnoringOtherApps(true);
        iv.window.makeKeyAndOrderFront(None);
        self.open_bar(Mode::NewTab);
    }

    /// The shortcut for an action, for the menu and the palette.
    pub fn shortcut(&self, id: &str) -> Option<Shortcut> {
        self.ivars().bindings.borrow().get(id).cloned().flatten()
    }

    /// Key handling that has to happen before any view sees the key. A "local monitor"
    /// sees every key event in our app first; returning null from it drops the event.
    /// - Ctrl+Tab: menu shortcuts can't tell when Ctrl is released, the monitor can.
    /// - Cmd+V on the home page: sets the home video from the clipboard.
    /// - Esc on the home page: back to the tab you were on.
    /// - Return on a locked private tab: ask for Touch ID again.
    pub fn install_key_monitor(this: &Retained<Self>) -> Option<Retained<AnyObject>> {
        let browser = this.clone();
        let handler = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            // unsafe: AppKit passes a valid event that lives at least for this call.
            let e = unsafe { event.as_ref() };
            let iv = browser.ivars();
            let flags = e.modifierFlags();
            let ctrl = flags.contains(NSEventModifierFlags::Control);
            let cmd = flags.contains(NSEventModifierFlags::Command);
            // While the tour or settings is open, keys belong to that page.
            let bar_hidden = iv.bar.isHidden() && iv.panel.borrow().is_none();
            let key_down = e.r#type() == NSEventType::KeyDown;
            if key_down && iv.recording.borrow().is_some() {
                browser.recorded(e);
                std::ptr::null_mut()
            } else if key_down && !iv.bar.isHidden() && e.keyCode() == KEY_ESCAPE {
                // Esc always closes the bar, even when a page (Meet, say) took the
                // keyboard focus from it and would otherwise get the key.
                browser.hide_bar();
                std::ptr::null_mut()
            } else if key_down && ctrl && e.keyCode() == KEY_TAB {
                browser.cycle_step(flags.contains(NSEventModifierFlags::Shift));
                std::ptr::null_mut()
            } else if key_down
                && cmd
                && bar_hidden
                && browser.home_on_screen()
                && e.charactersIgnoringModifiers().is_some_and(|c| c.to_string() == "v")
            {
                browser.paste_home_video();
                std::ptr::null_mut()
            } else if key_down && bar_hidden && browser.home_on_screen() && e.keyCode() == KEY_ESCAPE {
                if let Some(id) = iv.current.get() {
                    browser.show(id);
                }
                std::ptr::null_mut()
            } else if key_down
                && bar_hidden
                && let Some(i) = browser.option_shortcut(e)
            {
                // Option-only shortcuts (Option+arrows for split screen). Web pages would
                // take these keys before the menu sees them, so they're caught here.
                browser.run_action(i);
                std::ptr::null_mut()
            } else if e.r#type() == NSEventType::LeftMouseDown && {
                let p = iv.root.convertPoint_fromView(e.locationInWindow(), None);
                let f = iv.space_badge.frame();
                !iv.space_badge.isHidden() && p.x >= f.origin.x && p.x <= f.origin.x + f.size.width && p.y >= f.origin.y && p.y <= f.origin.y + f.size.height
            } {
                // The space badge: open the space picker (the page doesn't get this click).
                browser.open_bar(Mode::Spaces);
                std::ptr::null_mut()
            } else if e.r#type() == NSEventType::LeftMouseDown {
                // A click outside the bar closes it (the click still reaches the page).
                if !iv.bar.isHidden() {
                    let p = iv.root.convertPoint_fromView(e.locationInWindow(), None);
                    let f = iv.bar.frame();
                    let inside = p.x >= f.origin.x && p.x <= f.origin.x + f.size.width && p.y >= f.origin.y && p.y <= f.origin.y + f.size.height;
                    if !inside {
                        browser.hide_bar();
                    }
                }
                browser.split_click(e.locationInWindow().x);
                event.as_ptr()
            } else if key_down && bar_hidden && !iv.lock_screen.isHidden() && e.keyCode() == KEY_RETURN {
                browser.unlock_current();
                std::ptr::null_mut()
            } else if e.r#type() == NSEventType::FlagsChanged && !ctrl {
                browser.cycle_end();
                event.as_ptr()
            } else {
                event.as_ptr()
            }
        });
        // unsafe: the binding marks this unsafe; the block is valid and AppKit keeps its
        // own reference to it. The returned token must stay alive to keep the monitor.
        unsafe {
            NSEvent::addLocalMonitorForEventsMatchingMask_handler(
                NSEventMask::KeyDown | NSEventMask::FlagsChanged | NSEventMask::LeftMouseDown,
                &handler,
            )
        }
    }

    /// The action whose shortcut is this Option key press (no Cmd or Ctrl), if any.
    fn option_shortcut(&self, e: &NSEvent) -> Option<usize> {
        let flags = e.modifierFlags();
        if !flags.contains(NSEventModifierFlags::Option)
            || flags.intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control)
        {
            return None;
        }
        let key = crate::hotkey::key_for(e.keyCode())?;
        let shift = flags.contains(NSEventModifierFlags::Shift);
        let bindings = self.ivars().bindings.borrow();
        keys::ACTIONS.iter().position(|a| {
            bindings.get(a.id).cloned().flatten().is_some_and(|s| s.alt && !s.cmd && !s.ctrl && s.shift == shift && s.key == key)
        })
    }

    // ---------- tabs ----------

    fn tab_index(&self, id: TabId) -> Option<usize> {
        self.ivars().tabs.borrow().iter().position(|t| t.id == id)
    }

    /// The current tab's web view, if it's loaded and on screen (not under the home page).
    fn page(&self) -> Option<Retained<WKWebView>> {
        if self.home_on_screen() {
            return None;
        }
        let id = self.ivars().current.get()?;
        self.ivars().tabs.borrow().iter().find(|t| t.id == id)?.view.borrow().clone()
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
        // unsafe: both delegates are weak references; `self` lives as long as the app.
        unsafe {
            view.setUIDelegate(Some(ProtocolObject::from_ref(self)));
            view.setNavigationDelegate(Some(ProtocolObject::from_ref(self)));
        }
        crate::extensions::tab_opened(&view);
        view
    }

    /// Makes a new loaded tab and puts it in front.
    fn add_tab(&self, config: &WKWebViewConfiguration, private: bool) -> Retained<WKWebView> {
        let view = self.make_web_view(config);
        let id = self.push_tab(Some(view.clone()), Entry { url: String::new(), title: String::new() }, private);
        self.show(id);
        view
    }

    fn push_tab(&self, view: Option<Retained<WKWebView>>, entry: Entry, private: bool) -> TabId {
        let iv = self.ivars();
        let id = iv.next_id.get();
        iv.next_id.set(id + 1);
        iv.tabs.borrow_mut().push(Tab {
            id,
            view: RefCell::new(view),
            url: RefCell::new(entry.url),
            title: RefCell::new(entry.title),
            private,
            locked: Cell::new(false),
            term: RefCell::new(None),
            seen: Cell::new(Instant::now()),
            warned_at: Cell::new(None),
            pinned: Cell::new(false),
        });
        id
    }

    /// Puts tab `id` on screen and makes it the most recently used.
    fn show(&self, id: TabId) {
        self.display(id);
        self.ivars().mru.borrow_mut().touch(id);
        self.unlock_current();
        self.save_session();
    }

    /// Puts tab `id` on screen without changing MRU order (used while Ctrl+Tab cycles).
    /// Only visible pages are in the view tree. An unloaded tab loads now. In split
    /// screen, `id` replaces the side you're on (or just gets the focus if it's showing).
    fn display(&self, id: TabId) {
        let iv = self.ivars();
        if self.tab_index(id).is_none() {
            return;
        }
        self.drop_home();
        let old = iv.current.get();
        for tab in iv.tabs.borrow().iter().filter(|t| Some(t.id) == old || t.id == id) {
            tab.seen.set(Instant::now()); // idle time counts from when you leave a tab
        }
        if let Some((left, right)) = iv.split.get()
            && id != left
            && id != right
        {
            iv.split.set(Some(if old == Some(left) { (id, right) } else { (left, id) }));
        }
        let visible: Vec<TabId> = match iv.split.get() {
            Some((left, right)) => vec![left, right],
            None => vec![id],
        };
        let tabs = iv.tabs.borrow();
        for tab in tabs.iter() {
            if !visible.contains(&tab.id) {
                if let Some(view) = tab.view.borrow().as_ref() {
                    view.removeFromSuperview();
                }
                // Leaving a private tab locks it.
                if tab.private && Some(tab.id) == old {
                    tab.locked.set(true);
                }
            }
        }
        let bounds = iv.root.bounds();
        let half = (bounds.size.width / 2.0).round();
        let mut focus = None;
        for (side, shown) in visible.iter().enumerate() {
            let Some(tab) = tabs.iter().find(|t| t.id == *shown) else { continue };
            let existing = tab.view.borrow().clone();
            let view = existing.unwrap_or_else(|| {
                let folder = terminal::folder_of(&tab.url.borrow());
                if let Some(folder) = folder {
                    let view = self.terminal_view(tab, &folder);
                    *tab.view.borrow_mut() = Some(view.clone());
                    return view;
                }
                let url = tab.url.borrow().clone();
                let config = if tab.private {
                    make_config(self.mtm(), true)
                } else {
                    // An extension's settings page needs that extension's own setup.
                    crate::extensions::page_config(&url).unwrap_or_else(|| self.config())
                };
                let view = self.make_web_view(&config);
                load(&view, &url);
                *tab.view.borrow_mut() = Some(view.clone());
                view
            });
            self.put_on_screen(&view);
            if visible.len() == 2 {
                // Two pages side by side, with a 1-point gap between them.
                let x = if side == 0 { 0.0 } else { half + 1.0 };
                let width = if side == 0 { half } else { bounds.size.width - half - 1.0 };
                view.setFrame(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(width, bounds.size.height)));
            }
            if tab.id == id {
                crate::extensions::tab_shown(&view);
                focus = Some((view, tab.locked.get()));
            }
        }
        drop(tabs);
        iv.current.set(Some(id));
        let Some((view, locked)) = focus else { return };
        iv.lock_screen.setHidden(!locked);
        if iv.bar.isHidden() {
            if locked {
                iv.window.makeFirstResponder(None);
            } else {
                iv.window.makeFirstResponder(Some(&view));
            }
        }
    }

    fn put_on_screen(&self, view: &NSView) {
        let iv = self.ivars();
        view.setFrame(iv.root.bounds());
        // Below the lock screen and the bar, so they stay on top of every page.
        iv.root.addSubview_positioned_relativeTo(view, NSWindowOrderingMode::Below, Some(&iv.lock_screen));
    }

    /// Option+→ / Option+←: split the screen; the empty side lists your tabs to pick
    /// one for it. Already split, move to that side.
    fn split_to(&self, right: bool) {
        let iv = self.ivars();
        if self.page().is_none() {
            self.toast("Open a page first, then split the screen");
            return;
        };
        if let Some((left, other)) = iv.split.get() {
            self.show(if right { other } else { left });
            return;
        }
        // This page moves to one half; the empty half shows the tab list.
        iv.pending_split.set(Some(right));
        self.open_bar(Mode::SplitPick);
        if let Some(view) = self.page() {
            let bounds = iv.root.bounds();
            let half = (bounds.size.width / 2.0).round();
            let x = if right { 0.0 } else { half + 1.0 };
            view.setFrame(NSRect::new(NSPoint::new(x, 0.0), NSSize::new(half - 1.0, bounds.size.height)));
        }
    }

    /// The tab for the empty side was picked: show both.
    fn finish_split(&self, other: TabId) {
        let iv = self.ivars();
        let (Some(right), Some(current)) = (iv.pending_split.take(), iv.current.get()) else { return };
        iv.bar.setHidden(true);
        if other != current {
            iv.split.set(Some(if right { (current, other) } else { (other, current) }));
            self.toast("Split screen: ⌥← ⌥→ to move, ⌥↑ to close");
        }
        self.show(other);
    }

    /// Splitting was cancelled (Esc, or another bar opened): the page fills the screen again.
    fn cancel_split(&self) {
        let iv = self.ivars();
        if iv.pending_split.take().is_some()
            && let Some(id) = iv.current.get()
        {
            self.display(id);
        }
    }

    // ---------- quick sign-in ----------

    fn quick_sign_in(&self) {
        let Some(view) = self.page() else {
            self.toast("Open the site's sign-in or sign-up page first");
            return;
        };
        let host = host_of(&url_of(&view));
        if passwords::for_host(&host).is_empty() && accounts::list().is_empty() {
            self.toast("Nothing saved yet. Sign in once and Gen Z offers to save it, or add accounts in Settings");
        } else {
            self.open_bar(Mode::Accounts);
        }
    }

    /// Fills the page's sign-in or sign-up form with this login and submits it.
    fn sign_in(&self, user: &str, password: Option<String>) {
        let Some(view) = self.page() else { return };
        let url = url_of(&view);
        // Never hand a password to a page that would send it unencrypted.
        let local = url.starts_with("http://localhost") || url.starts_with("http://127.0.0.1");
        if !url.starts_with("https://") && !local {
            self.toast("Gen Z only fills passwords on secure (https) pages");
            return;
        }
        let Some(password) = password else {
            self.toast("Couldn't read that password from the Keychain");
            return;
        };
        // The page is about to be sent this password; don't offer to save it again.
        *self.ivars().offer.borrow_mut() = None;
        self.run_fill(&view, user, &password, true);
    }

    /// Runs fill.js in Gen Z's own script world (the page can't see or change it). The
    /// email and password go in as arguments, never pasted into the script's text.
    fn run_fill(&self, view: &WKWebView, user: &str, password: &str, first: bool) {
        let iv = self.ivars();
        iv.quiet_until.set(Instant::now() + Duration::from_secs(30));
        // If this step loads a new page, WebKit drops the script and never reports back,
        // so the "fill again on the next page" note is left before the script starts.
        *iv.pending_fill.borrow_mut() = first.then(|| PendingFill {
            view: view.retain(),
            site: passwords::site_of(&host_of(&url_of(view))),
            user: user.to_string(),
            password: password.to_string(),
            until: Instant::now() + Duration::from_secs(20),
        });
        let body = format!("return await ({})(email, password);", FILL_JS.trim_end());
        let keys = [NSString::from_str("email"), NSString::from_str("password")];
        let values = [NSString::from_str(user), NSString::from_str(password)];
        let arguments = NSDictionary::from_retained_objects(
            &keys.iter().map(|k| &**k).collect::<Vec<_>>(),
            &values.into_iter().map(|v| Retained::into_super(Retained::into_super(v))).collect::<Vec<_>>(),
        );
        let browser = self.retain();
        let user = user.to_string();
        let block = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            // unsafe: WebKit passes null or a valid object.
            let result = unsafe { Retained::retain(result) }.and_then(|r| r.downcast::<NSString>().ok()).map(|s| s.to_string());
            browser.fill_done(result.as_deref(), &user);
        });
        // unsafe: our own function body, valid arguments, and a block WebKit keeps alive
        // until it calls it. callAsyncJavaScript waits for the script's promise.
        unsafe {
            view.callAsyncJavaScript_arguments_inFrame_inContentWorld_completionHandler(
                &NSString::from_str(&body),
                Some(&arguments),
                None,
                &WKContentWorld::defaultClientWorld(self.mtm()),
                Some(&block),
            );
        }
    }

    /// What the fill did, when it finished on the same page.
    fn fill_done(&self, result: Option<&str>, user: &str) {
        *self.ivars().pending_fill.borrow_mut() = None;
        match result {
            Some("submitted") => self.toast(&format!("Signing in as {user}")),
            Some("missing") => self.toast("Filled in. Fill the empty field, then press Return"),
            Some("filled") => self.toast(&format!("Filled in as {user}. Press Return to continue")),
            Some("none") => self.toast("No sign-in form found on this page"),
            _ => self.toast("Couldn't find the password field. Press ⌘⇧L again on it"),
        }
    }

    /// A page sent a login (from capture.js): offer to save it, unless it's saved already.
    fn password_message(&self, message: &WKScriptMessage) {
        // unsafe: plain property getters on a valid message.
        let (view, frame, body) = unsafe { (message.webView(), message.frameInfo(), message.body()) };
        let Some(view) = view.filter(|_| Instant::now() >= self.ivars().quiet_until.get()) else { return };
        // unsafe: plain property getters.
        let (main, https, host) = unsafe {
            let origin = frame.securityOrigin();
            (frame.isMainFrame(), origin.protocol().to_string() == "https", origin.host().to_string())
        };
        let is_tab = self.ivars().tabs.borrow().iter().any(|t| !t.private && t.view.borrow().as_deref().is_some_and(|v| std::ptr::eq(v, &*view)));
        let local = host == "localhost" || host == "127.0.0.1"; // your own sites in development
        let Some(text) = body.downcast::<NSString>().ok().filter(|_| main && (https || local) && is_tab) else { return };
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&text.to_string()) else { return };
        let (Some(user), Some(password)) = (msg["user"].as_str(), msg["password"].as_str()) else { return };
        if password.is_empty() {
            return;
        }
        let login = passwords::Login { site: passwords::site_of(&host), user: user.to_string() };
        if passwords::list().contains(&login) && passwords::get(&login).as_deref() == Some(password) {
            return; // already saved, unchanged
        }
        *self.ivars().offer.borrow_mut() = Some((login, password.to_string()));
        self.open_bar(Mode::SavePassword);
    }

    /// Option+↑: back to one tab, the side you're on.
    fn split_close(&self) {
        let iv = self.ivars();
        if iv.split.take().is_some()
            && let Some(id) = iv.current.get()
        {
            self.display(id);
        }
    }

    /// A click in split screen moves the focus to the side clicked.
    fn split_click(&self, x: f64) {
        let iv = self.ivars();
        let Some((left, right)) = iv.split.get() else { return };
        if !iv.bar.isHidden() || self.home_on_screen() {
            return;
        }
        let id = if x < iv.root.bounds().size.width / 2.0 { left } else { right };
        if iv.current.get() != Some(id) {
            self.show(id);
        }
    }

    fn close_tab(&self) {
        let iv = self.ivars();
        if self.home_on_screen() && iv.bar.isHidden() {
            return; // Cmd+W on the home page has no tab to close
        }
        let Some(id) = iv.current.get() else { return };
        // Removing the view and dropping the last reference destroys the web view,
        // which ends its page and frees that memory.
        let removed = self.tab_index(id).map(|p| iv.tabs.borrow_mut().remove(p));
        if let Some(tab) = removed.as_ref() {
            self.keep_closed(tab);
        }
        if let Some(view) = removed.as_ref().and_then(|t| t.view.borrow().clone()) {
            view.removeFromSuperview();
        }
        drop(removed);
        iv.split.set(None);
        iv.mru.borrow_mut().remove(id);
        iv.current.set(None);
        iv.lock_screen.setHidden(true);
        let next = iv.mru.borrow().back(0); // the tab you used before this one
        self.hide_bar();
        match next {
            Some(next) => self.show(next),
            None => {
                self.save_session();
                self.show_home(); // nothing open: back to the home page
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
            self.unlock_current();
        }
    }

    /// A page finished loading: update its tab, history and the saved session.
    fn page_loaded(&self, view: &WKWebView) {
        let iv = self.ivars();
        // A two-step sign-in reached its next page: fill the password there.
        let pending = iv.pending_fill.borrow_mut().take();
        if let Some(p) = pending {
            let same_site = passwords::site_of(&host_of(&url_of(view))).ends_with(&p.site)
                || p.site.ends_with(&passwords::site_of(&host_of(&url_of(view))));
            if std::ptr::eq(&*p.view, view) && Instant::now() < p.until && same_site {
                self.run_fill(view, &p.user, &p.password, false);
            } else if Instant::now() < p.until {
                *iv.pending_fill.borrow_mut() = Some(p); // a different tab loaded: keep waiting
            }
        }
        let (url, title) = (url_of(view), title_of(view));
        let mut private = true;
        for tab in iv.tabs.borrow().iter() {
            if tab.view.borrow().as_deref().is_some_and(|v| std::ptr::eq(v, view)) {
                if tab.term.borrow().is_some() {
                    return; // a terminal keeps its own address and title
                }
                *tab.url.borrow_mut() = url.clone();
                *tab.title.borrow_mut() = title.clone();
                private = tab.private;
            }
        }
        if !private {
            iv.history.borrow_mut().add(&url, &title);
            self.save_session();
        }
    }

    /// Saves the space in front: its tabs and which one is on screen. The other spaces
    /// can't change while they're away, so their files are already up to date.
    fn save_session(&self) {
        let iv = self.ivars();
        let tabs = iv.tabs.borrow();
        let saved: Vec<&Tab> = tabs.iter().filter(|t| !t.private && !t.url.borrow().is_empty()).collect();
        let current = saved.iter().position(|t| Some(t.id) == iv.current.get()).unwrap_or(0);
        let entries: Vec<Entry> =
            saved.iter().map(|t| Entry { url: t.url.borrow().clone(), title: t.title.borrow().clone() }).collect();
        let pinned = saved.iter().take_while(|t| t.pinned.get()).count();
        store::save_session(iv.spaces.borrow()[iv.space.get()].num, &entries, current, pinned);
    }

    /// Brings back every space's tabs, unloaded: each loads when you open it.
    fn restore_session(&self) {
        let iv = self.ivars();
        let nums: Vec<usize> = iv.spaces.borrow().iter().map(|sp| sp.num).collect();
        for (space, num) in nums.iter().enumerate() {
            let (entries, current, pinned) = store::load_session(*num);
            let ids: Vec<TabId> = entries.into_iter().map(|e| self.push_tab(None, e, false)).collect();
            for tab in iv.tabs.borrow().iter().take(pinned) {
                tab.pinned.set(true);
            }
            // MRU order: the others, then the tab that was on screen last.
            for (i, id) in ids.iter().enumerate() {
                if i != current {
                    iv.mru.borrow_mut().touch(*id);
                }
            }
            if let Some(&id) = ids.get(current).or(ids.last()) {
                iv.mru.borrow_mut().touch(id);
                iv.current.set(Some(id));
            }
            iv.away.borrow_mut()[space] = self.take_space();
        }
        let last = store::load_space();
        let space = nums.iter().position(|&n| n == last).unwrap_or(0);
        iv.space.set(space);
        let back = std::mem::take(&mut iv.away.borrow_mut()[space]);
        self.put_space(back);
        self.show_space_colour();
    }

    /// The space's accent: a thin line at the top of the window and the bar's icon.
    fn show_space_colour(&self) {
        let iv = self.ivars();
        let space = iv.spaces.borrow()[iv.space.get()].clone();
        let accent = space.color.map(|(r, g, b)| NSColor::colorWithSRGBRed_green_blue_alpha(r, g, b, 1.0));
        iv.space_line.setHidden(accent.is_none());
        if let (Some(color), Some(layer)) = (accent.as_ref(), iv.space_line.layer()) {
            layer.setBackgroundColor(Some(&color.CGColor()));
        }
        let tint = accent.unwrap_or_else(secondary);
        iv.icon.setContentTintColor(Some(&tint));
        // The badge: the space's name in its colour, sized to fit, 16 pt from the corner.
        iv.space_badge_text.setStringValue(&NSString::from_str(&space.name));
        iv.space_badge_text.setTextColor(Some(&tint));
        let width = (iv.space_badge_text.fittingSize().width + 24.0).round();
        let area = iv.root.bounds().size;
        iv.space_badge.setFrame(NSRect::new(NSPoint::new(area.width - width - 16.0, 16.0), NSSize::new(width, 24.0)));
        iv.space_badge_text.setFrame(NSRect::new(NSPoint::new(0.0, 4.0), NSSize::new(width, 16.0)));
    }

    /// ⌘; (or ⌘⌥; to copy): letter labels on every link on screen.
    fn link_hints(&self, mode: &str) {
        let Some(view) = self.page().filter(|v| !self.is_terminal(v)) else { return };
        self.hide_bar();
        self.ivars().window.makeFirstResponder(Some(&view)); // the labels' keys go to the page
        let this = self.retain();
        self.run_js(&view, &HINTS_JS.replace("__MODE__", mode), move |result| {
            let result = result.and_then(|r| r.downcast::<NSString>().ok()).map(|s| s.to_string());
            if result.as_deref() == Some("none") {
                this.toast("No links on screen");
            }
        });
    }

    /// Remembers a tab you closed, for ⌘⇧T (the last 20; private tabs are never kept).
    fn keep_closed(&self, tab: &Tab) {
        if let Some(view) = tab.view.borrow().as_ref() {
            remember(tab, view);
        }
        let url = tab.url.borrow().clone();
        if tab.private || url.is_empty() {
            return;
        }
        let mut closed = self.ivars().closed.borrow_mut();
        closed.push(Entry { url, title: tab.title.borrow().clone() });
        if closed.len() > 20 {
            closed.remove(0);
        }
    }

    // ---------- memory ----------

    /// The tabs on screen right now (one, or two in split screen).
    fn visible_ids(&self) -> Vec<TabId> {
        let iv = self.ivars();
        match (iv.split.get(), iv.current.get()) {
            (Some((left, right)), _) => vec![left, right],
            (None, Some(id)) => vec![id],
            _ => Vec::new(),
        }
    }

    /// Once a minute: background tabs idle past the limit go to sleep (unless a video
    /// is playing or a form has unsent text), and a heavy background tab gets a warning.
    fn memory_tick(&self) {
        memory::give_back_freed();
        let iv = self.ivars();
        let visible = self.visible_ids();
        let mut sleepy = Vec::new();
        let mut warn = None;
        for tab in iv.tabs.borrow().iter().filter(|t| !visible.contains(&t.id) && !t.pinned.get()) {
            let idle = tab.seen.get().elapsed() >= iv.idle_limit.get();
            let protected = memory::never_suspend(&tab.url.borrow(), &iv.never_sleep);
            if let Some(term) = tab.term.borrow().as_ref() {
                // A terminal running a program (a dev server, ssh) is never stopped.
                if idle && term.at_prompt() {
                    sleepy.push((tab.id, None));
                }
                continue;
            }
            let Some(view) = tab.view.borrow().clone() else { continue };
            if idle && !protected {
                sleepy.push((tab.id, Some(view)));
                continue;
            }
            let mb = web_process(&view).and_then(memory::footprint).map(memory::megabytes).unwrap_or(0);
            if let Some(limit) = iv.alert_mb.get()
                && memory::alert_due(mb, limit, tab.warned_at.get())
            {
                tab.warned_at.set(Some(mb));
                warn = Some((tab_text(tab).0, mb));
            }
        }
        for (id, view) in sleepy {
            let Some(view) = view else {
                self.sleep_tab(id);
                continue;
            };
            let this = self.retain();
            self.run_js(&view, memory::BUSY_CHECK_JS, move |busy| {
                let busy = busy.and_then(|b| b.downcast::<objc2_foundation::NSNumber>().ok()).is_some_and(|b| b.boolValue());
                if !busy {
                    this.sleep_tab(id);
                }
            });
        }
        if let Some((title, mb)) = warn {
            self.toast(&format!("“{title}” is using {mb} MB. ⌘⇧M shows your tabs' memory"));
        }
    }

    /// Puts a tab to sleep: its page closes and gives its memory back; its address and
    /// title stay, and it reloads when you open it. A terminal's view closes; its shell
    /// closes too if it's idle at the prompt, and reopens in the same folder.
    fn sleep_tab(&self, id: TabId) {
        let iv = self.ivars();
        if visible_now(self, id) {
            let previous = iv.mru.borrow().back(1).filter(|&p| p != id);
            match previous {
                Some(p) => self.show(p),
                None => self.show_home(),
            }
        }
        let find = |tab: &Tab| {
            if let Some(view) = tab.view.take() {
                remember(tab, &view);
                view.removeFromSuperview();
            }
            let idle_shell = tab.term.borrow().as_ref().is_some_and(Terminal::at_prompt);
            if idle_shell {
                tab.term.take();
            }
        };
        if let Some(tab) = iv.tabs.borrow().iter().find(|t| t.id == id) {
            find(tab);
        }
        for away in iv.away.borrow().iter() {
            if let Some(tab) = away.tabs.iter().find(|t| t.id == id) {
                find(tab);
            }
        }
    }

    /// The memory popup's "sleep all": every awake tab not on screen. Returns how many.
    fn sleep_background(&self) -> usize {
        let visible = self.visible_ids();
        let awake: Vec<TabId> = self
            .ivars()
            .tabs
            .borrow()
            .iter()
            .filter(|t| !visible.contains(&t.id) && t.view.borrow().is_some())
            .map(|t| t.id)
            .collect();
        for &id in &awake {
            self.sleep_tab(id);
        }
        awake.len()
    }

    /// Shows a tab from any space, switching space first if needed.
    fn go_to_tab(&self, id: TabId) {
        let iv = self.ivars();
        if self.tab_index(id).is_none() {
            let space = iv.away.borrow().iter().position(|a| a.tabs.iter().any(|t| t.id == id));
            let Some(space) = space else { return };
            self.switch_space(space);
        }
        self.hide_bar();
        self.show(id);
    }

    /// Closes a tab from any space (the memory popup's ⌘⌫).
    fn close_by_id(&self, id: TabId) {
        let iv = self.ivars();
        if iv.current.get() == Some(id) {
            self.close_tab();
            self.open_bar(Mode::Memory);
            return;
        }
        if let Some(i) = self.tab_index(id) {
            let tab = iv.tabs.borrow_mut().remove(i);
            self.keep_closed(&tab);
            if let Some(view) = tab.view.take() {
                view.removeFromSuperview();
            }
            iv.mru.borrow_mut().remove(id);
            self.save_session();
            return;
        }
        for away in iv.away.borrow_mut().iter_mut() {
            away.tabs.retain(|t| t.id != id);
            away.mru.remove(id);
        }
        // shortcut: an away space's session file is rewritten next time you're in it.
    }

    /// How much memory a tab uses right now: its web page's process, plus its shell
    /// and everything running in it for a terminal.
    fn tab_memory(&self, tab: &Tab) -> u64 {
        let page = tab.view.borrow().as_ref().and_then(|v| web_process(v)).and_then(memory::footprint).unwrap_or(0);
        let shell = tab.term.borrow().as_ref().and_then(|t| t.pid).map(|p| memory::tree_footprint(p as i32)).unwrap_or(0);
        page + shell
    }

    /// Gen Z itself plus every page and terminal in every space.
    fn total_memory(&self) -> u64 {
        let iv = self.ivars();
        let mut total = memory::own_footprint();
        total += iv.tabs.borrow().iter().map(|t| self.tab_memory(t)).sum::<u64>();
        total += iv.away.borrow().iter().flat_map(|a| a.tabs.iter()).map(|t| self.tab_memory(t)).sum::<u64>();
        total
    }

    /// The memory popup's rows: "sleep all", then every tab in every space, heaviest first.
    fn memory_list(&self, query: &str) -> Vec<Item> {
        let iv = self.ivars();
        let visible = self.visible_ids();
        let mut rows: Vec<(u64, Item)> = Vec::new();
        let names: Vec<String> = iv.spaces.borrow().iter().map(|sp| sp.name.clone()).collect();
        let mut add = |tab: &Tab, space: usize| {
            let bytes = self.tab_memory(tab);
            let (title, url) = tab_text(tab);
            let words = format!("{title} {url} {}", names[space]).to_lowercase();
            if !query.split_whitespace().all(|w| words.contains(&w.to_lowercase())) {
                return;
            }
            let state = if visible.contains(&tab.id) && space == iv.space.get() {
                "on screen".to_string()
            } else if tab.view.borrow().is_none() && tab.term.borrow().is_none() {
                "asleep".to_string()
            } else {
                format!("idle {}", memory::format_idle(tab.seen.get().elapsed()))
            };
            let size = if bytes > 0 { memory::format(bytes) } else { "0 MB".into() };
            let title = if title.is_empty() { url } else { title };
            rows.push((bytes, Item {
                lead: String::new(),
                title,
                trail: format!("{size}, {state}, {}", names[space]),
                pick: Some(Pick::Tab(tab.id)),
            }));
        };
        for tab in iv.tabs.borrow().iter() {
            add(tab, iv.space.get());
        }
        for (space, away) in iv.away.borrow().iter().enumerate() {
            for tab in &away.tabs {
                add(tab, space);
            }
        }
        rows.sort_by_key(|r| std::cmp::Reverse(r.0));
        let freeable: u64 = rows.iter().filter(|(_, i)| !i.trail.contains("on screen")).map(|(b, _)| b).sum();
        let mut items = vec![Item {
            lead: String::new(),
            title: "Put every background tab to sleep".into(),
            trail: format!("frees about {}", memory::format(freeable)),
            pick: Some(Pick::SleepAll),
        }];
        items.extend(rows.into_iter().map(|(_, i)| i));
        items
    }

    // ---------- terminal tabs ----------

    /// Ctrl+` or /t: a terminal tab in your home folder (in the Dev space: ~/projects,
    /// if you have it).
    fn new_terminal(&self) {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("/"));
        let projects = home.join("projects");
        let dev = self.space_name() == "Dev";
        let folder = if dev && projects.is_dir() { projects } else { home };
        self.hide_bar();
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "/".into());
        let entry = Entry { url: terminal::address(&folder), title: format!("Terminal in {name}") };
        let id = self.push_tab(None, entry, false);
        self.show(id);
    }

    fn is_terminal(&self, view: &WKWebView) -> bool {
        self.ivars()
            .tabs
            .borrow()
            .iter()
            .any(|t| {
                terminal::folder_of(&t.url.borrow()).is_some()
                    && t.view.borrow().as_deref().is_some_and(|v| std::ptr::eq(v, view))
            })
    }

    /// A terminal tab's view: starts its shell if it isn't running yet, and loads the
    /// terminal page, which asks for the screen so far once it's ready.
    fn terminal_view(&self, tab: &Tab, folder: &std::path::Path) -> Retained<WKWebView> {
        if tab.term.borrow().is_none() {
            // The browser object lives as long as the app (main keeps it), so its address
            // stays valid for the reading thread.
            let address = self as *const Self as usize;
            let wake = move || {
                // unsafe: performSelectorOnMainThread may be called from any thread; it only
                // queues `terminalOutput:` to run later on the main thread.
                unsafe {
                    let this = &*(address as *const AnyObject);
                    let _: () = msg_send![this, performSelectorOnMainThread: sel!(terminalOutput:),
                        withObject: std::ptr::null_mut::<AnyObject>(), waitUntilDone: false];
                }
            };
            match Terminal::start(folder, wake) {
                Ok(term) => *tab.term.borrow_mut() = Some(term),
                Err(e) => self.toast(&e),
            }
        }
        let view = self.make_web_view(&self.ivars().term_config);
        let base = NSURL::URLWithString(&NSString::from_str(&format!("https://{TERM_HOST}/")));
        // unsafe: loads our own page from a string; nothing is fetched from that address.
        unsafe { view.loadHTMLString_baseURL(&NSString::from_str(&term_page()), base.as_deref()) };
        view
    }

    /// New output from shells: draws it in terminals on screen; the rest is kept and
    /// drawn when you open them.
    fn terminal_output(&self) {
        let iv = self.ivars();
        for tab in iv.tabs.borrow().iter() {
            let Some(term) = tab.term.borrow_mut().as_mut().map(Terminal::take_output) else { continue };
            if let (false, Some(view)) = (term.is_empty(), tab.view.borrow().as_ref()) {
                self.run_js(view, &format!("genzWrite('{}')", base64(&term)), |_| {});
            }
        }
        for away in iv.away.borrow().iter() {
            for tab in &away.tabs {
                if let Some(term) = tab.term.borrow_mut().as_mut() {
                    term.take_output();
                }
            }
        }
    }

    /// A message from a terminal page: keys typed, its new size, a title, or "ready".
    fn terminal_message(&self, message: &WKScriptMessage) {
        // unsafe: plain property getters on a valid message.
        let (view, frame, body) = unsafe { (message.webView(), message.frameInfo(), message.body()) };
        // unsafe: plain property getters.
        let from_terminal = unsafe { frame.isMainFrame() && frame.securityOrigin().host().to_string() == TERM_HOST };
        let (Some(view), Some(text)) = (view, body.downcast::<NSString>().ok().filter(|_| from_terminal)) else {
            return;
        };
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&text.to_string()) else { return };
        let tabs = self.ivars().tabs.borrow();
        let Some(tab) = tabs.iter().find(|t| t.view.borrow().as_deref().is_some_and(|v| std::ptr::eq(v, &*view)))
        else {
            return;
        };
        let term = tab.term.borrow();
        let Some(term) = term.as_ref() else { return };
        if let Some(input) = msg["input"].as_str() {
            term.write(input.as_bytes());
        }
        if let (Some(cols), Some(rows)) = (msg["cols"].as_u64(), msg["rows"].as_u64()) {
            term.resize(cols.min(1000) as u16, rows.min(1000) as u16);
        }
        if let Some(title) = msg["title"].as_str().filter(|t| !t.trim().is_empty()) {
            *tab.title.borrow_mut() = title.to_string();
        }
        if msg["ready"].as_bool() == Some(true) {
            self.run_js(&view, &format!("genzReplay('{}')", base64(&term.past)), |_| {});
        }
    }

    // ---------- spaces ----------

    /// Loads `url` in `view` and records it as its tab's address right away, so a tab
    /// that goes to sleep (or into another space) before its page finishes loading
    /// still knows where it was going.
    fn load_new(&self, view: &WKWebView, url: &str) {
        load(view, url);
        for tab in self.ivars().tabs.borrow().iter() {
            if tab.view.borrow().as_deref().is_some_and(|v| std::ptr::eq(v, view)) && tab.term.borrow().is_none() {
                *tab.url.borrow_mut() = url.to_string();
            }
        }
    }

    /// The configuration for a new normal tab in the space in front.
    fn config(&self) -> Retained<WKWebViewConfiguration> {
        let iv = self.ivars();
        iv.space_configs.borrow()[iv.space.get()].clone()
    }

    /// Takes the front space's tabs out, leaving it empty.
    fn take_space(&self) -> Away {
        let iv = self.ivars();
        Away { tabs: iv.tabs.take(), mru: iv.mru.take(), current: iv.current.take() }
    }

    fn put_space(&self, away: Away) {
        let iv = self.ivars();
        *iv.tabs.borrow_mut() = away.tabs;
        *iv.mru.borrow_mut() = away.mru;
        iv.current.set(away.current);
    }

    /// Ctrl+1/2/3 or the space picker: leave the space in front and bring up `to`.
    /// Every web page in the space you leave is closed (its memory goes back to macOS);
    /// only its address and title are kept.
    fn switch_space(&self, to: usize) {
        let iv = self.ivars();
        let from = iv.space.get();
        self.hide_bar();
        self.close_panel();
        if to == from || to >= iv.spaces.borrow().len() {
            self.toast(&format!("You're in {}", self.space_name()));
            return;
        }
        iv.split.set(None);
        iv.lock_screen.setHidden(true);
        for tab in iv.tabs.borrow().iter() {
            if let Some(view) = tab.view.take() {
                remember(tab, &view);
                view.removeFromSuperview(); // the last reference: the page closes
            }
            if tab.private {
                tab.locked.set(true);
            }
        }
        self.save_session();
        let leaving = self.take_space();
        let arriving = std::mem::take(&mut iv.away.borrow_mut()[to]);
        iv.away.borrow_mut()[from] = leaving;
        iv.space.set(to);
        store::save_space(iv.spaces.borrow()[to].num);
        self.put_space(arriving);
        self.show_space_colour();
        match iv.current.get() {
            Some(id) => self.show(id),
            None => self.show_home(),
        }
        self.toast(&self.space_name());
    }

    fn space_name(&self) -> String {
        let iv = self.ivars();
        iv.spaces.borrow()[iv.space.get()].name.clone()
    }

    /// Makes a space called `name` and goes to it.
    fn create_space(&self, name: &str) {
        let iv = self.ivars();
        let store_id = NSUUID::new().UUIDString().to_string();
        let space = crate::spaces::create(&iv.spaces.borrow(), name, store_id);
        let mut all = iv.spaces.borrow().clone();
        all.push(space.clone());
        if let Err(e) = crate::spaces::save(&all) {
            self.toast(&e);
            return;
        }
        *iv.spaces.borrow_mut() = all;
        iv.space_configs.borrow_mut().push(space_config(&iv.web_config, &space.store));
        iv.away.borrow_mut().push(Away::default());
        self.switch_space(iv.spaces.borrow().len() - 1);
    }

    /// ⌘⌫ in the space picker, pressed twice: deletes a space with its tabs, cookies
    /// and logins. Personal and the space you're in can't be deleted.
    fn delete_space(&self, i: usize) {
        let iv = self.ivars();
        let name = iv.spaces.borrow()[i].name.clone();
        if i == 0 || i == iv.space.get() {
            self.toast(if i == 0 { "Personal can't be deleted" } else { "Go to another space first, then delete this one" });
            return;
        }
        if iv.delete_space.get() != Some(i) {
            iv.delete_space.set(Some(i));
            self.toast(&format!("Press ⌘⌫ again to delete {name} with its tabs and logins"));
            return;
        }
        iv.delete_space.set(None);
        let mut all = iv.spaces.borrow().clone();
        let gone = all.remove(i);
        if let Err(e) = crate::spaces::save(&all) {
            self.toast(&e);
            return;
        }
        *iv.spaces.borrow_mut() = all;
        iv.space_configs.borrow_mut().remove(i);
        drop(iv.away.borrow_mut().remove(i)); // its tabs (and any terminals) close
        if iv.space.get() > i {
            iv.space.set(iv.space.get() - 1);
        }
        store::delete_session(gone.num);
        // The space's cookie store on disk. removeDataStoreForIdentifier needs macOS 14,
        // like the stores themselves.
        if let Some(uuid) = NSUUID::from_string(&NSString::from_str(&gone.store))
            && WKWebsiteDataStore::class().class_method(sel!(removeDataStoreForIdentifier:completionHandler:)).is_some()
        {
            // unsafe: a class method with a valid UUID and a block WebKit keeps until done.
            unsafe {
                WKWebsiteDataStore::removeDataStoreForIdentifier_completionHandler(&uuid, &RcBlock::new(|_err: *mut NSError| {}), self.mtm());
            }
        }
        self.toast(&format!("Deleted {name}"));
        self.refresh_list(false);
    }

    /// The space picker's rows: each space, with how many tabs it has, then "Create
    /// space" when what's typed isn't the name of one.
    fn space_list(&self, query: &str) -> Vec<Item> {
        let iv = self.ivars();
        let away = iv.away.borrow();
        let typed = query.trim();
        let query = typed.to_lowercase();
        let spaces = iv.spaces.borrow();
        let mut list: Vec<Item> = spaces
            .iter()
            .enumerate()
            .filter(|(_, sp)| sp.name.to_lowercase().contains(&query))
            .map(|(i, sp)| {
                let count = if i == iv.space.get() { iv.tabs.borrow().len() } else { away[i].tabs.len() };
                Item {
                    lead: if i < 3 { format!("⌃{}", i + 1) } else { String::new() },
                    title: if i == iv.space.get() { format!("{} (open now)", sp.name) } else { sp.name.clone() },
                    trail: match count {
                        1 => "1 tab".into(),
                        n => format!("{n} tabs"),
                    },
                    pick: Some(Pick::Space(i)),
                }
            })
            .collect();
        if !typed.is_empty() && !spaces.iter().any(|sp| sp.name.to_lowercase() == query) {
            list.push(Item {
                lead: String::new(),
                title: format!("Create space “{typed}”"),
                trail: "own tabs and logins".into(),
                pick: Some(Pick::NewSpace(typed.to_string())),
            });
        }
        list
    }

    // ---------- private tabs ----------

    /// If the tab on screen is a locked private tab, ask for Touch ID (or the Mac's
    /// password) and uncover it on success.
    fn unlock_current(&self) {
        let iv = self.ivars();
        let Some(id) = iv.current.get() else { return };
        let locked = iv.tabs.borrow().iter().any(|t| t.id == id && t.locked.get());
        if !locked || self.home_on_screen() {
            return;
        }
        // LAContext is macOS's LocalAuthentication: the same Touch ID / password sheet
        // that unlocks Notes or 1Password. "DeviceOwnerAuthentication" accepts Touch ID
        // and falls back to the login password, so it works on Macs without Touch ID.
        // unsafe: plain constructor, marked unsafe by the binding.
        let context = unsafe { LAContext::new() };
        let browser = self.retain();
        let reply = RcBlock::new(move |ok: Bool, _error: *mut NSError| {
            // The answer arrives on a background thread; views may only be touched on the
            // main thread, so hop to the main queue first.
            let browser = browser.clone();
            let on_main = RcBlock::new(move || {
                if ok.as_bool() {
                    browser.unlocked(id);
                }
            });
            // unsafe: the binding marks this unsafe; the block is valid and the queue
            // keeps it alive until it has run.
            unsafe { NSOperationQueue::mainQueue().addOperationWithBlock(&on_main) };
        });
        // unsafe: the binding marks this unsafe; the reason string and block are valid,
        // and LocalAuthentication keeps the block alive until it has answered.
        unsafe {
            context.evaluatePolicy_localizedReason_reply(
                LAPolicy::DeviceOwnerAuthentication,
                &NSString::from_str("open your private tab"),
                &reply,
            );
        }
    }

    fn unlocked(&self, id: TabId) {
        let iv = self.ivars();
        if let Some(tab) = iv.tabs.borrow().iter().find(|t| t.id == id) {
            tab.locked.set(false);
        }
        if iv.current.get() == Some(id) {
            iv.lock_screen.setHidden(true);
            if let Some(view) = self.page() {
                iv.window.makeFirstResponder(Some(&view));
            }
        }
    }

    // ---------- page tools ----------

    /// Cmd+= / Cmd+- (`Some(in)`) or Cmd+0 (`None`), remembered for the current site.
    fn zoom_by(&self, direction: Option<bool>) {
        let Some(view) = self.page() else { return };
        let url = url_of(&view);
        // unsafe: plain property getter/setter, marked unsafe by the binding.
        let now = unsafe { view.pageZoom() };
        let next = match direction {
            Some(in_) => zoom::step(now, in_),
            None => 1.0,
        };
        unsafe { view.setPageZoom(next) };
        self.ivars().zooms.borrow_mut().set(&url, next);
        self.toast(&format!("{}%", (next * 100.0).round()));
    }

    /// Cmd+Shift+R: rebuild the page as clean text, or reload it to go back.
    fn reader(&self) {
        let Some(view) = self.page() else { return };
        let browser = self.retain();
        self.run_js(&view, READER_JS, move |result| {
            let kept = result
                .and_then(|r| r.downcast::<objc2_foundation::NSNumber>().ok())
                .map_or(0, |n| n.integerValue());
            if kept == 0 {
                // Already in reader mode (or not an article): reload restores the page.
                // unsafe: reload returns a navigation object we ignore.
                if let Some(v) = browser.page() {
                    unsafe { v.reload() };
                }
            }
        });
    }

    /// Cmd+Shift+P: float the page's video over every app.
    fn picture_in_picture(&self) {
        let Some(view) = self.page() else { return };
        let browser = self.retain();
        self.run_js(&view, PIP_JS, move |result| {
            let answer = result.and_then(|r| r.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default();
            match answer.as_str() {
                "on" | "off" => {}
                "none" => browser.toast("No video on this page"),
                _ => browser.toast("This video can't float"),
            }
        });
    }

    /// Runs a script in the page and hands its result (if any) to `done`.
    fn run_js(&self, view: &WKWebView, script: &str, done: impl Fn(Option<Retained<AnyObject>>) + 'static) {
        let block = RcBlock::new(move |result: *mut AnyObject, _error: *mut NSError| {
            // unsafe: WebKit passes null or a valid object; retaining it keeps it alive.
            done(unsafe { Retained::retain(result) });
        });
        // unsafe: runs our own script; the block stays alive until WebKit calls it.
        unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&block)) };
    }

    /// Shows a short message at the bottom of the screen for two seconds.
    fn toast(&self, text: &str) {
        let iv = self.ivars();
        iv.toast_label.setStringValue(&NSString::from_str(text));
        let width = (iv.toast_label.fittingSize().width + 40.0).max(120.0).round();
        let area = iv.root.bounds().size;
        iv.toast.setFrame(NSRect::new(
            NSPoint::new(((area.width - width) / 2.0).round(), 56.0),
            NSSize::new(width, 36.0),
        ));
        iv.toast_label.setFrame(NSRect::new(NSPoint::new(0.0, 9.0), NSSize::new(width, 18.0)));
        iv.toast.setHidden(false);
        // unsafe: these NSObject methods exist on every object. The first cancels the
        // hide scheduled by an earlier toast; the second schedules `hideToast:` in 2 s.
        unsafe {
            let _: () = msg_send![NSObject::class(), cancelPreviousPerformRequestsWithTarget: self];
            let _: () = msg_send![self, performSelector: sel!(hideToast:), withObject: None::<&AnyObject>, afterDelay: 2.0f64];
        }
    }

    // ---------- bookmarks and downloads ----------

    fn toggle_bookmark(&self) {
        let iv = self.ivars();
        let Some(view) = self.page() else { return };
        let private = iv.current.get().is_some_and(|id| iv.tabs.borrow().iter().any(|t| t.id == id && t.private));
        let url = url_of(&view);
        if private {
            self.toast("Private tabs can't be bookmarked");
            return;
        }
        if url.is_empty() {
            return;
        }
        let added = iv.bookmarks.borrow_mut().toggle(&url, &title_of(&view));
        self.toast(if added { "Bookmarked · ⌘B to see bookmarks" } else { "Bookmark removed" });
    }

    fn delete_selected_bookmark(&self) {
        let iv = self.ivars();
        let pick = iv.selected.get().and_then(|i| iv.items.borrow().get(i)?.pick.clone());
        if let Some(Pick::Url(url)) = pick {
            iv.bookmarks.borrow_mut().remove(&url);
            self.refresh_list(false);
        }
    }

    /// Imports from browser number `which` in `import::detect()`, or from a file the
    /// person picks when `which` is None.
    fn import_bookmarks(&self, which: Option<usize>) {
        if let Some(text) = self.import_from(which) {
            self.toast(&text);
        }
    }

    /// Runs an import and returns what to tell the person (None if they cancelled).
    fn import_from(&self, which: Option<usize>) -> Option<String> {
        const ANY: &str = "Choose a bookmarks file exported from another browser (.html, or Safari's .zip)";
        let source = match which {
            Some(i) => import::detect().into_iter().nth(i).map(|f| f.source),
            None => pick_file(self.mtm(), ANY).map(import::Source::Html),
        }?;
        let mut result = import::read(&source);
        // macOS protects other browsers' folders (Chrome, Edge, Brave… since macOS 15):
        // open their bookmarks file in the Open window, where choosing it allows it.
        if result.is_err()
            && let Some((name, start, file)) = import::protected(&source)
        {
            let message = format!("macOS protects {name}'s files. Choose the file named “{file}” (already selected) and click Open, so Gen Z can read it once");
            let picked = pick_file_in(self.mtm(), &message, Some(&start))?;
            result = import::read(&import::Source::Html(picked));
        }
        // macOS keeps Safari's own file private: go straight to picking its export.
        if result.is_err() && matches!(source, import::Source::Safari(_)) {
            let message = "Safari keeps its bookmarks private. In Safari choose File → Export → Browsing Data, then choose the .zip here";
            let file = pick_file(self.mtm(), message)?;
            result = import::read(&import::Source::Html(file));
        }
        Some(match result {
            Ok(entries) => {
                let found = entries.len();
                let added = self.ivars().bookmarks.borrow_mut().import(entries);
                match (found, added) {
                    (0, _) => "No bookmarks found there".to_string(),
                    (_, 0) => "You already have all of those bookmarks".to_string(),
                    (_, n) => format!("Imported {n} bookmarks. ⌘B shows them."),
                }
            }
            Err(message) => message,
        })
    }

    // ---------- our own pages: the welcome tour and settings ----------

    fn is_panel(&self, view: &WKWebView) -> bool {
        self.ivars().panel.borrow().as_ref().is_some_and(|(_, v)| std::ptr::eq(&**v, view))
    }

    /// Opens one of our own pages full screen over frosted glass. Its configuration
    /// has the `genz` message handler; normal tabs never get one.
    fn show_panel(&self, html: &str) {
        let iv = self.ivars();
        self.close_panel();
        iv.bar.setHidden(true);
        let mtm = self.mtm();
        let config = make_config(mtm, false);
        // Tab moves through every button and field, not only text fields.
        // unsafe: a plain property setter.
        unsafe { config.preferences().setTabFocusesLinks(true) };
        // unsafe: registers `self` for messages named "genz" from pages in this view.
        // WebKit keeps a strong reference to the handler; Browser lives forever anyway.
        unsafe {
            config
                .userContentController()
                .addScriptMessageHandler_name(ProtocolObject::from_ref(self), &NSString::from_str("genz"));
        }
        let glass = glass_view(mtm, 0.0);
        glass.setFrame(iv.root.bounds());
        glass.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        glass.setAppearance(dark().as_deref());
        let view = self.make_web_view(&config);
        view.setFrame(iv.root.bounds());
        // Transparent, so the frosted glass shows through. "drawsBackground" is a
        // key-value setting WKWebView understands on macOS.
        // unsafe: setValue:forKey: on a key WKWebView supports.
        unsafe {
            let _: () = msg_send![&*view, setValue: &*objc2_foundation::NSNumber::new_bool(false), forKey: &*NSString::from_str("drawsBackground")];
        }
        glass.addSubview(&view);
        iv.root.addSubview_positioned_relativeTo(&glass, NSWindowOrderingMode::Below, Some(&iv.bar));
        let base = NSURL::URLWithString(&NSString::from_str(&format!("https://{PANEL_HOST}/")));
        // unsafe: loads our own HTML; the returned navigation object is ignored.
        unsafe { view.loadHTMLString_baseURL(&NSString::from_str(html), base.as_deref()) };
        iv.window.makeFirstResponder(Some(&view));
        *iv.panel.borrow_mut() = Some((glass, view));
    }

    fn close_panel(&self) {
        let iv = self.ivars();
        iv.recording.borrow_mut().take();
        let Some((glass, view)) = iv.panel.borrow_mut().take() else { return };
        // unsafe: removes the handler we added, so the page can't keep the app alive.
        unsafe {
            view.configuration().userContentController().removeScriptMessageHandlerForName(&NSString::from_str("genz"));
        }
        glass.removeFromSuperview();
        let front = iv.home.borrow().clone().or_else(|| self.page());
        if let Some(front) = front {
            iv.window.makeFirstResponder(Some(&front));
        }
    }

    /// On the very first launch, the welcome tour.
    pub fn welcome_if_new(&self) {
        if !store::dir().join("welcomed").exists() {
            self.show_tour();
        }
    }

    fn show_tour(&self) {
        let iv = self.ivars();
        let keys: serde_json::Map<String, serde_json::Value> = keys::ACTIONS
            .iter()
            .filter_map(|a| Some((a.id.to_string(), self.shortcut(a.id)?.symbols().into())))
            .collect();
        let global = crate::hotkey::current().map(|s| s.symbols()).unwrap_or_default();
        let browsers: Vec<String> = import::detect().into_iter().map(|f| f.name).collect();
        let data = serde_json::json!({ "keys": keys, "global": global, "browsers": browsers });
        // JSON is valid JavaScript; "</" is escaped so no value can close the <script>.
        let data = data.to_string().replace("</", "<\\/");
        if self.home_on_screen() || iv.current.get().is_none() {
            self.show_home();
        }
        self.show_panel(&WELCOME_HTML.replace("__GENZ_DATA__", &data));
    }

    /// A message from one of our pages. Anything not from our own page's main frame,
    /// at our own address, is ignored.
    fn panel_message(&self, message: &WKScriptMessage) {
        // unsafe: plain property getters on a valid message.
        let (view, frame, body) = unsafe { (message.webView(), message.frameInfo(), message.body()) };
        let from_us = view.as_deref().is_some_and(|v| self.is_panel(v))
            // unsafe: plain property getters.
            && unsafe { frame.isMainFrame() && frame.securityOrigin().host().to_string() == PANEL_HOST };
        let Some(text) = body.downcast::<NSString>().ok().filter(|_| from_us) else { return };
        let Ok(msg) = serde_json::from_str::<serde_json::Value>(&text.to_string()) else { return };
        match msg["do"].as_str() {
            Some("close") => {
                let flag = store::dir().join("welcomed");
                let _ = std::fs::create_dir_all(store::dir()).and_then(|()| std::fs::write(flag, ""));
                self.close_panel();
            }
            Some("import") => {
                let which = msg["index"].as_u64().map(|n| n as usize);
                let reply = self.import_from(which).unwrap_or_default();
                if let Some(view) = view {
                    // The tour shows the result with genzImported; Settings redraws.
                    let script = format!(
                        "window.genzImported ? genzImported({0}) : genzState({1})",
                        home::js_string(&reply),
                        self.settings_state(&reply)
                    );
                    // unsafe: runs our own script in our own page.
                    unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None) };
                }
            }
            Some(other) => {
                let reply = self.settings_change(other, &msg);
                self.push_state(&reply);
            }
            None => {}
        }
    }

    // ---------- settings ----------

    fn show_settings(&self) {
        let html = SETTINGS_HTML.replace("__GENZ_DATA__", &self.settings_state(""));
        self.show_panel(&html);
    }

    /// Everything the settings page shows, as JSON (safe to embed in a <script>).
    fn settings_state(&self, message: &str) -> String {
        let iv = self.ivars();
        let cfg = crate::config::load();
        let bindings = iv.bindings.borrow();
        let actions: Vec<serde_json::Value> = keys::ACTIONS
            .iter()
            .map(|a| {
                let keys = bindings.get(a.id).cloned().flatten().map(|s| s.symbols()).unwrap_or_default();
                let default = Shortcut::parse(a.default).map(|s| s.symbols()).unwrap_or_default();
                serde_json::json!({ "id": a.id, "title": a.title, "group": a.group, "help": a.help,
                    "keys": keys, "default": default, "custom": cfg.keys.contains_key(a.id) })
            })
            .collect();
        let bookmarks: Vec<serde_json::Value> = iv
            .bookmarks
            .borrow()
            .list
            .iter()
            .map(|b| serde_json::json!({ "title": b.title, "url": b.url }))
            .collect();
        let state = serde_json::json!({
            "actions": actions,
            "conflicts": keys::conflicts(&bindings),
            "global": crate::hotkey::current().map(|s| s.symbols()).unwrap_or_default(),
            "slash": iv.slash,
            "search": cfg.search,
            "zoom": cfg.default_zoom,
            "idle": iv.idle_limit.get().as_secs() / 60,
            "alert": iv.alert_mb.get().unwrap_or(0),
            "video": iv.home_video.borrow().clone(),
            "bookmarks": bookmarks,
            "browsers": import::detect().into_iter().map(|f| f.name).collect::<Vec<_>>(),
            "history": iv.history.borrow().list.len(),
            "accounts": accounts::list(),
            "passwords": passwords::list().into_iter().map(|l| serde_json::json!({ "site": l.site, "user": l.user })).collect::<Vec<_>>(),
            "adblock": cfg.adblock,
            "message": message,
        });
        // "</" is escaped so no value (a bookmark title) can close the page's <script>.
        state.to_string().replace("</", "<\\/")
    }

    fn push_state(&self, message: &str) {
        let Some((_, view)) = self.ivars().panel.borrow().clone() else { return };
        let script = format!("window.genzState && genzState({})", self.settings_state(message));
        // unsafe: runs our own script in our own page.
        unsafe { view.evaluateJavaScript_completionHandler(&NSString::from_str(&script), None) };
    }

    /// Applies one change from the settings page. Returns the line to show there.
    fn settings_change(&self, what: &str, msg: &serde_json::Value) -> String {
        use crate::config::{Change, save};
        let iv = self.ivars();
        let text = |k: &str| msg[k].as_str().unwrap_or_default().to_string();
        let result = match what {
            "record" => {
                *iv.recording.borrow_mut() = Some(text("id"));
                return String::new();
            }
            "key" => {
                let id = text("id");
                let known = id == "global" || keys::ACTIONS.iter().any(|a| a.id == id);
                if !known {
                    return String::new();
                }
                let result = save(&Change::Key(&id, msg["keys"].as_str()));
                result.map(|()| self.apply_keys())
            }
            "search" => {
                let value = text("value");
                let ok = matches!(value.as_str(), "duckduckgo" | "google")
                    || (value.starts_with("https://") && value.contains("{q}"));
                if !ok {
                    return "A custom search needs an https:// address with {q} in it.".into();
                }
                *iv.search.borrow_mut() = input::search_template(&value).to_string();
                save(&Change::Text("search", &value)).map(|()| "Search engine saved.".into())
            }
            "zoom" => {
                let value = msg["value"].as_f64().unwrap_or(1.0).clamp(0.5, 3.0);
                *iv.zooms.borrow_mut() = Zooms::load(value);
                save(&Change::Number("default_zoom", value)).map(|()| "Page size saved.".into())
            }
            "idle" => {
                let minutes = msg["value"].as_u64().unwrap_or(10).clamp(5, 60);
                iv.idle_limit.set(memory::idle_limit(minutes));
                save(&Change::Whole("idle_minutes", minutes as i64)).map(|()| "Saved.".into())
            }
            "alert" => {
                let mb = msg["value"].as_u64().unwrap_or(0);
                iv.alert_mb.set((mb > 0).then_some(mb));
                save(&Change::Bool("memory_alert", mb > 0))
                    .and_then(|()| if mb > 0 { save(&Change::Whole("memory_alert_mb", mb as i64)) } else { Ok(()) })
                    .map(|()| "Saved.".into())
            }
            "clearVideo" => {
                let _ = std::fs::remove_file(home::saved_path());
                *iv.home_video.borrow_mut() = None;
                if self.home_on_screen() {
                    self.drop_home();
                    self.show_home();
                    self.raise_panel();
                }
                Ok("Home video removed.".into())
            }
            "tour" => {
                self.show_tour();
                return String::new();
            }
            "deleteBookmark" => {
                iv.bookmarks.borrow_mut().remove(&text("url"));
                Ok(String::new())
            }
            "adblock" => {
                let on = msg["value"].as_bool().unwrap_or(true);
                crate::extensions::set_ads(self.mtm(), on);
                save(&Change::Bool("adblock", on))
                    .map(|()| if on { "uBlock Origin Lite is on. Reload a page to see it." } else { "uBlock Origin Lite is off. Ads allowed." }.into())
            }
            "addAccount" => {
                accounts::add(&text("email"), &text("password")).map(|()| "Account saved. ⌘⇧L on a sign-in page uses it.".into())
            }
            "importPasswords" => {
                const ASK: &str = "Choose a password export: Passwords.csv from Apple's Passwords app or Google, or Safari's export .zip";
                match pick_file(self.mtm(), ASK) {
                    None => Ok(String::new()),
                    Some(file) => import::read_file(&file, "passwords.csv", ".csv", "That zip has no passwords in it. In Safari's File → Export → Browsing Data, tick Passwords.")
                        .and_then(|text| passwords::parse_export(&text))
                        .and_then(|logins| passwords::import(&logins))
                        .map(|(added, updated)| format!(
                            "Imported {added} new and {updated} updated passwords. Now move the exported file to the Bin: it holds your passwords unencrypted."
                        )),
                }
            }
            "deleteAccount" => accounts::remove(&text("email")).map(|()| "Account removed.".into()),
            "deletePassword" => passwords::remove(&passwords::Login { site: text("site"), user: text("user") })
                .map(|()| "Password removed.".into()),
            "clearHistory" => {
                iv.history.borrow_mut().clear();
                Ok("History cleared.".into())
            }
            "clearData" => {
                // Each space's WKWebsiteDataStore holds its sites' cookies, storage and cache.
                // unsafe: plain calls with valid arguments; the empty block runs when done.
                unsafe {
                    let types = WKWebsiteDataStore::allWebsiteDataTypes(self.mtm());
                    for config in iv.space_configs.borrow().iter() {
                        config.websiteDataStore().removeDataOfTypes_modifiedSince_completionHandler(
                            &types,
                            &objc2_foundation::NSDate::distantPast(),
                            &RcBlock::new(|| {}),
                        );
                    }
                }
                Ok("Website data cleared in every space. Sites will ask you to sign in again.".into())
            }
            _ => return String::new(),
        };
        result.unwrap_or_else(|e| e)
    }

    /// The home page was rebuilt under an open panel: put the panel back on top.
    fn raise_panel(&self) {
        let iv = self.ivars();
        if let Some((glass, _)) = iv.panel.borrow().as_ref() {
            glass.removeFromSuperview();
            iv.root.addSubview_positioned_relativeTo(glass, NSWindowOrderingMode::Below, Some(&iv.bar));
        }
    }

    /// Reloads shortcuts from config.toml into the menu and the global hotkey.
    fn apply_keys(&self) -> String {
        let iv = self.ivars();
        let cfg = crate::config::load();
        *iv.bindings.borrow_mut() = keys::bindings(&cfg.keys);
        NSApplication::sharedApplication(self.mtm()).setMainMenu(Some(&crate::main_menu(self.mtm(), self)));
        let global = cfg.keys.get("global").map_or(keys::GLOBAL_DEFAULT, String::as_str);
        if crate::hotkey::register(self, Shortcut::parse(global).as_ref()) {
            "Saved.".into()
        } else {
            "Saved, but another app already uses that global key.".into()
        }
    }

    /// The keys pressed while Settings was recording a shortcut.
    fn recorded(&self, e: &NSEvent) {
        let iv = self.ivars();
        if e.keyCode() == KEY_ESCAPE {
            iv.recording.borrow_mut().take();
            self.push_state("");
            return;
        }
        let flags = e.modifierFlags();
        let shortcut = crate::hotkey::key_for(e.keyCode()).map(|key| Shortcut {
            key: key.to_string(),
            cmd: flags.contains(NSEventModifierFlags::Command),
            shift: flags.contains(NSEventModifierFlags::Shift),
            alt: flags.contains(NSEventModifierFlags::Option),
            ctrl: flags.contains(NSEventModifierFlags::Control),
        });
        let Some(shortcut) = shortcut.filter(Shortcut::allowed) else {
            self.push_state("Use ⌘ or ⌃ with a key, or ⌥ with an arrow. Esc cancels.");
            return;
        };
        let Some(id) = iv.recording.borrow_mut().take() else { return };
        let saved = crate::config::save(&crate::config::Change::Key(&id, Some(&shortcut.text())));
        let message = saved.map(|()| self.apply_keys()).unwrap_or_else(|e| e);
        self.push_state(&message);
    }

    fn start_download(&self, task: &WKDownload) {
        // unsafe: the delegate is a weak reference; `self` lives as long as the app.
        unsafe { task.setDelegate(Some(ProtocolObject::from_ref(self))) };
        self.ivars().downloads.borrow_mut().insert(
            0,
            Download { task: task.retain(), name: String::new(), path: None, state: Cell::new(DownloadState::Running) },
        );
        self.toast("Downloading · ⌘⇧J to see downloads");
    }

    fn download_ended(&self, task: &WKDownload, state: DownloadState) {
        let downloads = self.ivars().downloads.borrow();
        let Some(d) = downloads.iter().find(|d| same(&d.task, task)) else { return };
        d.state.set(state);
        let text = match state {
            DownloadState::Done => format!("Downloaded {}", d.name),
            _ => format!("Download failed: {}", d.name),
        };
        drop(downloads);
        self.toast(&text);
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
        if let Some(id) = iv.current.get()
            && let Some(pos) = self.tab_index(id)
            && let Some(view) = iv.tabs.borrow()[pos].view.borrow().as_ref()
        {
            view.removeFromSuperview();
        }
        iv.lock_screen.setHidden(true);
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
        if mode != Mode::SplitPick {
            self.cancel_split();
        }
        self.close_panel();
        iv.mode.set(mode);
        let current_url = self.page().map(|v| url_of(&v)).unwrap_or_default();
        let (text, placeholder, symbol) = match mode {
            Mode::NewTab => (String::new(), "Search, enter address, or type / for commands", "magnifyingglass"),
            Mode::NewPrivate => (String::new(), "Private: search or enter address", "lock"),
            Mode::EditUrl => (current_url, "Search, enter address, or type / for commands", "globe"),
            Mode::Find => (iv.last_find.borrow().clone(), "Find in page", "text.magnifyingglass"),
            Mode::Switch => (String::new(), "Switch to tab", "square.on.square"),
            Mode::Palette => (String::new(), "Type an action", "command"),
            Mode::Bookmarks => (String::new(), "Search bookmarks", "bookmark"),
            Mode::History => (String::new(), "Search history", "clock"),
            Mode::Downloads => (String::new(), "Search downloads", "arrow.down.circle"),
            Mode::Import => (String::new(), "Import bookmarks from", "square.and.arrow.down"),
            Mode::Accounts => (String::new(), "Sign in as", "person.crop.circle"),
            Mode::SavePassword => (String::new(), "Save this password?", "key"),
            Mode::Media => (String::new(), "Allow this site to use your camera or microphone?", "video"),
            Mode::SplitPick => (String::new(), "Open here: pick a tab or type an address", "rectangle.split.2x1"),
            Mode::Spaces => (String::new(), "Go to a space, or type a new name to create one", "square.stack.3d.up"),
            Mode::Memory => (String::new(), "", "memorychip"),
            Mode::Extensions => (String::new(), "Extensions", "puzzlepiece.extension"),
        };
        let placeholder = if mode == Mode::NewTab && iv.space.get() != 0 {
            format!("{} space: search, enter address, or type /", self.space_name())
        } else if mode == Mode::Memory {
            format!("Gen Z uses {}. Return sleeps, ⌘Return opens, ⌘⌫ closes", memory::format(self.total_memory()))
        } else {
            placeholder.to_string()
        };
        if matches!(mode, Mode::NewTab | Mode::NewPrivate) {
            self.show_home(); // a new tab starts from the home page
        }
        iv.field.setStringValue(&NSString::from_str(&text));
        iv.field.setPlaceholderString(Some(&NSString::from_str(&placeholder)));
        iv.field.setTextColor(Some(&primary()));
        iv.icon.setImage(symbol_image(symbol).as_deref());
        iv.items.borrow_mut().clear();
        iv.selected.set(None);
        self.draw_rows();
        iv.bar.setHidden(false);
        // Typing now goes to the field; becoming first responder selects its text,
        // so typing over a URL replaces it.
        iv.window.makeFirstResponder(Some(&*iv.field));
        if !matches!(mode, Mode::Find | Mode::EditUrl) {
            self.refresh_list(true);
        }
    }

    /// Sizes the bar for `rows` list rows below the text field.
    fn layout_bar(&self, rows: usize) {
        let iv = self.ivars();
        let area = iv.root.bounds().size;
        // While splitting, the bar sits in the middle of the empty half.
        let (left, span) = match (iv.mode.get(), iv.pending_split.get()) {
            (Mode::SplitPick, Some(right)) => {
                let half = (area.width / 2.0).round();
                (if right { half } else { 0.0 }, half)
            }
            _ => (0.0, area.width),
        };
        let width = (span - 80.0).min(BAR_WIDTH);
        let list = if rows > 0 { rows as f64 * ROW_HEIGHT + 16.0 } else { 0.0 };
        let height = BAR_HEIGHT + list;
        // The bar's top edge stays put as it grows. Find sits near the top, out of the
        // way of the matches it highlights; the others sit a little above the middle.
        let top = match iv.mode.get() {
            Mode::Find => area.height - 48.0,
            _ => (area.height * 0.66).round(),
        };
        iv.bar.setFrame(NSRect::new(
            NSPoint::new((left + (span - width) / 2.0).round(), (top - height).round()),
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
            let w = width - 16.0;
            row.view.setFrame(NSRect::new(NSPoint::new(8.0, y), NSSize::new(w, ROW_HEIGHT)));
            row.lead.setFrame(NSRect::new(NSPoint::new(12.0, 10.0), NSSize::new(22.0, 18.0)));
            row.trail.setFrame(NSRect::new(NSPoint::new(w - 196.0, 10.0), NSSize::new(184.0, 18.0)));
            row.title.setFrame(NSRect::new(NSPoint::new(46.0, 9.0), NSSize::new(w - 46.0 - 210.0, 20.0)));
        }
    }

    /// Rebuilds the bar's list for the current mode and text. `first_open` preselects a
    /// sensible row: in the switcher, the previous tab, so Cmd+E then Return flips
    /// between your last two tabs.
    fn refresh_list(&self, first_open: bool) {
        let iv = self.ivars();
        let query = iv.field.stringValue().to_string();
        let mode = iv.mode.get();
        let (items, empty) = match mode {
            Mode::Switch => (self.tab_list(&query), "No tabs in this space"),
            Mode::Spaces => (self.space_list(&query), "No space has that name"),
            Mode::Memory => (self.memory_list(&query), "No tabs match"),
            Mode::Extensions => (extension_list(&query), "No extension matches"),
            Mode::Palette => (self.action_list(&query), "No action matches"),
            Mode::Bookmarks => {
                let list = iv.bookmarks.borrow().list.clone();
                let empty =
                    if list.is_empty() { "No bookmarks yet. ⌘D saves the page you're on." } else { "No bookmark matches" };
                (entry_list(&list, &query, 200), empty)
            }
            Mode::History => {
                let list = iv.history.borrow().list.clone();
                (entry_list(&list, &query, 200), "No history matches")
            }
            Mode::Downloads => (self.download_list(&query), "No downloads yet"),
            Mode::Import => (import_list(&query), ""),
            Mode::Accounts => {
                let q = query.to_lowercase();
                let host = self.page().map(|v| host_of(&url_of(&v))).unwrap_or_default();
                // This site's saved logins first, then your sign-up accounts.
                let mut list: Vec<Item> = passwords::for_host(&host)
                    .into_iter()
                    .filter(|l| l.user.to_lowercase().contains(&q))
                    .map(|l| Item {
                        lead: String::new(),
                        title: if l.user.is_empty() { "(no username)".into() } else { l.user.clone() },
                        trail: format!("Saved for {}", l.site),
                        pick: Some(Pick::Login(l)),
                    })
                    .collect();
                list.extend(accounts::list().into_iter().filter(|e| e.to_lowercase().contains(&q)).map(|e| Item {
                    lead: String::new(),
                    title: e.clone(),
                    trail: "Account".into(),
                    pick: Some(Pick::Account(e)),
                }));
                (list, "No saved login matches")
            }
            Mode::SavePassword => {
                let list = iv.offer.borrow().as_ref().map_or_else(Vec::new, |(l, _)| {
                    let who = if l.user.is_empty() { String::new() } else { format!(" for {}", l.user) };
                    vec![
                        Item { lead: String::new(), title: format!("Save password{who} on {}", l.site), trail: "Encrypted".into(), pick: Some(Pick::SavePassword(true)) },
                        Item { lead: String::new(), title: "Not now".into(), trail: "Esc".into(), pick: Some(Pick::SavePassword(false)) },
                    ]
                });
                (list, "")
            }
            Mode::Media => {
                let list = iv.media_ask.borrow().as_ref().map_or_else(Vec::new, |(host, kind, _)| {
                    let what = match *kind {
                        0 => "camera",
                        1 => "microphone",
                        _ => "camera and microphone",
                    };
                    vec![
                        Item { lead: String::new(), title: format!("Allow {host} to use your {what}"), trail: "Until you quit".into(), pick: Some(Pick::Media(true)) },
                        Item { lead: String::new(), title: "Don't allow".into(), trail: "Esc".into(), pick: Some(Pick::Media(false)) },
                    ]
                });
                (list, "")
            }
            Mode::SplitPick => {
                let current = iv.current.get();
                let list = self.tab_list(&query).into_iter().filter(|i| !matches!(i.pick, Some(Pick::Tab(t)) if Some(t) == current)).collect();
                (list, "Type an address and press Return to open it here")
            }
            Mode::NewTab | Mode::NewPrivate | Mode::EditUrl if !query.trim().is_empty() => {
                // Private tabs don't send what you type to Google.
                if mode != Mode::NewPrivate {
                    self.fetch_suggestions(&query);
                }
                (self.suggestions(&query), "")
            }
            _ => (Vec::new(), ""),
        };
        let selected = if items.is_empty() {
            None
        } else if mode == Mode::Switch && first_open {
            let previous = iv.mru.borrow().back(1);
            Some(items.iter().position(|i| matches!(i.pick, Some(Pick::Tab(t)) if Some(t) == previous)).unwrap_or(0))
        } else if matches!(mode, Mode::NewTab | Mode::NewPrivate | Mode::EditUrl) {
            None // Return opens what you typed until you pick a suggestion with ↓
        } else {
            Some(0)
        };
        let items = if items.is_empty() && !empty.is_empty() {
            vec![Item { lead: String::new(), title: empty.to_string(), trail: String::new(), pick: None }]
        } else {
            items
        };
        *iv.items.borrow_mut() = items;
        iv.selected.set(selected);
        self.draw_rows();
    }

    fn tab_list(&self, query: &str) -> Vec<Item> {
        let tabs = self.ivars().tabs.borrow();
        let pairs: Vec<(String, String)> = tabs.iter().map(tab_text).collect();
        tabs::filter(&pairs, query)
            .into_iter()
            .map(|i| {
                let (title, url) = &pairs[i];
                Item {
                    lead: (i + 1).to_string(),
                    title: if title.is_empty() { url.clone() } else { title.clone() },
                    trail: if tabs[i].pinned.get() {
                        "Pinned".into()
                    } else if tabs[i].private {
                        "Private".into()
                    } else if terminal::folder_of(url).is_some() {
                        "Terminal".into()
                    } else {
                        zoom::site(url).unwrap_or_default()
                    },
                    pick: Some(Pick::Tab(tabs[i].id)),
                }
            })
            .collect()
    }

    fn action_list(&self, query: &str) -> Vec<Item> {
        let pairs: Vec<(String, String)> =
            keys::ACTIONS.iter().map(|a| (a.title.to_string(), a.help.to_string())).collect();
        tabs::filter(&pairs, query)
            .into_iter()
            .filter(|&i| !keys::ACTIONS[i].id.starts_with("tab_") && self.can_run(i))
            .map(|i| Item {
                lead: String::new(),
                title: keys::ACTIONS[i].title.to_string(),
                trail: self.shortcut(keys::ACTIONS[i].id).map(|s| s.symbols()).unwrap_or_default(),
                pick: Some(Pick::Action(i)),
            })
            .collect()
    }

    fn download_list(&self, query: &str) -> Vec<Item> {
        let downloads = self.ivars().downloads.borrow();
        let pairs: Vec<(String, String)> = downloads.iter().map(|d| (d.name.clone(), String::new())).collect();
        tabs::filter(&pairs, query)
            .into_iter()
            .map(|i| {
                let d = &downloads[i];
                // NSProgress: WebKit's live progress for the download, from 0.0 to 1.0.
                let done = d.task.progress().fractionCompleted();
                Item {
                    lead: String::new(),
                    title: if d.name.is_empty() { "Starting…".into() } else { d.name.clone() },
                    trail: match d.state.get() {
                        DownloadState::Running => format!("{}%", (done * 100.0).round()),
                        DownloadState::Done => "Done".into(),
                        DownloadState::Failed => "Failed".into(),
                    },
                    pick: Some(Pick::Download(i)),
                }
            })
            .collect()
    }

    /// While typing an address: matching open tabs, then bookmarks, then history.
    fn suggestions(&self, query: &str) -> Vec<Item> {
        let iv = self.ivars();
        let mut items: Vec<Item> = self.tab_list(query).into_iter().take(3).collect();
        for item in &mut items {
            item.trail = "Switch to tab".into();
            item.lead = String::new();
        }
        // Pages already open as tabs aren't offered again from bookmarks or history.
        let mut seen: Vec<String> = iv.tabs.borrow().iter().map(|t| tab_text(t).1).collect();
        let bookmarks = iv.bookmarks.borrow().list.clone();
        let history = iv.history.borrow().list.clone();
        for (list, max) in [(&bookmarks, 3), (&history, ROWS)] {
            for item in entry_list(list, query, max) {
                if let Some(Pick::Url(url)) = &item.pick
                    && !seen.contains(url)
                    && items.len() < ROWS
                {
                    seen.push(url.clone());
                    items.push(item);
                }
            }
        }
        items
    }

    /// Asks Google what people search for starting with `query`, and adds those below
    /// your own tabs, bookmarks and history when the answer arrives. Answers for text
    /// you've since changed are dropped.
    fn fetch_suggestions(&self, query: &str) {
        let q = query.trim();
        // Addresses and slash commands need no search suggestions.
        if q.starts_with('/') || (q.contains('.') && !q.contains(' ')) || q.contains("://") {
            return;
        }
        let address = format!("https://suggestqueries.google.com/complete/search?client=firefox&ie=utf-8&oe=utf-8&q={}", input::encode(q));
        let Some(url) = NSURL::URLWithString(&NSString::from_str(&address)) else { return };
        let browser = self.retain();
        let query = query.to_string();
        // Runs later on the main thread (the session's queue).
        let done = RcBlock::new(move |data: *mut NSData, _response: *mut NSURLResponse, _error: *mut NSError| {
            // unsafe: NSURLSession passes null or a valid object.
            let Some(data) = (unsafe { data.as_ref() }) else { return };
            browser.got_suggestions(&query, &data.to_vec());
        });
        // unsafe: valid URL and block; the task keeps the block alive until it runs.
        let task = unsafe { self.ivars().session.dataTaskWithURL_completionHandler(&url, &done) };
        task.resume();
    }

    fn got_suggestions(&self, query: &str, body: &[u8]) {
        let iv = self.ivars();
        let still_typing = !iv.bar.isHidden()
            && matches!(iv.mode.get(), Mode::NewTab | Mode::EditUrl)
            && iv.field.stringValue().to_string() == query;
        if !still_typing {
            return;
        }
        let words = google_suggestions(body);
        let mut items = iv.items.borrow_mut();
        let room = ROWS.saturating_sub(items.len()).max(4);
        let mut added = 0;
        for word in words {
            if added == room || word.eq_ignore_ascii_case(query.trim()) {
                continue;
            }
            let Some(url) = input::resolve(&word, &iv.search.borrow(), &iv.slash) else { continue };
            items.push(Item { lead: String::new(), title: word, trail: "Search".into(), pick: Some(Pick::Url(url)) });
            added += 1;
        }
        drop(items);
        self.draw_rows();
    }

    fn move_selection(&self, delta: isize) {
        let iv = self.ivars();
        let count = iv.items.borrow().iter().filter(|i| i.pick.is_some()).count() as isize;
        if count == 0 {
            return;
        }
        let next = match iv.selected.get() {
            None if delta > 0 => 0,
            None => count - 1,
            Some(s) => (s as isize + delta).rem_euclid(count),
        };
        iv.selected.set(Some(next as usize));
        self.draw_rows();
    }

    fn draw_rows(&self) {
        let iv = self.ivars();
        let items = iv.items.borrow();
        let selected = iv.selected.get();
        // Scroll the 9-row window so the selection is always visible.
        let start = selected.unwrap_or(0).saturating_sub(ROWS - 1);
        let current = iv.current.get();
        self.layout_bar(items.len().min(ROWS));
        for (i, row) in iv.rows.iter().enumerate() {
            let Some(item) = items.get(start + i) else {
                row.view.setHidden(true);
                continue;
            };
            row.lead.setStringValue(&NSString::from_str(&item.lead));
            // In the switcher, the current tab's number is white; the others are grey.
            let is_current = matches!(item.pick, Some(Pick::Tab(t)) if Some(t) == current);
            let lead_color = if is_current { primary() } else { tertiary() };
            row.lead.setTextColor(Some(&lead_color));
            row.title.setStringValue(&NSString::from_str(&item.title));
            let title_color = if item.pick.is_some() { primary() } else { secondary() };
            row.title.setTextColor(Some(&title_color));
            row.trail.setStringValue(&NSString::from_str(&item.trail));
            let highlight = if Some(start + i) == selected {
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
        // Esc on the camera question means no.
        if let Some((_, _, decide)) = iv.media_ask.borrow_mut().take() {
            decide.call((WKPermissionDecision::Deny,));
        }
        iv.bar.setHidden(true);
        self.cancel_split();
        // Cmd+T showed the home page over the current tab; Esc goes back to that tab.
        if matches!(iv.mode.get(), Mode::NewTab | Mode::NewPrivate)
            && self.home_on_screen()
            && let Some(id) = iv.current.get()
        {
            self.display(id);
        }
        let front = iv.home.borrow().clone().or_else(|| self.page());
        if let Some(view) = front
            && iv.lock_screen.isHidden()
        {
            iv.window.makeFirstResponder(Some(&view));
        }
    }

    /// Return pressed in the bar. `cmd` = Cmd+Return.
    fn submit(&self, cmd: bool) {
        let iv = self.ivars();
        let text = iv.field.stringValue().to_string();
        let mode = iv.mode.get();
        if mode == Mode::Find {
            let shift = NSApplication::sharedApplication(self.mtm())
                .currentEvent()
                .is_some_and(|e| e.modifierFlags().contains(NSEventModifierFlags::Shift));
            self.find(&text, shift); // the bar stays open so Return finds the next match
            return;
        }
        let pick = iv.selected.get().and_then(|i| iv.items.borrow().get(i)?.pick.clone());
        if mode == Mode::SplitPick {
            let other = match pick {
                Some(Pick::Tab(id)) => Some(id),
                _ => input::resolve(&text, &iv.search.borrow(), &iv.slash).map(|url| {
                    // A new tab, made without showing it; finish_split puts it on its side.
                    let view = self.make_web_view(&self.config());
                    load(&view, &url);
                    self.push_tab(Some(view), Entry { url, title: String::new() }, false)
                }),
            };
            if let Some(other) = other {
                self.finish_split(other);
            }
            return;
        }
        match pick {
            Some(Pick::Account(email)) => {
                self.hide_bar();
                self.sign_in(&email, accounts::password(&email));
            }
            Some(Pick::Login(login)) => {
                self.hide_bar();
                self.sign_in(&login.user, passwords::get(&login));
            }
            Some(Pick::SavePassword(save)) => {
                self.hide_bar();
                if let Some((login, password)) = iv.offer.borrow_mut().take().filter(|_| save) {
                    match passwords::save(&login, &password) {
                        Ok(()) => self.toast("Password saved. ⌘⇧L fills it next time"),
                        Err(e) => self.toast(&e),
                    }
                }
            }
            Some(Pick::Media(allow)) => {
                let ask = iv.media_ask.borrow_mut().take();
                self.hide_bar();
                if let Some((host, kind, decide)) = ask {
                    if allow {
                        iv.media_ok.borrow_mut().push((host, kind));
                    }
                    decide.call((if allow { WKPermissionDecision::Grant } else { WKPermissionDecision::Deny },));
                }
            }
            // In the memory popup, Return puts the tab to sleep and you stay in the list;
            // ⌘Return opens it (⌘E also opens tabs).
            Some(Pick::Tab(id)) if mode == Mode::Memory && !cmd => {
                self.sleep_tab(id);
                self.refresh_list(false);
            }
            Some(Pick::Tab(id)) => {
                iv.bar.setHidden(true);
                self.go_to_tab(id);
            }
            Some(Pick::SleepAll) => {
                self.hide_bar();
                let n = self.sleep_background();
                self.toast(&match n {
                    0 => "No background tabs are awake".to_string(),
                    1 => "1 tab is asleep now".to_string(),
                    n => format!("{n} tabs are asleep now"),
                });
            }
            Some(Pick::Space(i)) => self.switch_space(i),
            Some(Pick::NewSpace(name)) => self.create_space(&name),
            Some(Pick::Extension(i)) => {
                self.hide_bar();
                // An extension's pages only open in the setup WebKit made for it.
                match crate::extensions::settings(i) {
                    Some((config, url)) => self.load_new(&self.add_tab(&config, false), &url),
                    None => self.toast("This extension has no settings page"),
                }
            }
            Some(Pick::AddExtension) => {
                self.hide_bar();
                if let Some(path) = pick_file(self.mtm(), "Choose a Safari web extension (.zip)") {
                    match crate::extensions::add(self.mtm(), &path) {
                        Ok(name) => self.toast(&format!("Added {name}")),
                        Err(why) => self.toast(&why),
                    }
                }
            }
            Some(Pick::Action(i)) => {
                self.hide_bar();
                self.run_action(i);
            }
            Some(Pick::Download(i)) => {
                let path = iv.downloads.borrow().get(i).and_then(|d| d.path.clone());
                if let Some(path) = path {
                    self.hide_bar();
                    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
                    let workspace = NSWorkspace::sharedWorkspace();
                    if cmd {
                        workspace.activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
                    } else {
                        workspace.openURL(&url);
                    }
                }
            }
            Some(Pick::Url(url)) => self.open(&url, mode, cmd),
            Some(Pick::Import(which)) => {
                self.hide_bar();
                self.import_bookmarks(which);
            }
            None if matches!(mode, Mode::NewTab | Mode::EditUrl) && text.trim() == "/t" => self.new_terminal(),
            None if matches!(mode, Mode::NewTab | Mode::EditUrl) && text.trim_start().starts_with("/s ") => {
                let name = text.trim_start()[3..].trim().to_lowercase();
                let found = iv.spaces.borrow().iter().position(|sp| sp.name.to_lowercase().starts_with(&name));
                match found {
                    Some(i) if !name.is_empty() => self.switch_space(i),
                    _ => self.toast("No space has that name. ⌘⇧S, type a name, then Create"),
                }
            }
            None if matches!(mode, Mode::NewTab | Mode::NewPrivate | Mode::EditUrl) => {
                let url = input::resolve(&text, &iv.search.borrow(), &iv.slash);
                if let Some(url) = url {
                    self.open(&url, mode, cmd);
                }
            }
            None => {}
        }
    }

    /// Opens `url`: Cmd+L replaces the current page; everything else (or Cmd+Return)
    /// opens a new tab, private if the bar was opened with Cmd+Shift+N.
    fn open(&self, url: &str, mode: Mode, cmd: bool) {
        let iv = self.ivars();
        iv.bar.setHidden(true);
        let view = match (mode, self.page()) {
            (Mode::EditUrl, Some(view)) if !cmd => view,
            (Mode::NewPrivate, _) => self.add_tab(&make_config(self.mtm(), true), true),
            _ => self.add_tab(&self.config(), false),
        };
        self.load_new(&view, url);
        iv.window.makeFirstResponder(Some(&view));
    }

    /// Whether this object (or the app, for Quit and Hide) has the action's method.
    fn can_run(&self, i: usize) -> bool {
        let selector = selector(keys::ACTIONS[i].selector);
        // unsafe: respondsToSelector: exists on every Objective-C object.
        let ours: bool = unsafe { msg_send![self, respondsToSelector: selector] };
        ours || app_action(keys::ACTIONS[i].selector)
    }

    fn run_action(&self, i: usize) {
        let app = NSApplication::sharedApplication(self.mtm());
        // sendAction:to:from: delivers the action exactly as the menu would. A nil
        // target sends it to the app, which handles Quit and Hide.
        let target: Option<&AnyObject> = if app_action(keys::ACTIONS[i].selector) { None } else { Some(self) };
        // unsafe: the selector names a method the target has (checked by can_run).
        unsafe { app.sendAction_to_from(selector(keys::ACTIONS[i].selector), target, None) };
    }

    fn find(&self, text: &str, backwards: bool) {
        let iv = self.ivars();
        *iv.last_find.borrow_mut() = text.to_string();
        let Some(view) = self.page() else { return };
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

/// The Objective-C method name for an action, e.g. "newTab:".
/// Google's suggestion answer is `["what you typed", ["suggestion", …]]`.
fn google_suggestions(body: &[u8]) -> Vec<String> {
    let value: serde_json::Value = serde_json::from_slice(body).unwrap_or_default();
    value[1].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect()
}

/// The host of an address ("https://www.x.com/a" → "www.x.com").
fn host_of(url: &str) -> String {
    NSURL::URLWithString(&NSString::from_str(url)).and_then(|u| u.host()).map(|h| h.to_string()).unwrap_or_default()
}

/// The password manager's login catcher, in our own script world. Normal tabs only.
pub fn add_capture_script(controller: &WKUserContentController) {
    let mtm = objc2::MainThreadMarker::new().expect("main thread");
    // unsafe: plain constructors with valid arguments.
    unsafe {
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(CAPTURE_JS),
            WKUserScriptInjectionTime::AtDocumentEnd,
            true,
            &WKContentWorld::defaultClientWorld(mtm),
        );
        controller.addUserScript(&script);
    }
}

pub fn selector(name: &str) -> Sel {
    Sel::register(&std::ffi::CString::new(name).expect("selector names have no NUL byte"))
}

/// Quit and Hide are handled by the app itself, not by Browser.
pub fn app_action(selector: &str) -> bool {
    matches!(selector, "terminate:" | "hide:")
}

/// A tab's title and address, from its live page if loaded, else from what was saved.
/// A locked private tab hides both.
fn tab_text(t: &Tab) -> (String, String) {
    if t.locked.get() {
        return ("Private tab (locked)".into(), String::new());
    }
    match t.view.borrow().as_ref() {
        _ if terminal::folder_of(&t.url.borrow()).is_some() => (t.title.borrow().clone(), t.url.borrow().clone()),
        Some(v) if !url_of(v).is_empty() => (title_of(v), url_of(v)),
        _ => (t.title.borrow().clone(), t.url.borrow().clone()),
    }
}

/// The browsers found on this Mac, then the exported-file option.
fn import_list(query: &str) -> Vec<Item> {
    let found = import::detect();
    let mut pairs: Vec<(String, String)> = found.iter().map(|f| (f.name.clone(), String::new())).collect();
    pairs.push(("From a bookmarks file (.html or Safari .zip)".into(), "exported safari zip".into()));
    tabs::filter(&pairs, query)
        .into_iter()
        .map(|i| Item {
            lead: String::new(),
            title: pairs[i].0.clone(),
            trail: if i < found.len() { String::new() } else { "Choose file…".into() },
            pick: Some(Pick::Import((i < found.len()).then_some(i))),
        })
        .collect()
}

/// The standard macOS "Open" sheet, for an exported bookmarks file.
fn pick_file(mtm: objc2::MainThreadMarker, message: &str) -> Option<PathBuf> {
    pick_file_in(mtm, message, None)
}

/// The Open window, starting in `start` (a folder, or a file to have it selected).
/// A file you choose here may be read even inside another app's folder that macOS
/// protects: choosing it is your permission.
fn pick_file_in(mtm: objc2::MainThreadMarker, message: &str, start: Option<&std::path::Path>) -> Option<PathBuf> {
    let panel = objc2_app_kit::NSOpenPanel::openPanel(mtm);
    panel.setCanChooseFiles(true);
    panel.setCanChooseDirectories(false);
    panel.setShowsHiddenFiles(true);
    panel.setMessage(Some(&NSString::from_str(message)));
    if let Some(start) = start {
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&NSString::from_str(&start.to_string_lossy()))));
    }
    // runModal waits until the person picks a file or cancels; 1 means "Open".
    (panel.runModal() == 1).then(|| panel.URL()?.path().map(|p| PathBuf::from(p.to_string())))?
}

/// The extensions list: each loaded extension, then "Add extension".
fn extension_list(query: &str) -> Vec<Item> {
    let query = query.trim().to_lowercase();
    let mut list: Vec<Item> = crate::extensions::list()
        .into_iter()
        .enumerate()
        .filter(|(_, (name, _))| name.to_lowercase().contains(&query))
        .map(|(i, (name, has_settings))| Item {
            lead: String::new(),
            title: name,
            trail: if has_settings { "Settings".into() } else { "On".into() },
            pick: Some(Pick::Extension(i)),
        })
        .collect();
    list.push(Item { lead: String::new(), title: "Add extension…".into(), trail: ".zip".into(), pick: Some(Pick::AddExtension) });
    list
}

/// Bookmarks or history entries matching `query`, as list rows.
fn entry_list(list: &[Entry], query: &str, max: usize) -> Vec<Item> {
    let pairs: Vec<(String, String)> = list.iter().map(|e| (e.title.clone(), e.url.clone())).collect();
    tabs::filter(&pairs, query)
        .into_iter()
        .take(max)
        .map(|i| Item {
            lead: String::new(),
            title: if list[i].title.is_empty() { list[i].url.clone() } else { list[i].title.clone() },
            trail: zoom::site(&list[i].url).unwrap_or_default(),
            pick: Some(Pick::Url(list[i].url.clone())),
        })
        .collect()
}

/// A configuration for new web views. Private ones get a "non-persistent" data store:
/// cookies, storage and cache live only in memory and vanish with the tab.
fn make_config(mtm: objc2::MainThreadMarker, private: bool) -> Retained<WKWebViewConfiguration> {
    // unsafe: plain constructors and property setters, marked unsafe by the binding.
    unsafe {
        let config = WKWebViewConfiguration::new(mtm);
        // Sites decide what to serve from the "user agent", the browser's name tag. A bare
        // WKWebView's tag lacks Safari's version, so some sites treat it as an old or
        // embedded browser and break (Google sign-in refuses it). Adding Safari's own
        // version makes them serve exactly what Safari gets.
        config.setApplicationNameForUserAgent(Some(&NSString::from_str(&safari_user_agent())));
        if private {
            config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        }
        // Picture in picture is off in WebKit views by default and the switch is private
        // (Safari uses it). msg_send sends it by name; if a future macOS drops it,
        // respondsToSelector: is false and we skip it instead of crashing.
        // Every tab, private ones too, shares the one extension controller.
        if crate::extensions::supported() {
            config.setWebExtensionController(Some(&crate::extensions::controller(mtm)));
        }
        let prefs = config.preferences();
        let setter = sel!(_setAllowsPictureInPictureMediaPlayback:);
        let available: bool = msg_send![&*prefs, respondsToSelector: setter];
        if available {
            let _: () = msg_send![&*prefs, _setAllowsPictureInPictureMediaPlayback: true];
        }
        config
    }
}

/// The process ID of the WebKit process drawing `view`, read through WebKit's private
/// `_webProcessIdentifier` (Safari's own tools use it). None if a future macOS drops it.
fn web_process(view: &WKWebView) -> Option<i32> {
    let selector = sel!(_webProcessIdentifier);
    // unsafe: respondsToSelector: exists on every object; we only send the private
    // message when WebKit has it. It returns a plain C int.
    unsafe {
        let available: bool = msg_send![view, respondsToSelector: selector];
        let pid: i32 = if available { msg_send![view, _webProcessIdentifier] } else { 0 };
        (pid > 0).then_some(pid)
    }
}

/// Before a tab's page closes: keep its current address and title, which may be newer
/// than the last finished load (or the only ones, for a page still loading).
fn remember(tab: &Tab, view: &WKWebView) {
    if tab.term.borrow().is_some() || terminal::folder_of(&tab.url.borrow()).is_some() {
        return;
    }
    let url = url_of(view);
    if !url.is_empty() {
        *tab.url.borrow_mut() = url;
        let title = title_of(view);
        if !title.is_empty() {
            *tab.title.borrow_mut() = title;
        }
    }
}

/// Whether tab `id` is on screen (in the space in front).
fn visible_now(browser: &Browser, id: TabId) -> bool {
    browser.visible_ids().contains(&id) && !browser.home_on_screen()
}

/// The terminal page with xterm.js put inside it, so it loads nothing from the network.
fn term_page() -> String {
    TERM_HTML.replace("/*XTERM_CSS*/", XTERM_CSS).replace("/*XTERM_JS*/", XTERM_JS).replace("/*FIT_JS*/", FIT_JS)
}

/// Bytes as base64 text, using Foundation's own encoder.
fn base64(bytes: &[u8]) -> String {
    NSData::with_bytes(bytes).base64EncodedStringWithOptions(objc2_foundation::NSDataBase64EncodingOptions(0)).to_string()
}

/// A space's tab configuration: a copy of `base` with the space's own cookie store.
/// `id` empty = the default store.
fn space_config(base: &WKWebViewConfiguration, id: &str) -> Retained<WKWebViewConfiguration> {
    let mtm = base.mtm();
    // unsafe: `copy` returns a new, retained configuration. WebKit's copy keeps the same
    // userContentController object, so scripts, content rules and message handlers added
    // to the base (now or later) reach every space.
    let config: Retained<WKWebViewConfiguration> = unsafe { msg_send![base, copy] };
    // A store with its own ID needs macOS 14. On macOS 13 every space shares the
    // default store: tabs stay separate, logins don't.
    let available = WKWebsiteDataStore::class().class_method(sel!(dataStoreForIdentifier:)).is_some();
    if let Some(uuid) = NSUUID::from_string(&NSString::from_str(id)).filter(|_| available) {
        // unsafe: a class method with a valid, non-zero UUID (the only thing it requires).
        unsafe { config.setWebsiteDataStore(&WKWebsiteDataStore::dataStoreForIdentifier(&uuid, mtm)) };
    }
    config
}

fn same(a: &WKDownload, b: &WKDownload) -> bool {
    std::ptr::eq(a, b)
}

fn dark() -> Option<Retained<NSAppearance>> {
    // unsafe: reading an Apple-provided global constant; it always exists.
    NSAppearance::appearanceNamed(unsafe { NSAppearanceNameDarkAqua })
}

/// Dark glass: the macOS blur material used by Spotlight, with a black wash so white
/// text stays readable over white pages, rounded with the continuous (squircle) curve.
fn glass_view(mtm: objc2::MainThreadMarker, radius: f64) -> Retained<NSVisualEffectView> {
    // NSVisualEffectView blurs whatever is behind it (here, the page).
    let glass = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), NSRect::ZERO);
    glass.setMaterial(NSVisualEffectMaterial::HUDWindow); // the darkest system glass
    glass.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow); // blur our page, not the desktop
    glass.setState(NSVisualEffectState::Active); // blur even when the window isn't focused
    // A view's "layer" is its Core Animation drawing surface.
    glass.setWantsLayer(true);
    if let Some(layer) = glass.layer() {
        layer.setCornerRadius(radius);
        // unsafe: reading an Apple-provided global string constant; it always exists.
        layer.setCornerCurve(unsafe { kCACornerCurveContinuous });
        layer.setMasksToBounds(true);
        layer.setBorderWidth(1.0);
        layer.setBorderColor(Some(&NSColor::colorWithWhite_alpha(1.0, 0.14).CGColor()));
    }
    let tint = NSView::initWithFrame(NSView::alloc(mtm), NSRect::new(NSPoint::ZERO, NSSize::new(4000.0, 4000.0)));
    tint.setWantsLayer(true);
    if let Some(layer) = tint.layer() {
        layer.setBackgroundColor(Some(&NSColor::colorWithWhite_alpha(0.0, 0.42).CGColor()));
    }
    glass.addSubview(&tint);
    glass
}

/// The black cover over a locked private tab: a lock, a line, and how to open it.
fn lock_view(mtm: objc2::MainThreadMarker, frame: NSRect) -> Retained<NSView> {
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
    view.setWantsLayer(true);
    if let Some(layer) = view.layer() {
        layer.setBackgroundColor(Some(&NSColor::blackColor().CGColor()));
    }
    view.setAutoresizingMask(
        NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable,
    );
    let (w, h) = (frame.size.width, frame.size.height);
    let icon = NSImageView::initWithFrame(
        NSImageView::alloc(mtm),
        NSRect::new(NSPoint::new((w - 48.0) / 2.0, h / 2.0 + 24.0), NSSize::new(48.0, 48.0)),
    );
    let lock = NSImage::imageWithSystemSymbolName_accessibilityDescription(&NSString::from_str("lock.fill"), None);
    // unsafe: reading an Apple-provided global font-weight constant.
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(36.0, unsafe { NSFontWeightRegular });
    icon.setImage(lock.and_then(|i| i.imageWithSymbolConfiguration(&config)).as_deref());
    icon.setContentTintColor(Some(&primary()));
    view.addSubview(&icon);
    for (text, size, medium, color, y) in [
        ("Private tab locked", 22.0, true, primary(), h / 2.0 - 16.0),
        ("Press Return to open it with Touch ID or your password.", 15.0, false, secondary(), h / 2.0 - 44.0),
    ] {
        let l = label(mtm, size, medium, &color);
        l.setStringValue(&NSString::from_str(text));
        l.setAlignment(NSTextAlignment::Center);
        l.setFrame(NSRect::new(NSPoint::new(0.0, y), NSSize::new(w, size + 8.0)));
        view.addSubview(&l);
    }
    view.setHidden(true);
    view
}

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
    let lead = label(mtm, 13.0, true, &tertiary());
    lead.setAlignment(NSTextAlignment::Right);
    let title = label(mtm, 15.0, false, &primary());
    let trail = label(mtm, 13.0, false, &secondary());
    trail.setAlignment(NSTextAlignment::Right);
    view.addSubview(&lead);
    view.addSubview(&title);
    view.addSubview(&trail);
    view.setHidden(true);
    parent.addSubview(&view);
    Row { view, lead, title, trail }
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

fn url_of(view: &WKWebView) -> String {
    // unsafe: reading the URL property; marked unsafe by the binding, fine on the main thread.
    unsafe { view.URL() }.and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default()
}

fn title_of(view: &WKWebView) -> String {
    // unsafe: reading the page title property; marked unsafe by the binding.
    unsafe { view.title() }.map(|s| s.to_string()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_google_suggestions() {
        let body = br#"["dilh",["dilhaara","dilhaara outstation"],[],{"x":1}]"#;
        assert_eq!(super::google_suggestions(body), vec!["dilhaara", "dilhaara outstation"]);
        assert!(super::google_suggestions(b"<html>").is_empty());
    }
}
