//! Terminal tabs: your login shell (zsh) running on a pseudo-terminal, drawn by
//! xterm.js in a web view (term.html).
//!
//! - A pseudo-terminal ("pty") is a pair of connected ends that macOS gives a shell so
//!   it believes it's talking to a real terminal: it gets colours, line editing and
//!   Ctrl+C. We hold one end; the shell holds the other.
//! - The `portable-pty` crate opens the pty and starts the shell on it. It's small
//!   and only does that; it costs no memory until a terminal is opened.
//! - A background thread reads what the shell prints. It saves the bytes and asks
//!   the main thread to draw them, so idle terminals cost no CPU (no timers).
//! - The shell keeps running when its tab is off screen, or in a space you're not in:
//!   output is kept and drawn when you come back.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use portable_pty::{Child, CommandBuilder, MasterPty, PtySize, native_pty_system};

/// A terminal tab's address. What follows is the folder it starts in, so a terminal
/// tab saved in the session reopens in the same folder.
pub const PREFIX: &str = "genz-terminal:";
/// How much past output to keep, to redraw a terminal whose view was closed.
const KEEP: usize = 1 << 20; // 1 MB

pub fn address(folder: &Path) -> String {
    format!("{PREFIX}{}", folder.display())
}

/// The folder in a terminal tab's address, or None for a web page.
pub fn folder_of(url: &str) -> Option<PathBuf> {
    url.strip_prefix(PREFIX).map(PathBuf::from)
}

pub struct Terminal {
    master: Box<dyn MasterPty + Send>,
    writer: Mutex<Box<dyn Write + Send>>,
    child: Mutex<Box<dyn Child + Send + Sync>>,
    /// Printed by the shell, not yet taken by the main thread.
    pending: Arc<Mutex<Vec<u8>>>,
    /// The main thread has been asked to take output and hasn't yet: don't ask again.
    asked: Arc<AtomicBool>,
    /// The shell has exited.
    ended: Arc<AtomicBool>,
    /// The last `KEEP` bytes of output, to redraw the screen in a new view.
    pub past: Vec<u8>,
    /// "Shell ended" has been printed.
    told_end: bool,
    /// The shell's process ID, to measure its memory and see whether it's busy.
    pub pid: Option<u32>,
}

