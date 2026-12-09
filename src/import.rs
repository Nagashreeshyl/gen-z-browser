//! Bookmark import from other browsers on this Mac, or from an exported bookmarks file.
//!
//! - Chrome, Brave, Edge, Arc and Vivaldi (all built on Chromium) keep bookmarks in a
//!   JSON file named `Bookmarks` in each profile folder.
//! - Firefox keeps them in an SQLite database, read with macOS's own `sqlite3` tool.
//! - Safari keeps them in `~/Library/Safari/Bookmarks.plist`, which macOS only lets apps
//!   with Full Disk Access read. Without it, Safari's File → Export → Browsing Data makes
//!   a .zip holding `Bookmarks.html`, which "From a bookmarks file" reads straight from the zip.
//! - Every browser can export that same .html format, so it's the catch-all.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::store::Entry;

/// Where a set of bookmarks comes from.
#[derive(Debug, Clone, PartialEq)]
pub enum Source {
    /// A Chromium-family browser's data folder; every profile in it is read.
    Chromium(PathBuf),
    /// Firefox's Profiles folder; every profile's `places.sqlite` is read.
    Firefox(PathBuf),
    Safari(PathBuf),
    /// An exported .html bookmarks file.
    Html(PathBuf),
}

/// One browser found on this Mac: a name for the list and where to read it.
pub struct Found {
    pub name: String,
    pub source: Source,
}

fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default())
}

/// Every browser with a data folder on this Mac. Only the folder's existence is
/// checked here: macOS may refuse to show what's inside until the person allows it,
/// which it asks the first time we read.
pub fn detect() -> Vec<Found> {
    let base = home().join("Library/Application Support");
    let browsers = [
        ("Chrome", "Google/Chrome", true),
        ("Brave", "BraveSoftware/Brave-Browser", true),
        ("Edge", "Microsoft Edge", true),
        ("Arc", "Arc/User Data", true),
        ("Vivaldi", "Vivaldi", true),
        ("Firefox", "Firefox/Profiles", false),
    ];
    let mut found: Vec<Found> = browsers
        .iter()
        .map(|(name, folder, chromium)| (name, base.join(folder), chromium))
        // A real install has its "Local State" (Chromium) or profiles (Firefox); a folder
        // macOS won't let us list counts too. Others are leftovers of an uninstalled
        // browser (just helper files), which would only import nothing.
        .filter(|(_, dir, chromium)| match std::fs::read_dir(dir) {
            Ok(_) if **chromium => dir.join("Local State").exists(),
            Ok(mut entries) => entries.next().is_some(),
            Err(e) => is_denied(&e),
        })
        .map(|(name, dir, chromium)| Found {
            name: name.to_string(),
            source: if *chromium { Source::Chromium(dir) } else { Source::Firefox(dir) },
        })
        .collect();
    let safari = home().join("Library/Safari/Bookmarks.plist");
    if safari.exists() {
        found.push(Found { name: "Safari".into(), source: Source::Safari(safari) });
    }
    found
}

/// Files named `file` inside the subfolders of `dir` (a browser's profiles).
fn profile_files(dir: &Path, file: &str) -> Result<Vec<PathBuf>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| denied(&e))?;
    let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path().join(file)).filter(|p| p.is_file()).collect();
    files.sort();
    Ok(files)
}

/// A readable message for a failed read. "Not permitted" means macOS's privacy guard.
fn is_denied(e: &std::io::Error) -> bool {
    e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(1)
}

/// If macOS won't let Gen Z read this browser's folder: the browser's name, where its
/// bookmarks file is (the main profile's), and the file's name, for the Open window.
pub fn protected(source: &Source) -> Option<(String, PathBuf, &'static str)> {
    let (dir, file) = match source {
        Source::Chromium(dir) => (dir, "Bookmarks"),
        Source::Firefox(dir) => (dir, "places.sqlite"),
        _ => return None,
    };
    std::fs::read_dir(dir).err().filter(is_denied)?;
    let name = detect().into_iter().find(|f| &f.source == source).map(|f| f.name).unwrap_or_default();
    // Chromium's main profile is "Default"; Firefox's profile folders have random names,
    // so start in the folder that lists them.
    let start = if file == "Bookmarks" { dir.join("Default").join(file) } else { dir.clone() };
    Some((name, start, file))
}

