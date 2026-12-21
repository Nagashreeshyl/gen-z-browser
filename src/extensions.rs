//! Web extensions, with uBlock Origin Lite as the one built in.
//!
//! macOS's WebKit can run the same extensions Safari runs (WKWebExtension, macOS 15.4+).
//! Three objects do it:
//! - WKWebExtension: one extension read from its folder or .zip (manifest.json + files).
//! - WKWebExtensionContext: that extension running in this app, with the permissions we
//!   grant it (which sites it may touch, which browser APIs it may call).
//! - WKWebExtensionController: owns every loaded context. Each web view's setup points
//!   at the controller, and that is how the extensions reach the pages.
//!
//! uBlock Origin Lite (uBOL) blocks with WebKit's own rule engine (declarativeNetRequest:
//! WebKit compiles its lists once and checks requests natively, no extension code runs
//! per request), and fixes sites like YouTube with small scripts it injects before the
//! page's own code. Its background page only runs when something needs it, then sleeps.
//!
//! Where extensions come from:
//! - uBOL ships inside the app (Contents/Resources/ubol-<version>.zip).
//! - Once a week a background thread asks GitHub for uBOL's latest Safari build and
//!   downloads it to ~/.config/genz/extensions/ubol-<version>.zip; the newest copy wins
//!   at the next launch.
//! - Any other extension (a .zip or a folder with manifest.json) put in
//!   ~/.config/genz/extensions/ also loads. "Add extension" in the command bar copies one there.
//!
//! uBOL is GPL-3.0 and stays a separate program: we ship its official .zip unchanged.

use block2::RcBlock;
use objc2::rc::{Retained, Weak};
use objc2::runtime::ProtocolObject;
use objc2::{define_class, msg_send, MainThreadMarker, MainThreadOnly};
use objc2::DefinedClass;
use objc2_foundation::{NSArray, NSError, NSObject, NSObjectProtocol, NSString, NSURL};
use objc2_web_kit::{
    WKWebExtension, WKWebExtensionContext, WKWebExtensionContextPermissionStatus, WKWebExtensionController,
    WKWebExtensionControllerConfiguration, WKWebExtensionMatchPattern, WKWebExtensionTab, WKWebExtensionWindow,
    WKWebView, WKWebViewConfiguration,
};
use std::cell::{OnceCell, RefCell};
use std::path::{Path, PathBuf};

/// The id uBOL's storage is saved under, so its settings survive updates.
const UBOL: &str = "ubol";

define_class!(
    // The browser window as extensions see it (their `windows` API). Every method of
    // WKWebExtensionWindow is optional and WebKit's defaults (a normal, non-private
    // window) fit Gen Z's one window, so the class needs no methods.
    // uBOL needs a window to exist: WebKit only applies its filter lists after uBOL
    // re-enables them when it first sees a window get focus (WebKit bug 300236).
    // unsafe: NSObject is the real superclass.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "GenZExtensionWindow"]
    struct ExtWindow;

    unsafe impl NSObjectProtocol for ExtWindow {}

    // unsafe: the signatures match WebKit's protocol.
    unsafe impl WKWebExtensionWindow for ExtWindow {
        #[unsafe(method_id(tabsForWebExtensionContext:))]
        fn tabs(&self, _context: &WKWebExtensionContext) -> Retained<NSArray<ProtocolObject<dyn WKWebExtensionTab>>> {
            let tabs: Vec<Retained<ExtTab>> = TABS.with_borrow(|t| t.clone());
            let list: Vec<&ProtocolObject<dyn WKWebExtensionTab>> = tabs.iter().map(|t| ProtocolObject::from_ref(&**t)).collect();
            NSArray::from_slice(&list)
        }

        #[unsafe(method_id(activeTabForWebExtensionContext:))]
        fn active_tab(&self, _context: &WKWebExtensionContext) -> Option<Retained<ProtocolObject<dyn WKWebExtensionTab>>> {
            ACTIVE.with_borrow(|a| a.clone()).map(ProtocolObject::from_retained)
        }
    }
);

