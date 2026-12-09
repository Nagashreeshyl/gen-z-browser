//! What text typed into the command bar means: a URL to open, or a search.
//! Pure functions with no macOS calls, so they're tested with `cargo test`.

use std::collections::BTreeMap;

/// Turns command-bar text into the URL to load. `search` is a template where `{q}`
/// is replaced by the URL-encoded text; `slash` maps command names to templates.
/// Returns None for empty input.
pub fn resolve(text: &str, search: &str, slash: &BTreeMap<String, String>) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    // "/yt lofi beats" → the `yt` template with "lofi beats". An unknown command is
    // just searched as typed.
    if let Some(command) = text.strip_prefix('/') {
        let (name, rest) = command.split_once(char::is_whitespace).unwrap_or((command, ""));
        if let Some(template) = slash.get(name) {
            return Some(template.replace("{q}", &encode(rest.trim())));
        }
    }
    Some(if text.contains("://") || text.starts_with("about:") {
        text.to_string()
    } else if looks_like_host(text) {
        // Local addresses rarely have TLS; everything else defaults to https.
        let scheme = if is_local(text) { "http" } else { "https" };
        format!("{scheme}://{text}")
    } else {
        search.replace("{q}", &encode(text))
    })
}

/// `{q}` template for the `search` config value: a known engine name or a custom template.
pub fn search_template(engine: &str) -> &str {
    match engine {
        "google" => "https://www.google.com/search?q={q}",
        "duckduckgo" => "https://duckduckgo.com/?q={q}",
        custom => custom,
    }
}

/// `github.com`, `docs.rs/serde`, `localhost:3000`, `192.168.1.1` yes; `rust book`, `hello` no.
fn looks_like_host(text: &str) -> bool {
    if text.contains(char::is_whitespace) {
        return false;
    }
    let host = text.split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit_once(':').map_or(host, |(h, port)| {
        if port.chars().all(|c| c.is_ascii_digit()) { h } else { host }
    });
    if host == "localhost" || host.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    // A dotted name whose last part (the TLD) is 2+ letters.
    host.rsplit_once('.').is_some_and(|(name, tld)| {
        !name.is_empty() && tld.len() >= 2 && tld.chars().all(|c| c.is_ascii_alphabetic())
    })
}

fn is_local(text: &str) -> bool {
    text.starts_with("localhost") || text.starts_with("127.") || text.starts_with("192.168.")
}

/// Percent-encodes everything except unreserved URL characters (RFC 3986), spaces as %20.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const DDG: &str = "https://duckduckgo.com/?q={q}";

    fn slash() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("yt".to_string(), "https://www.youtube.com/results?search_query={q}".to_string()),
            ("cl".to_string(), "https://claude.ai/new?q={q}".to_string()),
        ])
    }

    fn r(text: &str) -> String {
        resolve(text, DDG, &slash()).unwrap()
    }

    #[test]
    fn domains_open_over_https() {
        assert_eq!(r("github.com"), "https://github.com");
        assert_eq!(r("docs.rs/serde"), "https://docs.rs/serde");
        assert_eq!(r("  example.co.uk?a=1 "), "https://example.co.uk?a=1");
    }

    #[test]
    fn full_urls_are_kept() {
        assert_eq!(r("http://example.com"), "http://example.com");
        assert_eq!(r("about:blank"), "about:blank");
    }

    #[test]
    fn local_addresses_use_http() {
        assert_eq!(r("localhost:3000"), "http://localhost:3000");
        assert_eq!(r("localhost"), "http://localhost");
        assert_eq!(r("127.0.0.1:8080/x"), "http://127.0.0.1:8080/x");
    }

    #[test]
    fn plain_text_searches() {
        assert_eq!(r("rust book"), "https://duckduckgo.com/?q=rust%20book");
        assert_eq!(r("hello"), "https://duckduckgo.com/?q=hello");
        assert_eq!(r("node.js vs deno"), "https://duckduckgo.com/?q=node.js%20vs%20deno");
        assert_eq!(r("v1.2"), "https://duckduckgo.com/?q=v1.2");
        assert_eq!(r("c++ & rust?"), "https://duckduckgo.com/?q=c%2B%2B%20%26%20rust%3F");
    }

    #[test]
    fn slash_commands_fill_their_template() {
        assert_eq!(r("/yt lofi beats"), "https://www.youtube.com/results?search_query=lofi%20beats");
        assert_eq!(r("/cl  explain  rust lifetimes "), "https://claude.ai/new?q=explain%20%20rust%20lifetimes");
        assert_eq!(r("/yt"), "https://www.youtube.com/results?search_query=");
    }

    #[test]
    fn unknown_slash_command_is_searched() {
        assert_eq!(r("/nope hi"), "https://duckduckgo.com/?q=%2Fnope%20hi");
    }

    #[test]
    fn empty_input_does_nothing() {
        assert_eq!(resolve("   ", DDG, &slash()), None);
    }

    #[test]
    fn engines() {
        assert_eq!(search_template("google"), "https://www.google.com/search?q={q}");
        assert_eq!(search_template("https://x.test/?s={q}"), "https://x.test/?s={q}");
        assert_eq!(resolve("ü", search_template("google"), &slash()).unwrap(), "https://www.google.com/search?q=%C3%BC");
    }
}
