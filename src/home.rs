//! The home page: a full-screen video the owner picks by pasting a link.
//! Everything here is pure (no macOS calls) so `cargo test` checks it; browser.rs
//! does the fetching and showing.

use std::path::PathBuf;

/// What a pasted link points at.
#[derive(Debug, PartialEq)]
pub enum Source {
    /// A YouTube video, by its 11-character ID. Plays through YouTube's embed player.
    YouTube(String),
    /// A video file the web view can play directly (.mp4, .webm, .mov, .m4v).
    File(String),
    /// Any other web page, e.g. a moewalls.com wallpaper. We fetch it and look for its video.
    Page(String),
}

/// Sorts a pasted link. None if it isn't an http(s) link at all.
pub fn classify(link: &str) -> Option<Source> {
    let link = link.trim();
    if !(link.starts_with("https://") || link.starts_with("http://")) || link.contains(char::is_whitespace) {
        return None;
    }
    if let Some(id) = youtube_id(link) {
        return Some(Source::YouTube(id));
    }
    let path = link.split(['?', '#']).next().unwrap_or("").to_lowercase();
    if [".mp4", ".webm", ".mov", ".m4v"].iter().any(|ext| path.ends_with(ext)) {
        return Some(Source::File(link.to_string()));
    }
    Some(Source::Page(link.to_string()))
}

/// youtube.com/watch?v=ID, youtu.be/ID, youtube.com/shorts/ID, /embed/ID, /live/ID.
fn youtube_id(link: &str) -> Option<String> {
    let rest = link.split("://").nth(1)?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let candidate = match host {
        "youtu.be" => path.split(['?', '#', '/']).next(),
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            if let Some(query) = path.strip_prefix("watch?") {
                query.split('&').find_map(|kv| kv.strip_prefix("v="))
            } else {
                ["shorts/", "embed/", "live/"]
                    .iter()
                    .find_map(|p| path.strip_prefix(p))
                    .and_then(|id| id.split(['?', '#', '/']).next())
            }
        }
        _ => None,
    }?;
    let valid = candidate.len() == 11
        && candidate.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    valid.then(|| candidate.to_string())
}

/// Finds the first video in a page's HTML: `<video src>`, a `<source src>` inside a
/// video, or an `og:video` meta tag. Relative paths are resolved against `page_url`.
// shortcut: a string scan, not an HTML parser; it reads the static HTML only, so a page
// that builds its player with JavaScript is not found. Upgrade if a favourite site fails.
pub fn video_in_page(html: &str, page_url: &str) -> Option<String> {
    let lower = html.to_lowercase();
    let mut found = Vec::new();
    for tag in ["<video", "<source"] {
        let mut from = 0;
        while let Some(at) = lower[from..].find(tag) {
            let start = from + at;
            let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
            let element = &html[start..end];
            if let Some(src) = attribute(element, "src") {
                let is_video = tag == "<video"
                    || attribute(element, "type").is_some_and(|t| t.starts_with("video/"))
                    || [".mp4", ".webm", ".mov", ".m4v"].iter().any(|x| src.to_lowercase().contains(x));
                if is_video {
                    found.push((start, src));
                }
            }
            from = end;
        }
    }
    let mut from = 0;
    while let Some(at) = lower[from..].find("<meta") {
        let start = from + at;
        let end = lower[start..].find('>').map_or(lower.len(), |e| start + e);
        let element = &html[start..end];
        let prop = attribute(element, "property").or_else(|| attribute(element, "name"));
        if matches!(prop.as_deref(), Some("og:video" | "og:video:url" | "og:video:secure_url"))
            && let Some(content) = attribute(element, "content")
        {
            found.push((start, content));
        }
        from = end;
    }
    found.sort_by_key(|(at, _)| *at); // the first one in the page wins
    found.into_iter().map(|(_, src)| absolute(&src, page_url)).find(|s| !s.is_empty())
}

/// Value of `name="…"` (or single-quoted) inside one tag's text.
fn attribute(element: &str, name: &str) -> Option<String> {
    let lower = element.to_lowercase();
    let mut from = 0;
    while let Some(at) = lower[from..].find(name) {
        let start = from + at;
        let before_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
        let rest = lower[start + name.len()..].trim_start();
        if before_ok && let Some(after_eq) = rest.strip_prefix('=') {
            let value_at = element.len() - after_eq.trim_start().len();
            let value = &element[value_at..];
            let quote = value.chars().next()?;
            return if quote == '"' || quote == '\'' {
                value[1..].split(quote).next().map(|v| v.replace("&amp;", "&"))
            } else {
                value.split(char::is_whitespace).next().map(str::to_string)
            };
        }
        from = start + name.len();
    }
    None
}