define_class!(
    // One browser tab as extensions see it (their `tabs` API). Extensions ask for a tab
    // whenever they act on a page: uBOL hides ads by asking WebKit to insert CSS "into
    // the tab that sent this message", which only works if WebKit can find that tab.
    // It holds its page weakly: when Gen Z closes the page (closing or sleeping the tab),
    // the tab disappears for extensions too.
    // unsafe: NSObject is the real superclass.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "GenZExtensionTab"]
    #[ivars = Weak<WKWebView>]
    struct ExtTab;

    unsafe impl NSObjectProtocol for ExtTab {}

    // unsafe: the signatures match WebKit's protocol; everything else uses WebKit's
    // defaults (title and address are read from the web view).
    unsafe impl WKWebExtensionTab for ExtTab {
        #[unsafe(method_id(webViewForWebExtensionContext:))]
        fn web_view(&self, _context: &WKWebExtensionContext) -> Option<Retained<WKWebView>> {
            self.ivars().load()
        }

        #[unsafe(method_id(windowForWebExtensionContext:))]
        fn window_of(&self, _context: &WKWebExtensionContext) -> Option<Retained<ProtocolObject<dyn WKWebExtensionWindow>>> {
            WINDOW.with(|w| w.get().cloned()).map(ProtocolObject::from_retained)
        }

        #[unsafe(method(isSelectedForWebExtensionContext:))]
        fn selected(&self, _context: &WKWebExtensionContext) -> bool {
            ACTIVE.with_borrow(|a| a.as_deref().is_some_and(|a| std::ptr::eq(a, self)))
        }
    }
);

thread_local! {
    static WINDOW: OnceCell<Retained<ExtWindow>> = const { OnceCell::new() };
    static WATCHING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Every page that's open, in the order opened, and the one on screen.
    static TABS: RefCell<Vec<Retained<ExtTab>>> = const { RefCell::new(Vec::new()) };
    static ACTIVE: RefCell<Option<Retained<ExtTab>>> = const { RefCell::new(None) };
    static CONTROLLER: OnceCell<Retained<WKWebExtensionController>> = const { OnceCell::new() };
    /// The running extensions: (file stem, context).
    static LOADED: RefCell<Vec<(String, Retained<WKWebExtensionContext>)>> = const { RefCell::new(Vec::new()) };
}

/// WebKit gained extensions in macOS 15.4; on older systems Gen Z runs without them.
pub fn supported() -> bool {
    objc2::available!(macos = 15.4)
}

pub fn folder() -> PathBuf {
    crate::store::dir().join("extensions")
}

/// The one controller every web view setup shares. Its storage is persistent, kept by
/// WebKit in the app's own data folder.
pub fn controller(mtm: MainThreadMarker) -> Retained<WKWebExtensionController> {
    CONTROLLER.with(|c| {
        c.get_or_init(|| {
            // unsafe: plain constructors.
            unsafe {
                WKWebExtensionController::initWithConfiguration(
                    WKWebExtensionController::alloc(mtm),
                    &WKWebExtensionControllerConfiguration::defaultConfiguration(mtm),
                )
            }
        })
        .clone()
    })
}

/// "2026.1218.1630" → [2026, 1218, 1630], so versions compare as numbers.
fn version_of(name: &str) -> Vec<u32> {
    name.trim_start_matches("ubol-").trim_end_matches(".zip").split('.').filter_map(|p| p.parse().ok()).collect()
}

/// The newest uBOL among the app's own copy and downloaded ones.
fn newest_ubol(places: &[PathBuf]) -> Option<PathBuf> {
    places
        .iter()
        .filter_map(|dir| std::fs::read_dir(dir).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("ubol-") && n.ends_with(".zip")))
        .max_by_key(|p| version_of(&p.file_name().unwrap_or_default().to_string_lossy()))
}

fn bundled() -> Option<PathBuf> {
    // The app's Resources folder; none when run with `cargo run`.
    let exe = std::env::current_exe().ok()?;
    Some(exe.parent()?.parent()?.join("Resources"))
}

/// Every extension to load: (id, path). uBOL comes first, unless ad blocking is off.
fn sources(ads: bool) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let mut places = vec![folder()];
    places.extend(bundled());
    if ads {
        out.extend(newest_ubol(&places).map(|p| (UBOL.to_string(), p)));
    }
    for entry in std::fs::read_dir(folder()).into_iter().flatten().flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_string();
        let is_ext = name.ends_with(".zip") || path.join("manifest.json").is_file();
        if is_ext && !name.starts_with("ubol-") && !name.starts_with('.') {
            out.push((name.trim_end_matches(".zip").to_string(), path));
        }
    }
    out
}

