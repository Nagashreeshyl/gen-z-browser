//! The password file: every saved login and account in one encrypted file,
//! ~/.config/genz/passwords.vault.
//!
//! Why not one Keychain item per password? macOS lets only the app that saved an item
//! read it without asking, and it recognises "the same app" by an Apple-issued
//! signature, which Gen Z doesn't have. So after every update macOS asked once per
//! saved password. Now the Keychain holds a single item, the file's key, so an update
//! asks once ("Always Allow" covers every site), and the key is read once per launch.
//!
//! The file is a JSON map { "kind\tname": "password" }, encrypted with
//! ChaCha20-Poly1305: a 12-byte random nonce, then the ciphertext. Poly1305 also
//! detects any change to the file, so a damaged file is refused rather than misread.

use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{ChaCha20Poly1305, Key, Nonce};
use security_framework::passwords;
use security_framework::random::SecRandom;
use std::collections::BTreeMap;
use std::sync::OnceLock;

const SERVICE: &str = "Gen Z Browser";
const KEY_ACCOUNT: &str = "Password file key";

fn file() -> std::path::PathBuf {
    crate::store::dir().join("passwords.vault")
}

fn random<const N: usize>() -> Result<[u8; N], String> {
    let mut bytes = [0u8; N];
    SecRandom::default().copy_bytes(&mut bytes).map_err(|e| format!("No random numbers: {e}"))?;
    Ok(bytes)
}

/// The file's key, read from the Keychain once per launch (or made the first time).
fn key() -> Result<[u8; 32], String> {
    static KEY: OnceLock<[u8; 32]> = OnceLock::new();
    if let Some(k) = KEY.get() {
        return Ok(*k);
    }
    // Tests: a key in hex instead of the Keychain, so they never show a dialog.
    let key = if let Ok(hex) = std::env::var("GENZ_TEST_KEY") {
        let mut k = [0u8; 32];
        for (i, b) in k.iter_mut().enumerate() {
            *b = u8::from_str_radix(hex.get(i * 2..i * 2 + 2).unwrap_or("00"), 16).unwrap_or(0);
        }
        k
    } else {
        match passwords::get_generic_password(SERVICE, KEY_ACCOUNT) {
            Ok(bytes) => bytes.try_into().map_err(|_| "The password file's key is damaged".to_string())?,
            // Only when there's truly no key yet: never replace one we just couldn't read
            // (you pressed Deny), or the file would be lost.
            Err(e) if e.code() == security_framework_sys::base::errSecItemNotFound => {
                let k = random::<32>()?;
                passwords::set_generic_password(SERVICE, KEY_ACCOUNT, &k).map_err(|e| format!("The Keychain didn't save the key: {e}"))?;
                k
            }
            Err(_) => return Err("Gen Z wasn't allowed to open your passwords".into()),
        }
    };
    Ok(*KEY.get_or_init(|| key))
}

fn cipher() -> Result<ChaCha20Poly1305, String> {
    Ok(ChaCha20Poly1305::new(Key::from_slice(&key()?)))
}

fn load() -> Result<BTreeMap<String, String>, String> {
    let Ok(bytes) = std::fs::read(file()) else { return Ok(BTreeMap::new()) };
    if bytes.len() < 12 {
        return Err("The password file is damaged".into());
    }
    let (nonce, sealed) = bytes.split_at(12);
    let plain = cipher()?.decrypt(Nonce::from_slice(nonce), sealed).map_err(|_| "The password file is damaged or its key changed".to_string())?;
    serde_json::from_slice(&plain).map_err(|_| "The password file is damaged".into())
}

fn store(map: &BTreeMap<String, String>) -> Result<(), String> {
    let nonce = random::<12>()?;
    let plain = serde_json::to_vec(map).map_err(|e| e.to_string())?;
    let sealed = cipher()?.encrypt(Nonce::from_slice(&nonce), plain.as_slice()).map_err(|_| "Couldn't encrypt".to_string())?;
    let mut bytes = nonce.to_vec();
    bytes.extend(sealed);
    // Write a new file, then rename it over the old one, so a crash mid-write can't
    // leave half a file.
    let tmp = file().with_extension("vault.new");
    std::fs::create_dir_all(crate::store::dir())
        .and_then(|()| std::fs::write(&tmp, bytes))
        .and_then(|()| std::fs::rename(&tmp, file()))
        .map_err(|e| format!("Couldn't save the password file: {e}"))
}

