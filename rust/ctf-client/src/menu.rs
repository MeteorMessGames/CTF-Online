//! The original's two drop-down menus (white, DOS text font, selected row inverted, hot letter underlined): Alt+C "Capture" and Alt+F "File",
//! plus the "End Your Turn?" box. The File menu is shared with the title screen.
use super::*;
use crate::gamefiles::Sw;

#[derive(Clone, Copy, PartialEq)]
pub enum Act { EndTurn, Options, Sound, Vision, Status, Settings, Chat }
#[derive(Clone, Copy, PartialEq)]
pub enum FileAct { Demo, New, Load, Online, MapBuilder, Save, Scores, About, Exit, Order, Page(usize), Print }

/// (label, hot letter, right-hand shortcut, action) -- as the original shows them (Alt+C)
const ITEMS: [(&str, char, &str, Act); 6] = [
    ("End Turn", 'E', "E", Act::EndTurn),
    ("Options ...", 'O', "O", Act::Options),
    ("Sound ...", 'S', "S", Act::Sound),
    ("Vision Mode", 'V', "V", Act::Vision),
    ("Status", 'T', "T", Act::Status),
    ("Settings", 'I', "I", Act::Settings),
];
/// The rows of the Commands menu: one more in an online match, for the chat with the opponent.
fn items(chat: bool) -> Vec<(&'static str, char, &'static str, Act)> { let mut v = ITEMS.to_vec(); if chat { v.push(("Chat ...", 'C', "F6", Act::Chat)); } v }
/// The File menu (Alt+F; on the title screen it is always open). "Load PBEM game" is replaced by "Online games".
pub const FILE_ITEMS: [(&str, char, &str, FileAct); 9] = [
    ("Demo/Tutorial", 'D', "", FileAct::Demo),
    ("New Game ...", 'N', "", FileAct::New),
    ("Load game ...", 'L', "", FileAct::Load),
    ("Online games ...", 'M', "F2", FileAct::Online),
    ("Map Builder ...", 'B', "", FileAct::MapBuilder),
    ("Save", 'S', "", FileAct::Save),
    ("Top Scores", 'T', "", FileAct::Scores),
    ("About Capture The Flag", 'A', "", FileAct::About),
    ("Exit Game", 'X', "", FileAct::Exit),
];
/// The File menu's rows. The shareware also lists its advert pages after New Game (texts from the player's own CAPTURE.EXE; v1.01 has only the order form) and says "Load ...".
fn file_items(sw: Option<Sw>) -> Vec<(&'static str, char, &'static str, FileAct)> {
    let mut v = FILE_ITEMS.to_vec();
    if let Some(ver) = sw {
        v[2].0 = "Load ...";
        let mut ads = vec![("Ordering Info ...", 'O', "", FileAct::Order)];
        if ver != Sw::V101 {
            ads.extend([("WOW! ...", 'W', "", FileAct::Page(13)), ("Home BBS ...", 'H', "", FileAct::Page(12)),
                if ver == Sw::V14 { ("Rescue! ...", 'R', "", FileAct::Page(11)) } else { ("Islands of Danger ...", 'I', "", FileAct::Page(11)) }]);
        }
        ads.push(("Print Order Form", 'P', "", FileAct::Print));
        v.splice(2..2, ads);
    }
    v
}
const RH: i32 = 19;
/// "No row highlighted": a menu opened by pressing the mouse shows its rows plain until the button is released (observed in the original)
pub const NOSEL: usize = usize::MAX;
/// The menus side by side as in the original (Left / Right switch between them): 0 File, 1 Capture, 2 Help.
fn geom(id: u8) -> (i32, i32) { match id { 0 => (0, 192), 1 => (48, 136), _ => (128, 160) } }
/// The Help menu lists the help topics in order (label, underlined letter as the original draws it).
pub const HELP_ITEMS: [(&str, char, &str); 15] = [
    ("Quick Start", 'Q', ""), ("Movement", 'M', ""), ("Mouse Commands", 'O', ""), ("Modem", 'E', ""), ("Keyboard Commands", 'B', ""), ("Map", 'A', ""),
    ("Misc", 'M', ""), ("Control Panel", 'C', ""), ("Hints", 'H', ""), ("Vision Mode", 'V', ""), ("Detail Info", 'D', ""), ("Commercial Options", 'C', ""), ("Terrain", 'T', ""),
    // ours, about the optional modern controls (modernhelp.rs)
    ("Modern Controls", 'N', ""),
    // ours: the guide for online play (guide.rs)
    ("Playing Online", 'P', ""),
];
/// The letters that pick a Help row (tested on the original: M is Movement, C is Commercial Options, I is Misc, O Mouse, E Modem, B Keyboard, A Map, D Detail;
/// U and K do nothing; Control Panel has no letter we could find).
const HELP_KEYS: [char; 15] = ['Q', 'M', 'O', 'E', 'B', 'A', 'I', ' ', 'H', 'V', 'D', 'C', 'T', 'N', 'P'];
/// The shareware's Help menu: no Modem (v1.01: no Commercial Options either), and other underlined letters for Keyboard Commands and Misc. Gives (row, letter that picks it, Help topic).
fn help_rows(sw: Option<Sw>) -> Vec<((&'static str, char, &'static str), char, usize)> {
    (0..HELP_ITEMS.len()).filter(|&k| sw.is_none() || k != 3 && !(k == 11 && sw == Some(Sw::V101))).map(|k| {
        let (mut row, mut key) = (HELP_ITEMS[k], HELP_KEYS[k]);
        if sw.is_some() { match k { 4 => { row.1 = 'K'; key = 'K'; } 6 => row.1 = 'I', _ => {} } }
        (row, key, k)
    }).collect()
}
fn count(app: &App, id: u8) -> usize { let sw = app.etext.look(); match id { 0 => file_items(sw).len(), 1 => items(app.board_foe().is_some()).len(), _ => help_rows(sw).len() } }