fn denied(e: &std::io::Error) -> String {
    if is_denied(e) {
        "macOS didn't allow it. Allow Gen Z in System Settings → Privacy & Security, or export the bookmarks to a file and import that.".into()
    } else {
        format!("Couldn't read the bookmarks: {e}")
    }
}

/// Reads the bookmarks from `source`. Errors are written for the person, not for logs.
pub fn read(source: &Source) -> Result<Vec<Entry>, String> {
    let entries = match source {
        Source::Chromium(dir) => {
            let mut all = Vec::new();
            for file in profile_files(dir, "Bookmarks")? {
                let text = std::fs::read_to_string(&file).map_err(|e| denied(&e))?;
                all.extend(chromium(&text)?);
            }
            all
        }
        Source::Firefox(dir) => {
            let mut all = Vec::new();
            for file in profile_files(dir, "places.sqlite")? {
                all.extend(firefox(&file)?);
            }
            all
        }
        // A file you picked: Firefox's database, a Chromium "Bookmarks" file (JSON), or
        // an exported .html / Safari .zip.
        Source::Html(path) if path.file_name().is_some_and(|n| n == "places.sqlite") => firefox(path)?,
        Source::Html(path) => {
            let text = file_text(path)?;
            if text.trim_start().starts_with('{') { chromium(&text)? } else { html(&text) }
        }
        Source::Safari(path) => safari(path)?,
    };
    // Only web pages: no javascript: bookmarklets or browser-internal pages.
    Ok(entries.into_iter().filter(|e| e.url.starts_with("http://") || e.url.starts_with("https://")).collect())
}

/// Chromium's file: `{"roots": {"bookmark_bar": {"children": [...]}, "other": …}}`, where
/// each child is a folder (with more children) or `{"type": "url", "name", "url"}`.
pub fn chromium(text: &str) -> Result<Vec<Entry>, String> {
    let json: serde_json::Value = serde_json::from_str(text).map_err(|_| "That isn't a bookmarks file.".to_string())?;
    let mut out = Vec::new();
    fn walk(node: &serde_json::Value, out: &mut Vec<Entry>) {
        if node["type"] == "url" {
            let text = |k: &str| node[k].as_str().unwrap_or_default().to_string();
            out.push(Entry { url: text("url"), title: text("name") });
        }
        for child in node["children"].as_array().into_iter().flatten() {
            walk(child, out);
        }
    }
    for root in json["roots"].as_object().into_iter().flat_map(|r| r.values()) {
        walk(root, &mut out);
    }
    Ok(out)
}

/// The "Netscape bookmark file" every browser exports: one `<A HREF="…">title</A>` per
/// bookmark, inside folders we flatten.
pub fn html(text: &str) -> Vec<Entry> {
    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(start) = lower[at..].find("<a ").map(|i| at + i) {
        let Some(tag_end) = lower[start..].find('>').map(|i| start + i) else { break };
        let close = lower[tag_end..].find("</a>").map_or(lower.len(), |i| tag_end + i);
        let tag = &text[start..tag_end];
        if let Some(url) = href(tag) {
            out.push(Entry { url: decode(&url), title: decode(text[tag_end + 1..close].trim()) });
        }
        at = close;
    }
    out
}

/// The HREF="…" value of an <A …> tag.
fn href(tag: &str) -> Option<String> {
    let i = tag.to_ascii_lowercase().find("href=")? + 5;
    let rest = &tag[i..];
    let quote = rest.chars().next().filter(|c| *c == '"' || *c == '\'')?;
    let value = &rest[1..];
    Some(value[..value.find(quote)?].to_string())
}