pub fn get(name: &str) -> Option<String> {
    load().ok()?.remove(name)
}

/// Saves a password, or removes it with None.
pub fn set(name: &str, password: Option<&str>) -> Result<(), String> {
    let mut map = load()?;
    match password {
        Some(p) => map.insert(name.to_string(), p.to_string()),
        None => map.remove(name),
    };
    store(&map)
}

/// Saves many passwords with one read and one write of the file (for imports).
pub fn set_many(entries: &[(String, String)]) -> Result<(), String> {
    let mut map = load()?;
    for (name, password) in entries {
        map.insert(name.clone(), password.clone());
    }
    store(&map)
}

/// The key WebKit uses to protect encryption keys that sites store (WhatsApp Web does).
/// WebKit would keep it in the Keychain itself and ask for it after every update, and
/// again on each read if you click Allow rather than Always Allow. Gen Z hands it over
/// from this file instead (see `web_crypto_key` in browser.rs). The first time, the key
/// WebKit already made is copied over, so sites stay signed in.
pub fn web_crypto_key() -> Option<Vec<u8>> {
    static WEB_KEY: OnceLock<Vec<u8>> = OnceLock::new();
    if let Some(k) = WEB_KEY.get() {
        return Some(k.clone());
    }
    const NAME: &str = "webcrypto";
    let key = match get(NAME).and_then(|hex| unhex(&hex)) {
        Some(k) => k,
        None => {
            let k = old_web_crypto_key().map_or_else(|| random::<16>().map(|r| r.to_vec()), Ok).ok()?;
            set(NAME, Some(&k.iter().map(|b| format!("{b:02x}")).collect::<String>())).ok()?;
            k
        }
    };
    Some(WEB_KEY.get_or_init(|| key).clone())
}

/// The master key WebKit saved before Gen Z 1.3 ("Gen Z WebCrypto Master Key"),
/// stored as base64 text. macOS may ask one last time to read it.
fn old_web_crypto_key() -> Option<Vec<u8>> {
    // Tests never read the real Keychain.
    if std::env::var_os("GENZ_TEST_KEY").is_some() {
        return None;
    }
    use security_framework::item::{ItemClass, ItemSearchOptions, SearchResult};
    let found = ItemSearchOptions::new()
        .class(ItemClass::generic_password())
        .account("com.apple.WebKit.WebCrypto.master+local.genz.browser")
        .load_data(true)
        .search()
        .ok()?;
    let Some(SearchResult::Data(data)) = found.into_iter().next() else { return None };
    let text = String::from_utf8(data).ok()?;
    let ns = objc2_foundation::NSData::initWithBase64EncodedString_options(
        <objc2_foundation::NSData as objc2::AnyThread>::alloc(),
        &objc2_foundation::NSString::from_str(text.trim()),
        objc2_foundation::NSDataBase64DecodingOptions(0),
    )?;
    Some(ns.to_vec())
}

fn unhex(hex: &str) -> Option<Vec<u8>> {
    (0..hex.len()).step_by(2).map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_reads_and_refuses_a_changed_file() {
        let dir = std::env::temp_dir().join(format!("genz-vault-{}", std::process::id()));
        // SAFETY of set_var: this is the only test that sets these variables.
        unsafe {
            std::env::set_var("GENZ_DIR", &dir);
            std::env::set_var("GENZ_TEST_KEY", "11".repeat(32));
        }
        set("site\tx.com\tme", Some("secret")).unwrap();
        assert_eq!(get("site\tx.com\tme").as_deref(), Some("secret"));
        let bytes = std::fs::read(file()).unwrap();
        assert!(!bytes.windows(6).any(|w| w == b"secret"), "the file must not hold the password in plain text");
        set("site\tx.com\tme", None).unwrap();
        assert_eq!(get("site\tx.com\tme"), None);
        set("a", Some("b")).unwrap();
        let mut bytes = std::fs::read(file()).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        std::fs::write(file(), bytes).unwrap();
        assert!(load().is_err());
        assert_eq!(unhex("00ff10"), Some(vec![0, 255, 16]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
