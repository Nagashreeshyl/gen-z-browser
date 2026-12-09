use serde::Deserialize;
use std::path::PathBuf;

/// Settings from ~/.config/genz/config.toml. Missing keys fall back to defaults.
#[derive(Debug, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Page opened at launch.
    pub home_url: String,
    /// Search engine for plain text typed into the command bar:
    /// "duckduckgo", "google", or a custom URL with `{q}` where the search text goes.
    pub search: String,
}

impl Default for Config {
    fn default() -> Self {
        Self { home_url: "https://duckduckgo.com".into(), search: "duckduckgo".into() }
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
        assert_eq!(parse("").unwrap().home_url, "https://duckduckgo.com");
    }

    #[test]
    fn home_url_is_read() {
        assert_eq!(parse("home_url = \"https://github.com\"").unwrap().home_url, "https://github.com");
    }

    #[test]
    fn bad_toml_is_an_error() {
        assert!(parse("home_url = ").is_err());
    }
}