/// The few HTML entities exported files use.
fn decode(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&#39;", "'").replace("&amp;", "&")
}

/// Firefox locks its database while running, so we read a copy.
fn firefox(path: &Path) -> Result<Vec<Entry>, String> {
    let copy = std::env::temp_dir().join("genz-firefox-places.sqlite");
    std::fs::copy(path, &copy).map_err(|e| denied(&e))?;
    // Recent changes may still be in the "-wal" journal beside the database.
    let wal = path.with_extension("sqlite-wal");
    let wal_copy = copy.with_extension("sqlite-wal");
    let _ = std::fs::copy(&wal, &wal_copy);
    let output = Command::new("/usr/bin/sqlite3")
        .args(["-readonly", "-separator", "\t"])
        .arg(&copy)
        .arg("SELECT p.url, IFNULL(b.title, '') FROM moz_bookmarks b JOIN moz_places p ON b.fk = p.id WHERE b.type = 1 ORDER BY b.dateAdded;")
        .output()
        .map_err(|e| format!("Couldn't run sqlite3: {e}"))?;
    let _ = std::fs::remove_file(&copy);
    let _ = std::fs::remove_file(&wal_copy);
    if !output.status.success() {
        return Err("Couldn't read Firefox's bookmarks. Quit Firefox and try again.".into());
    }
    Ok(String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|l| {
            let (url, title) = l.split_once('\t')?;
            Some(Entry { url: url.into(), title: title.into() })
        })
        .collect())
}

/// An exported bookmarks file's text. Safari exports a .zip; the bookmarks are the
/// `Bookmarks.html` inside it, read with macOS's own `unzip` tool (no new crate).
fn file_text(path: &Path) -> Result<String, String> {
    read_file(path, "bookmarks.html", ".html", "That zip has no bookmarks in it. Export from Safari with File → Export → Browsing Data.")
}

/// A text file, or the file inside a .zip whose name ends with `want` (else `fallback`).
/// Safari's File → Export → Browsing Data makes one .zip with Bookmarks.html and,
/// if you tick it, Passwords.csv.
pub fn read_file(path: &Path, want: &str, fallback: &str, none: &str) -> Result<String, String> {
    let is_zip = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if !is_zip {
        return std::fs::read_to_string(path).map_err(|e| denied(&e));
    }
    let run = |args: &[&std::ffi::OsStr]| {
        Command::new("/usr/bin/unzip")
            .args(args)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
    };
    let unreadable = || "Couldn't open that zip file.".to_string();
    // -Z1 lists the names inside, one per line.
    let names = run(&["-Z1".as_ref(), path.as_os_str()]).ok_or_else(unreadable)?;
    let names: Vec<&str> = names.lines().filter(|n| !n.starts_with("__MACOSX")).collect();
    let pick = names
        .iter()
        .find(|n| n.to_lowercase().ends_with(want))
        .or_else(|| names.iter().find(|n| n.to_lowercase().ends_with(fallback)))
        .ok_or(none)?;
    // -p prints the one file's contents instead of writing it to disk.
    run(&["-p".as_ref(), path.as_os_str(), pick.as_ref()]).ok_or_else(unreadable)
}

