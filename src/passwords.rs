//! The password manager: website logins saved in the macOS Keychain.
//!
//! When you sign in somewhere, Gen Z offers to save the login. It's stored as an
//! "Internet password" for that site, the same kind of Keychain item Safari used
//! before iCloud Keychain, so you can see and edit it in the Keychain Access app. ⌘⇧L
//! fills it in next time. Which sites have logins is listed in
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

pub fn get(login: &Login) -> Option<String> {
    let bytes = passwords::get_internet_password(
        &login.site, None, &login.user, "", None, SecProtocolType::HTTPS, SecAuthenticationType::HTMLForm,
    )
    .ok()?;
    String::from_utf8(bytes).ok()
}

/// Saves (or updates) a login.
pub fn save(login: &Login, password: &str) -> Result<(), String> {
    passwords::set_internet_password(
        &login.site, None, &login.user, "", None, SecProtocolType::HTTPS, SecAuthenticationType::HTMLForm,
        password.as_bytes(),
    )
    .map_err(|e| format!("The Keychain didn't save it: {e}"))?;
    let mut all = list();
    if !all.contains(login) {
        all.push(login.clone());
    }
    write(&all)
}

pub fn remove(login: &Login) -> Result<(), String> {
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

#[cfg(test)]
mod tests {
    use super::*;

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
