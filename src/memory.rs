//! Memory readings and the rules for suspending tabs and alerting.
//! The rules are pure functions so `cargo test` can check them.

use std::time::Duration;

const MB: u64 = 1024 * 1024;

/// A process's "physical footprint" in bytes: the number Activity Monitor shows in its
/// Memory column. None if the process is gone or isn't ours.
pub fn footprint(pid: i32) -> Option<u64> {
    // rusage_info_v4 is a plain C struct of numbers, so all-zero bytes are a valid value.
    // unsafe: `zeroed` is only safe for types where all-zero is valid, which is true here.
    let mut info: libc::rusage_info_v4 = unsafe { std::mem::zeroed() };
    // proc_pid_rusage: a macOS system call (part of libproc in libSystem) that fills
    // `info` with resource usage for process `pid`. It works for our own WebKit
    // processes because they run as the same user.
    // unsafe: a C function; we pass a pointer to a struct of the exact type and size
    // the flavor RUSAGE_INFO_V4 promises to write.
    let rc = unsafe {
        libc::proc_pid_rusage(pid, libc::RUSAGE_INFO_V4, (&raw mut info).cast::<libc::rusage_info_t>())
    };
    (rc == 0).then_some(info.ri_phys_footprint)
}

/// The memory of a process and everything it started (a shell and, say, the dev
/// server running in it). The process tree comes from one `ps` call.
pub fn tree_footprint(root: i32) -> u64 {
    let out = std::process::Command::new("/bin/ps").args(["-A", "-o", "pid=,ppid="]).output();
    let table = out.map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    family(&table, root).into_iter().filter_map(footprint).sum()
}

/// `root` and all its descendants, from `ps` lines of "pid ppid".
fn family(table: &str, root: i32) -> Vec<i32> {
    let pairs: Vec<(i32, i32)> = table
        .lines()
        .filter_map(|l| {
            let mut parts = l.split_whitespace().map(|n| n.parse().ok());
            Some((parts.next()??, parts.next()??))
        })
        .collect();
    let mut found = vec![root];
    let mut i = 0;
    while i < found.len() {
        let parent = found[i];
        found.extend(pairs.iter().filter(|(_, pp)| *pp == parent).map(|(p, _)| *p));
        i += 1;
    }
    found
}

/// Footprint of the browser's own process (the Rust app, not its WebKit processes).
pub fn own_footprint() -> u64 {
    footprint(std::process::id() as i32).unwrap_or(0)
}

// macOS's allocator (libSystem, always linked).
unsafe extern "C" {
    fn malloc_zone_pressure_relief(zone: *mut std::ffi::c_void, goal: usize) -> usize;
}

/// Hands memory this process freed back to macOS. The allocator keeps freed pages for
/// reuse, and they still count against the app: loading uBlock's filter lists briefly
/// needs a couple of hundred MB in WebKit's code here, which stayed held after it was
/// freed. Cheap (it only walks the allocator's free lists); run once a minute.
pub fn give_back_freed() {
    // unsafe: a null zone means "every zone"; a goal of 0 means "as much as possible".
    unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
}

pub fn megabytes(bytes: u64) -> u64 {
    bytes / MB
}

/// "312 MB", "1.4 GB".
pub fn format(bytes: u64) -> String {
    if bytes >= 1024 * MB {
        format!("{:.1} GB", bytes as f64 / (1024 * MB) as f64)
    } else {
        format!("{} MB", bytes / MB)
    }
}

/// "now", "4m", "2h".
pub fn format_idle(idle: Duration) -> String {
    match idle.as_secs() / 60 {
        0 => "now".into(),
        m if m < 60 => format!("{m}m"),
        m => format!("{}h", m / 60),
    }
}

/// Settings clamp: the idle time must stay between 5 and 60 minutes.
pub fn idle_limit(minutes: u64) -> Duration {
    Duration::from_secs(minutes.clamp(5, 60) * 60)
}

/// Should the high-memory toast fire for a background tab using `mb`?
/// After *Ignore* at `ignored_at` MB it stays quiet until the tab doubles that.
pub fn alert_due(mb: u64, limit_mb: u64, ignored_at: Option<u64>) -> bool {
    mb > limit_mb && ignored_at.is_none_or(|ignored| mb >= ignored * 2)
}

/// Does `url`'s host match an entry of the never-suspend list (that host or a subdomain)?
pub fn never_suspend(url: &str, sites: &[String]) -> bool {
    let host = url.split("://").nth(1).unwrap_or("").split(['/', ':', '?', '#']).next().unwrap_or("");
    sites.iter().any(|site| host == site || host.ends_with(&format!(".{site}")))
}

/// Run in a page before auto-suspending it. Returns true when suspending would lose
/// something: audio or video playing, or form text typed but not sent.
// shortcut: checks the top page only, not iframes; upgrade if an embedded editor loses text.
pub const BUSY_CHECK_JS: &str = r#"(() => {
  const playing = [...document.querySelectorAll('video, audio')].some(m => !m.paused && !m.ended);
  const fields = document.querySelectorAll('textarea, input:not([type=hidden]):not([type=checkbox]):not([type=radio]):not([type=submit]):not([type=button])');
  const typed = [...fields].some(f => f.value && f.value !== f.defaultValue);
  const editing = document.activeElement && document.activeElement.isContentEditable
    && document.activeElement.textContent.trim() !== '';
  return playing || typed || editing;
})()"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn our_own_footprint_is_readable() {
        let bytes = own_footprint();
        assert!(bytes > MB, "footprint was {bytes}");
        assert_eq!(footprint(-1), None);
    }

    #[test]
    fn family_finds_children_and_grandchildren() {
        let table = " 10 1\n 11 10\n 12 11\n 13 1\n 14 10\n";
        let mut found = family(table, 10);
        found.sort();
        assert_eq!(found, vec![10, 11, 12, 14]);
    }

    #[test]
    fn formats() {
        assert_eq!(format(312 * MB), "312 MB");
        assert_eq!(format(1536 * MB), "1.5 GB");
        assert_eq!(format_idle(Duration::from_secs(30)), "now");
        assert_eq!(format_idle(Duration::from_secs(4 * 60 + 5)), "4m");
        assert_eq!(format_idle(Duration::from_secs(3 * 3600)), "3h");
    }

    #[test]
    fn idle_limit_is_clamped() {
        assert_eq!(idle_limit(1), Duration::from_secs(5 * 60));
        assert_eq!(idle_limit(10), Duration::from_secs(10 * 60));
        assert_eq!(idle_limit(500), Duration::from_secs(60 * 60));
    }

    #[test]
    fn alert_rules() {
        assert!(!alert_due(400, 500, None));
        assert!(alert_due(600, 500, None));
        assert!(!alert_due(900, 500, Some(600))); // ignored, not doubled yet
        assert!(alert_due(1200, 500, Some(600))); // doubled
    }

    #[test]
    fn never_suspend_matches_host_and_subdomains() {
        let sites = vec!["google.com".to_string(), "localhost".to_string()];
        assert!(never_suspend("https://mail.google.com/mail/u/0", &sites));
        assert!(never_suspend("https://google.com", &sites));
        assert!(never_suspend("http://localhost:3000/", &sites));
        assert!(!never_suspend("https://notgoogle.com", &sites));
        assert!(!never_suspend("https://youtube.com", &sites));
    }
}
