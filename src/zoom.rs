//! Per-website zoom (Cmd+= / Cmd+- / Cmd+0), remembered across restarts in
//! ~/.config/genz/zoom.toml as `"youtube.com" = 0.9`.

use std::collections::BTreeMap;

/// The steps Safari uses, so Cmd+- and Cmd+= feel the same.
const STEPS: &[f64] = &[0.5, 0.67, 0.75, 0.8, 0.9, 1.0, 1.1, 1.25, 1.5, 1.75, 2.0, 2.5, 3.0];

/// One step bigger (`in_ = true`) or smaller from `current`.
pub fn step(current: f64, in_: bool) -> f64 {
    let found = if in_ {
        STEPS.iter().find(|&&s| s > current + 0.001)
    } else {
        STEPS.iter().rev().find(|&&s| s < current - 0.001)
    };
    found.copied().unwrap_or(current)
}

/// The site a zoom belongs to: the URL's host without "www.". None for pages
/// without a host (about:blank, the home page's own data).
pub fn site(url: &str) -> Option<String> {
    let host = url.split("://").nth(1)?.split(['/', '?', '#', ':']).next()?;
    let host = host.trim_start_matches("www.");
    (!host.is_empty()).then(|| host.to_lowercase())
}

pub struct Zooms {
    levels: BTreeMap<String, f64>,
    default: f64,
}

impl Zooms {
    /// A missing or broken zoom file just means no remembered zooms.
    pub fn load(default: f64) -> Self {
        let levels = std::fs::read_to_string(path())
            .ok()
            .and_then(|text| toml::from_str(&text).ok())
            .unwrap_or_default();
        Self { levels, default }
    }

    pub fn get(&self, url: &str) -> f64 {
        site(url).and_then(|s| self.levels.get(&s).copied()).unwrap_or(self.default)
    }

    /// Remembers `zoom` for the site of `url` and saves the file.
    pub fn set(&mut self, url: &str, zoom: f64) {
        let Some(site) = site(url) else { return };
        if (zoom - self.default).abs() < 0.001 {
            self.levels.remove(&site); // back to normal: nothing to remember
        } else {
            self.levels.insert(site, zoom);
        }
        // shortcut: writes the whole small file on every change; fine for a few hundred sites.
        match toml::to_string(&self.levels) {
            Ok(text) => {
                if let Err(e) = std::fs::create_dir_all(path().parent().unwrap_or(&path()))
                    .and_then(|()| std::fs::write(path(), text))
                {
                    eprintln!("genz: couldn't save zoom levels: {e}");
                }
            }
            Err(e) => eprintln!("genz: couldn't save zoom levels: {e}"),
        }
    }
}

fn path() -> std::path::PathBuf {
    crate::config::path().with_file_name("zoom.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_safari() {
        assert_eq!(step(1.0, false), 0.9);
        assert_eq!(step(1.0, true), 1.1);
        assert_eq!(step(0.5, false), 0.5); // smallest stays
        assert_eq!(step(3.0, true), 3.0); // largest stays
        assert_eq!(step(0.95, true), 1.0); // an in-between value snaps to the next step
    }

    #[test]
    fn site_is_host_without_www() {
        assert_eq!(site("https://www.YouTube.com/watch?v=1").as_deref(), Some("youtube.com"));
        assert_eq!(site("http://localhost:3000/x").as_deref(), Some("localhost"));
        assert_eq!(site("about:blank"), None);
    }

    #[test]
    fn get_falls_back_to_default() {
        let z = Zooms { levels: BTreeMap::from([("github.com".into(), 0.8)]), default: 0.9 };
        assert_eq!(z.get("https://github.com/rust-lang"), 0.8);
        assert_eq!(z.get("https://example.com"), 0.9);
    }
}
