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
        }
    }
}

pub fn path() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/genz/config.toml")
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

#[cfg(test)]
mod tests {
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
}
