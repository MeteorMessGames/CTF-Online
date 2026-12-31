//! The update screen (OTA): "Update Available" with the patch notes in the game's own Help-window look, then a progress box and a restart box.
use super::*;

const WIN: (i32, i32, i32, i32) = (30, 33, 426, 438);
const BOX: (i32, i32, i32, i32) = (45, 73, 380, 330);
const LINES: usize = 20;
// the same buttons and places as the Help window: OK 69x42, a 71x23 text button, Cancel 71x44
pub const B_UPDATE: (i32, i32, i32, i32) = (96, 421, 69, 42);
pub const B_SKIP: (i32, i32, i32, i32) = (206, 430, 71, 23);
pub const B_LATER: (i32, i32, i32, i32) = (306, 419, 71, 44);

#[derive(Clone, PartialEq)]
pub enum Phase { Ask, Downloading(u32), Ready }
/// `notes`: raw lines; '<' = red heading, '~' = blue sub-heading, anything else black text (as in the Help window).
#[derive(Clone)]
pub struct UpdateUi { pub version: String, pub build: u32, pub size_kb: u32, pub notes: Vec<String>, pub top: usize, pub phase: Phase, pub sha: String, pub sig: String, pub size: u64,
    /// opened because the player tried to start or join an online game with an old build: Skip is not offered and Cancel leaves the game unstarted
    pub required: bool }

/// Word-wrap one note line to the text box width.
fn wrap(app: &App, l: &str, out: &mut Vec<String>) {
    let (mark, body) = match l.chars().next() { Some(c @ ('<' | '~')) => (Some(c), &l[1..]), _ => (None, l) };
    let lead = if mark.is_none() && body.starts_with("- ") { "" } else { "" };
    let mut cur = String::new();
    for w in body.split(' ') {
        let t = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if !cur.is_empty() && app.atlas.text_width(&format!("{lead}{t}")) > BOX.2 - 46 { out.push(format!("{}{cur}", mark.map(String::from).unwrap_or_default())); cur = format!("  {w}"); } else { cur = t; }
    }
    out.push(format!("{}{cur}", mark.map(String::from).unwrap_or_default()));
}

fn layout(app: &App, u: &UpdateUi) -> Vec<String> {
    let mut lines: Vec<String> = vec![format!("<VERSION {} (build {}, {} KB)", u.version, u.build, u.size_kb)];
    let help: [&str; 2] = if u.required { ["Your version is out of date. Online games", "need the newest version: OK installs it."] } else { ["OK installs it now. Cancel asks again", "next time. Skip ignores this version."] };
    for l in help { lines.push(l.to_string()); }
    lines.push(String::new());
    for n in &u.notes { wrap(app, n, &mut lines); }
    lines
}

/// The path the updated program stands at, from the path the running one reports after the swap.
fn installed_path(exe: &std::path::Path) -> std::path::PathBuf {
    let s = exe.to_string_lossy(); let s = s.strip_suffix(" (deleted)").unwrap_or(&s);
    let p = std::path::PathBuf::from(s.strip_suffix(".old").unwrap_or(s));
    if p.exists() { p } else { exe.to_path_buf() }
}

/// The window of the update screen (x, y, width, height) at the place the game's own boxes have, over the map.
fn window_of(p: &Phase) -> (i32, i32, i32, i32) {
    let b = |n| { let g = online::box_geometry(3, n); (g.0, g.1, g.2, g.3) };
    match p { Phase::Ask => WIN, Phase::Downloading(_) => b(1), Phase::Ready => b(2) }
}
/// How far that window is moved to stand in the middle of the whole screen.
fn shift(p: &Phase) -> (i32, i32) { let w = window_of(p); ((W as i32 - w.2) / 2 - w.0, (H as i32 - w.3) / 2 - w.1) }

