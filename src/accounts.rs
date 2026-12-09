//! Saved sign-in accounts for quick sign-in (⌘⇧L).
//!
//! The email addresses are listed in ~/.config/genz/accounts.txt. The passwords go in
//! the encrypted password file (vault.rs), whose key is in the macOS Keychain.
//!
//! New crate: security-framework, Rust bindings to Apple's Security framework (the
//! Keychain). It's a thin layer over a system library, so it adds almost nothing to
//! memory; it only runs when you save an account or sign in.

use security_framework::passwords;

/// The Keychain groups our passwords under this name (shown in Keychain Access).
const SERVICE: &str = "Gen Z Browser";

fn file() -> std::path::PathBuf {
    crate::store::dir().join("accounts.txt")
}

/// Saved email addresses, in the order they were added.
pub fn list() -> Vec<String> {
    parse(&std::fs::read_to_string(file()).unwrap_or_default())
}

fn parse(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}

/// A rough check, enough to catch typos: something@something.something, no spaces.
pub fn looks_like_email(email: &str) -> bool {
    let Some((name, domain)) = email.split_once('@') else { return false };
    !name.is_empty() && domain.contains('.') && !domain.starts_with('.') && !domain.ends_with('.') && !email.contains(char::is_whitespace)
}

/// Saves an account, or changes the password of one already saved.
pub fn add(email: &str, password: &str) -> Result<(), String> {
    let email = email.trim();
    if !looks_like_email(email) {
        return Err("That doesn't look like an email address.".into());
    }
    if password.is_empty() {
        return Err("Type the password for this account.".into());
    }
    crate::vault::set(&format!("account\t{email}"), Some(password))?;
    let mut all = list();
    if !all.iter().any(|e| e == email) {
        all.push(email.to_string());
    }
    write(&all)
}

pub fn remove(email: &str) -> Result<(), String> {
    crate::vault::set(&format!("account\t{email}"), None)?;
    // An older version's Keychain copy, if any: may already be gone, which is fine.
    let _ = passwords::delete_generic_password(SERVICE, email);
    let all: Vec<String> = list().into_iter().filter(|e| e != email).collect();
    write(&all)
}

/// The password for a saved email. One saved by a version before 1.3 is read from
/// the Keychain once more and moved into the password file.
pub fn password(email: &str) -> Option<String> {
    let name = format!("account\t{email}");
    if let Some(p) = crate::vault::get(&name) {
        return Some(p);
    }
    let p = String::from_utf8(passwords::get_generic_password(SERVICE, email).ok()?).ok()?;
    let _ = crate::vault::set(&name, Some(&p));
    Some(p)
}

fn write(all: &[String]) -> Result<(), String> {
    let mut text = all.join("\n");
    text.push('\n');
    std::fs::create_dir_all(crate::store::dir())
        .and_then(|()| std::fs::write(file(), text))
        .map_err(|e| format!("Couldn't save the account list: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emails_are_checked_and_listed() {
        assert!(looks_like_email("me@example.com"));
        assert!(!looks_like_email("me@example"));
        assert!(!looks_like_email("me example@x.com"));
        assert!(!looks_like_email("@x.com"));
        assert_eq!(parse("a@x.com\n\n b@y.org \n"), vec!["a@x.com", "b@y.org"]);
    }
}
