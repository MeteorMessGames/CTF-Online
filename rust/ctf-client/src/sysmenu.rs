//! The Esc menu: picture size, filter, fullscreen, volume, sound, controls, scroll speed and quit, in the look of the game's own boxes. (The original has no such
//! menu; it was a DOS program.) Esc opens it on the title screen and while playing, F12 on the online screens too; Esc or F12 closes it.
use super::*;

#[derive(Default, Clone)]
pub struct Info { pub size: String, pub filter: &'static str, pub full: bool }
#[derive(Clone, Copy, PartialEq)]
pub enum Req { Size(i32), Filter(i32), Fullscreen }

// the rows in the order the arrow keys take them; Resume and Quit are the two buttons at the bottom
const SIZE: usize = 0; const FILTER: usize = 1; const FULL: usize = 2; const VOLUME: usize = 3; const SOUND: usize = 4; const CONTROLS: usize = 5; const SCROLL: usize = 6; const ALERTS: usize = 7; const RESUME: usize = 8; const QUIT: usize = 9;
const LABELS: [&str; 8] = ["Picture Size", "Filter", "Fullscreen", "Volume", "Sound", "Controls", "Scroll Speed", "Turn Alerts"];
const X: i32 = 150; const Y: i32 = 24; const W_: i32 = 340; const H_: i32 = 432;
const PX: i32 = X + 24; const PY: i32 = Y + 44; const PW: i32 = W_ - 48; const RH: i32 = 35;
const VX: i32 = PX + 120; const VW: i32 = PW - 134; // where a row's value stands
const TRACK: (i32, i32) = (VX + 6, 104); // the sliders: x, width
const BTN_RESUME: (i32, i32, i32, i32) = (X + 60, Y + H_ - 62, 90, 44);
const BTN_QUIT: (i32, i32, i32, i32) = (X + W_ - 150, Y + H_ - 62, 90, 44);
fn row_y(i: usize) -> i32 { PY + 8 + RH * i as i32 }
fn arrow_box(i: usize, left: bool) -> (i32, i32, i32, i32) { (if left { VX } else { VX + VW - 18 }, row_y(i) + 10, 18, 18) }

pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(sel) = app.sys else { return };
    let sel = (0..8).find(|&i| online::tapped((PX + 6, row_y(i), PW - 12, RH))).unwrap_or(sel);
    online::dialog(app, cv, X, Y, W_, H_, "Game Menu");
    let ph = 8 * RH + 16;
    cv.rect(PX, PY, PW, ph, online::PINK); online::bevel(cv, PX, PY, PW, ph, false);
    let vals = [app.sys_info.size.clone(), app.sys_info.filter.to_string(), if app.sys_info.full { "On" } else { "Off" }.to_string(), format!("{}%", app.opts.volume),
        ["PC Speaker", "Soundblaster", "Off"][app.opts.sound as usize % 3].to_string(), if app.opts.modern { "Modern" } else { "Original" }.to_string(), String::new(), alerts::NAMES[app.opts.alerts as usize % 3].to_string()];
    for (i, t) in vals.iter().enumerate() {
        let (y, on) = (row_y(i), sel == i);
        if on { cv.rect(PX + 6, y + 3, PW - 12, 32, online::MAROON); }
        let (tc, vc) = if on { (online::WHITE, online::WHITE) } else { (online::MAROON, 0xFF_00_00_00) };
        app.atlas.gtext(cv, PX + 18, y + 12, LABELS[i], tc);
        let tw = app.atlas.text_width(t);
        if i == VOLUME || i == SCROLL {
            let (tx, w) = TRACK; let k = if i == VOLUME { w * app.opts.volume as i32 / 100 } else { w * app.opts.scroll as i32 / options::SCROLL_MAX as i32 };
            cv.rect(tx, y + 16, w, 6, online::SLATE); cv.rect(tx, y + 16, k, 6, if on { 0xFF_FF_FF_52 } else { 0xFF_00_7D_00 });
            cv.rect(tx + k - 5, y + 10, 10, 18, online::PINK); online::bevel(cv, tx + k - 5, y + 10, 10, 18, true);
            app.atlas.gtext(cv, VX + VW - 8 - tw, y + 12, t, vc);
        } else {
            for left in [true, false] {
                let (bx, by, bw, bh) = arrow_box(i, left);
                cv.rect(bx, by, bw, bh, online::PINK); online::bevel(cv, bx, by, bw, bh, !online::tapped((bx, by, bw, bh)));
                for k in 0..5 { let h = if left { k } else { 4 - k }; cv.rect(bx + 6 + k, by + 9 - h, 1, 2 * h + 1, 0xFF_00_00_00); }
            }
            app.atlas.gtext(cv, VX + (VW - tw) / 2, y + 12, t, vc);
        }
    }
    online::button(app, cv, BTN_RESUME, "Resume", 1, sel == RESUME);
    online::button(app, cv, BTN_QUIT, "Quit", 2, sel == QUIT);
}