/// Draws the window at its usual place on a copy of the screen, then copies it to the middle.
pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(u) = &app.update else { return };
    let mut t = Canvas { buf: cv.buf.clone(), w: W, h: H };
    draw_window(app, &mut t, u);
    let ((x, y, w, h), (dx, dy)) = (window_of(&u.phase), shift(&u.phase));
    for yy in y..y + h { for xx in x..x + w { cv.buf[(yy + dy) as usize * W + (xx + dx) as usize] = t.buf[yy as usize * W + xx as usize]; } }
}

fn draw_window(app: &App, cv: &mut Canvas, u: &UpdateUi) {
    match u.phase {
        Phase::Ask => draw_ask(app, cv, u),
        Phase::Downloading(pct) => {
            let lines = [format!("Capture The Flag {}", u.version), format!("{} KB", u.size_kb), String::new()];
            online::message_box(app, cv, "Downloading Update", &lines, &[]);
            let (bx, by, bw, bh) = online::box_geometry(3, 1).4[0];
            let (x, y, w, h) = (152, 213, 236, 18);
            cv.rect(x, y, w, h, online::PINK); online::bevel(cv, x, y, w, h, false);
            let fill = ((w - 4) as u32 * pct.min(100) / 100) as i32;
            cv.rect(x + 2, y + 2, fill, h - 4, online::MAROON);
            let t = format!("{pct}%"); app.atlas.gtext(cv, x + (w - app.atlas.text_width(&t)) / 2, y + 1, &t, if pct >= 50 { online::PINK } else { online::MAROON });
            let _ = (bw, bh);
            online::button_ex(app, cv, (bx - 1, by, 71, 44), "Cancel", 2, false, Some((31, 14)));
        }
        Phase::Ready => { online::message_box(app, cv, "Update Installed", &["Capture The Flag was updated".to_string(), format!("to {}.", u.version), "OK restarts. Cancel keeps playing.".to_string()], &[("OK", 1), ("Cancel", 2)]); }
    }
}

fn draw_ask(app: &App, cv: &mut Canvas, u: &UpdateUi) {
    online::dialog_ex(app, cv, WIN.0, WIN.1, WIN.2, WIN.3, "Update Available", (0, 1));
    cv.rect(BOX.0, BOX.1, BOX.2, BOX.3, online::PINK); online::bevel(cv, BOX.0, BOX.1, BOX.2, BOX.3, false);
    let (red, blue, black) = (0xFF_FF_00_00u32, 0xFF_00_00_FFu32, 0xFF_00_00_00u32);
    let lines = layout(app, u);
    for (k, l) in lines.iter().skip(u.top).take(LINES).enumerate() {
        let (txt, col) = match l.chars().next() { Some('<') => (&l[1..], red), Some('~') => (&l[1..], blue), _ => (&l[..], black) };
        app.atlas.gtext(cv, 56, 83 + 15 * k as i32, txt, col);
    }
    // scroll bar on the right of the text panel (the file dialogs' look)
    let (sx, sy, sh) = (BOX.0 + BOX.2 - 17, BOX.1 + 1, BOX.3 - 2);
    cv.rect(sx, sy, 16, sh, online::PINK); cv.rect(sx - 1, sy, 1, sh, black);
    online::bevel(cv, sx, sy, 16, 16, true); newgame::arrow(cv, sx, sy, true);
    online::bevel(cv, sx, sy + sh - 16, 16, 16, true); newgame::arrow(cv, sx, sy + sh - 16, false);
    let span = (sh - 48).max(1); let maxt = lines.len().saturating_sub(LINES).max(1);
    online::bevel(cv, sx, sy + 16 + span * u.top.min(maxt) as i32 / maxt as i32, 16, 16, true);
    online::button_ex(app, cv, B_UPDATE, "OK", 1, true, None);
    if !u.required { online::button(app, cv, B_SKIP, "Skip", 0, false); }
    online::button_ex(app, cv, B_LATER, "Cancel", 2, false, Some((31, 14)));
}

