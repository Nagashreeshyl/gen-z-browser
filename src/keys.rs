//! Every browser action in one table: its name, the method it calls, its default
//! shortcut and a one-line explanation. The menu (which delivers shortcuts), the Cmd+K
//! command palette and the Settings guide are all built from this table, so they can
//! never disagree. `[keys]` in config.toml overrides any default.

use std::collections::BTreeMap;

pub struct Action {
    /// Stable name used in config.toml, e.g. `new_tab = "cmd+t"`.
    pub id: &'static str,
    pub title: &'static str,
    /// The Objective-C method on Browser (or the app) that runs it.
    pub selector: &'static str,
    pub default: &'static str,
    pub help: &'static str,
    /// Settings groups actions under these headings.
    pub group: &'static str,
}

const fn a(
    id: &'static str,
    title: &'static str,
    selector: &'static str,
    default: &'static str,
    group: &'static str,
    help: &'static str,
) -> Action {
    Action { id, title, selector, default, help, group }
}

pub const ACTIONS: &[Action] = &[
    a("new_tab", "New tab", "newTab:", "cmd+t", "Tabs", "Open the command bar over your home video; Return opens what you typed in a new tab."),
    a("edit_address", "Edit address", "editURL:", "cmd+l", "Tabs", "Change the current tab's address. Cmd+Return opens it in a new tab instead."),
    a("close_tab", "Close tab", "closeTab:", "cmd+w", "Tabs", "Close the tab and go back to the one you used before it."),
    a("switch_tab", "Switch tab", "switchTab:", "cmd+e", "Tabs", "Search your open tabs by title or address. Return twice flips between your last two tabs."),
    a("pin_tab", "Pin tab", "togglePin:", "cmd+alt+p", "Tabs", "Keep this tab first in the switcher and awake. Press again to unpin."),
    a("reopen_tab", "Reopen closed tab", "reopenTab:", "cmd+shift+t", "Tabs", "Bring back the tab you closed last. Press again for the one before."),
    a("private_tab", "New private tab", "newPrivateTab:", "cmd+shift+n", "Tabs", "A tab that saves no history or cookies. It locks with Touch ID when you leave it."),
    a("terminal", "New terminal", "newTerminal:", "ctrl+`", "Tabs", "A terminal tab with your shell. In the Dev space it opens in ~/projects. You can also type /t."),
    a("tab_1", "Go to tab 1", "selectTab:", "cmd+1", "Tabs", "Cmd+1 to Cmd+9 jump straight to that tab, numbered as in the switcher."),
    a("tab_2", "Go to tab 2", "selectTab:", "cmd+2", "Tabs", ""),
    a("tab_3", "Go to tab 3", "selectTab:", "cmd+3", "Tabs", ""),
    a("tab_4", "Go to tab 4", "selectTab:", "cmd+4", "Tabs", ""),
    a("tab_5", "Go to tab 5", "selectTab:", "cmd+5", "Tabs", ""),
    a("tab_6", "Go to tab 6", "selectTab:", "cmd+6", "Tabs", ""),
    a("tab_7", "Go to tab 7", "selectTab:", "cmd+7", "Tabs", ""),
    a("tab_8", "Go to tab 8", "selectTab:", "cmd+8", "Tabs", ""),
    a("tab_9", "Go to tab 9", "selectTab:", "cmd+9", "Tabs", ""),
    a("space_personal", "Personal space", "spacePersonal:", "ctrl+1", "Spaces", "Spaces keep their own tabs and logins. Ctrl+1, Ctrl+2 and Ctrl+3 jump to your first three spaces; ⌘⇧S lists them all and makes new ones."),
    a("space_work", "Work space", "spaceWork:", "ctrl+2", "Spaces", ""),
    a("space_dev", "Dev space", "spaceDev:", "ctrl+3", "Spaces", ""),
    a("spaces", "Space picker", "showSpaces:", "cmd+shift+s", "Spaces", "Pick a space from a list. You can also type /s work in the command bar."),
    a("hints", "Link hints", "linkHints:", "cmd+;", "Page", "Every link on screen gets letters: type them to click it, Shift+letters opens it in a new tab. Esc cancels."),
    a("hints_copy", "Copy a link with hints", "linkHintsCopy:", "cmd+alt+;", "Page", "Like link hints, but the letters copy the link's address."),
    a("copy_url", "Copy page address", "copyURL:", "cmd+shift+c", "Page", "Copy the address of the page you're on."),
    a("back", "Back", "back:", "cmd+[", "Page", "Go back a page."),
    a("forward", "Forward", "forward:", "cmd+]", "Page", "Go forward a page."),
    a("reload", "Reload", "reloadPage:", "cmd+r", "Page", "Load the page again."),
    a("find", "Find in page", "findInPage:", "cmd+f", "Page", "Return finds the next match, Shift+Return the previous one."),
    a("zoom_in", "Zoom in", "zoomIn:", "cmd+=", "Page", "Make this site bigger. Remembered for the site."),
    a("zoom_out", "Zoom out", "zoomOut:", "cmd+-", "Page", "Make this site smaller. Remembered for the site."),
    a("zoom_reset", "Actual size", "zoomReset:", "cmd+0", "Page", "Back to 100% for this site."),
    a("reader", "Reader mode", "readerMode:", "cmd+shift+r", "Page", "Show an article as clean text. Press again to go back."),
    a("pip", "Picture in picture", "pictureInPicture:", "cmd+shift+p", "Page", "Pop the page's video into a floating window that stays over other apps."),
    a("split_right", "Split screen: right", "splitRight:", "alt+right", "Page", "Show two tabs side by side, or move to the right one. Option+← does the left."),
    a("split_left", "Split screen: left", "splitLeft:", "alt+left", "Page", ""),
    a("split_close", "Close split screen", "splitClose:", "alt+up", "Page", "Back to one tab: the side you're on fills the screen."),
    a("signin", "Quick sign-in", "quickSignIn:", "cmd+shift+l", "Saved", "Pick a saved login or account; Gen Z fills in the email and password and signs you in."),
    a("bookmark", "Bookmark page", "addBookmark:", "cmd+d", "Saved", "Save the current page. Press again to remove it."),
    a("bookmarks", "Bookmarks", "showBookmarks:", "cmd+b", "Saved", "Search your bookmarks. Return opens one, Cmd+Backspace deletes it."),
    a("import", "Import bookmarks", "importBookmarks:", "", "Saved", "Bring in bookmarks from Chrome, Safari, Firefox, Brave, Edge, Arc or an exported file."),
    a("history", "History", "showHistory:", "cmd+y", "Saved", "Search pages you visited."),
    a("downloads", "Downloads", "showDownloads:", "cmd+shift+j", "Saved", "Your downloads. Return opens one, Cmd+Return shows it in Finder."),
    a("memory", "Memory", "showMemory:", "cmd+shift+m", "App", "Every tab and terminal in every space with its memory. Idle background tabs go to sleep on their own."),
    a("sleep_tab", "Put tab to sleep", "sleepTab:", "", "App", "Close this page to free its memory. It reloads when you open it."),
    a("extensions", "Extensions", "showExtensions:", "", "App", "uBlock Origin Lite and any extension you added. Return opens its settings; the last row adds a Safari extension .zip."),
    a("palette", "Command palette", "commandPalette:", "cmd+k", "App", "Every action by name, with its shortcut. The fastest way to find anything."),
    a("settings", "Settings", "openSettings:", "cmd+,", "App", "This guide, shortcuts, search, bookmarks, passwords and privacy."),
    a("tour", "Welcome tour", "showTour:", "", "App", "Replay the tour from your first launch."),
    a("hide", "Hide Gen Z", "hide:", "cmd+h", "App", "Hide the browser to get to other apps. Cmd+Tab also works."),
    a("quit", "Quit", "terminate:", "cmd+q", "App", "Quit. Your tabs come back next time."),
];

