//! App setup: the full-screen borderless window, the hidden menu that carries the
//! shortcuts, and the event loop. Tabs and the command bar live in browser.rs.
//!
//! Every macOS type here (NSApplication, NSWindow, WKWebView…) is an Objective-C object.
//! The `objc2` crates give Rust bindings to them. Many calls are marked `unsafe` because
//! Rust can't check Apple's rules for us (right thread, right argument types, object
//! lifetimes). Each `unsafe` block below says why that one is fine.

mod browser;
mod config;
mod home;
mod input;
mod tabs;
mod zoom;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationPresentationOptions,
    NSBackingStoreType, NSMenu, NSMenuItem, NSResponder, NSScreen, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSObject, NSString};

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

    window.makeKeyAndOrderFront(None);
    // Browser owns the tabs and the command bar and becomes the window's content.
    // `browser` must outlive app.run(), which never returns, so it lives for the whole app.
    let browser = browser::Browser::new(&window, &cfg);
    app.setMainMenu(Some(&main_menu(mtm, &browser)));
    // Kept in a variable so the monitor stays installed while the app runs.
    let _key_monitor = browser::Browser::install_key_monitor(&browser);

    #[allow(deprecated)] // the replacement, `activate`, won't take focus from the terminal that launched us
    app.activateIgnoringOtherApps(true);
    // While the browser is in front the Dock and menu bar are tucked away, but they slide
    // in when the pointer touches the bottom or top edge, so other apps stay one move away.
    app.setPresentationOptions(
        NSApplicationPresentationOptions::AutoHideDock | NSApplicationPresentationOptions::AutoHideMenuBar,
    );
    // Starts the macOS event loop. It never returns: Cmd+Q ends the process.
    app.run();
}

/// The menu bar is hidden, but its key equivalents still work, so menu items are how
/// shortcuts reach the app for now. Milestone 8 replaces this with the real shortcut layer.
/// Items with a target call that object (our Browser). Items without one go to whatever
/// view has keyboard focus: that's how Cmd+C reaches the page or the command bar.
fn main_menu(mtm: MainThreadMarker, browser: &browser::Browser) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);
    let submenu = |title: &str, target: Option<&AnyObject>, items: &[(&str, Sel, &str)]| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for (name, action, key) in items {
            // unsafe: `action` is a selector (a method name) that AppKit will send when the
            // key is pressed. Rust can't check it exists. Each one is either a standard
            // responder action (terminate:, copy:…) or one Browser defines.
            let item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    &NSString::from_str(name),
                    Some(*action),
                    &NSString::from_str(key), // lowercase = Cmd+key, uppercase = Cmd+Shift+key
                )
            };
            // unsafe: menu targets are weak references; Browser lives as long as the app.
            unsafe { item.setTarget(target) };
            // A menu item's tag is a spare number we can read back in the action:
            // Cmd+1…9 all call selectTab:, which reads the digit from the tag.
            if let Ok(n) = key.parse::<isize>() {
                item.setTag(n);
            }
            menu.addItem(&item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    submenu("Gen Z", None, &[("Quit", sel!(terminate:), "q")]);
    submenu(
        "Edit",
        None,
        &[
            ("Undo", sel!(undo:), "z"),
            ("Redo", sel!(redo:), "Z"),
            ("Cut", sel!(cut:), "x"),
            ("Copy", sel!(copy:), "c"),
            ("Paste", sel!(paste:), "v"),
            ("Select All", sel!(selectAll:), "a"),
        ],
    );
    submenu(
        "Browse",
        Some(browser),
        &[
            ("New Tab", sel!(newTab:), "t"),
            ("Edit Address", sel!(editURL:), "l"),
            ("Close Tab", sel!(closeTab:), "w"),
            ("Back", sel!(back:), "["),
            ("Forward", sel!(forward:), "]"),
            ("Reload", sel!(reloadPage:), "r"),
            ("Find in Page", sel!(findInPage:), "f"),
            ("Switch Tab", sel!(switchTab:), "e"),
            ("Zoom In", sel!(zoomIn:), "="),
            ("Zoom Out", sel!(zoomOut:), "-"),
            ("Actual Size", sel!(zoomReset:), "0"),
            ("Tab 1", sel!(selectTab:), "1"),
            ("Tab 2", sel!(selectTab:), "2"),
            ("Tab 3", sel!(selectTab:), "3"),
            ("Tab 4", sel!(selectTab:), "4"),
            ("Tab 5", sel!(selectTab:), "5"),
            ("Tab 6", sel!(selectTab:), "6"),
            ("Tab 7", sel!(selectTab:), "7"),
            ("Tab 8", sel!(selectTab:), "8"),
            ("Tab 9", sel!(selectTab:), "9"),
        ],
    );
    bar
}