/// Loads every extension in the background (WebKit reads the .zip off the main thread
/// and calls back here). Pages that load before it's ready aren't filtered.
pub fn start(mtm: MainThreadMarker, ads: bool) {
    if !supported() {
        return;
    }
    for (id, path) in sources(ads) {
        load(mtm, id, &path);
    }
    if ads {
        std::thread::spawn(update_ubol);
    }
}

fn load(mtm: MainThreadMarker, id: String, path: &Path) {
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    let shown = path.display().to_string();
    let done = RcBlock::new(move |ext: *mut WKWebExtension, err: *mut NSError| {
        // unsafe: WebKit hands us a valid object or null; retain keeps it alive.
        let Some(ext) = (unsafe { Retained::retain(ext) }) else {
            // unsafe: same for the error.
            let why = unsafe { Retained::retain(err) }.map(|e| describe(&e));
            eprintln!("genz: extension {shown} didn't load: {}", why.unwrap_or_default());
            return;
        };
        run(mtm, &id, &ext);
    });
    // unsafe: a valid file URL and a block WebKit keeps until it calls it.
    unsafe { WKWebExtension::extensionWithResourceBaseURL_completionHandler(&url, &done, mtm) };
}

/// Starts a loaded extension with every permission it asks for: you installed it on
/// purpose, and an ad blocker that can't see every site can't block anything.
fn run(mtm: MainThreadMarker, id: &str, ext: &WKWebExtension) {
    // unsafe: plain WebKit calls on valid objects, all on the main thread.
    unsafe {
        let context = WKWebExtensionContext::contextForExtension(ext);
        // A fixed id keeps the extension's saved settings from launch to launch.
        context.setUniqueIdentifier(&NSString::from_str(id));
        // And a fixed address for its pages (WebKit picks a random one each launch).
        let host: String = id.chars().filter(char::is_ascii_alphanumeric).collect::<String>().to_lowercase();
        if let Some(base) = NSURL::URLWithString(&NSString::from_str(&format!("webkit-extension://{host}/"))) {
            context.setBaseURL(&base);
        }
        for permission in ext.requestedPermissions() {
            context.setPermissionStatus_forPermission(WKWebExtensionContextPermissionStatus::GrantedExplicitly, &permission);
        }
        for pattern in ext.requestedPermissionMatchPatterns() {
            context.setPermissionStatus_forMatchPattern(WKWebExtensionContextPermissionStatus::GrantedExplicitly, &pattern);
        }
        // "<all_urls>" alone doesn't cover every page kind; grant all hosts explicitly too.
        if ext.requestedPermissionMatchPatterns().iter().any(|p| p.matchesAllHosts()) {
            context.setPermissionStatus_forMatchPattern(
                WKWebExtensionContextPermissionStatus::GrantedExplicitly,
                &WKWebExtensionMatchPattern::allHostsAndSchemesMatchPattern(mtm),
            );
        }
        match controller(mtm).loadExtensionContext_error(&context) {
            Ok(()) => {
                if std::env::var_os("GENZ_DEBUG_EXT").is_some() {
                    let c = context.clone();
                    let t = RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
                        let u = NSURL::URLWithString(&NSString::from_str("https://www.youtube.com/watch?v=x")).unwrap();
                        eprintln!("DEBUG injected any={} yt={} errors={}", c.hasInjectedContent(), c.hasInjectedContentForURL(&u), c.errors().len());
                    });
                    let _ = objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(5.0, true, &t);
                }
                // Wake its background page now (it would otherwise wait for an event),
                // then show it the window, so uBOL's filter lists take effect.
                let wake = RcBlock::new(move |_err: *mut NSError| show_window(mtm));
                context.loadBackgroundContentWithCompletionHandler(&wake);
                LOADED.with_borrow_mut(|l| l.push((id.to_string(), context)));
            }
            Err(e) => eprintln!("genz: extension {id} didn't start: {}", describe(&e)),
        }
    }
}