/// Sample notes for the mockup (the real ones come from the server's manifest).
pub fn sample() -> UpdateUi {
    let n = |s: &str| s.to_string();
    UpdateUi { version: n("0.9.13"), build: 87, size_kb: 8248, top: 0, phase: Phase::Ask, sha: String::new(), sig: String::new(), size: 0, required: false, notes: vec![
        n("~NEW"), n("Online games: a won game now ends properly. The winner is told, the loser sees it as finished."),
        n("Captured flags are announced to the other side when they open the turn."),
        n("~FIXED"), n("The computer's route choices now follow the original more closely."),
        n("The warning beep rings once per enemy who comes into view, and again when one is seen anew."),
        n("The Save dialog offers the name of the game you loaded."),
        n("The menu bar greys out while New Game, Vision and the Help pages are open, as in the original."),
        n("~LOOK"), n("The menus and dialogs now match the original down to the pixel."),
        n("~NOTES"), n("Updates are checked at the title, in the games list and at New Game. Nothing is installed without your OK."),
    ] }
}

// ---------------------------------------------------------------- the update system itself
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc};

/// The build number this program was compiled as (`CTF_BUILD=n cargo build`); 0 for a development build, which never checks.
pub fn build() -> u32 { option_env!("CTF_BUILD").and_then(|s| s.parse().ok()).unwrap_or(0) }
fn platform() -> &'static str { if cfg!(windows) { "windows" } else { "linux" } }
/// The public half of the key that signs every published build (the private half never leaves the author's computer).
const PUBKEY: [u8; 32] = [0xe8, 0x74, 0x4a, 0x58, 0xdf, 0xfe, 0x78, 0x9b, 0xd4, 0x6d, 0x73, 0xb7, 0x79, 0xbc, 0x49, 0xe0, 0x75, 0x69, 0x84, 0x96, 0x77, 0x89, 0x42, 0xc1, 0x89, 0xe0, 0x9f, 0x1e, 0x3c, 0xdd, 0xe4, 0xf9];

fn skip_path() -> String { format!("{}/.config/ctf-remake-update-skip.txt", home_dir()) }
fn skipped() -> u32 { std::fs::read_to_string(skip_path()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0) }
fn agent() -> ureq::Agent { crate::net::tls(); ureq::Agent::config_builder().timeout_global(Some(std::time::Duration::from_secs(120))).user_agent(crate::net::agent_name()).http_status_as_error(false).build().into() }
fn sign_message(platform: &str, build: u32, sha: &str) -> String { format!("ctf-update|{platform}|{build}|{sha}") }
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex(s: &str) -> Option<Vec<u8>> { if s.len() % 2 != 0 { return None; } (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).ok()).collect() }

/// What the player was doing when the version gate stopped them.
#[derive(Clone, Copy)]
pub enum Gate { New, Join(i64) }

pub enum Msg { Found(UpdateUi), Current, Gate(Gate, Option<UpdateUi>), Installed, Failed(String), Cancelled }
pub struct UpdNet { pub rx: mpsc::Receiver<Msg>, pub tx: mpsc::Sender<Msg>, pub progress: Arc<AtomicU32>, pub cancel: Arc<AtomicBool>,
    /// where the player was in the last frame, when the last check or answer was, and the update that is installed but not started yet
    at: Option<Place>, last: Option<std::time::Instant>, installed: Option<UpdateUi> }
/// The places where a newer version is looked for as the player arrives.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Place { Title, List, New }
/// No second check so soon after the last one or its answer, or going from the list to New Game would ask twice.
const PAUSE: std::time::Duration = std::time::Duration::from_secs(30);
/// Whether to look for an update now: on arriving somewhere, not while staying there.
fn due(before: Option<Place>, now: Option<Place>, since: Option<std::time::Duration>) -> bool { now.is_some() && now != before && since.map_or(true, |d| d >= PAUSE) }
impl UpdNet { pub fn new() -> UpdNet { let (tx, rx) = mpsc::channel(); UpdNet { rx, tx, progress: Arc::new(AtomicU32::new(0)), cancel: Arc::new(AtomicBool::new(false)), at: None, last: None, installed: None } } }