impl Terminal {
    /// Starts your login shell in `folder`. `wake` is called (from the reading thread)
    /// when there's new output; it must get the main thread to call `take_output`.
    pub fn start(folder: &Path, wake: impl Fn() + Send + 'static) -> Result<Self, String> {
        let pty = native_pty_system()
            .openpty(PtySize { rows: 30, cols: 100, pixel_width: 0, pixel_height: 0 })
            .map_err(|e| format!("Couldn't open a terminal: {e}"))?;
        // new_default_prog runs the shell in $SHELL as a login shell, like Terminal.app,
        // so your PATH and settings from ~/.zprofile and ~/.zshrc load.
        let mut command = CommandBuilder::new_default_prog();
        command.cwd(folder);
        command.env("TERM", "xterm-256color");
        command.env("COLORTERM", "truecolor");
        command.env("TERM_PROGRAM", "GenZ");
        if std::env::var_os("LANG").is_none() {
            command.env("LANG", "en_US.UTF-8"); // apps started from Finder have no LANG
        }
        let child = pty.slave.spawn_command(command).map_err(|e| format!("Couldn't start the shell: {e}"))?;
        let pid = child.process_id();
        drop(pty.slave); // the shell holds its end; ours would keep the pty open after it exits
        let mut reader = pty.master.try_clone_reader().map_err(|e| e.to_string())?;
        let writer = pty.master.take_writer().map_err(|e| e.to_string())?;
        let pending = Arc::new(Mutex::new(Vec::new()));
        let asked = Arc::new(AtomicBool::new(false));
        let ended = Arc::new(AtomicBool::new(false));
        let (p, a, e) = (pending.clone(), asked.clone(), ended.clone());
        std::thread::Builder::new()
            .name("terminal-reader".into())
            .spawn(move || {
                let mut buf = [0u8; 16 * 1024];
                // read() waits until the shell prints; it returns 0 (or fails) when it exits.
                while let Ok(n) = reader.read(&mut buf) {
                    if n == 0 {
                        break;
                    }
                    let mut pending = p.lock().unwrap_or_else(|e| e.into_inner());
                    pending.extend_from_slice(&buf[..n]);
                    // Nobody is drawing (say, the app is busy): don't grow without end.
                    if pending.len() > 4 * KEEP {
                        let cut = pending.len() - KEEP;
                        pending.drain(..cut);
                    }
                    drop(pending);
                    if !a.swap(true, Ordering::AcqRel) {
                        wake();
                    }
                }
                e.store(true, Ordering::Release);
                if !a.swap(true, Ordering::AcqRel) {
                    wake();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(Self {
            master: pty.master,
            writer: Mutex::new(writer),
            child: Mutex::new(child),
            pending,
            asked,
            ended,
            past: Vec::new(),
            told_end: false,
            pid,
        })
    }

    /// Takes the output printed since last time, and keeps it in `past`.
    pub fn take_output(&mut self) -> Vec<u8> {
        self.asked.store(false, Ordering::Release);
        let mut new = std::mem::take(&mut *self.pending.lock().unwrap_or_else(|e| e.into_inner()));
        if self.ended() && !self.told_end {
            self.told_end = true;
            new.extend_from_slice("\r\n\x1b[2m[The shell ended. ⌘W closes this tab.]\x1b[0m\r\n".as_bytes());
        }
        self.past.extend_from_slice(&new);
        trim(&mut self.past, KEEP);
        new
    }

    /// Typing: sends the keys to the shell.
    pub fn write(&self, bytes: &[u8]) {
        let mut writer = self.writer.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writer.write_all(bytes).and_then(|()| writer.flush());
    }

    /// The view changed size: tell the shell, so programs like vim redraw to fit.
    pub fn resize(&self, cols: u16, rows: u16) {
        if cols > 0 && rows > 0 {
            let _ = self.master.resize(PtySize { rows, cols, pixel_width: 0, pixel_height: 0 });
        }
    }

    /// True when the shell is waiting at its prompt with no program running in it
    /// (the terminal's foreground process is the shell itself), so closing it loses nothing.
    pub fn at_prompt(&self) -> bool {
        let front = self.master.process_group_leader();
        self.ended() || (front.is_some() && front.map(|p| p as u32) == self.pid)
    }

    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Acquire)
    }
}

impl Drop for Terminal {
    /// Closing the tab ends the shell and everything it started.
    fn drop(&mut self) {
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        let _ = child.kill();
        let _ = child.wait(); // collects the exited shell, so it doesn't linger as a zombie
    }
}

/// Keeps the last `max` bytes, cut at a line start so the redraw doesn't begin
/// in the middle of a colour code.
fn trim(bytes: &mut Vec<u8>, max: usize) {
    if bytes.len() <= max {
        return;
    }
    let mut cut = bytes.len() - max;
    if let Some(newline) = bytes[cut..].iter().position(|&b| b == b'\n') {
        cut += newline + 1;
    }
    bytes.drain(..cut);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address_round_trip() {
        let folder = Path::new("/Users/me/projects");
        assert_eq!(folder_of(&address(folder)), Some(folder.to_path_buf()));
        assert_eq!(folder_of("https://example.com"), None);
    }

    #[test]
    fn trim_cuts_at_a_line_start() {
        let mut bytes = b"one\ntwo\nthree\n".to_vec();
        trim(&mut bytes, 9);
        assert_eq!(bytes, b"three\n");
    }

    #[test]
    fn runs_a_shell_command() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut term = Terminal::start(Path::new("/tmp"), move || {
            let _ = tx.send(());
        })
        .unwrap();
        term.write(b"echo genz-$((40+2)); exit\n");
        let mut seen = Vec::new();
        while rx.recv_timeout(std::time::Duration::from_secs(10)).is_ok() {
            seen.extend(term.take_output());
            if String::from_utf8_lossy(&seen).contains("genz-42") {
                return;
            }
        }
        panic!("no output: {}", String::from_utf8_lossy(&seen));
    }
}