/// The global hotkey works from any app, so it isn't a menu shortcut.
pub const GLOBAL_DEFAULT: &str = "ctrl+alt+space";

/// A parsed shortcut: the key (as AppKit's key-equivalent string) and its modifiers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shortcut {
    pub key: String,
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

/// Named keys → the character AppKit uses for them (function keys use private-use
/// Unicode characters, e.g. U+F700 is the up arrow).
const NAMED: &[(&str, &str)] = &[
    ("space", " "),
    ("return", "\r"),
    ("tab", "\t"),
    ("delete", "\u{8}"),
    ("up", "\u{F700}"),
    ("down", "\u{F701}"),
    ("left", "\u{F702}"),
    ("right", "\u{F703}"),
];

impl Shortcut {
    /// Reads "cmd+shift+n". Returns None for text it can't understand.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim().to_lowercase();
        // "cmd++" means Cmd and the plus key: split off the last part by hand.
        let (mods, key) = match text.rsplit_once('+') {
            Some((m, "")) if m.ends_with('+') => (m.trim_end_matches('+'), "+"),
            Some((m, k)) => (m, k),
            None => ("", text.as_str()),
        };
        let mut s = Shortcut { key: String::new(), cmd: false, shift: false, alt: false, ctrl: false };
        for m in mods.split('+').filter(|m| !m.is_empty()) {
            match m {
                "cmd" | "command" => s.cmd = true,
                "shift" => s.shift = true,
                "alt" | "opt" | "option" => s.alt = true,
                "ctrl" | "control" => s.ctrl = true,
                _ => return None,
            }
        }
        s.key = match NAMED.iter().find(|(n, _)| *n == key) {
            Some((_, c)) => c.to_string(),
            None if key.chars().count() == 1 => key.to_string(),
            None if key.len() <= 3 && key.starts_with('f') => {
                let n: u32 = key[1..].parse().ok().filter(|n| (1..=12).contains(n))?;
                char::from_u32(0xF703 + n)?.to_string() // F1 is U+F704
            }
            None => return None,
        };
        s.allowed().then_some(s)
    }

    /// A shortcut must not steal plain typing from web pages: it needs Cmd or Ctrl, or
    /// Option with a key that types nothing (an arrow or F-key, e.g. Option+→).
    pub fn allowed(&self) -> bool {
        let special = self.key.chars().next().is_some_and(|c| ('\u{F700}'..='\u{F70F}').contains(&c));
        self.cmd || self.ctrl || (self.alt && special)
    }

    /// Back to the config-file form, e.g. "cmd+shift+n".
    pub fn text(&self) -> String {
        let mut parts = Vec::new();
        for (on, name) in [(self.ctrl, "ctrl"), (self.alt, "alt"), (self.shift, "shift"), (self.cmd, "cmd")] {
            if on {
                parts.push(name.to_string());
            }
        }
        parts.push(match NAMED.iter().find(|(_, c)| *c == self.key) {
            Some((n, _)) => n.to_string(),
            None => match self.key.chars().next().map(|c| c as u32) {
                Some(c @ 0xF704..=0xF70F) => format!("f{}", c - 0xF703),
                _ => self.key.clone(),
            },
        });
        parts.join("+")
    }

    /// How macOS menus show it: ⌃⌥⇧⌘K.
    pub fn symbols(&self) -> String {
        let mut s = String::new();
        for (on, sym) in [(self.ctrl, "⌃"), (self.alt, "⌥"), (self.shift, "⇧"), (self.cmd, "⌘")] {
            if on {
                s.push_str(sym);
            }
        }
        let key = self.text();
        let key = key.rsplit('+').next().unwrap_or_default();
        s.push_str(&match key {
            "space" => "Space".to_string(),
            "return" => "↩".to_string(),
            "tab" => "⇥".to_string(),
            "delete" => "⌫".to_string(),
            "up" => "↑".to_string(),
            "down" => "↓".to_string(),
            "left" => "←".to_string(),
            "right" => "→".to_string(),
            "" => "+".to_string(),
            k => k.to_uppercase(),
        });
        s
    }
}

