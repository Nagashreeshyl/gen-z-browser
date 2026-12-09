//! Ad and tracker blocking with WebKit's built-in content blocker
//! (WKContentRuleListStore, the same engine Safari's content blockers use).
//!
//! We hand WebKit a list of rules in JSON. It compiles them once into a fast native
//! matcher and saves that on disk, so later launches only look it up. Blocking then
//! happens inside WebKit's network code: no Rust code runs per request, and blocked
//! ads never download, which saves memory and data instead of costing it.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_foundation::{NSError, NSString};
use objc2::MainThreadOnly;
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKContentWorld, WKUserContentController, WKUserScript,
    WKUserScriptInjectionTime,
};
use std::cell::RefCell;

const LIST: &str = include_str!("blocklist.txt");
const YOUTUBE_JS: &str = include_str!("youtube.js");

/// YouTube's own ad boxes (sponsored cards in the feed and beside the video, the
/// banner over the player), hidden on youtube.com.
const YOUTUBE_HIDE: &str = "ytd-ad-slot-renderer, ytd-in-feed-ad-layout-renderer, \
ytd-promoted-sparkles-web-renderer, ytd-display-ad-renderer, ytd-companion-slot-renderer, \
ytd-action-companion-ad-renderer, ytd-banner-promo-renderer, ytd-statement-banner-renderer, \
ytd-player-legacy-desktop-watch-ads-renderer, ytd-engagement-panel-section-list-renderer[target-id=engagement-panel-ads], \
#player-ads, #masthead-ad, .ytp-ad-overlay-container, .ytp-ad-player-overlay-layout, .ytp-suggested-action";

thread_local! {
    /// The compiled rules, once WebKit has them ready.
    static RULES: RefCell<Option<Retained<WKContentRuleList>>> = const { RefCell::new(None) };
}

/// The domains in blocklist.txt (comments and blank lines skipped).
fn domains(list: &str) -> Vec<&str> {
    list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect()
}

/// WebKit's rule JSON: block any third-party load from each domain or its subdomains.
pub fn rules_json(list: &str) -> String {
    let rules: Vec<serde_json::Value> = domains(list)
        .into_iter()
        .map(|d| {
            // url-filter is a regular expression: dots are escaped so they match only dots.
            let filter = format!("^https?://([^/]+\\.)?{}[:/]", d.replace('.', "\\."));
            serde_json::json!({
                "trigger": { "url-filter": filter, "load-type": ["third-party"] },
                "action": { "type": "block" }
            })
        })
        .collect::<Vec<_>>();
    let mut rules = rules;
    // YouTube's ad requests come from youtube.com itself, so these aren't third-party.
    // (WebKit's patterns have no "a|b", so one rule per path.)
    for path in ["pagead/", "ptracking", "api/stats/ads"] {
        rules.push(serde_json::json!({
            "trigger": { "url-filter": format!("^https?://[^/]*youtube\\.com/{path}") },
            "action": { "type": "block" }
        }));
    }
    rules.push(serde_json::json!({
        "trigger": { "url-filter": ".*", "if-domain": ["*youtube.com"] },
        "action": { "type": "css-display-none", "selector": YOUTUBE_HIDE }
    }));
    serde_json::Value::Array(rules).to_string()
}

/// The identifier changes with the list, so an edited list gets recompiled.
fn identifier() -> String {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    rules_json(LIST).hash(&mut h);
    format!("genz-ads-{:x}", h.finish())
}

/// Adds the rules to a web view setup if they're ready and blocking is on.
pub fn apply(controller: &WKUserContentController) {
    if crate::config::load().adblock {
        add(controller);
    }
}

/// The rules (once compiled) and the YouTube ad skipper.
fn add(controller: &WKUserContentController) {
    // unsafe: adds a valid compiled rule list.
    RULES.with_borrow(|r| r.iter().for_each(|rules| unsafe { controller.addContentRuleList(rules) }));
    add_script(controller);
}