/// Resolves `src` from a page at `base`: absolute, //host/x, /root/x, or dir/x.
fn absolute(src: &str, base: &str) -> String {
    let src = src.trim();
    if src.starts_with("http://") || src.starts_with("https://") {
        return src.to_string();
    }
    let scheme = base.split("://").next().unwrap_or("https");
    if let Some(rest) = src.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let after = base.split("://").nth(1).unwrap_or("");
    let host = after.split('/').next().unwrap_or("");
    if src.starts_with('/') {
        return format!("{scheme}://{host}{src}");
    }
    let dir = base.split(['?', '#']).next().unwrap_or(base);
    let dir = &dir[..dir.rfind('/').map_or(dir.len(), |i| i + 1)];
    format!("{dir}{src}")
}

/// The saved, already-resolved video for the home page.
pub fn saved_path() -> PathBuf {
    crate::config::path().with_file_name("home-video")
}

/// The home page's HTML with the video filled in. `video` is a resolved YouTube or file
/// link (never a page link), or None for the empty state.
pub fn html(video: Option<&str>) -> String {
    let data = match video.and_then(classify) {
        Some(Source::YouTube(id)) => format!("{{\"kind\":\"youtube\",\"id\":{}}}", js_string(&id)),
        Some(Source::File(src)) => format!("{{\"kind\":\"file\",\"src\":{}}}", js_string(&src)),
        _ => "null".to_string(),
    };
    include_str!("home.html").replace("__GENZ_VIDEO__", &data)
}

/// A JavaScript string literal that is safe inside a <script> tag.
pub fn js_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '<' => out.push_str("\\u003c"), // so "</script>" can't end the script
            '>' => out.push_str("\\u003e"),
            '&' => out.push_str("\\u0026"),
            '\u{2028}' => out.push_str("\\u2028"),
            '\u{2029}' => out.push_str("\\u2029"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn youtube_links() {
        let id = Some(Source::YouTube("dQw4w9WgXcQ".into()));
        assert_eq!(classify("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10s"), id);
        assert_eq!(classify("https://youtu.be/dQw4w9WgXcQ?si=abc"), id);
        assert_eq!(classify("https://youtube.com/shorts/dQw4w9WgXcQ"), id);
        assert_eq!(classify("https://m.youtube.com/watch?feature=x&v=dQw4w9WgXcQ"), id);
        // Not a video ID: treated as an ordinary page.
        assert!(matches!(classify("https://www.youtube.com/@channel"), Some(Source::Page(_))));
    }

    #[test]
    fn files_pages_and_junk() {
        assert_eq!(classify("https://x.com/a/clip.MP4?token=1"), Some(Source::File("https://x.com/a/clip.MP4?token=1".into())));
        assert!(matches!(classify("https://moewalls.com/games/spider-man/"), Some(Source::Page(_))));
        assert_eq!(classify("hello world"), None);
        assert_eq!(classify("javascript:alert(1)"), None);
        assert_eq!(classify("file:///etc/passwd"), None);
    }

    #[test]
    fn finds_moewalls_style_video() {
        // The real page has image <source srcset> tags before the video one.
        let html = r#"<picture><source media="(min-width: 1025px)" srcset="/logo.png 2x"></picture>
            <video autoplay loop><source src="/wp-content/uploads/preview/2024/spiderman-preview.webm" label="" type="video/mp4" /></video>"#;
        assert_eq!(
            video_in_page(html, "https://moewalls.com/games/spider-man-marvel-rivals-live-wallpaper/").as_deref(),
            Some("https://moewalls.com/wp-content/uploads/preview/2024/spiderman-preview.webm")
        );
    }

    #[test]
    fn finds_video_src_og_video_and_relative_paths() {
        assert_eq!(
            video_in_page("<VIDEO SRC='clips/a.mp4'>", "https://site.test/walls/page.html").as_deref(),
            Some("https://site.test/walls/clips/a.mp4")
        );
        assert_eq!(
            video_in_page(r#"<meta property="og:video" content="//cdn.test/v.mp4?a=1&amp;b=2">"#, "https://site.test/").as_deref(),
            Some("https://cdn.test/v.mp4?a=1&b=2")
        );
        assert_eq!(video_in_page("<img src='a.png'><source src='b.png'>", "https://x.test/"), None);
    }

    #[test]
    fn html_embeds_data_safely() {
        let page = html(Some("https://x.test/a.mp4?q=</script><script>alert(1)"));
        assert!(page.contains(r#""kind":"file""#));
        assert!(!page.contains("</script><script>alert"));
        assert!(html(None).contains("const VIDEO = null"));
        assert!(html(Some("https://youtu.be/dQw4w9WgXcQ")).contains(r#""id":"dQw4w9WgXcQ""#));
        // A page link is never embedded: only resolved videos are.
        assert!(html(Some("https://moewalls.com/x/")).contains("const VIDEO = null"));
    }
}
