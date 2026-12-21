//! App setup: the full-screen borderless window, the hidden menu that carries the
//! shortcuts, and the event loop. Tabs and the command bar live in browser.rs.
//!
//! Every macOS type here (NSApplication, NSWindow, WKWebView…) is an Objective-C object.
//! The `objc2` crates give Rust bindings to them. Many calls are marked `unsafe` because
//! Rust can't check Apple's rules for us (right thread, right argument types, object
//! lifetimes). Each `unsafe` block below says why that one is fine.

mod accounts;
mod vault;
mod extensions;
mod browser;
mod config;
mod home;
mod hotkey;
mod import;
mod passwords;
mod input;
mod keys;
mod memory;
mod spaces;
mod store;
mod tabs;
mod terminal;
mod zoom;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSApplicationPresentationOptions,
    NSBackingStoreType, NSEventModifierFlags, NSMenu, NSMenuItem, NSResponder, NSScreen, NSWindow,
    NSWindowStyleMask,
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

    // NSScreen::frame is the whole display in points; visibleFrame leaves out the menu
    // bar (and the Dock). The window fills everything below the menu bar, which stays
    // on screen. The Dock hides itself (below), so the window keeps the bottom edge.
    let screen = NSScreen::mainScreen(mtm).expect("no screen");
    let mut frame = screen.frame();
    let visible = screen.visibleFrame();
    frame.size.height = visible.origin.y + visible.size.height - frame.origin.y;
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
    // The global hotkey: `[keys] global = "…"` in config.toml, or the default.
    let global = cfg.keys.get("global").map_or(keys::GLOBAL_DEFAULT, String::as_str);
    if !hotkey::register(&browser, keys::Shortcut::parse(global).as_ref()) {
        eprintln!("genz: the global hotkey {global} is taken by another app or not supported");
    }
    browser.welcome_if_new();
    // Kept in a variable so the monitor stays installed while the app runs.
    let _key_monitor = browser::Browser::install_key_monitor(&browser);

    #[allow(deprecated)] // the replacement, `activate`, won't take focus from the terminal that launched us
    app.activateIgnoringOtherApps(true);
    // While the browser is in front the Dock is tucked away; it slides in when the
    // pointer touches the bottom edge. The menu bar stays visible.
    app.setPresentationOptions(NSApplicationPresentationOptions::AutoHideDock);
    // Starts the macOS event loop. It never returns: Cmd+Q ends the process.
    app.run();
}

/// Menu items are how shortcuts reach the app. The menus are built from the action
/// table in keys.rs, one menu per group, with each action's shortcut as set in
/// config.toml. The first menu is the app menu (shown in bold with the app's name). Items with a target call that object
/// (our Browser). Items without one go to whatever has keyboard focus: that's how Cmd+C
/// reaches the page or the command bar, and how Quit and Hide reach the app.
pub fn main_menu(mtm: MainThreadMarker, browser: &browser::Browser) -> Retained<NSMenu> {
    let bar = NSMenu::new(mtm);
    let add_menu = |title: &str, items: Vec<Retained<NSMenuItem>>| {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(title));
        for item in &items {
            menu.addItem(item);
        }
        let holder = NSMenuItem::new(mtm);
        holder.setSubmenu(Some(&menu));
        bar.addItem(&holder);
    };
    let item = |name: &str, action: Sel, key: &str, mods: NSEventModifierFlags, target: Option<&AnyObject>| {
        // unsafe: `action` is a selector (a method name) AppKit sends when the key is
        // pressed. Rust can't check it exists: each one is a standard responder action
        // (copy:, terminate:…) or one Browser defines.
        let item = unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(name),
                Some(action),
                &NSString::from_str(key),
            )
        };
        item.setKeyEquivalentModifierMask(mods);
        // unsafe: menu targets are weak references; Browser lives as long as the app.
        unsafe { item.setTarget(target) };
        item
    };
    let cmd = NSEventModifierFlags::Command;
    let edit = [
        ("Undo", sel!(undo:), "z", cmd),
        ("Redo", sel!(redo:), "z", cmd | NSEventModifierFlags::Shift),
        ("Cut", sel!(cut:), "x", cmd),
        ("Copy", sel!(copy:), "c", cmd),
        ("Paste", sel!(paste:), "v", cmd),
        ("Select All", sel!(selectAll:), "a", cmd),
    ];
    let edit: Vec<_> = edit.iter().map(|(n, a, k, m)| item(n, *a, k, *m, None)).collect();

    let mut groups: Vec<(&str, Vec<Retained<NSMenuItem>>)> = Vec::new();
    for action in keys::ACTIONS {
        let keys = browser.shortcut(action.id).unwrap_or(keys::Shortcut {
            key: String::new(), // no shortcut: still listed, chosen with the mouse
            cmd: false,
            shift: false,
            alt: false,
            ctrl: false,
        });
        let mut mods = NSEventModifierFlags::empty();
        for (on, flag) in [
            (keys.cmd, NSEventModifierFlags::Command),
            (keys.shift, NSEventModifierFlags::Shift),
            (keys.alt, NSEventModifierFlags::Option),
            (keys.ctrl, NSEventModifierFlags::Control),
        ] {
            if on {
                mods |= flag;
            }
        }
        let target: Option<&AnyObject> = if browser::app_action(action.selector) { None } else { Some(browser) };
        let entry = item(action.title, browser::selector(action.selector), &keys.key, mods, target);
        // A menu item's tag is a spare number read back in the action: Cmd+1…9 all
        // call selectTab:, which reads the tab number from the tag.
        if let Some(n) = action.id.strip_prefix("tab_").and_then(|n| n.parse().ok()) {
            entry.setTag(n);
        }
        match groups.iter_mut().find(|(g, _)| *g == action.group) {
            Some((_, list)) => list.push(entry),
            None => groups.push((action.group, vec![entry])),
        }
    }
    // App first (it becomes the app menu), then Edit, then the rest in table order.
    if let Some(i) = groups.iter().position(|(g, _)| *g == "App") {
        let (_, app_items) = groups.remove(i);
        add_menu("Gen Z", app_items);
    }
    add_menu("Edit", edit);
    for (group, list) in groups {
        add_menu(group, list);
    }
    bar
}
