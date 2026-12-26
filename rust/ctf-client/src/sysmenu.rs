//! The Esc menu: display filter, whole-number scaling, fullscreen, volume, sound mode and quit. (The original has no such menu;
//! it was a DOS program.) F12 opens it anywhere; Esc or F12 again resumes. While playing, Esc and F10 open the File menu as in the original.
use super::*;

#[derive(Default, Clone)]
pub struct Info { pub filter: String, pub integer: bool, pub full: bool }
#[derive(Clone, Copy, PartialEq)]
pub enum Req { Filter, Integer, Fullscreen }

fn mx(app: &App) -> i32 { if app.title.is_some() { 210 } else { 48 } }
const MW: i32 = 330; const RH: i32 = 19; const N: usize = 7;
const HOT: [char; N] = ['R', 'F', 'W', 'U', 'V', 'O', 'Q'];

/// (label, hot letter, current value) as the in-game drop-down shows them.
fn rows(app: &App) -> Vec<(String, char, String)> {
    let onoff = |b: bool| if b { "on" } else { "off" }.to_string();
    let l = ["Resume game", "Filter", "Whole-number scaling", "Fullscreen", "Volume", "Sound", "Quit game"];
    let v = [String::new(), app.sys_info.filter.clone(), onoff(app.sys_info.integer), onoff(app.sys_info.full), format!("{}%", app.opts.volume),
        ["PC speaker", "Soundblaster", "Off"][app.opts.sound as usize % 3].to_string(), String::new()];
    (0..N).map(|i| (l[i].to_string(), HOT[i], v[i].clone())).collect()
}

pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(sel) = app.sys else { return };
    let r = rows(app);
    let list: Vec<(&str, char, &str)> = r.iter().map(|(a, b, c)| (a.as_str(), *b, c.as_str())).collect();
    menu::draw_list(cv, mx(app), 0, MW, &list, sel);
}

impl App {
    fn sys_do(&mut self, i: usize, dir: i32) {
        match i {
            0 => self.sys = None,
            1 => self.sys_req = Some(Req::Filter),
            2 => self.sys_req = Some(Req::Integer),
            3 => self.sys_req = Some(Req::Fullscreen),
            4 => { let v = (self.opts.volume as i32 + if dir == 0 { 10 } else { dir * 10 }).clamp(0, 100); if dir == 0 && self.opts.volume == 100 { self.opts.volume = 0 } else { self.opts.volume = v as u8 } self.apply_volume(); }
            5 => { let m = ((self.opts.sound as i32 + if dir == 0 { 1 } else { dir } + 3) % 3) as u8; self.set_sound_mode(m); }
            _ => self.quit = true,
        }
    }
    fn apply_volume(&mut self) {
        let _ = self.opts.save();
        self.init_sound();
        if let Some(p) = &self.sound { p.set_volume(self.opts.volume); }
        self.sfx(sound::Sfx::Beep);
    }
    pub fn sys_input(&mut self, keys: &[Key], click: Option<(i32, i32)>) {
        for k in keys {
            let Some(s) = self.sys else { return };
            match k {
                Key::Escape | Key::F12 => self.sys = None,
                Key::Up => self.sys = Some((s + N - 1) % N),
                Key::Down | Key::Tab => self.sys = Some((s + 1) % N),
                Key::Left => self.sys_do(s, -1),
                Key::Right => self.sys_do(s, 1),
                Key::Enter | Key::Space => self.sys_do(s, 0),
                k => if let Some(ch) = key_char(*k) { if let Some(i) = HOT.iter().position(|h| h.eq_ignore_ascii_case(&ch)) { self.sys = Some(i); self.sys_do(i, 0); } },
            }
        }
        if let Some(p) = click {
            let inside = p.0 >= mx(self) && p.0 < mx(self) + MW && p.1 >= 0 && p.1 < N as i32 * RH + 2;
            if inside { let i = ((p.1 - 1).max(0) / RH) as usize; if i < N { self.sys = Some(i); self.sys_do(i, 0); } } else { self.sys = None; }
        }
    }
}

/// The game window: 2x size and resizable, or borderless over the whole screen.
pub fn make_window(full: bool) -> Window {
    let mut w = if full {
        let (sw, sh) = screen_size();
        let mut w = Window::new("Capture the Flag", sw, sh, WindowOptions { borderless: true, resize: false, ..Default::default() }).expect("window");
        w.set_position(0, 0);
        w
    } else {
        Window::new("Capture the Flag (remake prototype)", 1280, 960, WindowOptions { resize: true, ..Default::default() }).expect("window")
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