/// The original's text face: the standard PC 8x16 screen font plus a bolder 7x10 face for the shortcut letters in the menus.
/// Both are read at run time from `vgafont.bin` (4096 bytes of font, then per key letter: the letter and 10 rows of 16 bits), found next to the
/// program, in the game folder or in the current folder. Without the file the built-in open face is used.
struct UiFont { vga: Vec<u8>, keys: Vec<(u8, [u16; 10])> }
/// The built-in face (tools/mkfont.py, from the open Uni-VGA font, see NOTICES.md): used when no vgafont.bin is found.
const OPEN_FONT: &[u8] = include_bytes!("../assets/vgafont.bin");
fn parse_font(b: &[u8]) -> UiFont {
    let keys = b[4096..].chunks_exact(21).map(|c| { let mut r = [0u16; 10]; for i in 0..10 { r[i] = u16::from_be_bytes([c[1 + i * 2], c[2 + i * 2]]); } (c[0], r) }).collect();
    UiFont { vga: b[..4096].to_vec(), keys }
}
fn ui_font() -> Option<&'static UiFont> {
    static F: std::sync::OnceLock<Option<UiFont>> = std::sync::OnceLock::new();
    F.get_or_init(|| {
        let mut dirs: Vec<std::path::PathBuf> = vec![];
        if let Ok(e) = std::env::current_exe() { if let Some(d) = e.parent() { dirs.push(d.to_path_buf()); } }
        if let Ok(g) = std::env::var("CTF_GAME_DIR") { dirs.push(g.into()); }
        dirs.push(".".into()); dirs.push("..".into()); dirs.push("../samples/game".into());
        for d in dirs {
            let Ok(b) = std::fs::read(d.join("vgafont.bin")) else { continue };
            if b.len() >= 4096 { return Some(parse_font(&b)); }
        }
        Some(parse_font(OPEN_FONT))
    }).as_ref()
}

pub fn tall_text(cv: &mut Canvas, x: i32, y: i32, s: &str, c: u32) {
    if let Some(f) = ui_font() {
        for (i, ch) in s.chars().enumerate() {
            let n = (ch as usize).min(255);
            for ry in 0..16 { let row = f.vga[n * 16 + ry]; for rx in 0..8 { if row >> (7 - rx) & 1 == 1 { cv.rect(x + i as i32 * 8 + rx, y + ry as i32, 1, 1, c); } } }
        }
        return;
    }
    for (i, ch) in s.chars().enumerate() {
        let g = BASIC_LEGACY.get(ch as usize).copied().unwrap_or([0; 8]);
        for (ry, row) in g.iter().enumerate() { for rx in 0..8 { if row >> rx & 1 == 1 { cv.rect(x + i as i32 * 8 + rx, y + ry as i32 * 2, 1, 2, c); } } }
    }
}