/// Gen Z's one window as extensions see it, made (and announced) on first use.
fn window(mtm: MainThreadMarker) -> Retained<ExtWindow> {
    WINDOW.with(|w| {
        w.get_or_init(|| {
            // unsafe: a plain NSObject subclass with no state.
            let window: Retained<ExtWindow> = unsafe { msg_send![ExtWindow::alloc(mtm), init] };
            // unsafe: a plain notification to the controller.
            unsafe { controller(mtm).didOpenWindow(ProtocolObject::from_ref(&*window)) };
            window
        })
        .clone()
    })
}

/// Tells the extensions whether the window has focus (Gen Z is the app in front).
fn focus(mtm: MainThreadMarker, on: bool) {
    let window = window(mtm);
    let focused = on.then(|| ProtocolObject::from_ref(&*window));
    // unsafe: a plain notification to the controller.
    unsafe { controller(mtm).didFocusWindow(focused) };
}

/// Shows the extensions the window, then keeps them told when Gen Z gains or loses
/// focus, the way a browser's windows do. NSNotificationCenter calls the blocks when
/// macOS posts "app became active" / "app resigned active"; no polling.
fn show_window(mtm: MainThreadMarker) {
    window(mtm);
    // Focus away and back a moment later: uBOL re-enables its lists on the first focus
    // change it sees, and it must be listening by then.
    let refocus = RcBlock::new(move |_t: std::ptr::NonNull<objc2_foundation::NSTimer>| {
        focus(mtm, false);
        focus(mtm, true);
    });
    // unsafe: the run loop keeps the timer and its block until it fires.
    let _ = unsafe { objc2_foundation::NSTimer::scheduledTimerWithTimeInterval_repeats_block(2.0, false, &refocus) };
    WATCHING.with(|w| {
        if w.replace(true) {
            return;
        }
        let center = objc2_foundation::NSNotificationCenter::defaultCenter();
        for (name, on) in [
            // unsafe: AppKit's notification names are plain constants.
            (unsafe { objc2_app_kit::NSApplicationDidBecomeActiveNotification }, true),
            (unsafe { objc2_app_kit::NSApplicationDidResignActiveNotification }, false),
        ] {
            let block = RcBlock::new(move |_n: std::ptr::NonNull<objc2_foundation::NSNotification>| focus(mtm, on));
            // unsafe: the center keeps the block for the app's life; the main queue
            // runs it on the main thread.
            let observer = unsafe {
                center.addObserverForName_object_queue_usingBlock(
                    Some(name),
                    None,
                    Some(&objc2_foundation::NSOperationQueue::mainQueue()),
                    &block,
                )
            };
            std::mem::forget(observer); // observing for the app's life
        }
    });
}

/// Tells extensions about pages Gen Z closed since last time (their views are gone).
fn forget_closed(mtm: MainThreadMarker) {
    let closed: Vec<Retained<ExtTab>> = TABS.with_borrow_mut(|tabs| {
        let (gone, open) = std::mem::take(tabs).into_iter().partition(|t| t.ivars().load().is_none());
        *tabs = open;
        gone
    });
    for tab in closed {
        ACTIVE.with_borrow_mut(|a| {
            if a.as_deref().is_some_and(|a| std::ptr::eq(a, &*tab)) {
                *a = None;
            }
        });
        // unsafe: a plain notification to the controller.
        unsafe { controller(mtm).didCloseTab_windowIsClosing(ProtocolObject::from_ref(&*tab), false) };
    }
}

/// A new page (a tab's web view) was made.
pub fn tab_opened(view: &WKWebView) {
    if !supported() {
        return;
    }
    let mtm = view.mtm();
    forget_closed(mtm);
    let tab = ExtTab::alloc(mtm).set_ivars(Weak::from(view));
    // unsafe: NSObject's plain init.
    let tab: Retained<ExtTab> = unsafe { msg_send![super(tab), init] };
    TABS.with_borrow_mut(|t| t.push(tab.clone()));
    window(mtm); // the window has to exist before its tabs
    // unsafe: a plain notification to the controller.
    unsafe { controller(mtm).didOpenTab(ProtocolObject::from_ref(&*tab)) };
}