/// Ask the server for the newest build. `Ok(None)`: this one is current (or the server has nothing for this platform).
fn fetch_offer(base: &str) -> Result<Option<UpdateUi>, String> {
    let r = ask_offer(base);
    crate::gamelog::say(&match &r {
        Ok(None) => "update check: this version is current".into(),
        Ok(Some(u)) => format!("update check: {} (build {}) is offered", u.version, u.build),
        Err(e) => format!("update check FAILED: {}", crate::gamelog::hide(base, e)),
    });
    r
}
fn ask_offer(base: &str) -> Result<Option<UpdateUi>, String> {
    let mut r = agent().get(&format!("{base}/api/update")).call().map_err(|e| e.to_string())?;
    if r.status().as_u16() == 404 { return Ok(None); }
    let text = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let b = v["build"].as_u64().unwrap_or(0) as u32;
    let me = v[platform()].clone();
    if b <= build() || me.is_null() { return Ok(None); }
    let size = me["size"].as_u64().unwrap_or(0);
    Ok(Some(UpdateUi { version: v["version"].as_str().unwrap_or("?").to_string(), build: b, size_kb: (size / 1024) as u32, top: 0, phase: Phase::Ask, size, required: false,
        notes: v["notes"].as_array().map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
        sha: me["sha256"].as_str().unwrap_or("").to_string(), sig: me["sig"].as_str().unwrap_or("").to_string() }))
}

/// Download, check the checksum and the signature, then swap the new file in. The old program stays as `.old`.
fn download(base: &str, u: &UpdateUi, progress: &AtomicU32, cancel: &AtomicBool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let new = exe.with_file_name(format!("{}.new", exe.file_name().unwrap().to_string_lossy()));
    let old = exe.with_file_name(format!("{}.old", exe.file_name().unwrap().to_string_lossy()));
    let mut r = agent().get(&format!("{base}/api/update/file/{}", platform())).call().map_err(|e| e.to_string())?;
    if r.status().as_u16() != 200 { return Err(format!("server said {}", r.status().as_u16())); }
    let mut body = r.body_mut().as_reader();
    let mut data: Vec<u8> = Vec::with_capacity(u.size as usize);
    let mut buf = [0u8; 32768];
    loop {
        if cancel.load(Ordering::Relaxed) { return Err("cancelled".into()); }
        let n = body.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 { break; }
        data.extend_from_slice(&buf[..n]);
        if u.size > 0 { progress.store((data.len() as u64 * 100 / u.size).min(100) as u32, Ordering::Relaxed); }
    }
    if data.len() as u64 != u.size { return Err("the download is incomplete".into()); }
    let sha = hex(ring::digest::digest(&ring::digest::SHA256, &data).as_ref());
    let sig = unhex(&u.sig).ok_or("bad signature")?;
    let ok = sha == u.sha && ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, &PUBKEY).verify(sign_message(platform(), u.build, &sha).as_bytes(), &sig).is_ok();
    if !ok { return Err("the update could not be verified and was not installed".into()); }
    { let mut f = std::fs::File::create(&new).map_err(|e| e.to_string())?; f.write_all(&data).map_err(|e| e.to_string())?; }
    #[cfg(unix)] { use std::os::unix::fs::PermissionsExt; let _ = std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755)); }
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).map_err(|e| format!("cannot replace the program: {e}"))?;
    if let Err(e) = std::fs::rename(&new, &exe) { let _ = std::fs::rename(&old, &exe); return Err(format!("cannot replace the program: {e}")); }
    Ok(())
}