/// A menu's shortcut letter in the original's bold face (falls back to the plain text when the letter or the font file is missing).
fn key_text(cv: &mut Canvas, x: i32, y: i32, key: &str, c: u32) {
    if let (Some(f), Some(k)) = (ui_font(), key.bytes().next()) {
        if key.len() == 1 { if let Some((_, rows)) = f.keys.iter().find(|(l, _)| *l == k) {
            for (ry, r) in rows.iter().enumerate() { for rx in 0..16 { if r >> (15 - rx) & 1 == 1 { cv.rect(x + rx, y + 3 + ry as i32, 1, 1, c); } } }
            return;
        } }
    }
    tall_text(cv, x + 11 - 8 * key.len() as i32, y + 1, key, c);
}

/// Draw a list of (label, hot letter, shortcut) rows at (mx, my) with width mw, laid out as the original's menu: a black frame, rows of 19 px,
/// the selected row inverted (18 px), the hot letter underlined.
pub fn draw_list(cv: &mut Canvas, mx: i32, my: i32, mw: i32, rows: &[(&str, char, &str)], sel: usize) {
    let h = rows.len() as i32 * RH + 1;
    // the row that is being pressed lights up before it runs
    let sel = (0..rows.len()).find(|&k| online::tapped((mx, my + 1 + k as i32 * RH, mw, RH))).unwrap_or(sel);
    cv.rect(mx, my, mw + 1, h + 2, 0xFF_00_00_00); cv.rect(mx + 1, my + 1, mw - 1, h, 0xFF_FF_FF_FF);
    // with no row lit (menu just opened by a mouse press) the original's top line is white, not black
    if sel >= rows.len() { cv.rect(mx + 1, my, mw - 1, 1, 0xFF_FF_FF_FF); }
    for (k, (label, hot, key)) in rows.iter().enumerate() {
        let y = my + 1 + k as i32 * RH;
        let (bg, fg) = if k == sel { (0xFF_00_00_00, 0xFF_FF_FF_FF) } else { (0xFF_FF_FF_FF, 0xFF_00_00_00) };
        cv.rect(mx + 1, y, mw - 1, RH - 1, bg);
        tall_text(cv, mx + 8, y + 1, label, fg);
        if !key.is_empty() { key_text(cv, mx + mw - 19, y, key, fg); }
        if let Some(p) = label.to_ascii_uppercase().find(*hot) { cv.rect(mx + 7 + p as i32 * 8, y + 14, 9, 1, fg); }
    }
}

pub fn draw_menu(app: &App, cv: &mut Canvas, sel: usize) {
    let (id, sw) = (app.menu_id, app.etext.look());
    let (mx, mw) = geom(id);
    let rows: Vec<(&str, char, &str)> = match id { 0 => file_items(sw).iter().map(|i| (i.0, i.1, i.2)).collect(), 1 => items(app.board_foe().is_some()).iter().map(|i| (i.0, i.1, i.2)).collect(), _ => help_rows(sw).iter().map(|r| r.0).collect() };
    draw_list(cv, mx, 24, mw, &rows, sel);
}

impl App {
    pub fn open_menu(&mut self) { self.learn_select(); self.menu = Some(0); self.menu_id = 1; self.sfx(sound::Sfx::Click); }
    pub fn open_file_menu(&mut self) { self.learn_select(); self.menu = Some(0); self.menu_id = 0; self.sfx(sound::Sfx::Click); }
    pub fn open_help_menu(&mut self) { self.menu = Some(0); self.menu_id = 2; self.sfx(sound::Sfx::Click); }
    /// Open menu `id` (0 File, 1 Commands, 2 Help) from the bar with the mouse: no row is lit until the button comes up.
    pub fn open_bar(&mut self, id: u8) { self.menu = Some(NOSEL); self.menu_id = id; self.sfx(sound::Sfx::Click); }
    /// The bar title (menu id) under a point of the top bar, if any.
    pub fn bar_title_at(p: (i32, i32)) -> Option<u8> { if p.1 >= 0 && p.1 < 23 && p.0 >= 0 && p.0 < 176 { Some(if p.0 < 48 { 0 } else if p.0 < 128 { 1 } else { 2 }) } else { None } }
    /// Per frame: the original closes the open menu when another bar title is pressed, and opens that title's menu only if the button is
    /// still down a moment later (a quick click on another title just closes; measured: 0.15 s closes, 0.6 s switches).
    pub fn bar_tick(&mut self, p: (i32, i32), down: bool) {
        if let Some((id, t0)) = self.bar_hold {
            if !down { self.bar_hold = None; }
            else if t0.elapsed().as_millis() >= 300 { self.bar_hold = None; if Self::bar_title_at(p) == Some(id) && self.menu.is_none() { self.open_bar(id); } }
        }
    }

