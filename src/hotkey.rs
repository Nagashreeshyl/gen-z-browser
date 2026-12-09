//! The global hotkey: one shortcut (default Ctrl+Option+Space) that brings Gen Z to the
//! front from any app, straight into the command bar.
//!
//! Menu shortcuts only work while Gen Z is the active app. For a key that works
//! everywhere, macOS still uses an old C API from the Carbon framework,
//! `RegisterEventHotKey`. Unlike a global key monitor it needs no Accessibility
//! permission, and macOS only wakes us for that one key combination, so it costs
//! nothing while idle.

use std::cell::Cell;
use std::ffi::c_void;

use crate::browser::Browser;
use crate::keys::Shortcut;

#[repr(C)]
struct EventTypeSpec {
    class: u32,
    kind: u32,
}

#[repr(C)]
struct EventHotKeyId {
    signature: u32,
    id: u32,
}

type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32;

// The Carbon functions we call. `#[link]` tells the linker to use macOS's Carbon framework.
#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(
        target: *mut c_void,
        handler: Handler,
        count: u32,
        types: *const EventTypeSpec,
        user_data: *mut c_void,
        out: *mut *mut c_void,
    ) -> i32;
    fn RegisterEventHotKey(
        key_code: u32,
        modifiers: u32,
        id: EventHotKeyId,
        target: *mut c_void,
        options: u32,
        out: *mut *mut c_void,
    ) -> i32;
    fn UnregisterEventHotKey(hotkey: *mut c_void) -> i32;
}

/// Carbon names event kinds with four letters packed into a number: 'keyb' = keyboard.
const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const HOTKEY_PRESSED: u32 = 5;
/// Carbon's modifier bits (they differ from AppKit's).
const CMD: u32 = 1 << 8;
const SHIFT: u32 = 1 << 9;
const OPTION: u32 = 1 << 11;
const CONTROL: u32 = 1 << 12;

thread_local! {
    /// The registered hotkey, so changing it in Settings can remove the old one.
    static CURRENT: Cell<*mut c_void> = const { Cell::new(std::ptr::null_mut()) };
    /// Which keys it is, for the tour and Settings to show.
    static KEYS: std::cell::RefCell<Option<Shortcut>> = const { std::cell::RefCell::new(None) };
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Carbon calls this on the main thread when the hotkey is pressed.
extern "C" fn pressed(_call: *mut c_void, _event: *mut c_void, browser: *mut c_void) -> i32 {
    // unsafe: `browser` is the pointer we registered below; Browser lives for the whole
    // app, so it's still valid, and Carbon calls us on the main thread.
    let browser = unsafe { &*(browser as *const Browser) };
    browser.summon();
    0 // "noErr": handled
}

/// Registers `shortcut` as the global hotkey (None turns it off). Returns false if the
/// key can't be used (another app already owns it, or it's not on the key map).
pub fn register(browser: &Browser, shortcut: Option<&Shortcut>) -> bool {
    // unsafe (this block): plain C calls into Carbon with valid arguments. The Browser
    // pointer stays valid because Browser is never freed.
    unsafe {
        if !INSTALLED.get() {
            let spec = EventTypeSpec { class: KEYBOARD, kind: HOTKEY_PRESSED };
            let user = browser as *const Browser as *mut c_void;
            InstallEventHandler(GetApplicationEventTarget(), pressed, 1, &spec, user, std::ptr::null_mut());
            INSTALLED.set(true);
        }
        let old = CURRENT.replace(std::ptr::null_mut());
        if !old.is_null() {
            UnregisterEventHotKey(old);
        }
        KEYS.set(shortcut.cloned());
        let Some(s) = shortcut else { return true };
        let Some(code) = key_code(&s.key) else { return false };
        let mods = [(s.cmd, CMD), (s.shift, SHIFT), (s.alt, OPTION), (s.ctrl, CONTROL)]
            .iter()
            .filter(|(on, _)| *on)
            .fold(0, |m, (_, bit)| m | bit);
        let id = EventHotKeyId { signature: u32::from_be_bytes(*b"genz"), id: 1 };
        let mut out = std::ptr::null_mut();
        let status = RegisterEventHotKey(code, mods, id, GetApplicationEventTarget(), 0, &mut out);
        CURRENT.set(out);
        status == 0
    }
}

/// The global hotkey's keys, if one is set.
pub fn current() -> Option<Shortcut> {
    KEYS.with_borrow(Clone::clone)
}

/// The key at a physical key code, as a shortcut key (the reverse of `key_code`).
pub fn key_for(code: u16) -> Option<&'static str> {
    MAP.iter().find(|(_, c)| *c == code as u32).map(|(k, _)| *k)
}

/// The physical key code for a key, on the US layout's positions (Carbon hotkeys name
/// keys by position, not by the letter printed on them).
fn key_code(key: &str) -> Option<u32> {
    MAP.iter().find(|(k, _)| *k == key).map(|(_, c)| *c)
}

const MAP: &[(&str, u32)] = &[
        ("a", 0), ("s", 1), ("d", 2), ("f", 3), ("h", 4), ("g", 5), ("z", 6), ("x", 7), ("c", 8),
        ("v", 9), ("b", 11), ("q", 12), ("w", 13), ("e", 14), ("r", 15), ("y", 16), ("t", 17),
        ("1", 18), ("2", 19), ("3", 20), ("4", 21), ("6", 22), ("5", 23), ("=", 24), ("9", 25),
        ("7", 26), ("-", 27), ("8", 28), ("0", 29), ("]", 30), ("o", 31), ("u", 32), ("[", 33),
        ("i", 34), ("p", 35), ("\r", 36), ("l", 37), ("j", 38), ("'", 39), ("k", 40), (";", 41),
        ("\\", 42), (",", 43), ("/", 44), ("n", 45), ("m", 46), (".", 47), ("\t", 48), (" ", 49),
        ("`", 50), ("\u{8}", 51), ("\u{F702}", 123), ("\u{F703}", 124), ("\u{F701}", 125),
        ("\u{F700}", 126), ("\u{F704}", 122), ("\u{F705}", 120), ("\u{F706}", 99), ("\u{F707}", 118),
        ("\u{F708}", 96), ("\u{F709}", 97), ("\u{F70A}", 98), ("\u{F70B}", 100), ("\u{F70C}", 101),
        ("\u{F70D}", 109), ("\u{F70E}", 103), ("\u{F70F}", 111),
    ];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_common_keys_have_codes() {
        let s = Shortcut::parse(crate::keys::GLOBAL_DEFAULT).unwrap();
        assert_eq!(key_code(&s.key), Some(49));
        assert_eq!(key_code(&Shortcut::parse("cmd+f12").unwrap().key), Some(111));
        assert_eq!(key_code("€"), None);
        assert_eq!(key_for(45), Some("n"));
    }
}
