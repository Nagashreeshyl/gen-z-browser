//! Saved sign-in accounts for quick sign-in (⌘⇧L).
//!
//! The email addresses are listed in ~/.config/genz/accounts.txt. The passwords are
//! never written to a file: they go into the macOS Keychain, the encrypted store
//! Safari and Mail use, unlocked by your Mac login.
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
    passwords::set_generic_password(SERVICE, email, password.as_bytes())
        .map_err(|e| format!("The Keychain didn't save it: {e}"))?;
    let mut all = list();
    if !all.iter().any(|e| e == email) {
        all.push(email.to_string());
    }
    write(&all)
}

pub fn remove(email: &str) -> Result<(), String> {
    // The Keychain item may already be gone (deleted in Keychain Access): fine.
    let _ = passwords::delete_generic_password(SERVICE, email);
    let all: Vec<String> = list().into_iter().filter(|e| e != email).collect();
    write(&all)
}

/// The password for a saved email. macOS may ask you to allow it the first time
/// after Gen Z is updated.
pub fn password(email: &str) -> Option<String> {
    let bytes = passwords::get_generic_password(SERVICE, email).ok()?;
    String::from_utf8(bytes).ok()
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