    fn run(&mut self, a: Act) {
        self.menu = None;
        self.sfx(sound::Sfx::Click);
        // on the title screen only Options and Sound work; the rest says so (as the original)
        if self.title.is_some() && !matches!(a, Act::Options | Act::Sound) { self.pop("Available only during game.", &[]); return; }
        match a {
            Act::EndTurn => { self.learn_end_turn(); }
            Act::Options => self.open_options(),
            Act::Status => self.show_status(),
            Act::Settings => self.show_settings(),
            Act::Sound => self.open_sound(),
            Act::Vision => self.open_vision(),
            Act::Chat => self.board_chat(),
        }
    }

    /// Leaving a game (File > Exit, New): an unfinished one against the computer first offers the look at the other side (0x18C83).
    pub fn leave_game(&mut self, to: Leaving) {
        if self.leaves_unfinished() {
            self.picker = None; self.newgame = None; self.leaving = Some(to);
            self.won_view = self.g.flags[1 - self.side()]; self.won_fill = None; self.held_scores = None;
            self.mode = Mode::Won; self.eog = 1;
        } else { self.leave_on(to); }
    }
    pub fn leaves_unfinished(&self) -> bool { self.title.is_none() && self.ai.is_some() && self.online.is_none() && self.demo.is_none() && self.mode == Mode::Play && self.g.winner.is_none() }
    pub fn to_title(&mut self) { self.mode = Mode::Pass; self.title = load_title(&self.dir); self.tmenu = Some(titlemenu::TitleMenu::new()); self.open_file_menu_quiet(); }
    pub fn leave_on(&mut self, to: Leaving) {
        self.ended = None;
        match to {
            // back to the title picture; Exit there ends the program (moves of an online turn are kept, see keep.rs)
            Leaving::Exit => {
                self.keep_tick();
                let list = self.online.is_some() && self.ui.client.token.is_some();
                self.keep = None; self.online = None; self.ui.foe.clear(); self.base = None; self.ai = None; self.ai_playback = false; self.actions.clear(); self.start_snapshot = None;
                self.anim = None; self.cap_show = None; self.step_anim = None; self.pending_slide = None; self.pending_step = None; self.panel_hold = None; self.hold = None; self.auto = false;
                self.picker = None; self.popup = None; self.confirm = None; self.move_dlg = false; self.placing = None; self.gmap = false; self.viewer_log.clear(); self.ghosts = vec![None; 50]; self.msgs.clear();
                // (an online game leads back to the list of games)
                if list { self.mode = Mode::Pass; self.enter_online(); self.ui.screen = online::Screen::Lobby; self.refresh_games(); } else { self.to_title(); }
            }
            // the old game is over: a cancelled New Game ends at the title picture
            Leaving::New => {
                self.ai = None; self.mode = Mode::Play; self.viewer_log.clear(); self.ghosts = vec![None; 50];
                self.title = load_title(&self.dir); self.tmenu = None; self.open_new_game(true);
            }
        }
    }

    /// One File-menu entry, from the title screen or from a running game.
    pub fn file_act(&mut self, a: FileAct) {
        self.menu = None;
        self.sfx(sound::Sfx::Click);
        let on_title = self.title.is_some();
        match a {
            FileAct::Demo => if on_title { self.start_demo() } else { self.pop("Demo/Tutorial", &["Start the demo from the title screen."]) },
            FileAct::New => { let at_title = self.title.is_some(); self.tmenu = None; if !at_title { self.title = None; } self.open_new_game(at_title); }
            FileAct::Load => self.open_picker(),
            FileAct::MapBuilder => { self.menu = None; match mapedit::Editor::open(&self.dir, load_pair_table(&self.dir)) { Ok(mut e) => { e.modern = self.opts.modern; e.left_was = true; e.eat = true; self.mapedit = Some(e) } Err(why) => self.popup = Some(("Map Builder".to_string(), vec![why])) } }
            FileAct::Online => self.online_from_title(),
            FileAct::Save => if on_title { self.pop("Must first be playing a game", &[]) } else { self.open_save() },
            FileAct::Scores => self.show_scores(), // (over the title picture when no game runs)
            FileAct::About => self.open_about(),
            FileAct::Order => self.open_advert(None),
            FileAct::Page(t) => self.open_advert(Some(t)),
            // the original prints the form on LPT1 without asking; with no printer there it shows this box
            FileAct::Print => self.pop("Printer Problems", &["Printer may be offline or not LPT1"]),
            FileAct::Exit => if on_title { std::process::exit(0) } else { self.picker = Some(filedlg::Dlg::Leave) },
        }
    }

