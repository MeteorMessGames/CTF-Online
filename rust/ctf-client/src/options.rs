//! The original's Options dialog (Game menu > Options ...). Settings are applied for the session by OK and written to disk by SAVE.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Opts { pub sound: u8, pub learn: bool, pub grid: bool, pub edge: bool, pub slow: bool, pub mp_global: bool, pub local_live: bool, pub after: u8, pub volume: u8, pub fullscreen: bool, pub modern: bool, pub modern_graphics: bool, pub scroll: u8, /** turn alerts: 0 off, 1 banner, 2 banner and desktop */ pub alerts: u8, /** squares the small map shows across: index of `MINI` */ pub mini: u8 }
/// The scroll speeds: frames (60 a second) from one square to the next at the screen edge, slowest first.
const SCROLL_FRAMES: [u32; 9] = [20, 14, 10, 8, 6, 5, 4, 3, 2];
pub const SCROLL_MAX: u8 = SCROLL_FRAMES.len() as u8 - 1;
/// The zoom steps of the small map: squares across. 71 is the original's; 100 is the whole height of the field.
pub const MINI: [i32; 5] = [100, 71, 47, 35, 24];
impl Default for Opts { fn default() -> Opts { Opts { sound: 1, learn: false, grid: false, edge: false, slow: false, mp_global: false, local_live: true, after: 1, volume: 100, fullscreen: false, modern: false, modern_graphics: false, scroll: 3, alerts: 2, mini: 1 } } }

/// What the original's OPTIONS.FLG (file name matched without regard to case, like DOS) holds.
pub enum Flg { Missing, Empty, WrongVersion, Good([u16; 7]) }
pub fn original_flg(dir: &str) -> Flg {
    let Ok(rd) = std::fs::read_dir(dir) else { return Flg::Missing };
    let Some(e) = rd.flatten().find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case("options.flg")) else { return Flg::Missing };
    let Ok(b) = std::fs::read(e.path()) else { return Flg::Missing };
    if b.is_empty() { return Flg::Empty; }
    if b[0] != 0x1e { return Flg::WrongVersion; }
    let mut w = [0u16; 7];
    for (k, x) in w.iter_mut().enumerate() { if let Some(s) = b.get(1 + 2 * k..3 + 2 * k) { *x = u16::from_le_bytes([s[0], s[1]]); } }
    Flg::Good(w)
}

fn path() -> String { let d = format!("{}/.config", crate::home_dir()); let _ = std::fs::create_dir_all(&d); format!("{d}/ctf-remake-options.txt") }
impl Opts {
    pub fn load() -> Opts { Opts::load_checked().0 }
    /// The saved options (this remake's own file; anything unreadable just gives the defaults) and the original's message number from reading its own options file
    /// OPTIONS.FLG in the game folder (0x168F3, read once at start-up): 119 when the file is there but cannot be read (empty), 120 when its first byte is not 0x1E
    /// (written by another version). A missing file shows nothing. A good original file (marker, then seven words: Learnmode, grid, edge scrolling, slow animation
    /// (2 = on), movement points in the global map, local map update, after-move choice) supplies the settings when this remake has no file of its own yet.
    pub fn load_checked_in(dir: &str) -> (Opts, Option<u16>) {
        let mut o = Opts::default();
        let flg = original_flg(dir);
        let mut err = None;
        let own = std::fs::read_to_string(path()).ok();
        if let Some(t) = &own {
            for l in t.lines() { if let Some((k, v)) = l.split_once('=') {
                let b = v.trim() == "1";
                match k.trim() { "learn" => o.learn = b, "grid" => o.grid = b, "edge" => o.edge = b, "slow" => o.slow = b, "mp_global" => o.mp_global = b, "local_live" => o.local_live = b, "sound" => o.sound = v.trim().parse().unwrap_or(0).min(2), "after" => o.after = v.trim().parse().unwrap_or(1).min(2), "modern" => o.modern = b, "modern_graphics" => o.modern_graphics = b, "alerts" => o.alerts = v.trim().parse().unwrap_or(2).min(2), "mini" => o.mini = v.trim().parse().unwrap_or(1).min(MINI.len() as u8 - 1), "scroll" => o.scroll = v.trim().parse().unwrap_or(3).min(SCROLL_MAX), "volume" => o.volume = v.trim().parse().unwrap_or(100).min(100), "fullscreen" => o.fullscreen = b, _ => {} }
            } }
        }
        match flg {
            Flg::Empty => err = Some(119),
            Flg::WrongVersion => err = Some(120),
            Flg::Good(w) if own.is_none() => { o.learn = w[0] == 1; o.grid = w[1] == 1; o.edge = w[2] == 1; o.slow = w[3] == 2; o.mp_global = w[4] == 1; o.local_live = w[5] == 1; }
            _ => {}
        }
        (o, err)
    }
    pub fn load_checked() -> (Opts, Option<u16>) { Opts::load_checked_in(".") }
    pub fn save(&self) -> bool {
        let t = format!("sound={}\nlearn={}\ngrid={}\nedge={}\nslow={}\nmp_global={}\nlocal_live={}\nafter={}\nvolume={}\nfullscreen={}\nmodern={}\nmodern_graphics={}\nscroll={}\nalerts={}\nmini={}\n", self.sound, self.learn as u8, self.grid as u8, self.edge as u8, self.slow as u8, self.mp_global as u8, self.local_live as u8, self.after, self.volume, self.fullscreen as u8, self.modern as u8, self.modern_graphics as u8, self.scroll, self.alerts, self.mini);
        std::fs::write(path(), t).is_ok()
    }
    pub fn scroll_frames(&self) -> u32 { SCROLL_FRAMES[self.scroll.min(SCROLL_MAX) as usize] }
    fn get(&self, i: usize) -> bool { match i { 9 => self.fullscreen, 0 => self.learn, 1 => self.grid, 2 => self.edge, 3 => self.slow, 4 => self.mp_global, 5 => self.local_live, k => self.after as usize == k - 6 } }
    fn flip(&mut self, i: usize) { match i { 9 => self.fullscreen ^= true, 0 => self.learn ^= true, 1 => self.grid ^= true, 2 => self.edge ^= true, 3 => self.slow ^= true, 4 => self.mp_global ^= true, 5 => self.local_live ^= true, k => self.after = (k - 6) as u8 } }
}