/// A page came on screen.
pub fn tab_shown(view: &WKWebView) {
    let mtm = view.mtm();
    forget_closed(mtm);
    let Some(tab) = TABS.with_borrow(|t| t.iter().find(|t| t.ivars().load().is_some_and(|v| std::ptr::eq(&*v, view))).cloned())
    else {
        return;
    };
    let previous = ACTIVE.with_borrow_mut(|a| a.replace(tab.clone()));
    if previous.as_deref().is_some_and(|p| std::ptr::eq(p, &*tab)) {
        return;
    }
    // unsafe: a plain notification to the controller.
    unsafe {
        controller(mtm).didActivateTab_previousActiveTab(
            ProtocolObject::from_ref(&*tab),
            previous.as_deref().map(ProtocolObject::from_ref),
        )
    };
}

/// The setup for a page at `url`: an extension's own pages need its setup; None for
/// every other page.
pub fn page_config(url: &str) -> Option<Retained<WKWebViewConfiguration>> {
    let host = url.strip_prefix("webkit-extension://")?.split('/').next()?;
    LOADED.with_borrow(|l| {
        // unsafe: plain getters.
        l.iter().find_map(|(_, c)| unsafe { (c.baseURL().host()?.to_string() == host).then(|| c.webViewConfiguration()).flatten() })
    })
}

/// An error's text. WebKit's errors are a wrapper class that only answers the basic
/// NSObject messages, so ask for `description` (asking for localizedDescription trips
/// objc2's checks).
fn describe(e: &NSError) -> String {
    // unsafe: every object answers `description` with a string.
    let text: Retained<NSString> = unsafe { objc2::msg_send![e, description] };
    text.to_string()
}

/// Turns uBOL on or off without a restart (pages reload to see the change).
pub fn set_ads(mtm: MainThreadMarker, on: bool) {
    if !supported() {
        return;
    }
    let running = LOADED.with_borrow(|l| l.iter().position(|(id, _)| id == UBOL));
    match (on, running) {
        (true, None) => {
            let mut places = vec![folder()];
            places.extend(bundled());
            if let Some(path) = newest_ubol(&places) {
                load(mtm, UBOL.to_string(), &path);
            }
        }
        (false, Some(i)) => {
            let (_, context) = LOADED.with_borrow_mut(|l| l.remove(i));
            // unsafe: unloads a context this controller loaded.
            let _ = unsafe { controller(mtm).unloadExtensionContext_error(&context) };
        }
        _ => {}
    }
}

/// The running extensions: (name, has a settings page), in load order.
pub fn list() -> Vec<(String, bool)> {
    LOADED.with_borrow(|l| {
        l.iter()
            .map(|(id, c)| {
                // unsafe: plain getters.
                unsafe {
                    let name = c.webExtension().displayName().map(|n| n.to_string()).unwrap_or_else(|| id.clone());
                    (name, c.optionsPageURL().is_some())
                }
            })
            .collect()
    })
}

/// Extension `i`'s settings page and the web view setup its pages must use.
pub fn settings(i: usize) -> Option<(Retained<WKWebViewConfiguration>, String)> {
    LOADED.with_borrow(|l| {
        let (_, c) = l.get(i)?;
        // unsafe: plain getters.
        unsafe { Some((c.webViewConfiguration()?, c.optionsPageURL()?.absoluteString()?.to_string())) }
    })
}

/// Copies an extension (.zip or folder) the user picked into the extensions folder
/// and starts it. Returns its name for the message.
pub fn add(mtm: MainThreadMarker, picked: &Path) -> Result<String, String> {
    let name = picked.file_name().ok_or("That isn't a file.")?.to_string_lossy().to_string();
    let is_zip = name.ends_with(".zip");
    if !is_zip && !picked.join("manifest.json").is_file() {
        return Err("Choose an extension's .zip, or its folder with manifest.json inside.".into());
    }
    std::fs::create_dir_all(folder()).map_err(|e| e.to_string())?;
    let dest = folder().join(&name);
    if dest.exists() {
        return Err(format!("{name} is already added."));
    }
    // `cp -R` copies a folder with everything in it; std has no recursive copy.
    let ok = std::process::Command::new("/bin/cp").arg("-R").arg(picked).arg(&dest).status().is_ok_and(|s| s.success());
    if !ok {
        return Err(format!("Couldn't copy {name}."));
    }
    load(mtm, name.trim_end_matches(".zip").to_string(), &dest);
    Ok(name)
}