    fn menu_pick(&mut self, id: u8, k: usize) {
        match id { 0 => { let a = file_items(self.etext.look())[k].3; self.file_act(a) }, 1 => if let Some(i) = items(self.board_foe().is_some()).get(k) { self.run(i.3) }, _ => { self.menu = None; self.sfx(sound::Sfx::Click); let t = help_rows(self.etext.look())[k].2; self.open_help(t); } }
    }

    pub fn menu_keys(&mut self, keys: &[Key]) {
        let Some(mut s) = self.menu else { return };
        let mut id = self.menu_id;
        for k in keys {
            let n = count(self, id);
            // Alt+F / Alt+C / Alt+H close the open menu
            if self.alt { if matches!(k, Key::F | Key::C | Key::H) {
                self.menu = None; return; // any Alt+F / C / H closes the open menu (observed: even another menu's letter)
            } }
            match k {
                Key::Escape => { self.menu = None; return; }
                Key::Up => s = if s >= n { n - 1 } else { (s + n - 1) % n },
                Key::Down => s = if s >= n { 0 } else { (s + 1) % n },
                Key::Left => { id = (id + 2) % 3; s = 0; }
                Key::Right => { id = (id + 1) % 3; s = 0; }
                Key::Enter => { if s >= n { s = 0; } self.menu_pick(id, s); return; }
                k => if let Some(ch) = key_char(*k) {
                    let hot: Vec<char> = match id { 0 => file_items(self.etext.look()).iter().map(|i| i.1).collect(), 1 => items(self.board_foe().is_some()).iter().map(|i| i.1).collect(), _ => help_rows(self.etext.look()).iter().map(|r| r.1).collect() };
                    if let Some(i) = hot.iter().position(|h| h.eq_ignore_ascii_case(&ch)) { self.menu_pick(id, i); return; }
                },
            }
        }
        self.menu_id = id;
        self.menu = Some(s);
    }

    /// Mouse while a menu is open (screen coordinates). As the original: hovering lights nothing; pressing a row runs it; pressing outside the
    /// menu closes it (and the press goes no further); pressing a bar title closes the menu (see `bar_tick` for switching); releasing the button
    /// after the menu was opened with the mouse lights the first row.
    pub fn menu_mouse(&mut self, p: (i32, i32), press: bool) {
        if self.menu == Some(NOSEL) && !self.mdown { self.menu = Some(0); }
        if !press { return; }
        if let Some(id) = Self::bar_title_at(p) {
            self.menu = None;
            if id != self.menu_id { self.bar_hold = Some((id, std::time::Instant::now())); }
            return;
        }
        let id = self.menu_id;
        let (mx, mw) = geom(id);
        let n = count(self, id);
        let inside = p.0 >= mx && p.0 < mx + mw && p.1 >= 24 && p.1 < 24 + n as i32 * RH + 3;
        if inside { let k = ((p.1 - 25).max(0) / RH) as usize; if k < n { self.menu = Some(k); self.menu_pick(id, k); } }
        else { self.menu = None; }
    }

    pub fn end_ask_keys(&mut self, keys: &[Key]) {
        for k in keys { match k { Key::Enter | Key::O => { self.end_ask = false; self.end_turn(); return; } Key::Escape | Key::N => { self.end_ask = false; return; } _ => {} } }
    }
    pub fn end_ask_click(&mut self, p: (i32, i32)) {
        let rects = online::box_geometry(0, 2).4;
        if let Some(k) = rects.iter().position(|r| online::in_rect(*r, p)) { self.end_ask = false; if k == 0 { self.end_turn(); } }
    }
}

pub fn draw_end_ask(app: &App, cv: &mut Canvas) { online::message_box(app, cv, "End Your Turn?", &[], &[("OK", 1), ("NO", 2)]); }

/// Where the player goes after leaving a running game.
#[derive(Clone, Copy, PartialEq)]
pub enum Leaving { Exit, New }