impl App {
    pub fn open_sys(&mut self) { self.sys = Some(RESUME); self.sys_drag = false; self.sfx(sound::Sfx::Click); }
    fn sys_do(&mut self, i: usize, dir: i32) {
        match i {
            SIZE => { self.sys_req = Some(Req::Size(dir)); self.sfx(sound::Sfx::Click); }
            FILTER => { self.sys_req = Some(Req::Filter(dir)); self.sfx(sound::Sfx::Click); }
            FULL => { self.sys_req = Some(Req::Fullscreen); self.sfx(sound::Sfx::Click); }
            VOLUME => { self.opts.volume = (self.opts.volume as i32 + dir * 5).clamp(0, 100) as u8; self.apply_volume(); }
            SCROLL => { self.opts.scroll = (self.opts.scroll as i32 + dir).clamp(0, options::SCROLL_MAX as i32) as u8; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            ALERTS => { self.opts.alerts = (self.opts.alerts as i32 + dir).rem_euclid(3) as u8; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            CONTROLS => { self.opts.modern ^= true; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            SOUND => { let m = (self.opts.sound as i32 + dir).rem_euclid(3) as u8; self.set_sound_mode(m); }
            RESUME => { self.sys = None; self.sfx(sound::Sfx::Click); }
            // a running game asks first, as File > Exit does
            _ => { self.sys = None; if self.title.is_some() || self.mode == Mode::Online { self.quit = true; } else { self.file_act(menu::FileAct::Exit); } }
        }
    }
    fn apply_volume(&mut self) {
        let _ = self.opts.save();
        self.init_sound();
        if let Some(p) = &self.sound { p.set_volume(self.opts.volume); }
        self.sfx(sound::Sfx::Beep);
    }
    /// One frame of the menu: the keys, the pointer, and whether the button is down and was just pressed.
    pub fn sys_input(&mut self, keys: &[Key], p: (i32, i32), down: bool, press: bool) {
        for k in keys {
            let Some(s) = self.sys else { return };
            match k {
                Key::Escape | Key::F12 => { self.sys = None; self.sys_drag = false; return; }
                Key::Up => self.sys = Some(match s { SIZE => RESUME, RESUME | QUIT => ALERTS, _ => s - 1 }),
                Key::Down => self.sys = Some(match s { RESUME | QUIT => SIZE, _ => s + 1 }),
                Key::Tab => self.sys = Some((s + 1) % 10),
                Key::Left | Key::Right if s >= RESUME => self.sys = Some(RESUME + QUIT - s),
                Key::Left => self.sys_do(s, -1),
                Key::Right | Key::Enter | Key::NumPadEnter | Key::Space => self.sys_do(s, 1),
                _ => {}
            }
        }
        if self.sys.is_none() { return; }
        if press {
            if online::in_rect(BTN_RESUME, p) { self.sys_do(RESUME, 1); return; }
            if online::in_rect(BTN_QUIT, p) { self.sys_do(QUIT, 1); return; }
            for i in 0..8 {
                if !online::in_rect((PX + 6, row_y(i), PW - 12, RH), p) { continue; }
                self.sys = Some(i);
                if i == VOLUME || i == SCROLL { self.sys_drag = p.0 >= TRACK.0 - 8 && p.0 < TRACK.0 + TRACK.1 + 8; }
                else if online::in_rect(arrow_box(i, true), p) { self.sys_do(i, -1); }
                else if p.0 >= VX + 18 { self.sys_do(i, 1); } // the value itself or its right arrow
            }
        }
        if self.sys_drag {
            let scroll = self.sys == Some(SCROLL);
            if down { if p.0 >= 0 { // off the picture there is no position
                let (at, w) = ((p.0 - TRACK.0).clamp(0, TRACK.1), TRACK.1);
                if scroll { let n = options::SCROLL_MAX as i32; self.opts.scroll = ((at * n + w / 2) / w) as u8; } else { self.opts.volume = (at * 100 / w) as u8; }
            } }
            else { self.sys_drag = false; if scroll { let _ = self.opts.save(); self.sfx(sound::Sfx::Click); } else { self.apply_volume(); } }
        }
    }
}

/// F11, read from the window itself. A held key counts once: the window that fullscreen opens sees it as pressed anew (key repeat),
/// and the picture flipped back and forth.
#[derive(Default)]
pub struct FullKey { quiet_until: Option<std::time::Instant> }
impl FullKey {
    pub fn pressed(&mut self, down: bool, now: std::time::Instant) -> bool {
        if !down { return false; }
        let first = self.quiet_until.map_or(true, |t| now >= t);
        // key repeat may take up to a second to start again in a new window
        let quiet = now + std::time::Duration::from_millis(if first { 700 } else { 250 });
        self.quiet_until = Some(self.quiet_until.map_or(quiet, |t| t.max(quiet)));
        first
    }
    /// The new window stands: a key still held from before does not count yet. It shows up there only with its key repeat, which Windows lets
    /// people set to start after up to a second.
    pub fn reopened(&mut self, now: std::time::Instant) { self.quiet_until = Some(now + std::time::Duration::from_millis(1200)); }
}

/// On a Wayland desktop the graphics card can be used only through its X11 side (the Wayland window gives no OpenGL); without the card the
/// filter costs over a whole processor core. So X11 is taken when it answers. CTF_WAYLAND keeps the Wayland window.
#[cfg(not(windows))]
pub fn prefer_x11() {
    if std::env::var_os("WAYLAND_DISPLAY").is_none() || std::env::var_os("DISPLAY").is_none() || std::env::var_os("CTF_WAYLAND").is_some() { return; }
    let Ok(x) = x11_dl::xlib::Xlib::open() else { return };
    let d = unsafe { (x.XOpenDisplay)(std::ptr::null()) };
    if d.is_null() { return; }
    unsafe { (x.XCloseDisplay)(d); }
    std::env::remove_var("WAYLAND_DISPLAY");
}
#[cfg(windows)]
pub fn prefer_x11() {}

const FULL_SIZE: (usize, usize) = (1280, 960);
/// The picture's size in a new window: 2x, or the largest 4:3 size the room on the screen allows. Windows cuts a window that is larger than
/// the screen without the window library noticing, and then the pointer is taken for somewhere else than it is.
fn fit_window(w: i32, h: i32) -> (usize, usize) {
    if w >= FULL_SIZE.0 as i32 && h >= FULL_SIZE.1 as i32 { return FULL_SIZE; }
    let n = (w / 4).min(h / 3).clamp(80, 320) as usize;
    (4 * n, 3 * n)
}
/// Where a window can stand (left, top) and the room for the picture inside its frame (width, height): the screen without the taskbar.
#[cfg(windows)]
fn window_room() -> Option<(i32, i32, i32, i32)> {
    extern "system" {
        fn SystemParametersInfoW(action: u32, n: u32, out: *mut [i32; 4], flags: u32) -> i32;
        fn AdjustWindowRect(r: *mut [i32; 4], style: u32, menu: i32) -> i32;
    }
    let (mut a, mut f) = ([0i32; 4], [0i32; 4]); // left, top, right, bottom
    // 0x30 = the work area, 0xCF0000 = a window with title bar and sizing frame
    if unsafe { SystemParametersInfoW(0x30, 0, &mut a, 0) == 0 || AdjustWindowRect(&mut f, 0xCF_0000, 0) == 0 } { return None; }
    let r = (a[0], a[1], a[2] - a[0] - (f[2] - f[0]), a[3] - a[1] - (f[3] - f[1]));
    (r.2 > 0 && r.3 > 0).then_some(r)
}
#[cfg(not(windows))]
fn window_room() -> Option<(i32, i32, i32, i32)> { None }

/// The game window: 2x size and resizable, or borderless over the whole screen.
pub fn make_window(full: bool) -> Window {
    let mut w = if full {
        let (sw, sh) = screen_size();
        // on Windows `borderless` alone keeps the title bar, which pushed the picture down and off the screen; `none` is a bare window
        let mut w = Window::new("Capture the Flag", sw, sh, WindowOptions { borderless: true, none: cfg!(windows), resize: false, ..Default::default() }).expect("window");
        w.set_position(0, 0);
        w
    } else {
        let room = window_room();
        let (ww, wh) = room.map_or(FULL_SIZE, |r| fit_window(r.2, r.3));
        let mut w = Window::new("Capture the Flag", ww, wh, WindowOptions { resize: true, ..Default::default() }).expect("window");
        // a window made smaller for the screen also has to stand where all of it is seen
        if let (Some(r), true) = (room, (ww, wh) != FULL_SIZE) { w.set_position((r.0 + (r.2 - ww as i32) / 2) as isize, r.1 as isize); }
        w
    };
    w.set_target_fps(60);
    w
}

#[cfg(windows)]
fn screen_size() -> (usize, usize) {
    extern "system" { fn GetSystemMetrics(i: i32) -> i32; }
    let (w, h) = unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) };
    if w > 0 && h > 0 { (w as usize, h as usize) } else { (1920, 1080) }
}
#[cfg(not(windows))]
fn screen_size() -> (usize, usize) {
    // "Screen 0: minimum 320 x 200, current 1920 x 1080, maximum ..."
    if let Ok(o) = std::process::Command::new("xrandr").arg("--current").output() {
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        if let Some(i) = t.find("current ") {
            let mut it = t[i + 8..].split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty());
            if let (Some(w), Some(h)) = (it.next().and_then(|v| v.parse().ok()), it.next().and_then(|v| v.parse().ok())) { return (w, h); }
        }
    }
    (1920, 1080)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    #[test]
    fn a_held_f11_counts_once() {
        let (t, mut k) = (Instant::now(), FullKey::default());
        let ms = |n: u64| t + Duration::from_millis(n);
        assert!(k.pressed(true, ms(0)));
        // the new window does not see the key until it repeats, half a second later
        assert!(!k.pressed(false, ms(16)) && !k.pressed(true, ms(500)));
        for n in (516..3000).step_by(16) { assert!(!k.pressed(true, ms(n)), "{n}"); }
        assert!(!k.pressed(false, ms(3010)) && k.pressed(true, ms(3300)), "a second press works");
        // a slow window and the slowest key repeat
        let mut k = FullKey::default();
        assert!(k.pressed(true, ms(0))); k.reopened(ms(300));
        for n in (1300..4000).step_by(16) { assert!(!k.pressed(true, ms(n)), "{n}"); }
        assert!(k.pressed(true, ms(4300)));
    }
    #[test]
    fn the_window_fits_the_screen() {
        assert_eq!(fit_window(2544, 1361), (1280, 960)); assert_eq!(fit_window(1280, 960), (1280, 960));
        for (w, h) in [(1008, 689), (1350, 689), (1520, 785), (784, 521), (1264, 960), (1279, 2000)] {
            let (a, b) = fit_window(w, h);
            assert!(a as i32 <= w && b as i32 <= h && a * 3 == b * 4 && (w - a as i32 <= 4 || h - b as i32 <= 3), "{w}x{h}: {a}x{b}");
        }
    }
    #[test]
    fn rows_do_not_overlap_the_buttons() { assert!(row_y(ALERTS) + RH < BTN_RESUME.1 && Y + H_ <= H as i32 && VX + VW <= PX + PW && TRACK.0 + TRACK.1 < VX + VW - 30); }
}