fn add_script(controller: &WKUserContentController) {
    let mtm = objc2::MainThreadMarker::new().expect("main thread");
    // WKUserScript: JavaScript WebKit runs in every page this setup loads. The script
    // checks the address itself, so it only acts on YouTube. It runs in a separate
    // "content world", so the page's own scripts can't see or change it.
    // unsafe: plain constructors with valid arguments.
    unsafe {
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
            WKUserScript::alloc(mtm),
            &NSString::from_str(YOUTUBE_JS),
            WKUserScriptInjectionTime::AtDocumentEnd,
            true,
            &WKContentWorld::defaultClientWorld(mtm),
        );
        controller.addUserScript(&script);
    }
}

/// Turns blocking on or off for a web view setup (pages reload to see the change).
pub fn set(controller: &WKUserContentController, on: bool) {
    // unsafe: plain call; ours is the only rule list we add.
    // Ours are the only rule lists and scripts on normal tabs.
    unsafe {
        controller.removeAllContentRuleLists();
        controller.removeAllUserScripts();
    }
    if on {
        add(controller);
    }
    // Removing all scripts also took out the password manager's: put it back.
    crate::browser::add_capture_script(controller);
}

/// Loads the compiled rules (compiling them on first launch), then adds them to the
/// normal tabs' setup. Runs in the background; pages that load before it's ready
/// simply aren't filtered.
pub fn start(shared: Retained<WKUserContentController>) {
    let mtm = objc2::MainThreadMarker::new().expect("main thread");
    // unsafe: the default store is a plain WebKit singleton.
    let Some(store) = (unsafe { WKContentRuleListStore::defaultStore(mtm) }) else { return };
    let id = NSString::from_str(&identifier());
    let ready = move |list: *mut WKContentRuleList| {
        // unsafe: WebKit hands us a valid object or null; retain keeps it alive.
        let Some(list) = (unsafe { Retained::retain(list) }) else { return };
        // unsafe: adds a valid compiled rule list (the script was added at setup).
        unsafe { shared.addContentRuleList(&list) };
        RULES.set(Some(list));
    };
    let store2 = store.clone();
    let id2 = id.clone();
    let looked_up = RcBlock::new(move |found: *mut WKContentRuleList, _err: *mut NSError| {
        if !found.is_null() {
            ready(found);
            return;
        }
        // Not compiled yet (first launch, or the list changed): compile and save it.
        let ready = ready.clone();
        let compiled = RcBlock::new(move |list: *mut WKContentRuleList, err: *mut NSError| {
            if list.is_null() {
                // unsafe: a valid NSError or null.
                if let Some(e) = unsafe { err.as_ref() } {
                    eprintln!("genz: ad blocker rules failed to compile: {}", e.localizedDescription());
                }
            }
            ready(list);
        });
        // unsafe: valid identifier, JSON and block; WebKit keeps the block until it answers.
        unsafe {
            store2.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
                Some(&id2),
                Some(&NSString::from_str(&rules_json(LIST))),
                Some(&compiled),
            );
        }
    });
    // unsafe: valid identifier and block; WebKit calls it back on the main thread.
    unsafe { store.lookUpContentRuleListForIdentifier_completionHandler(Some(&id), Some(&looked_up)) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_cover_each_domain_with_escaped_dots() {
        let json: serde_json::Value = serde_json::from_str(&rules_json("# c\n\nads.example.com\nx.net\n")).unwrap();
        let rules = json.as_array().unwrap();
        assert_eq!(rules.len(), 6); // 2 domains + 3 YouTube request rules + 1 hiding rule
        assert_eq!(rules[0]["trigger"]["url-filter"], "^https?://([^/]+\\.)?ads\\.example\\.com[:/]");
        assert_eq!(rules[0]["action"]["type"], "block");
        assert!(domains(LIST).len() > 50);
    }
}
