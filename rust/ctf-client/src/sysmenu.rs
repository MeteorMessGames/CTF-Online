//! The Esc menu: picture size, resolution, filter, fullscreen, volume, sound, controls, scroll speed and quit, in the look of the game's own boxes. (The original has no such
//! menu; it was a DOS program.) Esc opens it on the title screen and while playing, F12 on the online screens too; Esc or F12 closes it.
use super::*;

#[derive(Default, Clone)]
pub struct Info { pub size: &'static str, pub res: String, pub filter: &'static str, pub full: bool }
#[derive(Clone, Copy, PartialEq)]
pub enum Req { Size(i32), Res(i32), Filter(i32), Fullscreen }

// the rows in the order the arrow keys take them; Resume and Quit are the two buttons at the bottom
const SIZE: usize = 0; const RES: usize = 1; const FILTER: usize = 2; const FULL: usize = 3; const VOLUME: usize = 4; const SOUND: usize = 5; pub const CONTROLS: usize = 6; const SCROLL: usize = 7; const ALERTS: usize = 8; const GRAPHICS: usize = 9; const RESUME: usize = 10; const QUIT: usize = 11;
const ROWS_: usize = RESUME;
const LABELS: [&str; ROWS_] = ["Picture Size", "Resolution", "Filter", "Fullscreen", "Volume", "Sound", "Controls", "Scroll Speed", "Turn Alerts", "Graphics"];
const X: i32 = 150; const Y: i32 = 6; const W_: i32 = 340; const H_: i32 = 467;
const PX: i32 = X + 24; const PY: i32 = Y + 44; const PW: i32 = W_ - 48; const RH: i32 = 34;
const VX: i32 = PX + 120; const VW: i32 = PW - 134; // where a row's value stands
const TRACK: (i32, i32) = (VX + 6, 104); // the sliders: x, width
const BTN_RESUME: (i32, i32, i32, i32) = (X + 60, Y + H_ - 58, 90, 44);
const BTN_QUIT: (i32, i32, i32, i32) = (X + W_ - 150, Y + H_ - 58, 90, 44);
pub fn row_rect(i: usize) -> (i32, i32, i32, i32) { (PX + 6, row_y(i), PW - 12, RH) }
fn row_y(i: usize) -> i32 { PY + 8 + RH * i as i32 }
fn arrow_box(i: usize, left: bool) -> (i32, i32, i32, i32) { (if left { VX } else { VX + VW - 18 }, row_y(i) + 10, 18, 18) }

pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(sel) = app.sys else { return };
    let sel = (0..ROWS_).find(|&i| online::tapped((PX + 6, row_y(i), PW - 12, RH))).unwrap_or(sel);
    online::dialog(app, cv, X, Y, W_, H_, "Game Menu");
    let ph = ROWS_ as i32 * RH + 16;
    cv.rect(PX, PY, PW, ph, online::PINK); online::bevel(cv, PX, PY, PW, ph, false);
    let vals = [app.sys_info.size.to_string(), app.sys_info.res.clone(), app.sys_info.filter.to_string(), if app.sys_info.full { "On" } else { "Off" }.to_string(), format!("{}%", app.opts.volume),
        ["PC Speaker", "Soundblaster", "Off"][app.opts.sound as usize % 3].to_string(), if app.opts.modern { "Modern" } else { "Original" }.to_string(), String::new(), alerts::NAMES[app.opts.alerts as usize % 3].to_string(), if app.opts.modern_graphics { "Modern" } else { "Classic" }.to_string()];
    for (i, t) in vals.iter().enumerate() {
        let (y, on) = (row_y(i), sel == i);
        if on { cv.rect(PX + 6, y + 3, PW - 12, RH - 3, online::MAROON); }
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
    tips::draw(app, cv);
}

