//! The password manager: website logins saved in the macOS Keychain.
//!
//! When you sign in somewhere, Gen Z offers to save the login. The password goes into
//! the encrypted password file (see vault.rs); ⌘⇧L fills it in next time. Versions
//! before 1.3 kept each one as a Keychain "Internet password": those are read once
//! more and moved into the file the first time they're used. Which sites have logins is listed in
//! ~/.config/genz/passwords.tsv (site and username only, never the password).
//!
//! Apple's Passwords app shows iCloud Keychain items, which only apps signed with an
//! Apple Developer account may write, so these logins live in your Mac's own Keychain.

use security_framework::passwords;
// The enums that say "website (https), HTML form login" to the Keychain.
use security_framework_sys::keychain::{SecAuthenticationType, SecProtocolType};

/// A saved login: the site (e.g. "github.com") and the username or email.
#[derive(Clone, Debug, PartialEq)]
pub struct Login {
    pub site: String,
    pub user: String,
}

fn file() -> std::path::PathBuf {
    crate::store::dir().join("passwords.tsv")
}

pub fn list() -> Vec<Login> {
    parse(&std::fs::read_to_string(file()).unwrap_or_default())
}

fn parse(text: &str) -> Vec<Login> {
    text.lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(site, user)| Login { site: site.to_string(), user: user.to_string() })
        .collect()
}

/// The site a login belongs to: the host without "www.", so www.x.com and x.com share.
pub fn site_of(host: &str) -> String {
    host.to_lowercase().trim_start_matches("www.").to_string()
}

/// Logins for this host (also counting its parent site, e.g. accounts.x.com → x.com).
pub fn for_host(host: &str) -> Vec<Login> {
    let host = site_of(host);
    list().into_iter().filter(|l| host == l.site || host.ends_with(&format!(".{}", l.site))).collect()
}

fn name(login: &Login) -> String {
    format!("site\t{}\t{}", login.site, login.user)
}

pub fn get(login: &Login) -> Option<String> {
    if let Some(p) = crate::vault::get(&name(login)) {
        return Some(p);
    }
    // Saved by an older version: read it from the Keychain this one last time.
    let bytes = passwords::get_internet_password(
        &login.site, None, &login.user, "", None, SecProtocolType::HTTPS, SecAuthenticationType::HTMLForm,
    )
    .ok()?;
    let p = String::from_utf8(bytes).ok()?;
    let _ = crate::vault::set(&name(login), Some(&p));
    Some(p)
}

/// Saves (or updates) a login.
pub fn save(login: &Login, password: &str) -> Result<(), String> {
    crate::vault::set(&name(login), Some(password))?;
    let mut all = list();
    if !all.contains(login) {
        all.push(login.clone());
    }
    write(&all)
}

pub fn remove(login: &Login) -> Result<(), String> {
    crate::vault::set(&name(login), None)?;
    // An older version's Keychain copy, if any (macOS may ask once to delete it).
    let _ = passwords::delete_internet_password(
        &login.site, None, &login.user, "", None, SecProtocolType::HTTPS, SecAuthenticationType::HTMLForm,
    );
    let all: Vec<Login> = list().into_iter().filter(|l| l != login).collect();
    write(&all)
}

fn write(all: &[Login]) -> Result<(), String> {
    let text: String = all.iter().map(|l| format!("{}\t{}\n", l.site, l.user)).collect();
    std::fs::create_dir_all(crate::store::dir())
        .and_then(|()| std::fs::write(file(), text))
        .map_err(|e| format!("Couldn't save the password list: {e}"))
}

/// Splits CSV text into rows of fields: commas between fields, double quotes around
/// fields that hold commas, quotes ("" inside) or line breaks.
fn csv(text: &str) -> Vec<Vec<String>> {
    let (mut rows, mut row, mut field) = (Vec::new(), Vec::new(), String::new());
    let mut chars = text.trim_start_matches('\u{feff}').chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                field.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => row.push(std::mem::take(&mut field)),
            ('\r', false) => {}
            ('\n', false) => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

/// The logins in a password export: Apple's Passwords app and Safari write
/// Title,URL,Username,Password,…; Google Password Manager writes name,url,username,
/// password,…. Columns are found by their header, so either works. Rows without a web
/// address (Android apps) or without a password are skipped.
pub fn parse_export(text: &str) -> Result<Vec<(Login, String)>, String> {
    let rows = csv(text);
    let header: Vec<String> = rows.first().ok_or("That file is empty")?.iter().map(|h| h.trim().to_lowercase()).collect();
    let col = |names: &[&str]| header.iter().position(|h| names.contains(&h.as_str()));
    let (Some(url), Some(user), Some(pass)) = (col(&["url", "website", "login_uri"]), col(&["username", "login_username"]), col(&["password", "login_password"])) else {
        return Err("That doesn't look like a password export (it needs url, username and password columns)".into());
    };
    Ok(rows
        .iter()
        .skip(1)
        .filter_map(|r| {
            let address = r.get(url)?.trim();
            let rest = address.strip_prefix("https://").or_else(|| address.strip_prefix("http://"))?;
            let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?.split(':').next()?;
            let password = r.get(pass)?;
            (!host.is_empty() && !password.is_empty())
                .then(|| (Login { site: site_of(host), user: r.get(user).map_or("", |u| u.trim()).to_string() }, password.clone()))
        })
        .collect())
}

/// Saves imported logins: (how many were new, how many updated a saved one).
pub fn import(logins: &[(Login, String)]) -> Result<(usize, usize), String> {
    crate::vault::set_many(&logins.iter().map(|(l, p)| (name(l), p.clone())).collect::<Vec<_>>())?;
    let mut all = list();
    let before = all.len();
    for (login, _) in logins {
        if !all.contains(login) {
            all.push(login.clone());
        }
    }
    let added = all.len() - before;
    write(&all)?;
    Ok((added, logins.len() - added))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_apple_and_google_exports() {
        let apple = "\u{feff}Title,URL,Username,Password,Notes,OTPAuth\r\nGitHub,https://github.com/login,me@x.com,\"p,a\"\"ss\",\"two\nlines\",\nApp,,u,p,,\n";
        let got = parse_export(apple).unwrap();
        assert_eq!(got, vec![(Login { site: "github.com".into(), user: "me@x.com".into() }, "p,a\"ss".into())]);
        let google = "name,url,username,password,note\nx.com,https://www.x.com:8443/a?b,bob,pw,\nApp,android://h@com.app/,a,b,\n";
        let got = parse_export(google).unwrap();
        assert_eq!(got, vec![(Login { site: "x.com".into(), user: "bob".into() }, "pw".into())]);
        assert!(parse_export("a,b\n1,2\n").is_err());
    }

    #[test]
    fn sites_match_their_subdomains() {
        assert_eq!(site_of("WWW.GitHub.com"), "github.com");
        assert_eq!(parse("github.com\tme@x.com\nbad line\n"), vec![Login { site: "github.com".into(), user: "me@x.com".into() }]);
        // for_host's rule, checked without touching the real file:
        let l = Login { site: "x.com".into(), user: "u".into() };
        let matches = |host: &str| site_of(host) == l.site || site_of(host).ends_with(&format!(".{}", l.site));
        assert!(matches("accounts.x.com") && matches("www.x.com") && !matches("notx.com"));
    }
}
