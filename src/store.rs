//! Bookmarks, history and the saved session, each a plain text file in
//! ~/.config/genz/ with one page per line: `address<TAB>title`. Plain text keeps them
//! readable, easy to back up and needs no database library.

use std::io::Write;
use std::path::PathBuf;

/// History keeps this many pages. 3000 lines is about 300 KB on disk and in memory.
const HISTORY_LIMIT: usize = 3000;

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub url: String,
    pub title: String,
}

pub fn dir() -> PathBuf {
    // GENZ_DIR moves all of Gen Z's files elsewhere: used by tests so they never touch
    // your real bookmarks, history or settings.
    if let Some(dir) = std::env::var_os("GENZ_DIR") {
        return PathBuf::from(dir);
    }
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/genz")
}

fn line(e: &Entry) -> String {
    // Tabs and line breaks inside a title would break the file's layout.
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    format!("{}\t{}\n", clean(&e.url), clean(&e.title))
}

fn parse(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|l| {
            let (url, title) = l.split_once('\t').unwrap_or((l, ""));
            (!url.is_empty()).then(|| Entry { url: url.to_string(), title: title.to_string() })
        })
        .collect()
}

fn read(path: &PathBuf) -> Vec<Entry> {
    std::fs::read_to_string(path).map(|t| parse(&t)).unwrap_or_default()
}

fn write(path: &PathBuf, entries: &[Entry]) {
    let text: String = entries.iter().map(line).collect();
    let result = std::fs::create_dir_all(dir()).and_then(|()| std::fs::write(path, text));
    if let Err(e) = result {
        eprintln!("genz: couldn't save {}: {e}", path.display());
    }
}

pub struct Bookmarks {
    pub list: Vec<Entry>,
    path: PathBuf,
}

impl Bookmarks {
    pub fn load() -> Self {
        let path = dir().join("bookmarks.tsv");
        Self { list: read(&path), path }
    }

    pub fn contains(&self, url: &str) -> bool {
        self.list.iter().any(|e| e.url == url)
    }

    /// Adds the page, or removes it if it's already saved. Returns true if added.
    pub fn toggle(&mut self, url: &str, title: &str) -> bool {
        let added = !self.contains(url);
        if added {
            self.list.insert(0, Entry { url: url.to_string(), title: title.to_string() });
        } else {
            self.list.retain(|e| e.url != url);
        }
        write(&self.path, &self.list);
        added
    }

    /// Adds bookmarks from another browser, skipping ones already saved. Returns how
    /// many were new.
    pub fn import(&mut self, entries: Vec<Entry>) -> usize {
        let before = self.list.len();
        for e in entries {
            if !self.contains(&e.url) {
                self.list.push(e);
            }
        }
        write(&self.path, &self.list);
        self.list.len() - before
    }

    pub fn remove(&mut self, url: &str) {
        self.list.retain(|e| e.url != url);
        write(&self.path, &self.list);
    }
}

/// Visited pages, newest first, each address once.
pub struct History {
    pub list: Vec<Entry>,
    path: PathBuf,
}

/// Oldest-first lines (the file's order) → newest-first, keeping each address's
/// latest visit, at most `limit` entries.
fn newest_first(lines: Vec<Entry>, limit: usize) -> Vec<Entry> {
    let mut seen = std::collections::HashSet::new();
    let mut list: Vec<Entry> = lines.into_iter().rev().filter(|e| seen.insert(e.url.clone())).collect();
    list.truncate(limit);
    list
}

impl History {
    pub fn load() -> Self {
        let path = dir().join("history.tsv");
        let lines = read(&path);
        let total = lines.len();
        let list = newest_first(lines, HISTORY_LIMIT);
        // The file only grows (one line per visit); squeeze it back down now and then.
        if total > list.len() * 2 + 100 {
            write(&path, &list.iter().rev().cloned().collect::<Vec<_>>());
        }
        Self { list, path }
    }

    pub fn add(&mut self, url: &str, title: &str) {
        if !url.starts_with("http") {
            return;
        }
        let entry = Entry { url: url.to_string(), title: title.to_string() };
        // Same page again (a reload) only updates the title.
        if self.list.first().is_some_and(|e| e.url == url) {
            self.list[0].title = entry.title;
            return;
        }
        self.list.retain(|e| e.url != url);
        self.list.insert(0, entry.clone());
        self.list.truncate(HISTORY_LIMIT);
        // Appending one line is far cheaper than rewriting the whole file per visit.
        let appended = std::fs::create_dir_all(dir())
            .and_then(|()| std::fs::OpenOptions::new().create(true).append(true).open(&self.path))
            .and_then(|mut f| f.write_all(line(&entry).as_bytes()));
        if let Err(e) = appended {
            eprintln!("genz: couldn't save history: {e}");
        }
    }