impl App {
    pub fn open_sys(&mut self) { self.sys = Some(RESUME); self.sys_drag = false; self.sfx(sound::Sfx::Click); }
    fn sys_do(&mut self, i: usize, dir: i32) {
        match i {
            SIZE => { self.sys_req = Some(Req::Size(dir)); self.sfx(sound::Sfx::Click); }
            RES => { self.sys_req = Some(Req::Res(dir)); self.sfx(sound::Sfx::Click); }
            FILTER => { self.sys_req = Some(Req::Filter(dir)); self.sfx(sound::Sfx::Click); }
            FULL => { self.sys_req = Some(Req::Fullscreen); self.sfx(sound::Sfx::Click); }
            VOLUME => { self.opts.volume = (self.opts.volume as i32 + dir * 5).clamp(0, 100) as u8; self.apply_volume(); }
            SCROLL => { self.opts.scroll = (self.opts.scroll as i32 + dir).clamp(0, options::SCROLL_MAX as i32) as u8; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            ALERTS => { self.opts.alerts = (self.opts.alerts as i32 + dir).rem_euclid(3) as u8; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            GRAPHICS => { self.opts.modern_graphics ^= true; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            CONTROLS => { self.opts.modern ^= true; let _ = self.opts.save(); self.sfx(sound::Sfx::Click); }
            SOUND => { let m = (self.opts.sound as i32 + dir).rem_euclid(3) as u8; self.set_sound_mode(m); }
            RESUME => { self.sys = None; self.sfx(sound::Sfx::Click); }
            // a running game asks first, as File > Exit does
            _ if self.mapedit.is_some() => { self.sys = None; self.sfx(sound::Sfx::Click); if let Some(e) = self.mapedit.as_mut() { e.leave(); } }
            _ => { self.sys = None; if self.title.is_some() { self.file_act(menu::FileAct::Exit); }
                else if self.mode == Mode::Online { self.sfx(sound::Sfx::Click); self.ui.to_title = false; self.online = None; self.ui.unsent = None; self.ui.back = Mode::Pass; self.to_title(); } else { self.file_act(menu::FileAct::Exit); } }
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
                Key::Up => self.sys = Some(match s { SIZE => RESUME, RESUME | QUIT => GRAPHICS, _ => s - 1 }),
                Key::Down => self.sys = Some(match s { RESUME | QUIT => SIZE, _ => s + 1 }),
                Key::Tab => self.sys = Some((s + 1) % (QUIT + 1)),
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
            for i in 0..ROWS_ {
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

/// Windows stretches the windows of programs that do not know about its scaling; then a resolution would not be the screen's own pixels.
#[cfg(windows)]
pub fn real_pixels() { extern "system" { fn SetProcessDPIAware() -> i32; } unsafe { SetProcessDPIAware(); } }
#[cfg(not(windows))]
pub fn real_pixels() {}

/// left, top, width, height
type Area = (i32, i32, i32, i32);
/// The main screen, and the room for the picture of a window on it (without the taskbar and the window's frame).
#[derive(Clone, Copy, Debug)]
pub struct Space { screen: Area, room: Area }
impl Space {
    pub fn now() -> Space { let screen = screen_area(); Space { screen, room: window_room(screen).unwrap_or(screen) } }
    /// The largest picture there is room for.
    pub fn max(&self, full: bool) -> (u32, u32) { let a = if full { self.screen } else { self.room }; (a.2 as u32, a.3 as u32) }
    /// Where the window's picture stands: in the middle of the room; native takes all of it.
    fn window(&self, res: Option<(u32, u32)>) -> Area { let (x, y, w, h) = self.room; let (a, b) = res.map_or((w, h), |r| (r.0 as i32, r.1 as i32)); (x + (w - a) / 2, y + (h - b) / 2, a, b) }
}
/// Height of the screen under a fullscreen window on Windows, 0 in a window. The fullscreen window is one row taller than the screen: a window of
/// exactly its size takes the monitor over, and a monitor with a changing refresh rate (G-Sync) then shimmers with a picture that seldom changes.
static FULL_H: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
/// The picture goes out every frame, changed or not (the other half of the same cure).
pub fn steady() -> bool { FULL_H.load(std::sync::atomic::Ordering::Relaxed) > 0 }
fn on_screen(dh: usize, full_h: usize) -> usize { if full_h > 0 && dh == full_h + 1 { full_h } else { dh } }
/// The part of a `dw` x `dh` window that the picture gets: all of it, or in fullscreen the chosen resolution in the middle.
pub fn part(dw: usize, dh: usize, full: bool, res: Option<(u32, u32)>) -> (usize, usize, usize, usize) {
    let dh = if full { on_screen(dh, FULL_H.load(std::sync::atomic::Ordering::Relaxed)) } else { dh };
    match res { Some((w, h)) if full && w as usize <= dw && h as usize <= dh => ((dw - w as usize) / 2, (dh - h as usize) / 2, w as usize, h as usize), _ => (0, 0, dw, dh) }
}

/// (Windows positions the frame, whose left and top edges are this much outside the picture.)
#[cfg(windows)]
fn frame() -> Option<[i32; 4]> {
    extern "system" { fn AdjustWindowRect(r: *mut [i32; 4], style: u32, menu: i32) -> i32; }
    let mut f = [0i32; 4]; // left, top, right, bottom; 0xCF0000 = a window with title bar and sizing frame
    (unsafe { AdjustWindowRect(&mut f, 0xCF_0000, 0) } != 0).then_some(f)
}
#[cfg(windows)]
fn window_room(_: Area) -> Option<Area> {
    extern "system" { fn SystemParametersInfoW(action: u32, n: u32, out: *mut [i32; 4], flags: u32) -> i32; }
    let (mut a, f) = ([0i32; 4], frame()?);
    if unsafe { SystemParametersInfoW(0x30, 0, &mut a, 0) } == 0 { return None; } // the work area
    let r = (a[0] - f[0], a[1] - f[1], a[2] - a[0] - (f[2] - f[0]), a[3] - a[1] - (f[3] - f[1]));
    (r.2 > 0 && r.3 > 0).then_some(r)
}
/// The desktop's work area less a usual title bar. None without a window manager (then there is no frame either).
#[cfg(not(windows))]
fn window_room(s: Area) -> Option<Area> {
    use x11_dl::xlib;
    let x = xlib::Xlib::open().ok()?;
    unsafe {
        let d = (x.XOpenDisplay)(std::ptr::null()); if d.is_null() { return None; }
        let name = (x.XInternAtom)(d, c"_NET_WORKAREA".as_ptr(), 1);
        let (mut ty, mut fmt, mut n, mut left, mut p) = (0, 0, 0, 0, std::ptr::null_mut());
        let ok = name != 0 && (x.XGetWindowProperty)(d, (x.XDefaultRootWindow)(d), name, 0, 4, 0, xlib::XA_CARDINAL, &mut ty, &mut fmt, &mut n, &mut left, &mut p) == 0 && !p.is_null() && fmt == 32 && n == 4;
        let v = if ok { let q = p as *const std::ffi::c_long; Some([*q as i32, *q.add(1) as i32, *q.add(2) as i32, *q.add(3) as i32]) } else { None };
        if !p.is_null() { (x.XFree)(p as *mut _); }
        (x.XCloseDisplay)(d);
        v.and_then(|v| inside(s, (v[0], v[1], v[2], v[3])))
    }
}
#[cfg(not(windows))]
const FRAME: (i32, i32) = (4, 40);
/// What the work area leaves of the main screen, less the frame.
#[cfg(not(windows))]
fn inside(s: Area, a: Area) -> Option<Area> {
    let (l, t, r, b) = (s.0.max(a.0), s.1.max(a.1), (s.0 + s.2).min(a.0 + a.2), (s.1 + s.3).min(a.1 + a.3));
    let q = (l + FRAME.0 / 2, t + FRAME.1 - FRAME.0 / 2, r - l - FRAME.0, b - t - FRAME.1);
    (q.2 >= 320 && q.3 >= 240).then_some(q)
}

/// The game window: the chosen resolution and resizable, or borderless over the whole screen.
pub fn make_window(full: bool, space: &Space, res: Option<(u32, u32)>) -> Window {
    let row = (full && cfg!(windows)) as usize;
    FULL_H.store(row * space.screen.3 as usize, std::sync::atomic::Ordering::Relaxed);
    let mut w = if full {
        let (x, y, sw, sh) = space.screen;
        // on Windows `borderless` alone keeps the title bar, which pushed the picture down and off the screen; `none` is a bare window
        let mut w = Window::new("Capture the Flag", sw as usize, sh as usize + row, WindowOptions { borderless: true, none: cfg!(windows), resize: false, ..Default::default() }).expect("window");
        w.set_position(x as isize, y as isize);
        w
    } else {
        let (_, _, ww, wh) = space.window(res);
        let mut w = Window::new("Capture the Flag", ww as usize, wh as usize, WindowOptions { resize: true, ..Default::default() }).expect("window");
        resize(&mut w, space, res);
        w
    };
    w.set_target_fps(60);
    w
}
/// Give the open window another resolution. False where that cannot be done (Wayland): it needs a new window.
#[cfg(windows)]
pub fn resize(win: &mut Window, space: &Space, res: Option<(u32, u32)>) -> bool {
    extern "system" { fn ShowWindow(w: *mut std::ffi::c_void, how: i32) -> i32; fn IsZoomed(w: *mut std::ffi::c_void) -> i32; fn SetWindowPos(w: *mut std::ffi::c_void, after: *mut std::ffi::c_void, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32; }
    let (x, y, w, h) = space.window(res); let Some(f) = frame() else { return false };
    let hwnd = win.get_window_handle() as *mut std::ffi::c_void;
    unsafe { if IsZoomed(hwnd) != 0 { ShowWindow(hwnd, 9); } SetWindowPos(hwnd, std::ptr::null_mut(), x + f[0], y + f[1], w + f[2] - f[0], h + f[3] - f[1], 0x14) != 0 } // no other order, not activated
}
#[cfg(not(windows))]
pub fn resize(win: &mut Window, space: &Space, res: Option<(u32, u32)>) -> bool {
    use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
    use x11_dl::xlib;
    let (Ok(RawWindowHandle::Xlib(h)), Ok(RawDisplayHandle::Xlib(d))) = (win.window_handle().map(|h| h.as_raw()), win.display_handle().map(|d| d.as_raw())) else { return false };
    let (Some(d), Ok(x)) = (d.display.map(|p| p.as_ptr() as *mut xlib::Display), xlib::Xlib::open()) else { return false };
    let (l, t, w, hh) = space.window(res);
    unsafe {
        // a maximized window would keep its size
        let atom = |n: &std::ffi::CStr| (x.XInternAtom)(d, n.as_ptr(), 0) as std::ffi::c_long;
        let mut data = xlib::ClientMessageData::new();
        for (i, v) in [0, atom(c"_NET_WM_STATE_MAXIMIZED_VERT"), atom(c"_NET_WM_STATE_MAXIMIZED_HORZ"), 1].into_iter().enumerate() { data.set_long(i, v); }
        let mut ev = xlib::XEvent { client_message: xlib::XClientMessageEvent { type_: xlib::ClientMessage, serial: 0, send_event: 1, display: d, window: h.window, message_type: atom(c"_NET_WM_STATE") as _, format: 32, data } };
        (x.XSendEvent)(d, (x.XDefaultRootWindow)(d), 0, xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask, &mut ev);
        (x.XMoveResizeWindow)(d, h.window, l, t, w as u32, hh as u32); (x.XFlush)(d);
    }
    true
}

#[cfg(windows)]
fn screen_area() -> Area {
    extern "system" { fn GetSystemMetrics(i: i32) -> i32; }
    let (w, h) = unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) };
    if w > 0 && h > 0 { (0, 0, w, h) } else { (0, 0, 1920, 1080) }
}
#[cfg(not(windows))]
fn screen_area() -> Area {
    let t = std::process::Command::new("xrandr").arg("--current").output().map(|o| String::from_utf8_lossy(&o.stdout).to_string()).unwrap_or_default();
    main_screen(&t).unwrap_or((0, 0, 1920, 1080))
}
/// From xrandr's list: the main monitor, else the first one, else the whole desktop.
#[cfg(not(windows))]
fn main_screen(t: &str) -> Option<Area> {
    // "HDMI-1 connected primary 1920x1080+0+0 (normal ..."
    let on: Vec<&str> = t.lines().filter(|l| l.contains(" connected ")).collect();
    let area = |l: &&str| l.split_whitespace().find_map(|w| { let v: Vec<i32> = w.split(['x', '+']).map(|n| n.parse().ok()).collect::<Option<_>>()?; (v.len() == 4 && v[0] > 0 && v[1] > 0).then(|| (v[2], v[3], v[0], v[1])) });
    if let Some(a) = on.iter().filter(|l| l.contains(" primary ")).find_map(area).or_else(|| on.iter().find_map(area)) { return Some(a); }
    // "Screen 0: minimum 320 x 200, current 1920 x 1080, maximum ..."
    let mut it = t[t.find("current ")? + 8..].split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty());
    Some((0, 0, it.next()?.parse().ok()?, it.next()?.parse().ok()?))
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
    fn the_window_and_the_picture_stand_in_the_middle() {
        let s = Space { screen: (0, 0, 1920, 1080), room: (2, 38, 1916, 1000) };
        assert_eq!((s.max(true), s.max(false)), ((1920, 1080), (1916, 1000)));
        assert_eq!((s.window(None), s.window(Some((1280, 960)))), ((2, 38, 1916, 1000), (320, 58, 1280, 960)));
        assert_eq!(part(1920, 1080, true, Some((1280, 960))), (320, 60, 1280, 960));
        assert_eq!(part(1920, 1080, true, None), (0, 0, 1920, 1080));
        assert_eq!((on_screen(1441, 1440), on_screen(1440, 1440), on_screen(1441, 0)), (1440, 1440, 1441));
        assert_eq!(part(1280, 960, false, Some((800, 600))), (0, 0, 1280, 960)); // a window the player pulled larger is filled
        assert_eq!(part(1280, 960, true, Some((1920, 1080))), (0, 0, 1280, 960));
    }
    #[cfg(not(windows))]
    #[test]
    fn the_main_screen_counts() {
        let t = "Screen 0: minimum 320 x 200, current 4480 x 1440, maximum 16384 x 16384\nDP-1 connected 2560x1440+1920+0 (normal left) 597mm x 336mm\n   2560x1440 60.0*+\nHDMI-1 connected primary 1920x1080+0+0 (normal) 5mm x 3mm\nDP-2 disconnected (normal)\n";
        assert_eq!(main_screen(t), Some((0, 0, 1920, 1080)));
        assert_eq!(main_screen(&t.replace(" primary", "")), Some((1920, 0, 2560, 1440)));
        assert_eq!(main_screen("Screen 0: minimum 1 x 1, current 1280 x 960, maximum 1 x 1\nscreen connected (normal)\n"), Some((0, 0, 1280, 960)));
        assert_eq!(main_screen(""), None);
        assert_eq!(inside((0, 0, 1920, 1080), (0, 32, 4480, 1408)), Some((2, 70, 1916, 1008)));
    }
    #[test]
    fn rows_do_not_overlap_the_buttons() { assert!(row_y(GRAPHICS) + RH < BTN_RESUME.1 && Y + H_ <= H as i32 && VX + VW <= PX + PW && TRACK.0 + TRACK.1 < VX + VW - 30); }
}