/// (lines, hot letter of the first line) of each row, as printed by the original; row 9 is this remake's added full-screen switch
const ROWS_TXT: [(&[&str], Option<(usize, i32, i32, i32)>); 10] = [
    (&["Learnmode:  help popups appear while playing"], Some((0, 0, 6, 14))),
    (&["Grid:  playing field shown with grid"], Some((0, 0, 7, 14))),
    (&["Edge scrolling:  mouse at screen edge causes scrolling"], Some((0, 0, 7, 14))),
    (&["Slow Animation:  makes animation smoother on slow PCs"], Some((5, 0, 7, 14))),
    (&["Display Movement Points Left in GLOBAL MAP"], Some((0, 0, 7, 14))),
    (&["Update LOCAL MAP continuously:  makes animation jerky", "on slow PCs"], Some((0, 0, 9, 14))),
    (&["Show GLOBAL MAP with next person selected"], Some((12, 1, 10, 14))),
    (&["Select next person"], Some((12, 0, 7, 15))),
    (&["Nothing"], Some((0, 0, 8, 14))),
    (&["Full screen"], Some((0, 0, 6, 14))),
];
/// (checkbox x, y) of each row
pub fn box_at(i: usize) -> (i32, i32) { if i < 6 { (60, 110 + 20 * i as i32) } else if i == 9 { (30, 395) } else { (90, 295 + 20 * (i as i32 - 6)) } }
const BTN_OK: (i32, i32, i32, i32) = (142, 382, 69, 42);
const BTN_SAVE: (i32, i32, i32, i32) = (261, 391, 71, 23);

pub(crate) fn checkbox(cv: &mut Canvas, x: i32, y: i32, on: bool, focus: bool) {
    cv.rect(x, y, 16, 16, online::PINK); online::bevel(cv, x, y, 16, 16, !on);
    if on {
        // the original's green tick, 10 rows of 2-5 pixels
        const TICK: [(i32, i32, i32); 10] = [(11, 12, 3), (10, 12, 4), (9, 12, 5), (4, 5, 6), (3, 5, 7), (3, 9, 8), (3, 8, 9), (3, 7, 10), (3, 6, 11), (3, 5, 12)];
        for &(a, b, r) in &TICK { cv.rect(x + a, y + r, b - a + 1, 1, 0xFF_00_AA_00); }
        for &(a, b, r) in &[(8i32, 11i32, 6i32), (7, 10, 7)] { cv.rect(x + a, y + r, b - a + 1, 1, 0xFF_00_AA_00); }
    }
    if focus { cv.frame(x - 2, y - 2, 20, 20, 0xFF_00_00_00); }
}

pub fn group(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str) { online::group_box(app, cv, x, y, w, h, title); }

pub fn draw_options(app: &App, cv: &mut Canvas) {
    let Some((o, focus)) = &app.opts_dlg else { return };
    online::dialog_ex(app, cv, 20, 32, 446, 409, "Options", (0, 1)); // the original sets this title 1 px lower
    online::group_box_ex(app, cv, 45, 75, 396, 171, "Misc", 1); // the original sets this heading 1 px lower than the other
    online::group_box(app, cv, 75, 260, 321, 101, "What to do after a person is done moving");
    for i in 0..10 {
        let (bx, by) = box_at(i);
        let _ = focus; checkbox(cv, bx, by, o.get(i), false);
        let (lines, hot) = ROWS_TXT[i];
        let tx = if i == 9 { bx + 22 } else { bx + 25 };
        for (k, l) in lines.iter().enumerate() { online::label(app, cv, tx, by + k as i32 * 14, l, if k == 0 { hot } else { None }); }
    }
    let list = [(BTN_OK, "OK", 1u8), (BTN_SAVE, "SAVE", 0u8)];
    let any = list.iter().any(|b| online::in_rect(b.0, app.mpos));
    for (k, (r, l, ic)) in list.iter().enumerate() { online::button(app, cv, *r, l, *ic, in_rect_or_default(r, k, any, app)); }
}
fn in_rect_or_default(r: &(i32, i32, i32, i32), k: usize, any: bool, app: &App) -> bool { online::in_rect(*r, app.mpos) || (k == 0 && !any) }