/// Safari's plist, read with Foundation's own property-list reader.
fn safari(path: &Path) -> Result<Vec<Entry>, String> {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::{NSArray, NSDictionary, NSString, NSURL};
    let blocked =
        "Safari keeps its bookmarks private. In Safari choose File → Export → Browsing Data, then pick the .zip it makes.";
    let url = NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
    // NSDictionary reads binary and XML property lists alike.
    // unsafe: the binding can't check the file's value types; we only read them through
    // downcasts, so a surprise type is skipped, never misused.
    let dict: Retained<NSDictionary<NSString, AnyObject>> =
        unsafe { NSDictionary::dictionaryWithContentsOfURL_error(&url) }.map_err(|_| blocked.to_string())?;
    let key = |d: &NSDictionary<NSString, AnyObject>, k: &str| d.objectForKey(&NSString::from_str(k));
    let string = |o: Option<Retained<AnyObject>>| {
        o.and_then(|o| o.downcast::<NSString>().ok()).map(|s| s.to_string()).unwrap_or_default()
    };
    let mut out = Vec::new();
    let mut stack = vec![dict];
    // Folders have "Children"; bookmarks have "URLString" and a title in "URIDictionary".
    while let Some(d) = stack.pop() {
        let url = string(key(&d, "URLString"));
        if !url.is_empty() {
            let title = key(&d, "URIDictionary")
                .and_then(|o| o.downcast::<NSDictionary>().ok())
                .map(|t| string(t.objectForKey(&NSString::from_str("title"))))
                .unwrap_or_default();
            out.push(Entry { url, title });
        }
        if let Some(children) = key(&d, "Children").and_then(|o| o.downcast::<NSArray>().ok()) {
            let children: Vec<Retained<AnyObject>> = children.iter().collect();
            for child in children.into_iter().rev() {
                if let Ok(child) = child.downcast::<NSDictionary>() {
                    // unsafe: a plist dictionary always has string keys and object values.
                    stack.push(unsafe { Retained::cast_unchecked(child) });
                }
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_chromium_folders() {
        let json = r#"{"roots": {
            "bookmark_bar": {"type": "folder", "children": [
                {"type": "url", "name": "Rust", "url": "https://rust-lang.org"},
                {"type": "folder", "name": "Dev", "children": [
                    {"type": "url", "name": "Docs", "url": "https://docs.rs"}]}]},
            "other": {"type": "folder", "children": [{"type": "url", "name": "X", "url": "javascript:void(0)"}]}
        }}"#;
        let got = chromium(json).unwrap();
        assert_eq!(got.len(), 3);
        assert_eq!(got[1], Entry { url: "https://docs.rs".into(), title: "Docs".into() });
        assert!(chromium("not json").is_err());
    }

    #[test]
    fn reads_exported_html() {
        let file = r#"<!DOCTYPE NETSCAPE-Bookmark-file-1>
<DL><p><DT><H3>Folder</H3>
<DL><p><DT><A HREF="https://a.com/?x=1&amp;y=2" ADD_DATE="1">A &amp; B</A>
<DT><a href='https://b.com'>b</a></DL></DL>"#;
        assert_eq!(
            html(file),
            vec![
                Entry { url: "https://a.com/?x=1&y=2".into(), title: "A & B".into() },
                Entry { url: "https://b.com".into(), title: "b".into() },
            ]
        );
    }

    #[test]
    fn reads_bookmarks_inside_a_safari_zip() {
        let dir = std::env::temp_dir().join(format!("genz-zip-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Bookmarks.html"), r#"<DT><A HREF="https://example.com/">Example</A>"#).unwrap();
        std::fs::write(dir.join("History.json"), "{}").unwrap();
        let zip = dir.join("Safari Export.zip");
        let made = Command::new("/usr/bin/zip").current_dir(&dir).args(["-q", "Safari Export.zip", "Bookmarks.html", "History.json"]).status();
        assert!(made.unwrap().success());
        let entries = read(&Source::Html(zip)).unwrap();
        assert_eq!(entries, vec![Entry { url: "https://example.com/".into(), title: "Example".into() }]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picked_chromium_bookmarks_file_is_read_as_json() {
        let path = std::env::temp_dir().join(format!("genz-test-{}-Bookmarks", std::process::id()));
        std::fs::write(&path, r#"{"roots":{"bookmark_bar":{"children":[{"type":"url","name":"A","url":"https://a.com/"}]}}}"#).unwrap();
        let got = read(&Source::Html(path.clone())).unwrap();
        let _ = std::fs::remove_file(path);
        assert_eq!(got, vec![Entry { url: "https://a.com/".into(), title: "A".into() }]);
    }
}
