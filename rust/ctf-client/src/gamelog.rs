//! The game's own log, for finding out why something did not work: `<home>/.config/ctf-remake-log.txt`, one line per event, times in UTC.
//! Never in it: passwords, login tokens, chat texts, the server's address.

use std::io::Write;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX: u64 = 512 * 1024;
static LOCK: Mutex<()> = Mutex::new(());

pub fn path() -> String { format!("{}/.config/ctf-remake-log.txt", crate::home_dir()) }

/// `2026-12-30 04:28:39` for seconds since 1970.
fn stamp(t: u64) -> String {
    let (d, s) = ((t / 86400) as i64 + 719468, t % 86400);
    let e = d / 146097; let n = d - e * 146097;
    let y = (n - n / 1460 + n / 36524 - n / 146096) / 365;
    let k = n - (365 * y + y / 4 - y / 100); let p = (5 * k + 2) / 153;
    let m = if p < 10 { p + 3 } else { p - 9 };
    format!("{:04}-{m:02}-{:02} {:02}:{:02}:{:02}", y + e * 400 + (m <= 2) as i64, k - (153 * p + 2) / 5 + 1, s / 3600, s / 60 % 60, s % 60)
}

pub fn say(line: &str) {
    if cfg!(test) { return; }
    let _g = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let p = path();
    // a full log is put aside once, so there are never more than two files
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > MAX) { let _ = std::fs::rename(&p, format!("{p}.old")); }
    let _ = std::fs::create_dir_all(format!("{}/.config", crate::home_dir()));
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let line: String = line.chars().take(500).map(|c| if c.is_control() { ' ' } else { c }).collect();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) { let _ = writeln!(f, "{} {line}", stamp(now)); }
}

/// `text` without the server's address.
pub fn hide(base: &str, text: &str) -> String {
    let host = base.split("://").last().unwrap_or("").split('/').next().unwrap_or("");
    let bare = host.split(':').next().unwrap_or("");
    let mut t = text.to_string();
    for h in [host, bare] { if h.len() > 2 { t = t.replace(h, "SERVER"); } }
    t
}

/// Called once when the game opens: what is running, and crashes go into the log from here on.
pub fn start() {
    say(&format!("---- game started: build {}, {} {}", crate::update::build(), std::env::consts::OS, std::env::consts::ARCH));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |i| { say(&format!("CRASH: {i}")); before(i); }));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn dates() {
        assert_eq!(stamp(0), "1970-01-01 00:00:00");
        assert_eq!(stamp(1798604919), "2026-12-30 04:28:39");
        assert_eq!(stamp(1709164800), "2024-02-29 00:00:00");
    }
    #[test]
    fn the_address_stays_out() {
        assert_eq!(hide("https://play.example.org:8443/ctf", "lookup play.example.org failed, https://play.example.org:8443/ctf/api"), "lookup SERVER failed, https://SERVER/ctf/api");
        assert_eq!(hide("", "timeout"), "timeout");
    }
}