/// Weekly check for a newer uBOL. Runs on its own thread, uses the system's curl (no
/// web library compiled in), and only ever writes inside the extensions folder.
/// Cost: one short curl run a week; nothing stays in memory.
fn update_ubol() {
    let dir = folder();
    let stamp = dir.join(".ubol-checked");
    let week = std::time::Duration::from_secs(7 * 24 * 3600);
    let fresh = std::fs::metadata(&stamp).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < week));
    if fresh || std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    let _ = std::fs::write(&stamp, "");
    let curl = |args: &[&str]| {
        std::process::Command::new("/usr/bin/curl").args(["-fsSL", "--max-time", "120"]).args(args).output().ok().filter(|o| o.status.success())
    };
    let Some(json) = curl(&["https://api.github.com/repos/uBlockOrigin/uBOL-home/releases/latest"]) else { return };
    let Ok(release) = serde_json::from_slice::<serde_json::Value>(&json.stdout) else { return };
    let Some(url) = latest_safari_zip(&release) else { return };
    let tag = release["tag_name"].as_str().unwrap_or_default();
    let name = format!("ubol-{tag}.zip");
    let mut places = vec![dir.clone()];
    places.extend(bundled());
    let have = newest_ubol(&places).map(|p| version_of(&p.file_name().unwrap_or_default().to_string_lossy()));
    if have.is_some_and(|v| v >= version_of(&name)) {
        return;
    }
    let part = dir.join(".ubol-download.zip");
    if curl(&["-o", &part.to_string_lossy(), &url]).is_none() {
        let _ = std::fs::remove_file(&part);
        return;
    }
    // Keep it only if it's a whole zip with a manifest (`unzip -l` lists without unpacking).
    let listing = std::process::Command::new("/usr/bin/unzip").arg("-l").arg(&part).output();
    if !listing.is_ok_and(|o| o.status.success() && String::from_utf8_lossy(&o.stdout).contains("manifest.json")) {
        let _ = std::fs::remove_file(&part);
        return;
    }
    if std::fs::rename(&part, dir.join(&name)).is_ok() {
        // The older downloaded copies aren't needed any more.
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().to_string();
            if n.starts_with("ubol-") && n != name {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// The Safari build's download address in a GitHub release, only from GitHub itself.
fn latest_safari_zip(release: &serde_json::Value) -> Option<String> {
    release["assets"].as_array()?.iter().find_map(|a| {
        let name = a["name"].as_str()?;
        let url = a["browser_download_url"].as_str()?;
        (name.ends_with(".safari.zip") && url.starts_with("https://github.com/uBlockOrigin/uBOL-home/releases/download/"))
            .then(|| url.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_ubol_wins_and_only_github_downloads_count() {
        let dir = std::env::temp_dir().join(format!("genz-ext-{}", std::process::id()));
        let (a, b) = (dir.join("a"), dir.join("b"));
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("ubol-2026.1218.1630.zip"), "").unwrap();
        std::fs::write(b.join("ubol-2026.999.1.zip"), "").unwrap();
        std::fs::write(b.join("other.zip"), "").unwrap();
        assert_eq!(newest_ubol(&[a.clone(), b.clone()]), Some(a.join("ubol-2026.1218.1630.zip")));
        std::fs::remove_dir_all(&dir).unwrap();

        let ok = serde_json::json!({"assets": [
            {"name": "uBOLite_1.chromium.zip", "browser_download_url": "https://github.com/uBlockOrigin/uBOL-home/releases/download/1/c.zip"},
            {"name": "uBOLite_1.safari.zip", "browser_download_url": "https://github.com/uBlockOrigin/uBOL-home/releases/download/1/s.zip"}]});
        assert_eq!(latest_safari_zip(&ok).as_deref(), Some("https://github.com/uBlockOrigin/uBOL-home/releases/download/1/s.zip"));
        let elsewhere = serde_json::json!({"assets": [{"name": "x.safari.zip", "browser_download_url": "https://evil.example/s.zip"}]});
        assert_eq!(latest_safari_zip(&elsewhere), None);
    }
}