impl App {
    pub fn open_options(&mut self) { self.opts_dlg = Some((self.opts, 0)); }

    fn close_options(&mut self, apply: bool, save: bool) {
        if let Some((o, _)) = self.opts_dlg.take() {
            if apply { self.opts = o; }
            if save { let ok = o.save(); if ok { self.msg("Options saved"); } else { self.pop("Unable to save options", &[]); } }
        }
    }

    /// The original applies every change at once (there is no cancel): the flags live in the game's data segment, OK only closes, SAVE writes options.flg (decoded from 0x148BF).
    pub fn options_keys(&mut self, keys: &[Key]) {
        for k in keys {
            let Some((o, f)) = self.opts_dlg.as_mut() else { return };
            let row = match k { Key::L => Some(0), Key::G => Some(1), Key::E => Some(2), Key::A => Some(3), Key::D => Some(4), Key::U => Some(5), Key::M => Some(6), Key::P => Some(7), Key::N => Some(8), _ => None };
            match k {
                // the original has no keyboard focus here: Up/Down/Tab/Space/Home/End/arrows are ignored (probed key by key in DOSBox Staging)
                Key::Enter | Key::Escape | Key::O => { self.close_options(true, false); return; }
                Key::S => { self.close_options(true, true); return; }
                _ => if let Some(i) = row { *f = i; o.flip(i); self.opts = *o; }
            }
        }
    }

    pub fn options_click(&mut self, p: (i32, i32)) {
        if online::in_rect(BTN_OK, p) { self.close_options(true, false); return; }
        if online::in_rect(BTN_SAVE, p) { self.close_options(true, true); return; }
        if let Some((o, f)) = self.opts_dlg.as_mut() {
            // the original only reacts on x 58..174 of a row and y from 1 above to 18 below the box top
            for i in 0..10 { let (bx, by) = box_at(i); let (lines, _) = ROWS_TXT[i]; let (x0, w) = if i == 9 { (bx - 2, 110) } else if i < 6 { (58, 117) } else { (58, 117) };
                if online::in_rect((x0, by - 1, w, 19 + 14 * (lines.len() as i32 - 1)), p) { *f = i; o.flip(i); self.opts = *o; } }
        }
    }

    /// After a step: when the walker is out of movement points, "Select next person" moves on to the next person who can still move.
    pub fn after_move(&mut self) {
        if self.g.persons[self.sel].mp <= 0 { self.go_next(); }
    }
    /// The person is done: what the option "What to do after a person is done moving" says.
    pub fn go_next(&mut self) {
        if self.opts.after == 2 { self.picked = false; return; }
        if self.movers_left() == 0 { return; } // ("End Your Turn?" follows)
        if let Some(n) = self.next_person() { if !self.learn_auto_next(n) { self.select(n); if self.opts.after == 0 { self.gmap = true; } } }
    }
}

#[cfg(test)]
mod flg_tests {
    use super::*;
    #[test]
    fn scroll_speed_starts_as_before() {
        assert_eq!(Opts::default().scroll_frames(), 8);
        assert!(SCROLL_FRAMES.windows(2).all(|w| w[0] > w[1]) && Opts { scroll: 200, ..Opts::default() }.scroll_frames() == 2);
    }
    #[test]
    fn original_options_file() {
        let d = std::env::temp_dir().join(format!("ctf_flg_{}", std::process::id())); let _ = std::fs::create_dir_all(&d);
        let ds = d.to_string_lossy().to_string();
        assert!(matches!(original_flg(&ds), Flg::Missing));
        std::fs::write(d.join("Options.FLG"), b"").unwrap();
        assert!(matches!(original_flg(&ds), Flg::Empty));
        std::fs::write(d.join("Options.FLG"), [1u8, 0, 0]).unwrap();
        assert!(matches!(original_flg(&ds), Flg::WrongVersion));
        let mut g = vec![0x1eu8]; for w in [1u16, 1, 0, 2, 1, 1, 1] { g.extend(w.to_le_bytes()); }
        std::fs::write(d.join("Options.FLG"), g).unwrap();
        assert!(matches!(original_flg(&ds), Flg::Good([1, 1, 0, 2, 1, 1, 1])));
        let _ = std::fs::remove_dir_all(&d);
    }
}