    pub fn clear(&mut self) {
        self.list.clear();
        let _ = std::fs::remove_file(&self.path);
    }
}

/// The open tabs, saved so they come back after quitting. Private tabs are never saved.
/// The first line is the number of the tab that was on screen.
/// Each space's tabs are saved in their own file. The first space keeps the original
/// `session.tsv`, so tabs saved before spaces existed open in it.
fn session_file(space: usize) -> PathBuf {
    dir().join(if space == 0 { "session.tsv".to_string() } else { format!("session-{space}.tsv") })
}

/// The first line holds the tab on screen and how many tabs at the front are pinned.
pub fn save_session(space: usize, tabs: &[Entry], current: usize, pinned: usize) {
    let text = format!("{current} {pinned}\n{}", tabs.iter().map(line).collect::<String>());
    let result = std::fs::create_dir_all(dir()).and_then(|()| std::fs::write(session_file(space), text));
    if let Err(e) = result {
        eprintln!("genz: couldn't save the session: {e}");
    }
}

pub fn load_session(space: usize) -> (Vec<Entry>, usize, usize) {
    let text = std::fs::read_to_string(session_file(space)).unwrap_or_default();
    let (first, rest) = text.split_once('\n').unwrap_or(("0", ""));
    let (current, pinned) = header(first);
    (parse(rest), current, pinned)
}

/// "3 1" → (3, 1). Files saved before pinning existed have just "3".
fn header(line: &str) -> (usize, usize) {
    let mut numbers = line.split_whitespace().map(|n| n.parse().unwrap_or(0));
    (numbers.next().unwrap_or(0), numbers.next().unwrap_or(0))
}

/// A deleted space's saved tabs.
pub fn delete_session(space: usize) {
    let _ = std::fs::remove_file(session_file(space));
}

/// The number (see spaces.rs) of the space that was in front when Gen Z last quit.
pub fn load_space() -> usize {
    std::fs::read_to_string(dir().join("space")).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)
}

pub fn save_space(space: usize) {
    let _ = std::fs::write(dir().join("space"), space.to_string());
}

/// Where a download goes: `name` in `folder`, or "name 2.ext", "name 3.ext"… if taken.
pub fn unique_path(folder: &std::path::Path, name: &str, taken: impl Fn(&std::path::Path) -> bool) -> PathBuf {
    // A server-chosen name must not climb out of the folder ("../x") or be empty.
    let name = name.rsplit(['/', '\\']).next().filter(|n| !n.is_empty() && *n != "..").unwrap_or("download");
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    (1..)
        .map(|n| folder.join(if n == 1 { name.to_string() } else { format!("{stem} {n}{ext}") }))
        .find(|p| !taken(p))
        .unwrap_or_else(|| folder.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_header_reads_old_and_new() {
        assert_eq!(header("3"), (3, 0));
        assert_eq!(header("3 1"), (3, 1));
        assert_eq!(header(""), (0, 0));
    }

    fn e(url: &str) -> Entry {
        Entry { url: url.into(), title: String::new() }
    }

    #[test]
    fn lines_round_trip_and_clean_titles() {
        let entry = Entry { url: "https://a.com".into(), title: "A\ttitle\nwith breaks".into() };
        assert_eq!(parse(&line(&entry)), vec![Entry { url: "https://a.com".into(), title: "A title with breaks".into() }]);
        assert_eq!(parse("https://b.com\n\n"), vec![e("https://b.com")]);
    }

    #[test]
    fn download_names_never_collide_or_escape() {
        let dir = std::path::Path::new("/d");
        let taken = |p: &std::path::Path| p.ends_with("a.zip") || p.ends_with("a 2.zip");
        assert_eq!(unique_path(dir, "a.zip", taken), dir.join("a 3.zip"));
        assert_eq!(unique_path(dir, "../../etc/passwd", |_| false), dir.join("passwd"));
        assert_eq!(unique_path(dir, "", |_| false), dir.join("download"));
        assert_eq!(unique_path(dir, ".env", |p| p.ends_with(".env")), dir.join(".env 2"));
    }

    #[test]
    fn history_keeps_latest_visit_once() {
        let file = vec![e("a"), e("b"), e("a"), e("c")];
        assert_eq!(newest_first(file, 10), vec![e("c"), e("a"), e("b")]);
        assert_eq!(newest_first(vec![e("a"), e("b"), e("c")], 2), vec![e("c"), e("b")]);
    }
}