/// Each action's shortcut: the default, unless config.toml's `[keys]` table changes it.
/// An empty string in the config turns a shortcut off. Unreadable entries are reported
/// and the default is kept.
pub fn bindings(overrides: &BTreeMap<String, String>) -> BTreeMap<&'static str, Option<Shortcut>> {
    for id in overrides.keys() {
        if id != "global" && !ACTIONS.iter().any(|a| a.id == id) {
            eprintln!("genz: [keys] has no action named \"{id}\"");
        }
    }
    ACTIONS
        .iter()
        .map(|a| {
            let chosen = match overrides.get(a.id) {
                Some(text) if text.trim().is_empty() => None,
                Some(text) => Shortcut::parse(text).or_else(|| {
                    eprintln!("genz: can't read shortcut \"{text}\" for {}; using {}", a.id, a.default);
                    Shortcut::parse(a.default)
                }),
                None => Shortcut::parse(a.default),
            };
            (a.id, chosen)
        })
        .collect()
}

/// Pairs of actions that share a shortcut, so Settings can warn about them.
pub fn conflicts(bindings: &BTreeMap<&'static str, Option<Shortcut>>) -> Vec<(&'static str, &'static str)> {
    let list: Vec<_> = bindings.iter().filter_map(|(id, s)| Some((*id, s.as_ref()?))).collect();
    let mut found = Vec::new();
    for (i, (a, sa)) in list.iter().enumerate() {
        for (b, sb) in &list[i + 1..] {
            if sa == sb {
                found.push((*a, *b));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_default_parses_and_is_unique() {
        let b = bindings(&BTreeMap::new());
        assert!(ACTIONS.iter().all(|a| a.default.is_empty() || b[a.id].is_some()));
        assert!(conflicts(&b).is_empty());
        assert!(Shortcut::parse(GLOBAL_DEFAULT).is_some());
    }

    #[test]
    fn parses_and_prints() {
        let s = Shortcut::parse("Cmd+Shift+N").unwrap();
        assert!(s.cmd && s.shift && !s.alt && s.key == "n");
        assert_eq!(s.text(), "shift+cmd+n");
        assert_eq!(s.symbols(), "⇧⌘N");
        assert_eq!(Shortcut::parse("ctrl+alt+space").unwrap().symbols(), "⌃⌥Space");
        assert_eq!(Shortcut::parse("cmd++").unwrap().key, "+");
        assert_eq!(Shortcut::parse("cmd+f5").unwrap().text(), "cmd+f5");
        assert_eq!(Shortcut::parse("cmd+up").unwrap().symbols(), "⌘↑");
    }

    #[test]
    fn rejects_bad_or_unsafe_shortcuts() {
        assert_eq!(Shortcut::parse("shift+a"), None); // would steal typing
        assert_eq!(Shortcut::parse("cmd+hyper+a"), None);
        assert_eq!(Shortcut::parse("cmd+enter-key"), None);
        assert_eq!(Shortcut::parse("alt+a"), None); // Option+letter types characters
        assert_eq!(Shortcut::parse("alt+left").unwrap().symbols(), "⌥←");
    }

    #[test]
    fn overrides_apply_and_conflicts_show() {
        let mut o = BTreeMap::new();
        o.insert("bookmarks".to_string(), "cmd+e".to_string());
        o.insert("reader".to_string(), String::new());
        let b = bindings(&o);
        assert_eq!(b["reader"], None);
        assert_eq!(conflicts(&b), vec![("bookmarks", "switch_tab")]);
    }
}
