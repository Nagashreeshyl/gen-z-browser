//! Milestone 1: one full-screen borderless window holding one WKWebView.
//!
//! Every macOS type here (NSApplication, NSWindow, WKWebView…) is an Objective-C object.
//! The `objc2` crates give Rust bindings to them. Many calls are marked `unsafe` because
//! Rust can't check Apple's rules for us (right thread, right argument types, object
//! lifetimes). Each `unsafe` block below says why that one is fine.

mod config;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationPresentationOptions,
    NSBackingStoreType, NSMenu, NSMenuItem, NSResponder, NSScreen, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSString, NSURL, NSURLRequest};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

define_class!(
    // `define_class!` creates a new Objective-C class at runtime: a subclass of NSWindow.
    // A borderless NSWindow refuses keyboard focus by default, so typing into the page
    // would do nothing. Overriding these two methods to return true fixes that.
    // unsafe: we promise the superclass chain (NSWindow → NSResponder → NSObject) is real.
    #[unsafe(super(NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly] // windows may only be touched on the main thread
    #[name = "GenZWindow"]
    struct Window;

    impl Window {
        // unsafe: we promise the Rust signature matches Apple's `- (BOOL)canBecomeKeyWindow`.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            true
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            true
        }
    }
);

fn main() {
    let cfg = config::load();
    // MainThreadMarker is a zero-size proof that we're on the main thread. AppKit
    // constructors demand it, so the compiler stops us using UI from another thread.
    let mtm = MainThreadMarker::new().expect("must run on the main thread");

    // NSApplication: the one app object that owns the event loop, menus and the Dock icon.
    let app = NSApplication::sharedApplication(mtm);
    // Regular = a normal app with a Dock icon that can take keyboard focus. A plain
    // binary started from the terminal would otherwise get no focus at all.
    app.setActivationPolicy(NSApplicationActivationPolicy::Regular);
    app.setMainMenu(Some(&main_menu(mtm)));

    // NSScreen::frame is the whole display in points, menu bar area included.
    let frame = NSScreen::mainScreen(mtm).expect("no screen").frame();
    // unsafe: `msg_send!` sends a raw Objective-C message, and Rust can't check that the
    // method name and argument types are right. They match NSWindow's documented
    // initWithContentRect:styleMask:backing:defer: initializer. We call it this way
    // because our subclass has no generated Rust wrapper.
    let window: Retained<Window> = unsafe {
        msg_send![
            Window::alloc(mtm),
            initWithContentRect: frame,
            styleMask: NSWindowStyleMask::Borderless, // no title bar, no traffic lights
            backing: NSBackingStoreType::Buffered,
            defer: false,
        ]
    };
    // unsafe: by default AppKit frees a window when it closes, while Rust's `Retained`
    // also frees it, which would free it twice. Turning that off leaves Rust in charge.
    unsafe { window.setReleasedWhenClosed(false) };

    // WKWebView: Apple's WebKit page view, the engine Safari uses. The page itself runs
    // in a separate WebKit process that macOS starts for us, and its memory lives there.
    // unsafe: the binding marks this initializer unsafe. We pass a fresh, valid configuration
    // and call it on the main thread, which is all it needs.
    let webview = unsafe {
        WKWebView::initWithFrame_configuration(
            WKWebView::alloc(mtm),
            frame,
            &WKWebViewConfiguration::new(mtm),
        )
    };
    let url = NSURL::URLWithString(&NSString::from_str(&cfg.home_url))
        .unwrap_or_else(|| panic!("home_url is not a valid URL: {}", cfg.home_url));
    // unsafe: loadRequest is marked unsafe in the binding only because it returns an
    // optional navigation object we ignore. The request is a valid NSURLRequest.
    unsafe { webview.loadRequest(&NSURLRequest::requestWithURL(&url)) };

    // The content view fills the window and resizes with it.
    window.setContentView(Some(&webview));
    window.makeKeyAndOrderFront(None);
    // First responder = the view that gets keystrokes. Without this, typing goes nowhere.
    window.makeFirstResponder(Some(&webview));

    #[allow(deprecated)] // the replacement, `activate`, won't take focus from the terminal that launched us
    app.activateIgnoringOtherApps(true);
    // Hide the Dock and menu bar while the browser is in front, so only the page is on
    // screen. They come back when you switch to another app.
    app.setPresentationOptions(
        NSApplicationPresentationOptions::HideDock | NSApplicationPresentationOptions::HideMenuBar,
    );
    // Starts the macOS event loop. It never returns: Cmd+Q ends the process.
    app.run();
}

/// The menu bar is hidden, but its key equivalents still work. Without it there is no
/// Cmd+Q, and copy/paste never reach the web view (AppKit sends `copy:` etc. down to
/// the first responder). Milestone 8 replaces this with the real shortcut layer.
fn main_menu(mtm: MainThreadMarker) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);
    let submenu = |title: &str, items: &[(&str, Sel, &str)]| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for (name, action, key) in items {
            // unsafe: `action` is a selector (a method name) that AppKit will send when the
            // key is pressed. Rust can't check it exists. These are standard responder
            // actions (terminate:, copy:…) that NSApplication and WKWebView implement.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(name),
                    Some(*action),
                    &NSString::from_str(key), // lowercase = Cmd+key, uppercase = Cmd+Shift+key
                )
            };
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    submenu("Gen Z", &[("Quit", sel!(terminate:), "q")]);
    submenu(
        "Edit",
        &[
            ("Undo", sel!(undo:), "z"),
            ("Redo", sel!(redo:), "Z"),
            ("Cut", sel!(cut:), "x"),
            ("Copy", sel!(copy:), "c"),
            ("Paste", sel!(paste:), "v"),
            ("Select All", sel!(selectAll:), "a"),
        ],
    );
    bar
}
