use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// Settings from ~/.config/genz/config.toml. Missing keys fall back to defaults.
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Search engine for plain text typed into the command bar:
    /// "duckduckgo", "google", or a custom URL with `{q}` where the search text goes.
    pub search: String,
    /// Extra or changed slash commands from the `[slash]` table: name → URL template
    /// with `{q}`. An empty template removes a built-in one. Use `slash_commands()`.
    slash: BTreeMap<String, String>,
    /// Zoom for sites you haven't zoomed yet (1.0 = 100%). Cmd+= / Cmd+- remember a
    /// zoom per site on top of this.
    pub default_zoom: f64,
    /// Shortcut changes from the `[keys]` table: action name → keys, e.g.
    /// `bookmarks = "cmd+shift+b"`. An empty string turns a shortcut off.
    pub keys: BTreeMap<String, String>,
    /// Block ads and trackers with the built-in uBlock Origin Lite. On unless set to false.
    pub adblock: bool,
    /// Minutes a background tab waits before it's put to sleep (5 to 60).
    pub idle_minutes: u64,
    /// Warn when a background tab passes `memory_alert_mb`.
    pub memory_alert: bool,
    pub memory_alert_mb: u64,
    /// Sites never put to sleep, e.g. ["mail.google.com", "localhost"]. Subdomains match.
    pub never_suspend: Vec<String>,
}

/// Built-in slash commands. `{q}` is replaced by the URL-encoded text after the name.
const DEFAULT_SLASH: &[(&str, &str)] = &[
    ("ch", "https://chatgpt.com/?q={q}"),
    ("cl", "https://claude.ai/new?q={q}"),
    ("g", "https://www.google.com/search?q={q}"),
    ("d", "https://duckduckgo.com/?q={q}"),
    ("yt", "https://www.youtube.com/results?search_query={q}"),
    ("gh", "https://github.com/search?q={q}"),
];

impl Config {
    /// The built-in commands with the config file's `[slash]` table laid over them.
    pub fn slash_commands(&self) -> BTreeMap<String, String> {
        let mut all: BTreeMap<String, String> =
            DEFAULT_SLASH.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        for (name, template) in &self.slash {
            if template.is_empty() {
                all.remove(name);
            } else {
                all.insert(name.clone(), template.clone());
            }
        }
        all
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            search: "duckduckgo".into(),
            slash: BTreeMap::new(),
            default_zoom: 1.0,
            keys: BTreeMap::new(),
            adblock: true,
            idle_minutes: 10,
            memory_alert: true,
            memory_alert_mb: 500,
            never_suspend: vec!["localhost".into()],
        }
    }
}

pub fn path() -> PathBuf {
    crate::store::dir().join("config.toml")
}

/// A missing file means defaults; a broken file is reported and also means defaults,
/// so a typo never stops the browser from opening.
pub fn load() -> Config {
    let path = path();
    match std::fs::read_to_string(&path) {
        Ok(text) => parse(&text).unwrap_or_else(|e| {
            eprintln!("genz: ignoring {}: {e}", path.display());
            Config::default()
        }),
        Err(_) => Config::default(),
    }
}

fn parse(text: &str) -> Result<Config, toml::de::Error> {
    toml::from_str(text)
}

/// A change Settings makes to config.toml.
pub enum Change<'a> {
    /// A top-level setting, e.g. `search = "google"`.
    Text(&'a str, &'a str),
    Number(&'a str, f64),
    /// A whole number, e.g. `idle_minutes = 10` (written without ".0", which a whole-number
    /// setting wouldn't read back).
    Whole(&'a str, i64),
    Bool(&'a str, bool),
    /// A shortcut in `[keys]`: Some(keys) sets it ("" = off), None removes the line
    /// so the default comes back.
    Key(&'a str, Option<&'a str>),
}

/// Applies `change` to the file's text. toml_edit keeps everything else exactly as
/// written, comments and blank lines included, so hand edits survive Settings.
pub fn edit_text(text: &str, change: &Change) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("config.toml has a mistake: {e}"))?;
    match change {
        Change::Text(key, value) => doc[key] = toml_edit::value(*value),
        Change::Number(key, value) => doc[key] = toml_edit::value(*value),
        Change::Whole(key, value) => doc[key] = toml_edit::value(*value),
        Change::Bool(key, value) => doc[key] = toml_edit::value(*value),
        Change::Key(id, Some(keys)) => {
            // A normal [keys] section, not `keys = { … }` on one line.
            if doc.get("keys").is_none() {
                doc["keys"] = toml_edit::table();
            }
            doc["keys"][id] = toml_edit::value(*keys);
        }
        Change::Key(id, None) => {
            if let Some(table) = doc.get_mut("keys").and_then(|t| t.as_table_like_mut()) {
                table.remove(id);
            }
        }
    }
    Ok(doc.to_string())
}

/// Saves one change to ~/.config/genz/config.toml (creating it if needed).
pub fn save(change: &Change) -> Result<(), String> {
    let path = path();
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let new = edit_text(&text, change)?;
    std::fs::create_dir_all(path.parent().unwrap_or(&path))
        .and_then(|()| std::fs::write(&path, new))
        .map_err(|e| format!("Couldn't save settings: {e}"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn edits_keep_comments_and_other_settings() {
        let text = "# my search\nsearch = \"google\"\n\n[slash]\nw = \"https://w/{q}\"\n";
        let out = edit_text(text, &Change::Key("bookmarks", Some("cmd+shift+b"))).unwrap();
        assert!(out.contains("# my search") && out.contains("w = "));
        assert_eq!(parse(&out).unwrap().keys["bookmarks"], "cmd+shift+b");
        assert!(out.contains("[keys]"));
        let out = edit_text(&out, &Change::Key("bookmarks", None)).unwrap();
        assert!(!parse(&out).unwrap().keys.contains_key("bookmarks"));
        let out = edit_text(&out, &Change::Text("search", "duckduckgo")).unwrap();
        assert!(out.contains("# my search") && parse(&out).unwrap().search == "duckduckgo");
        let out = edit_text("", &Change::Number("default_zoom", 0.9)).unwrap();
        assert_eq!(parse(&out).unwrap().default_zoom, 0.9);
        assert!(edit_text("search = ", &Change::Number("x", 1.0)).is_err());
    }

    use super::*;

    #[test]
    fn empty_file_uses_defaults() {
        assert_eq!(parse("").unwrap().search, "duckduckgo");
    }

    #[test]
    fn search_is_read() {
        assert_eq!(parse("search = \"google\"").unwrap().search, "google");
    }

    #[test]
    fn slash_table_adds_overrides_and_removes() {
        let cfg = parse(
            "[slash]\nw = \"https://en.wikipedia.org/w/index.php?search={q}\"\ng = \"https://google.co.uk/search?q={q}\"\nch = \"\"\n",
        )
        .unwrap();
        let all = cfg.slash_commands();
        assert_eq!(all["w"], "https://en.wikipedia.org/w/index.php?search={q}");
        assert_eq!(all["g"], "https://google.co.uk/search?q={q}");
        assert!(!all.contains_key("ch"));
        assert_eq!(all["cl"], "https://claude.ai/new?q={q}"); // untouched built-in
    }

    #[test]
    fn bad_toml_is_an_error() {
        assert!(parse("search = ").is_err());
    }

    #[test]
    fn whole_numbers_read_back() {
        let text = edit_text("", &Change::Whole("idle_minutes", 15)).unwrap();
        assert_eq!(text.trim(), "idle_minutes = 15");
        assert_eq!(parse(&text).unwrap().idle_minutes, 15);
    }
}
