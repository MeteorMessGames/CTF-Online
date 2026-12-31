//! The title screen: the File menu is always open (the same menu as Alt+F in a game, see menu.rs), plus the Load game file picker
//! that both contexts use.
use super::*;

pub struct TitleMenu;
impl TitleMenu { pub fn new() -> TitleMenu { TitleMenu } }

/// Log on / Log out at the right end of the bar (none without a server address).
fn log_button(app: &App) -> Option<((i32, i32, i32, i32), &'static str)> {
    if app.ui.client.base.is_empty() { return None; }
    let (l, w) = if app.ui.client.token.is_some() { ("Log out", 66) } else { ("Log on", 60) };
    Some(((W as i32 - 4 - w, 4, w, 15), l))
}

pub fn draw(app: &App, cv: &mut Canvas) {
    // the full game only: the shareware title has no such line
    if app.etext.sw.is_none() { for (x, y, t) in [(312, 184, "Commercial"), (384, 178, "Series"), (312, 216, "Not Shareware")] { app.atlas.gtext(cv, x, y, t, 0xFF_FF_00_00); } }
    if app.tmenu.is_none() { return; }
    let (black, white) = (0xFF_00_00_00u32, 0xFF_FF_FF_FFu32);
    cv.rect(0, 0, W as i32, 23, white); cv.rect(0, 23, W as i32, 1, black);
    // dialogs, message boxes and the password prompts leave the title bar black in the original (checked: Load game, Load PBEM, About, Enter Your Name /
    // Password, 'Must first be playing a game'); only the running demo greys it
    let idle = app.demo.is_some() || super::help::text_help_open(app);
    let open = if idle { None } else { app.menu.map(|_| app.menu_id) };
    for (x0, w, label, sel) in [(0, 48, "File", open == Some(0)), (48, 80, "Commands", open == Some(1)), (128, 48, "Help", open == Some(2))] {
        if sel { cv.rect(x0, 0, w, 23, black); }
        let c = if sel { white } else if idle { 0xFF_A2_A2_A2 } else { black };
        menu::tall_text(cv, x0 + 8, 4, label, c);
        cv.rect(x0 + 7, 17, 9, 1, c);
    }
    if let (false, Some((b, l))) = (idle, log_button(app)) {
        online::row_button(app, cv, b, l);
        if app.ui.client.token.is_some() { let t = format!("Logged in as {}", app.ui.name); app.atlas.gtext(cv, b.0 - 10 - app.atlas.text_width(&t), 3, &t, black); }
    }
    if !idle { if let Some(sel) = app.menu { menu::draw_menu(app, cv, sel); } }
}

impl App {
    /// The File menu open with its first row lit, as the title screen starts.
    pub fn open_file_menu_quiet(&mut self) { self.menu = Some(0); self.menu_id = 0; }

    /// The title screen's menu bar, as the original (same three menus as in a game): F10 / Alt+F, Alt+C, Alt+H (or H) open one, a press on a
    /// bar title opens it, and while one is open the keys and mouse work as in menu.rs.
    pub fn title_input(&mut self, keys: &[Key], pt: Option<(i32, i32)>, down: bool, was_down: bool) {
        if self.help.is_some() { return; }
        let press = down && !was_down;
        let p = pt.unwrap_or((-1, -1));
        // Options and Sound work here too (the main loop only drives them during play)
        if self.opts_dlg.is_some() {
            if press { self.sfx(sound::Sfx::Click); self.options_click(p); } else { self.options_keys(keys); }
            return;
        }
        if self.sound_dlg.is_some() {
            if press { self.sfx(sound::Sfx::Click); self.sound_click(p); } else { self.sound_keys(keys); }
            return;
        }
        if press && log_button(self).map_or(false, |b| online::in_rect(b.0, p)) {
            self.sfx(sound::Sfx::Click);
            if self.ui.client.token.is_some() { self.log_out(); } else { self.menu = None; self.login_on_open(); }
            return;
        }
        if self.menu.is_some() {
            self.menu_mouse(p, press);
            if self.menu.is_some() { self.menu_keys(keys); }
            return;
        }
        for k in keys {
            match k {
                Key::Escape => { self.open_sys(); return; }
                Key::F10 => { self.open_file_menu(); return; }
                Key::F if self.alt => { self.open_file_menu(); return; }
                Key::C if self.alt => { self.open_menu(); return; }
                Key::H => { self.open_help_menu(); return; }
                _ => {}
            }
        }
        if press { if let Some(id) = App::bar_title_at(p) { self.open_bar(id); } }
    }

    pub fn load_file(&mut self, name: &str) {
        let path = filedlg::file_in(self.saves_dir(), name);
        let data = match std::fs::read(&path) { Ok(d) => d, Err(_) => { self.pop("Unable to restore game", &["File can't be found and/or read."]); return } };
        let turn_file = name.to_ascii_uppercase().ends_with(".MD2");
        match load_save_bytes(&self.dir.clone(), Some(self.saves_dir()), &data, turn_file) {
            Ok(l) => {
                self.apply_loaded(l, turn_file);
                self.save_name = std::path::Path::new(name).file_stem().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                self.online = None; self.menu = None;
                self.mode = Mode::Pass;
                self.ai_playback = turn_file && !self.viewer_log.is_empty(); // a turn file starts with the other side's moves
                self.title = None; self.tmenu = None;
                self.msgs.clear(); self.msg(turn_text(self.side()));
            }
            Err(e) => match e.split_once('\n') {
                // a refused version byte: the original's own dialog (title, then its lines)
                Some((title, rest)) => { let lines: Vec<&str> = rest.lines().collect(); self.pop(title, &lines) }
                None => { let _ = e; self.pop("Unable to restore game", &["File can't be found and/or read."]) }
            },
        }
    }
}