impl App {
    fn update_place(&self) -> Option<Place> {
        if self.newgame.is_some() || self.mode == Mode::Online && self.ui.screen == online::Screen::NewGame { Some(Place::New) }
        else if self.mode == Mode::Online { Some(Place::List) } else if self.title.is_some() { Some(Place::Title) } else { None }
    }
    /// Every frame: arriving at the title, the online games or New Game looks for a newer build.
    fn update_arrive(&mut self) {
        let now = self.update_place();
        let go = due(self.upd.at, now, self.upd.last.map(|t| t.elapsed())); self.upd.at = now;
        if go && self.update.is_none() { self.update_check_start(); }
    }
    /// Look for a newer build in the background (only with a build number and a server address).
    pub fn update_check_start(&mut self) {
        let base = self.ui.client.base.clone();
        if build() == 0 || base.is_empty() || self.upd.installed.is_some() { return; }
        self.upd.last = Some(std::time::Instant::now());
        let tx = self.upd.tx.clone();
        std::thread::spawn(move || { let _ = tx.send(match fetch_offer(&base) { Ok(Some(u)) if u.build != skipped() => Msg::Found(u), _ => Msg::Current }); });
    }
    /// Before starting or joining an online game: the version must be current, else the update screen comes up and the game is not started.
    pub fn gated(&mut self, g: Gate) {
        let base = self.ui.client.base.clone();
        if build() == 0 || base.is_empty() { self.run_gate(g); return; }
        if let Some(u) = self.upd.installed.clone() { self.update = Some(u); return; } // only the restart is missing
        self.ui.status = "Checking the version...".into();
        let tx = self.upd.tx.clone();
        std::thread::spawn(move || { let _ = tx.send(Msg::Gate(g, fetch_offer(&base).ok().flatten())); });
    }
    pub fn update_poll(&mut self) {
        self.update_arrive();
        while let Ok(m) = self.upd.rx.try_recv() {
            match m {
                // (a late answer does not interrupt a turn: the next arrival asks again)
                Msg::Found(u) => if self.update.is_none() && self.update_place().is_some() { self.update = Some(u); },
                Msg::Current => {}
                Msg::Gate(g, None) => self.run_gate(g),
                Msg::Gate(_, Some(mut u)) => { self.ui.status.clear(); self.upd.last = Some(std::time::Instant::now()); u.required = true; self.update = Some(u); }
                Msg::Installed => { if let Some(u) = self.update.as_mut() { u.phase = Phase::Ready; self.upd.installed = Some(u.clone()); } }
                Msg::Failed(e) => { self.update = None; self.pop("Update failed", &[&e]); }
                Msg::Cancelled => { self.update = None; }
            }
        }
        if let Some(UpdateUi { phase: Phase::Downloading(p), .. }) = self.update.as_mut() { *p = self.upd.progress.load(Ordering::Relaxed); }
    }
    fn update_start_download(&mut self) {
        let Some(u) = self.update.as_mut() else { return };
        u.phase = Phase::Downloading(0);
        let u2 = u.clone(); let base = self.ui.client.base.clone();
        self.upd.progress.store(0, Ordering::Relaxed); self.upd.cancel.store(false, Ordering::Relaxed);
        let (tx, pr, ca) = (self.upd.tx.clone(), self.upd.progress.clone(), self.upd.cancel.clone());
        std::thread::spawn(move || { let r = download(&base, &u2, &pr, &ca); crate::gamelog::say(&match &r { Ok(()) => format!("update to build {} installed", u2.build), Err(e) => format!("update to build {} not installed: {}", u2.build, crate::gamelog::hide(&base, e)) });
            let _ = tx.send(match r { Ok(()) => Msg::Installed, Err(e) if e == "cancelled" => Msg::Cancelled, Err(e) => Msg::Failed(e) }); });
    }
    fn update_restart(&mut self) {
        // on Linux current_exe() follows the running program to the name it was put aside under (<name>.old): start the new one, not that
        if let Ok(exe) = std::env::current_exe() { let exe = installed_path(&exe); let _ = std::process::Command::new(exe).args(std::env::args().skip(1)).spawn(); }
        std::process::exit(0);
    }
    /// The pointer as the update window's buttons see it (for their lit look).
    pub fn update_pointer(&self, p: (i32, i32)) -> (i32, i32) { self.update.as_ref().map_or(p, |u| { let d = shift(&u.phase); (p.0 - d.0, p.1 - d.1) }) }
    pub fn update_wheel(&mut self, dy: i32) {
        let n = self.update.as_ref().map_or(0, |u| layout(self, u).len());
        if let Some(u) = self.update.as_mut() { u.top = (u.top as i32 - 3 * dy).clamp(0, n.saturating_sub(LINES) as i32) as usize; }
    }
    /// Keys and one left click (if any) while the update window is open.
    pub fn update_input(&mut self, keys: &[Key], click: Option<(i32, i32)>) {
        let Some(u) = self.update.as_ref() else { return };
        self.upd.last = Some(std::time::Instant::now());
        // the window is shown moved: bring the pointer to where its buttons are laid out
        let (dx, dy) = shift(&u.phase);
        let click = click.map(|p| (p.0 - dx, p.1 - dy));
        let (phase, required, n) = (u.phase.clone(), u.required, layout(self, u).len());
        let scroll = |app: &mut App, d: i32| { if let Some(u) = app.update.as_mut() { u.top = (u.top as i32 + d).clamp(0, n.saturating_sub(LINES) as i32) as usize; } };
        let (ok, cancel, skip) = match phase {
            Phase::Ask => (keys.iter().any(|k| matches!(k, Key::Enter)) || click.map_or(false, |p| online::in_rect(B_UPDATE, p)),
                keys.iter().any(|k| matches!(k, Key::Escape)) || click.map_or(false, |p| online::in_rect(B_LATER, p)),
                !required && click.map_or(false, |p| online::in_rect(B_SKIP, p))),
            Phase::Downloading(_) => (false, keys.contains(&Key::Escape) || click.map_or(false, |p| online::in_rect((235, 257, 71, 44), p)), false),
            Phase::Ready => { let b = online::box_geometry(3, 2).4; (keys.contains(&Key::Enter) || click.map_or(false, |p| online::in_rect(b[0], p)), keys.contains(&Key::Escape) || click.map_or(false, |p| online::in_rect(b[1], p)), false) }
        };
        if phase == Phase::Ask {
            for k in keys { match k { Key::Up => scroll(self, -1), Key::Down => scroll(self, 1), Key::PageUp => scroll(self, -(LINES as i32 - 1)), Key::PageDown => scroll(self, LINES as i32 - 1), _ => {} } }
            if let Some(p) = click { let (sx, sy, sh) = (BOX.0 + BOX.2 - 17, BOX.1 + 1, BOX.3 - 2); if online::in_rect((sx, sy, 16, 16), p) { scroll(self, -1); } if online::in_rect((sx, sy + sh - 16, 16, 16), p) { scroll(self, 1); } }
        }
        match phase {
            Phase::Ask => {
                if ok { self.update_start_download(); }
                else if cancel { self.update = None; }
                else if skip { let b = self.update.as_ref().map_or(0, |u| u.build); let _ = std::fs::write(skip_path(), b.to_string()); self.update = None; }
            }
            Phase::Downloading(_) => if cancel { self.upd.cancel.store(true, Ordering::Relaxed); },
            Phase::Ready => { if ok { self.update_restart(); } else if cancel { self.update = None; } }
        }
    }
}

/// `CTF_UPDATETEST=1 CTF_SERVER=... ctf-client <dir> <map>`: look for an update, download it over this very program and report (no window).
pub fn selftest(base: &str) {
    println!("this build: {}", build());
    match fetch_offer(base) {
        Ok(None) => println!("up to date"),
        Err(e) => println!("check failed: {e}"),
        Ok(Some(u)) => {
            println!("offer: version {} build {} {} KB, notes {}", u.version, u.build, u.size_kb, u.notes.len());
            let (p, c) = (AtomicU32::new(0), AtomicBool::new(false));
            match download(base, &u, &p, &c) { Ok(()) => println!("installed ok (progress {}%)", p.load(Ordering::Relaxed)), Err(e) => println!("download refused: {e}") }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_check_is_due_on_arriving_only() {
        let s = |n| Some(std::time::Duration::from_secs(n));
        assert!(due(None, Some(Place::Title), None) && due(None, Some(Place::List), s(60)) && due(Some(Place::Title), Some(Place::New), s(60)));
        assert!(!due(Some(Place::List), Some(Place::List), s(600)) && !due(Some(Place::Title), None, s(600)));
        assert!(!due(Some(Place::New), Some(Place::List), s(5)));
    }
}
