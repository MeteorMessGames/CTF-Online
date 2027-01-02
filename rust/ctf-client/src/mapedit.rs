//! The map builder (File > Map Builder ...): the original MAPBUILD's editing screen inside the game. The map operations live in
//! `ctf_formats::mapedit`; this file is the screen, the keys and the dialogs. Its text comes from the player's own MAPBUILD.EXE.
use crate::*;
use ctf_formats::mapedit::{Clip, Grid, COLS as MC, ROWS as MR};

#[path = "mapmodern.rs"]
mod modern;

const VC: i32 = 20; // tiles across the map view
const VR: i32 = 19; // tiles down (the view starts under the 24 px bar)
const PAL_ORIGIN: (i32, i32) = (495, 164);
const PAL_COLS: i32 = 6;
/// The tile palette as the original lays it out, row by row (6 across, 13 down; the last row is cut off by the screen's edge).
const PAL: [u8; 78] = [
    26, 29, 30, 43, 34, 20, 48, 49, 50, 51, 54, 21, 68, 69, 70, 71, 73, 24, 81, 89, 90, 46, 93, 25, 46, 66, 78, 58, 38, 22, 74, 75, 57, 79, 99, 23,
    94, 95, 77, 59, 39, 27, 82, 83, 61, 84, 97, 28, 32, 33, 76, 92, 88, 91, 52, 53, 96, 98, 45, 65, 80, 85, 42, 31, 44, 86, 62, 64, 37, 55, 87, 35,
    60, 67, 56, 47, 36, 63,
];
/// W: the inner 4 woods squares (the middle of the palette's first woods group), two across and two down.
const WOODS_W: [u8; 4] = [49, 50, 69, 70];

/// Offsets of the texts inside the unpacked MAPBUILD.EXE.
mod txt {
    pub const LOAD: usize = 0x23b08; pub const SAVE: usize = 0x23b11; pub const BRUSH: usize = 0x23b74; pub const SAVE_FIRST: usize = 0x23bc8;
    pub const EXCHANGE: usize = 0x23be6; pub const FLIP: usize = 0x23c0d; pub const BLANK: usize = 0x23c30; pub const LOSE: usize = 0x23c55;
    pub const LEAVE: usize = 0x23c73; pub const CHECK: usize = 0x23c85; pub const MAP_EQ: usize = 0x246b9;
    pub const F_LOAD: usize = 0x24387; pub const F_SAVE: usize = 0x24397; pub const F_BLANK: usize = 0x243a4; pub const F_EXIT: usize = 0x243c8;
    pub const C_GLOBAL: usize = 0x243d8; pub const C_SCROLL: usize = 0x243f1; pub const C_GRID: usize = 0x24407;
    pub const NEED_NAME: usize = 0x24a01; pub const QUIT_DUP: usize = 0x24a45; pub const QUIT_MOVE: usize = 0x24a5e; pub const NO_DIR: usize = 0x24ace;
    pub const NO_SAVE: usize = 0x24b3c; pub const BAD_MAP: usize = 0x24977;
    pub const TRAIL: usize = 0x24216; pub const STREAM: usize = 0x2422c;
    pub const FROM: [usize; 4] = [0x24da9, 0x24dcb, 0x24def, 0x24e0e];
    pub const INFO: [usize; 6] = [0x24f8b, 0x24fad, 0x24fb5, 0x24fc7, 0x24fe2, 0x24ffb];
    pub const NOCLICK_T: [usize; 3] = [0x24be0, 0x24bf5, 0x24c17]; pub const NOCLICK_S: [usize; 3] = [0x24c3d, 0x24c53, 0x24c75];
    pub const HELP_START: usize = 0x1b603;
    pub const HELP_ITEMS: [usize; 5] = [0x24420, 0x2442c, 0x24431, 0x24445, 0x2444c];
    pub const T_TITLE: usize = 0x24d92; pub const S_TITLE: usize = 0x24d9d;
}

/// the Help menu's left edge and width
const HELP_MENU: (i32, i32) = (130, 170);
#[derive(Clone, Copy, PartialEq)]
enum Ask { Exchange, Flip, Blank, Lose, Leave, SaveFirst, Review }
enum Modal {
    None,
    Menu(u8, usize),
    File { save: bool, typed: String, files: Vec<String>, scroll: usize },
    Ask(Ask),
    Msg(String),
    Brush { w: String, h: String, on_h: bool },
}
#[derive(Clone, Copy, PartialEq)]
enum Tool { Paint, Dup(Option<(usize, usize)>), Move(Option<(usize, usize)>) }

/// Stream and Trail mode: arrow keys lay tiles from the pointer's square. `prev` is the way the last step went (the first arrow key only tells it).
struct Flow { trail: bool, from_pending: bool, info: bool, cell: (usize, usize), prev: usize }
/// Tile to lay for a step in direction `new` after one in `prev` (directions 0 up, 1 right, 2 down, 3 left); 99 = a turn the original refuses.
const TRAIL: [[u8; 4]; 4] = [[45, 98, 99, 96], [76, 31, 96, 99], [99, 92, 45, 76], [92, 99, 98, 31]];
const STREAM: [[u8; 4]; 4] = [[39, 59, 99, 77], [57, 58, 77, 99], [99, 79, 39, 57], [79, 99, 59, 58]];
const DIRS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];

pub struct Editor {
    grid: Grid,
    table: Option<ctf_formats::mapcodec::Table>,
    module: Vec<u8>,
    scroll: (i32, i32),
    cur: u8,
    picked: bool,
    brush: (usize, usize),
    help: Option<crate::help::Help>,
    grid_on: bool,
    nums: bool,
    scroll_mode: bool,
    glob: bool,
    flow: Option<Flow>,
    rng: u32,
    tool: Tool,
    clip: Option<(Clip, Option<((usize, usize), (usize, usize))>)>, // the copied area, and for Move the area to clear when it is pasted
    name: String,
    dirty: bool,
    modal: Modal,
    pub(crate) right_was: bool,
    pub(crate) left_was: bool, pub(crate) eat: bool,
    pub done: bool,
    /// Drive (true) or Directory was pressed in the file box: the App opens the box for it
    pub want_folder: Option<bool>,
    /// how far the file box's list and buttons stand to the right (the box is widened for a long path)
    pub file_shift: i32,
    /// Controls: Modern (mapmodern.rs); the window's edge the pointer is at, and whether the view moves on in this frame
    pub modern: bool, pub edge: (i32, i32),
    /// Esc: the App opens the Game Menu over the builder
    pub want_sys: bool,
    m: modern::State,
}

fn text(m: &[u8], at: usize) -> String { m.get(at..).map(|s| s.iter().take_while(|&&b| b != 0).map(|&b| b as char).collect()).unwrap_or_default() }

impl Editor {
    /// A menu, box or Help window is open.
    pub fn boxed(&self) -> bool { !matches!(self.modal, Modal::None) || self.help.is_some() }
    /// Opens the editor on a blank map. Without the player's MAPBUILD.EXE there is nothing to take the texts from: `Err(why)`.
    pub fn open(dir: &str, table: Option<ctf_formats::mapcodec::Table>) -> Result<Editor, String> {
        let exe = std::fs::read(format!("{dir}/MAPBUILD.EXE")).map_err(|_| "The map builder needs MAPBUILD.EXE from the original game in the game folder.".to_string())?;
        let module = ctf_formats::lzexe::unpack(&exe).map_err(|_| "MAPBUILD.EXE could not be read.".to_string())?;
        if text(&module, txt::LOAD) != "Load Map" { return Err("MAPBUILD.EXE is not the version this map builder knows (3.0).".into()); }
        Ok(Editor { grid: Grid::blank(), table, module, scroll: (40, 90), cur: 20, picked: false, brush: (1, 1), help: None, grid_on: false, nums: false, scroll_mode: false, glob: false, flow: None, rng: 0x2545_f491, tool: Tool::Paint, clip: None,
            name: String::new(), dirty: false, modal: Modal::None, right_was: false, left_was: false, eat: false, done: false, want_folder: None, file_shift: 0, modern: false, edge: (0, 0), want_sys: false, m: Default::default() })
    }
    /// Test hook for the screen dumps: put the editor into the state a dump spec names.
    pub fn preview(&mut self, spec: &str, dir: &str) {
        if let Some(w) = spec.strip_prefix("MapModern") { self.modern_preview(w); return; }
        match spec { "MapEditGlobal" => self.glob = true,
            "MapEditVerify" => { self.grid_on = true; self.nums = true; }
            "MapEditHelpMenu" => self.modal = Modal::Menu(2, 0),
            "MapEditCmd" => self.modal = Modal::Menu(1, 0),
            "MapEditBrush" => self.modal = Modal::Brush { w: String::new(), h: String::new(), on_h: false },
            "MapEditHelp" => self.open_help(0),
            "MapEditHelp2" => { self.open_help(0); if let Some(h) = self.help.as_mut() { h.page_down(); h.last = 0; } } "MapEditFile" => { self.open_file(false, dir); if let Modal::File { files, .. } = &self.modal { eprintln!("files {} dir {dir}", files.len()); } } "MapEditAsk" => self.modal = Modal::Ask(Ask::Review),
            "MapEditTrail" | "MapEditTrail2" => { self.flow = Some(Flow { trail: true, from_pending: spec == "MapEditTrail", info: spec == "MapEditTrail2", cell: (92, 42), prev: 0 }); }
            _ => {} }
    }
    fn t(&self, at: usize) -> String { text(&self.module, at) }
    /// Rows of the map in view: the modern controls have their buttons in the last one.
    fn vr(&self) -> i32 { VR - self.modern as i32 }
    fn clamp(&mut self) { self.scroll = (self.scroll.0.clamp(0, MR as i32 - self.vr()), self.scroll.1.clamp(0, MC as i32 - VC)); }
    fn tile_at(&self, p: (i32, i32)) -> Option<(usize, usize)> {
        if p.0 < 0 || p.0 >= VC * 24 || p.1 < 24 || p.1 >= 24 + self.vr() * 24 { return None; }
        Some(((self.scroll.1 + p.0 / 24) as usize, (self.scroll.0 + (p.1 - 24) / 24) as usize))
    }
    fn set_tile(&mut self, c: usize, r: usize, t: u8) { if self.grid.get(c, r) != t { self.grid.set(c, r, t); self.dirty = true; } }
    fn files(dir: &str) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_ascii_uppercase()).filter(|n| n.ends_with(".MAP")).collect()).unwrap_or_default();
        v.sort(); v
    }
    fn stem(f: &str) -> String { f.to_ascii_lowercase().trim_end_matches(".map").to_string() }

    fn file_menu_rows(&self) -> Vec<(String, char, String)> {
        let mut l = self.t(txt::F_LOAD); let key = if l.trim_end().ends_with('L') { l.pop(); l = l.trim_end().to_string(); "L" } else { "" };
        vec![(l.trim_end_matches(' ').to_string(), 'L', key.to_string()), (self.t(txt::F_SAVE), 'S', String::new()), (self.t(txt::F_BLANK), 'B', String::new()), (self.t(txt::F_EXIT), 'X', String::new())]
    }
    fn help_menu_rows(&self) -> Vec<(String, char, String)> {
        let own = self.modern.then(|| ("Modern Controls".to_string(), 'M', String::new()));
        txt::HELP_ITEMS.iter().zip(['Q', 'K', 'H', 'T', 'C']).map(|(&o, h)| (self.t(o).trim_end().to_string(), h, String::new())).chain(own).collect()
    }
    fn cmd_menu_rows(&self) -> Vec<(String, char, String)> {
        let g = self.t(txt::C_GLOBAL); let g = g.split("  ").next().unwrap_or("").trim_end().to_string();
        let s = if self.scroll_mode { self.t(txt::C_SCROLL).replace("ON", "OFF") } else { self.t(txt::C_SCROLL) };
        let r = if self.grid_on { self.t(txt::C_GRID).replace("ON", "OFF") } else { self.t(txt::C_GRID) };
        vec![(g, 'V', "ENTER".into()), (s.trim_end().to_string(), 'S', String::new()), (r.trim_end().to_string(), 'G', String::new())]
    }

    fn ask_title(&self, a: Ask) -> String {
        self.t(match a { Ask::Exchange => txt::EXCHANGE, Ask::Flip => txt::FLIP, Ask::Blank => txt::BLANK, Ask::Lose => txt::LOSE, Ask::Leave => txt::LEAVE, Ask::SaveFirst => txt::SAVE_FIRST, Ask::Review => txt::CHECK })
    }
    fn answer(&mut self, a: Ask, yes: bool, dir: &str) {
        self.modal = Modal::None;
        match (a, yes) {
            (Ask::Exchange, true) => { self.grid.exchange(); self.dirty = true; }
            (Ask::Flip, true) => { self.grid.flip(); self.dirty = true; }
            (Ask::Blank, true) => { self.grid = Grid::blank(); self.name.clear(); self.dirty = false; }
            (Ask::Lose, true) => self.open_file(false, dir),
            (Ask::Leave, true) => self.done = true,
            (Ask::SaveFirst, true) => self.open_file(true, dir),
            (Ask::SaveFirst, false) => self.modal = Modal::Ask(Ask::Leave),
            (Ask::Review, true) => {
                let errs = self.grid.review();
                for &(c, r, _) in &errs { self.grid.set(c, r, ctf_formats::woods::CHECK_TILE); }
                if !errs.is_empty() { self.dirty = true; }
                self.modal = Modal::Msg(if errs.is_empty() { "No errors found".into() } else { format!("{} errors found: marked with check tiles", errs.len()) });
            }
            _ => {}
        }
    }
    fn open_file(&mut self, save: bool, dir: &str) {
        self.modal = Modal::File { save, typed: if save { self.name.clone() } else { String::new() }, files: Self::files(dir), scroll: 0 };
    }
    /// The file box after a change of folder.
    pub fn relist(&mut self, dir: &str) { if let Modal::File { files, scroll, .. } = &mut self.modal { *files = Self::files(dir); *scroll = 0; } }
    fn accept_file(&mut self, dir: &str) {
        let Modal::File { save, typed, .. } = &self.modal else { return };
        let (save, name) = (*save, typed.trim().to_string());
        if name.is_empty() { self.modal = Modal::Msg(self.t(txt::NEED_NAME)); return; }
        let path = crate::filedlg::file_in(dir, &format!("{}.MAP", name.to_ascii_uppercase().trim_end_matches(".MAP")));
        let Some(table) = self.table.as_ref() else { self.modal = Modal::Msg(self.t(txt::BAD_MAP)); return };
        if save {
            match std::fs::write(&path, self.grid.to_file(table)) {
                Ok(_) => { self.name = name.to_ascii_lowercase(); self.dirty = false; self.modal = Modal::None; }
                Err(_) => self.modal = Modal::Msg(self.t(txt::NO_SAVE)),
            }
        } else {
            match std::fs::read(&path) {
                Ok(d) => match Grid::from_file(&d, table) {
                    Ok(g) => { self.grid = g; self.name = name.to_ascii_lowercase(); self.dirty = false; self.modal = Modal::None; self.history_clear(); }
                    Err(_) => self.modal = Modal::Msg(self.t(txt::BAD_MAP)),
                },
                Err(_) => self.modal = Modal::Msg(self.t(txt::NEED_NAME)),
            }
        }
    }
    /// The Help text as MAPBUILD.EXE keeps it: lines run on from "Quick Start" to "END OF HOME BBS"; each line starting with '<' opens a topic.
    fn help_topics(&self) -> Option<Vec<Vec<String>>> {
        let m = &self.module;
        let mut lines: Vec<String> = vec![]; let mut at = txt::HELP_START;
        loop {
            let l = text(m, at); at += l.len() + 1;
            let end = l.contains("END OF HOME BBS");
            lines.push(l);
            if end { break; }
            if lines.len() > 400 { return None; }
        }
        if lines[0].trim_start_matches('<').trim() != "Quick Start" { return None; }
        let mut topics: Vec<Vec<String>> = vec![];
        for l in lines { if l.starts_with('<') { topics.push(vec![]); } topics.last_mut()?.push(l); }
        Some(topics)
    }
    /// The wheel scrolls the Help window.
    pub fn wheel(&mut self, notches: i32) { if let Some(h) = self.help.as_mut() { h.wheel(notches); } }
    fn open_help(&mut self, topic: usize) {
        if topic == 5 { self.help = Some(crate::help::Help { topic: crate::modernhelp::TOPIC, ..crate::help::Help::new(vec![crate::modernhelp::builder_page()], 0) }); return; }
        // menu order: Quick Start, Keys, How To Build Woods, Tricks, Commands (the sixth topic, HOME BBS, is only reached by scrolling on)
        if let Some(mut t) = self.help_topics() { if self.modern { let mut own = crate::modernhelp::builder_page(); own.push(String::new()); t.insert(5.min(t.len()), own); } if topic < t.len() { self.help = Some(crate::help::Help::new(t, topic)); } }
    }
    /// Quit in the Game Menu: the same as File > Exit, which asks about a map that is not saved.
    pub fn leave(&mut self) { self.menu_pick(0, 3, ""); }
    fn menu_pick(&mut self, id: u8, k: usize, dir: &str) {
        self.modal = Modal::None;
        if id == 2 { self.open_help(k); return; }
        match (id, k) {
            (0, 0) => if self.dirty { self.modal = Modal::Ask(Ask::Lose) } else { self.open_file(false, dir) },
            (0, 1) => self.open_file(true, dir),
            (0, 2) => self.modal = Modal::Ask(Ask::Blank),
            (0, 3) => self.modal = Modal::Ask(if self.dirty { Ask::SaveFirst } else { Ask::Leave }),
            (1, 0) => self.glob = true,
            (1, 1) => self.scroll_mode = !self.scroll_mode,
            (1, 2) => self.grid_on = !self.grid_on,
            _ => {}
        }
    }

    /// One frame of input. `p` is the pointer in screen pixels; returns nothing: `done` says the editor wants to close.
    pub fn input(&mut self, keys: &[Key], p: Option<(i32, i32)>, left: bool, right: bool, shift: bool, ctrl: bool, alt: bool, dir: &str) {
        if self.modern { self.history_keep(); }
        self.frame_input(keys, p, left, right, shift, ctrl, alt, dir);
        if self.modern { self.history_keep(); }
    }
    fn frame_input(&mut self, keys: &[Key], p: Option<(i32, i32)>, left: bool, right: bool, shift: bool, ctrl: bool, alt: bool, dir: &str) {
        let (lpress, rpress) = (left && !self.left_was, right && !self.right_was);
        self.left_was = left; self.right_was = right;
        // a press that worked a box, a menu, the Help window or the whole map (or that opened the builder) must not also paint while it is held
        if !left { self.eat = false; } else if lpress && (self.help.is_some() || self.glob || !matches!(self.modal, Modal::None)) { self.eat = true; }
        let hold = left && !self.eat;
        let p = p.unwrap_or((-1, -1));
        // the Help window is modal and has the game's buttons
        if let Some(h) = self.help.as_mut() {
            let mut close = false;
            for k in keys { if h.key(k) { close = true; } }
            if lpress { if crate::help::Help::contains(p) { close |= h.click(p); } }
            if close { self.help = None; }
            return;
        }
        // dialogs first
        match &mut self.modal {
            Modal::None => {}
            Modal::Msg(_) => { if lpress || keys.iter().any(|k| matches!(k, Key::Enter | Key::Escape | Key::Space | Key::O)) { self.modal = Modal::None; } return; }
            Modal::Ask(a) => {
                let a = *a;
                let (_, _, _, _, rects) = online::box_geometry(0, 2);
                if lpress { if online::in_rect(rects[0], p) { self.answer(a, true, dir); } else if online::in_rect(rects[1], p) { self.answer(a, false, dir); if matches!(a, Ask::SaveFirst) {} } }
                for k in keys { match k { Key::Enter | Key::O => { self.answer(a, true, dir); return; } Key::Escape | Key::N => { self.answer(a, false, dir); return; } _ => {} } }
                return;
            }
            Modal::Brush { w, h, on_h } => {
                if lpress {
                    if online::in_rect((172, 284, 69, 42), p) { let (bw, bh) = (w.parse::<usize>().unwrap_or(1).clamp(1, 50), h.parse::<usize>().unwrap_or(1).clamp(1, 50)); self.brush = (bw, bh); self.modal = Modal::None; return; }
                    if online::in_rect((273, 283, 71, 44), p) { self.modal = Modal::None; return; }
                    if online::in_rect((175, 175, 161, 36), p) { *on_h = false; self.m.fresh = self.modern; } else if online::in_rect((175, 227, 161, 36), p) { *on_h = true; self.m.fresh = self.modern; }
                }
                for k in keys { match k {
                    Key::Escape => { self.modal = Modal::None; return; }
                    Key::Tab => { *on_h = !*on_h; self.m.fresh = self.modern; }
                    Key::Enter => { if !*on_h { *on_h = true; self.m.fresh = self.modern; } else {
                        let (bw, bh) = (w.parse::<usize>().unwrap_or(1).clamp(1, 50), h.parse::<usize>().unwrap_or(1).clamp(1, 50));
                        self.brush = (bw, bh); self.modal = Modal::None; return; } }
                    Key::Backspace => { self.m.fresh = false; if *on_h { h.pop(); } else { w.pop(); } }
                    k => if let Some(ch) = key_char(*k).filter(|c| c.is_ascii_digit()) { let f = if *on_h { &mut *h } else { &mut *w }; if std::mem::take(&mut self.m.fresh) { f.clear(); } if f.len() < 2 { f.push(ch); } },
                } }
                return;
            }
            Modal::File { .. } => { self.file_input(keys, p, lpress, dir); return; }
            Modal::Menu(id, sel) => {
                let (id, n) = (*id, [4, 3, 5 + self.modern as usize][*id as usize]);
                for k in keys { match k {
                    Key::Escape => { self.modal = Modal::None; return; }
                    Key::Up => *sel = (*sel + n - 1) % n, Key::Down => *sel = (*sel + 1) % n,
                    Key::Left => { self.modal = Modal::Menu((id + 2) % 3, 0); return; }
                    Key::Right => { self.modal = Modal::Menu((id + 1) % 3, 0); return; }
                    Key::Enter => { let s = *sel; self.menu_pick(id, s, dir); return; }
                    _ => {}
                } }
                if lpress {
                    let (mx, mw) = [(0, 192), (48, 208), (HELP_MENU.0, HELP_MENU.1)][id as usize];
                    for k in 0..n as i32 { if online::in_rect((mx, 25 + 19 * k, mw, 19), p) { self.menu_pick(id, k as usize, dir); return; } }
                    self.modal = Modal::None;
                }
                return;
            }
        }
        if self.glob {
            if lpress && p.0 >= 40 && p.0 < 440 && p.1 >= 80 && p.1 < 280 {
                self.scroll = ((p.1 - 80) / 2 - self.vr() / 2, (p.0 - 40) / 2 - VC / 2); self.clamp();
            }
            if lpress || rpress || !keys.is_empty() { self.glob = false; }
            return;
        }
        if self.modern && self.modern_bar(keys, p, lpress, rpress) { return; }
        if self.flow.is_some() { self.flow_input(keys, p, lpress, rpress); return; }
        // keys
        let step = if shift { 8 } else { 1 };
        for k in keys {
            match k {
                Key::Up => self.scroll.0 -= step, Key::Down => self.scroll.0 += step, Key::Left => self.scroll.1 -= step, Key::Right => self.scroll.1 += step,
                Key::Enter => self.glob = true,
                Key::Escape if self.modern && !self.tool_is_away() => self.choose(modern::MTool::Paint),
                Key::Escape if self.tool != Tool::Paint => self.tool = Tool::Paint,
                Key::Escape | Key::F12 => { self.want_sys = true; return; }
                Key::F10 => self.modal = Modal::Menu(0, 0),
                Key::F | Key::C | Key::H if alt => self.modal = Modal::Menu(match k { Key::F => 0, Key::C => 1, _ => 2 }, 0),
                _ if alt => {}
                Key::Z | Key::Y if ctrl && self.modern => self.step_back(*k == Key::Y || shift),
                Key::B if ctrl => { self.m.fresh = self.modern; self.modal = Modal::Brush { w: self.brush.0.to_string(), h: self.brush.1.to_string(), on_h: false } }
                k => self.letter(*k, p, dir),
            }
            if !matches!(self.modal, Modal::None) { return; }
        }
        self.clamp();
        // scroll mode: the screen follows the pointer at its edge
        if self.scroll_mode && (0..640).contains(&p.0) {
            if p.0 <= 0 { self.scroll.1 -= 1; } else if p.0 >= VC * 24 - 1 && p.0 < VC * 24 + 4 { self.scroll.1 += 1; }
            if p.1 >= 0 && p.1 <= 25 { self.scroll.0 -= 1; } else if p.1 >= 24 + self.vr() * 24 - 2 { self.scroll.0 += 1; }
            self.clamp();
        }
        if self.modern && self.edge != (0, 0) { self.scroll.0 += self.edge.0; self.scroll.1 += self.edge.1; self.clamp(); }
        // the bar
        if lpress && p.1 >= 0 && p.1 < 23 && p.0 < 176 { self.modal = Modal::Menu(if p.0 < 48 { 0 } else if p.0 < 128 { 1 } else { 2 }, 0); return; }
        if rpress && self.modern && !self.tool_is_away() { self.choose(modern::MTool::Paint); return; }
        if rpress { self.eat |= left && self.modern; self.glob = true; return; }
        // the palette
        if lpress && p.0 >= PAL_ORIGIN.0 && p.1 >= PAL_ORIGIN.1 {
            let (c, r) = ((p.0 - PAL_ORIGIN.0) / 24, (p.1 - PAL_ORIGIN.1) / 24);
            if c < PAL_COLS { if let Some(&t) = PAL.get((r * PAL_COLS + c) as usize) { self.cur = t; self.picked = true; if self.modern { self.choose(modern::MTool::Paint); } } }
            return;
        }
        // the minimap: a click moves the view there
        if lpress && p.0 >= 489 && p.0 < 631 && p.1 >= 4 && p.1 < 146 {
            let o = self.mini_origin();
            self.scroll = (o.0 + (p.1 - 4) / 2 - self.vr() / 2, o.1 + (p.0 - 489) / 2 - VC / 2); self.clamp(); self.eat |= self.modern; return;
        }
        if self.modern { self.modern_map(p, lpress, left && !self.eat); return; }
        // the map
        if let Some((c, r)) = self.tile_at(p) {
            if lpress {
                match self.tool {
                    Tool::Paint => { self.picked = true; self.set_tile(c, r, self.cur) }
                    Tool::Dup(a) | Tool::Move(a) => { let _ = a; }
                }
            } else if hold && self.tool == Tool::Paint { self.set_tile(c, r, self.cur); }
        }
    }

    fn letter(&mut self, k: Key, p: (i32, i32), dir: &str) {
        let at = self.tile_at(p);
        match (self.tool, k) {
            (Tool::Dup(_) | Tool::Move(_), Key::D | Key::M | Key::P | Key::Escape) => {}
            (Tool::Dup(_), _) => { self.modal = Modal::Msg(self.t(txt::QUIT_DUP)); self.tool = Tool::Paint; return; }
            (Tool::Move(_), _) => { self.modal = Modal::Msg(self.t(txt::QUIT_MOVE)); self.tool = Tool::Paint; return; }
            _ => {}
        }
        match k {
            Key::B => if let Some((c, r)) = at { let (w, h) = self.brush; let cur = self.cur; self.grid.brush(c, r, w, h, cur); self.dirty = true; },
            Key::C => if let Some((c, r)) = at { self.cur = self.grid.get(c, r); self.picked = true; },
            Key::D => if let Some((c, r)) = at { self.tool = match self.tool {
                Tool::Dup(Some(a)) => { self.clip = Some((self.grid.copy_rect(a, (c, r)), None)); Tool::Paint }
                Tool::Dup(None) => Tool::Dup(Some((c, r))),
                _ => Tool::Dup(Some((c, r))),
            }; },
            Key::M => if let Some((c, r)) = at { self.tool = match self.tool {
                Tool::Move(Some(a)) => { self.clip = Some((self.grid.copy_rect(a, (c, r)), Some((a, (c, r))))); Tool::Paint }
                _ => Tool::Move(Some((c, r))),
            }; },
            Key::P => if let Some((c, r)) = at { self.paste_at(c, r); },
            Key::E => self.modal = Modal::Ask(Ask::Exchange),
            Key::F => self.modal = Modal::Ask(Ask::Flip),
            Key::G => self.grid_on = !self.grid_on,
            Key::N => self.nums = !self.nums,
            Key::V => { let on = !(self.grid_on && self.nums); self.grid_on = on; self.nums = on; }
            Key::L => if self.dirty { self.modal = Modal::Ask(Ask::Lose) } else { self.open_file(false, dir) },
            Key::R => self.modal = Modal::Ask(Ask::Review),
            Key::S | Key::T => if let Some((c, r)) = at { self.flow = Some(Flow { trail: k == Key::T, from_pending: true, info: false, cell: (c, r), prev: 0 }); },
            Key::W | Key::I | Key::O | Key::Z => if let Some((c, r)) = at { self.woods_group(k, c as i32, r as i32); },
            _ => {}
        }
    }


    /// P: the copied area with its top left at (c, r); after Move the place it came from is cleared.
    fn paste_at(&mut self, c: usize, r: usize) {
        let Some((clip, src)) = self.clip.clone() else { return };
        if let Some((a, b)) = src { let blank = Grid(vec![ctf_formats::mapedit::GRASS; MC * MR]); self.grid.paste(&blank.copy_rect(a, b), a.0.min(b.0), a.1.min(b.1)); if let Some(cl) = self.clip.as_mut() { cl.1 = None; } }
        self.grid.paste(&clip, c, r); self.dirty = true;
    }
    /// W, I, O and Z: a fixed group of woods tiles around the pointer's square (c, r), laid one by one as MAPBUILD's routines 0xB712 (W), 0xA314 (I),
    /// 0xA3DB (O) and 0xB77E (Z) do; a tile outside columns 1..=198 and rows 1..=98 is skipped (routine 0xB613).
    fn woods_cells(k: Key) -> Vec<(i32, i32, u8)> {
        const W4: [(i32, i32, u8); 4] = [(0, 0, 49), (1, 0, 50), (0, 1, 69), (1, 1, 70)];
        const I4: [(i32, i32, u8); 4] = [(0, 0, 74), (1, 0, 75), (0, 1, 94), (1, 1, 95)];
        const O4: [(i32, i32, u8); 4] = [(0, 0, 32), (1, 0, 33), (0, 1, 52), (1, 1, 53)];
        const Z_RING: [(i32, i32, u8); 8] = [(0, -1, 29), (1, -1, 30), (-1, 0, 48), (-1, 1, 68), (2, 0, 51), (2, 1, 71), (0, 2, 89), (1, 2, 90)];
        match k { Key::W => W4.to_vec(), Key::I => I4.to_vec(), Key::O => O4.to_vec(), _ => W4.iter().chain(Z_RING.iter()).copied().collect() }
    }
    fn woods_group(&mut self, k: Key, c: i32, r: i32) {
        for (dc, dr, t) in Self::woods_cells(k) {
            let (cc, rr) = (c + dc, r + dr);
            if cc > 0 && cc < MC as i32 - 1 && rr > 0 && rr < MR as i32 - 1 { self.set_tile(cc as usize, rr as usize, t); }
        }
    }
    fn rand(&mut self) -> u32 { self.rng ^= self.rng << 13; self.rng ^= self.rng >> 17; self.rng ^= self.rng << 5; self.rng }
    /// The tile for a step in direction `d` after one in `prev`; None for a turn the original refuses.
    fn path_tile(&mut self, trail: bool, d: usize, prev: usize) -> Option<u8> {
        let t = if trail { TRAIL[d][prev] } else { STREAM[d][prev] };
        if t == 99 { return None; }
        if !trail { let r = self.rand(); if t == 39 && r % 2 != 0 { return Some(99) } else if t == 58 && r % 2 != 0 { return Some(78) } }
        Some(t)
    }
    fn flow_input(&mut self, keys: &[Key], p: (i32, i32), lpress: bool, rpress: bool) {
        let Some(mut f) = self.flow.take() else { return };
        if rpress { self.glob = true; }
        if lpress && self.tile_at(p).is_some() {
            let l = if f.trail { txt::NOCLICK_T } else { txt::NOCLICK_S };
            self.modal = Modal::Msg(format!("{}\n{}\n{}", self.t(l[0]), self.t(l[1]), self.t(l[2])));
        }
        for k in keys {
            let d = match k { Key::Up => Some(0), Key::Right => Some(1), Key::Down => Some(2), Key::Left => Some(3), _ => None };
            match (k, d) {
                (Key::Escape | Key::Q, _) => { self.flow = None; return; }
                (Key::Enter, _) => self.glob = true,
                (Key::C, _) => self.center_on(f.cell),
                (_, Some(d)) if f.from_pending => { f.prev = d; f.from_pending = false; f.info = true; }
                (_, Some(d)) => {
                    f.info = false;
                    let Some(t) = self.path_tile(f.trail, d, f.prev) else { continue };
                    let (c, r) = f.cell;
                    if c == 0 || c >= MC - 1 || r == 0 || r >= MR - 1 { continue; }
                    self.set_tile(c, r, t);
                    f.cell = ((c as i32 + DIRS[d].0) as usize, (r as i32 + DIRS[d].1) as usize); f.prev = d;
                    let (sr, sc) = self.scroll; let (cc, cr) = (f.cell.0 as i32, f.cell.1 as i32);
                    if sc + 2 > cc || sc + 17 < cc || sr + 2 > cr || sr + 16 < cr { self.center_on(f.cell); }
                }
                _ => {}
            }
        }
        self.flow = Some(f);
    }
    fn center_on(&mut self, cell: (usize, usize)) { self.scroll = (cell.1 as i32 - self.vr() / 2, cell.0 as i32 - VC / 2); self.clamp(); }

    fn file_input(&mut self, keys: &[Key], p: (i32, i32), lpress: bool, dir: &str) {
        let mut accept = false;
        let Modal::File { typed, files, scroll, .. } = &mut self.modal else { return };
        for k in keys { match k {
            Key::Escape => { self.modal = Modal::None; return; }
            Key::Enter => accept = true,
            Key::Backspace => { typed.pop(); }
            Key::Up | Key::Down if !files.is_empty() => {
                let cur = files.iter().position(|f| Self::stem(f) == typed.to_ascii_lowercase()); let n = files.len();
                let i = match (k, cur) { (Key::Up, Some(i)) => (i + n - 1) % n, (Key::Down, Some(i)) => (i + 1) % n, (Key::Down, None) => 0, _ => continue };
                *typed = Self::stem(&files[i]);
                if i < *scroll { *scroll = i; } else if i >= *scroll + FROWS { *scroll = i + 1 - FROWS; }
            }
            k => if let Some(ch) = key_char(*k) { if typed.len() < 12 { typed.push(ch.to_ascii_lowercase()); } },
        } }
        if lpress {
            let o = FILE_OFF; let p = (p.0 - self.file_shift, p.1);
            if online::in_rect(off(DRIVE, o), p) { self.want_folder = Some(true); return; }
            if online::in_rect(off(DIRECTORY, o), p) { self.want_folder = Some(false); return; }
            if online::in_rect(off(CANCEL, o), p) { self.modal = Modal::None; return; }
            if online::in_rect(off(OK, o), p) { accept = true; }
            if online::in_rect(off((163, 221, 16, 16), o), p) { *scroll = scroll.saturating_sub(1); }
            if online::in_rect(off((163, 373, 16, 16), o), p) { *scroll = (*scroll + 1).min(files.len().saturating_sub(FROWS)); }
            if online::in_rect(off((87, 224, 75, 16 * FROWS as i32), o), p) { let i = *scroll + ((p.1 - o.1 - 224) / 16) as usize; if let Some(f) = files.get(i) { *typed = Self::stem(f); } }
        }
        if accept { self.accept_file(dir); }
    }

    /// The minimap shows 71 x 71 squares around the view.
    fn mini_origin(&self) -> (i32, i32) { ((self.scroll.0 + 10 - 35).clamp(0, MR as i32 - 71), (self.scroll.1 + VC / 2 - 35).clamp(0, MC as i32 - 71)) }
}

const FROWS: usize = 10;
const FILE_OFF: (i32, i32) = (0, 25); // the editor's file dialog sits 25 px lower than the game's
const OK: (i32, i32, i32, i32) = (216, 202, 69, 42);
const CANCEL: (i32, i32, i32, i32) = (215, 346, 71, 44);
const DRIVE: (i32, i32, i32, i32) = (215, 263, 71, 23);
const DIRECTORY: (i32, i32, i32, i32) = (215, 303, 71, 23);
fn off(r: (i32, i32, i32, i32), o: (i32, i32)) -> (i32, i32, i32, i32) { (r.0 + o.0, r.1 + o.1, r.2, r.3) }


/// The woods tiles' labels shown by N / V: (text, colour) for tile `id`.
fn woods_label(id: u8) -> Option<(&'static str, u32)> {
    let ring = rgb(255, 223, 190);
    Some(match id {
        29 => ("1t", ring), 30 => ("2t", ring), 89 => ("3b", ring), 90 => ("4b", ring), 48 => ("1l", ring), 68 => ("3l", ring), 51 => ("2r", ring), 71 => ("4r", ring),
        49 => ("1", rgb(255, 255, 255)), 50 => ("2", rgb(255, 255, 255)), 69 => ("3", rgb(255, 255, 255)), 70 => ("4", rgb(255, 255, 255)),
        74 => ("1", rgb(255, 0, 0)), 75 => ("2", rgb(255, 0, 0)), 94 => ("3", rgb(255, 0, 0)), 95 => ("4", rgb(255, 0, 0)),
        32 => ("1", rgb(255, 255, 0)), 33 => ("2", rgb(255, 255, 0)), 52 => ("3", rgb(255, 255, 0)), 53 => ("4", rgb(255, 255, 0)),
        _ => return None,
    })
}
const LABEL_AT: (i32, i32) = (6, 6);

pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(e) = &app.mapedit else { return };
    let mut art = crate::modern::Board::icons(app.opts.modern_graphics);
    let a = &app.atlas;
    let (black, white) = (rgb(0, 0, 0), rgb(255, 255, 255));
    cv.rect(0, 0, W as i32, H as i32, rgb(0, 125, 0));
    // the map
    for vr in 0..e.vr() { for vc in 0..VC {
        let (r, c) = ((e.scroll.0 + vr) as usize, (e.scroll.1 + vc) as usize);
        art.tile(a, cv, e.grid.get(c, r), vc * 24, 24 + vr * 24);
    } }
    if e.nums { for vr in 0..e.vr() { for vc in 0..VC {
        if let Some((t, c)) = woods_label(e.grid.get((e.scroll.1 + vc) as usize, (e.scroll.0 + vr) as usize)) { a.gtext(cv, vc * 24 + LABEL_AT.0, 24 + vr * 24 + LABEL_AT.1, t, c); }
    } } }
    if e.grid_on { for vr in 0..e.vr() { for vc in 0..VC { for t in 0..24 {
        for (x, y) in [(vc * 24 + t, 24 + vr * 24), (vc * 24, 24 + vr * 24 + t)] { if x < 480 { cv.buf[y as usize * W + x as usize] = rgb(69, 81, 89); } }
    } } } }
    // the right-hand panel
    cv.rect(480, 0, 160, 480, rgb(0, 125, 0)); cv.rect(480, 0, 1, 480, black);
    cv.rect(488, 3, 144, 144, black);
    let o = e.mini_origin();
    for y in 0..71 { for x in 0..71 {
        let pat = a.mini_pattern(e.grid.get((o.1 + x) as usize, (o.0 + y) as usize));
        for k in 0..4 { cv.buf[(4 + y * 2 + k as i32 / 2) as usize * W + (489 + x * 2 + k as i32 % 2) as usize] = a.pal[pat[k] as usize]; }
    } }
    // the view's frame on the minimap
    let (fx, fy) = (489 + (e.scroll.1 - o.1) * 2, 4 + (e.scroll.0 - o.0) * 2);
    cv.frame(fx - 1, fy - 1, 42, e.vr() * 2 + 2, rgb(130, 0, 0));
    a.gtext(cv, 510, 147, &format!("{}{}", e.t(txt::MAP_EQ).trim_end(), if e.name.is_empty() { String::new() } else { format!(" {}", e.name) }), white);
    cv.rect(495, 164, 146, 313, rgb(146, 198, 36));
    for (i, &t) in PAL.iter().enumerate() {
        let (x, y) = (PAL_ORIGIN.0 + (i as i32 % PAL_COLS) * 24, PAL_ORIGIN.1 + (i as i32 / PAL_COLS) * 24);
        if x + 24 <= 640 && y < 480 { art.tile(a, cv, t, x, y); }
    }
    if e.nums { for (i, &t) in PAL.iter().enumerate() { if let Some((l, c)) = woods_label(t) { a.gtext(cv, PAL_ORIGIN.0 + (i as i32 % PAL_COLS) * 24 + LABEL_AT.0, PAL_ORIGIN.1 + (i as i32 / PAL_COLS) * 24 + LABEL_AT.1, l, c); } } }
    for k in 0..=PAL_COLS { cv.rect(PAL_ORIGIN.0 + k * 24, PAL_ORIGIN.1, 1, 313, rgb(69, 81, 89)); }
    for k in 0..14 { if PAL_ORIGIN.1 + k * 24 < 480 { cv.rect(PAL_ORIGIN.0, PAL_ORIGIN.1 + k * 24, 145, 1, rgb(69, 81, 89)); } }
    // the top bar
    cv.rect(0, 0, 480, 23, white); cv.rect(0, 23, 480, 1, black);
    let open = if let Modal::Menu(id, _) = e.modal { Some(id) } else { None };
    for (id, x0, w, label) in [(0u8, 0, 48, "File"), (1, 48, 80, "Commands"), (2, 128, 48, "Help")] {
        let sel = open == Some(id);
        if sel { cv.rect(x0, 0, w, 23, black); }
        let c = if sel { white } else { black };
        menu::tall_text(cv, x0 + 8, 4, label, c); cv.rect(x0 + 7, 17, 9, 1, c);
    }
    if let Some(f) = &e.flow {
        art.tile(a, cv, e.cur, 205, 0); cv.rect(192, 4, 72, 15, white);
        a.gtext(cv, 192, 4, &e.t(if f.trail { txt::TRAIL } else { txt::STREAM }), if f.trail { rgb(170, 138, 0) } else { rgb(0, 0, 255) });
    } else { match e.tool {
        Tool::Dup(_) => menu::tall_text(cv, 196, 4, "Duplicate", rgb(0, 170, 0)),
        Tool::Move(_) => menu::tall_text(cv, 196, 4, "Move", rgb(0, 170, 0)),
        Tool::Paint => { art.tile(a, cv, e.cur, 205, 0); if e.picked { menu::tall_text(cv, 240, 4, &e.cur.to_string(), rgb(0, 125, 0)); } }
    }
    }
    let m = e.tile_at(app.mpos);
    let (mr, mc) = m.map(|(c, r)| (r as i32, c as i32)).unwrap_or((e.scroll.0 + 9, e.scroll.1 + 10));
    menu::tall_text(cv, 266, 4, &format!("Mouse {},{}", mr, mc), rgb(0, 125, 0));
    menu::tall_text(cv, 374, 4, &format!("Screen {},{}", e.scroll.0, e.scroll.1), rgb(170, 138, 0));
    if let Some(f) = &e.flow {
        let (vc, vr) = (f.cell.0 as i32 - e.scroll.1, f.cell.1 as i32 - e.scroll.0);
        if (0..VC).contains(&vc) && (0..e.vr()).contains(&vr) { cv.frame(vc * 24, 24 + vr * 24, 24, 24, white); }
        if f.from_pending || f.info {
            let (title, lines): (String, Vec<String>) = if f.from_pending { (e.t(if f.trail { txt::T_TITLE } else { txt::S_TITLE }), txt::FROM.iter().map(|&o| e.t(o)).collect()) }
                else { (e.t(if f.trail { txt::T_TITLE } else { txt::S_TITLE }), txt::INFO.iter().map(|&o| e.t(o)).collect()) };
            let h = if f.from_pending { 200 } else { 232 };
            online::dialog_ex(app, cv, 130, 130, 281, h, &title, (0, 1));
            let ph = if f.from_pending { 89 } else { 122 };
            cv.rect(145, 170, 251, ph, online::PINK); online::bevel(cv, 145, 170, 251, ph, false);
            for (i, l) in lines.iter().enumerate() { a.gtext(cv, 160, 182 + 16 * i as i32, l, online::MAROON); }
        }
    }
    if e.modern { modern::draw(app, cv, e); }
    if e.glob {
        for y in 0..MR { for x in 0..MC {
            let pat = a.mini_pattern(e.grid.get(x, y));
            for k in 0..4 { cv.buf[(80 + y as i32 * 2 + k as i32 / 2) as usize * W + (40 + x as i32 * 2 + k as i32 % 2) as usize] = a.pal[pat[k] as usize]; }
        } }
        cv.frame(39, 79, 402, 202, black);
        let (fx, fy) = (40 + e.scroll.1 * 2, 80 + e.scroll.0 * 2);
        cv.frame(fx, fy, VC * 2 + 1, e.vr() * 2 + 2, rgb(255, 0, 0));
    }
    // menus and dialogs
    match &e.modal {
        Modal::Menu(id, sel) => {
            let rows = match *id { 0 => e.file_menu_rows(), 1 => e.cmd_menu_rows(), _ => e.help_menu_rows() };
            let r: Vec<(&str, char, &str)> = rows.iter().map(|(a, b, c)| (a.as_str(), *b, c.as_str())).collect();
            let (mx, mw) = [(0, 192), (48, 208), HELP_MENU][*id as usize];
            menu::draw_list(cv, mx, 24, mw, &r, *sel);
        }
        Modal::Ask(k) => online::message_box(app, cv, &e.ask_title(*k), &[], &[("OK", 1), ("NO", 2)]),
        Modal::Msg(m) => { let l: Vec<String> = m.split('\n').map(|s| s.to_string()).collect(); if l.len() > 1 { online::message_box(app, cv, &l[0], &l[1..], &[("OK", 1)]) } else { online::message_box(app, cv, m, &[], &[("OK", 1)]) } }
        Modal::Brush { w, h, on_h } => {
            online::dialog_ex(app, cv, 130, 130, 251, 214, &e.t(txt::BRUSH), (0, 1));
            for (i, (lab, v, cur)) in [("How wide:", w, !*on_h), ("How tall:", h, *on_h)].into_iter().enumerate() {
                let y = 175 + 52 * i as i32;
                cv.rect(175, y, 161, 36, online::PINK); online::bevel(cv, 175, y, 161, 36, false);
                a.gtext(cv, 190 + 10 * i as i32, y + 10, &format!("{lab} {v}{}", if cur && !v.is_empty() && online::caret_on() { "_" } else { "" }), online::MAROON);
            }
            let (okr, nor) = ((172, 284, 69, 42), (273, 283, 71, 44));
            let any = online::in_rect(okr, app.mpos) || online::in_rect(nor, app.mpos);
            online::button(app, cv, okr, "OK", 1, online::in_rect(okr, app.mpos) || !any);
            online::button_ex(app, cv, nor, "NO", 2, online::in_rect(nor, app.mpos), Some((39, 15)));
        }
        Modal::File { save, typed, files, scroll } => draw_file(app, cv, e, *save, typed, files, *scroll),
        Modal::None => {}
    }
    if let Some(h) = &e.help { crate::help::draw_window(app, cv, h); }
    sysmenu::draw(app, cv);
}

fn draw_file(app: &App, cv: &mut Canvas, e: &Editor, save: bool, typed: &str, files: &[String], scroll: usize) {
    let (maroon, black) = (online::MAROON, 0xFF_00_00_00u32);
    let (dx, dy) = FILE_OFF;
    let a = &app.atlas;
    let (path, wide) = newgame::path_line(app, app.maps_dir(), "*.map"); let m = wide / 2;
    online::dialog_ex(app, cv, 34 + dx, 72 + dy, 301 + wide, 339, &e.t(if save { txt::SAVE } else { txt::LOAD }), (0, 1));
    cv.rect(67 + dx, 120 + dy, 235 + wide, 59, online::PINK); online::bevel(cv, 67 + dx, 120 + dy, 235 + wide, 59, false);
    a.gtext(cv, 77 + dx, 127 + dy, "Directory:", maroon); a.gtext(cv, 142 + dx, 127 + dy, &path, maroon);
    a.gtext(cv, 98 + dx, 149 + dy, "Name:", maroon);
    cv.rect(142 + dx, 147 + dy, 108, 24, online::PINK); online::bevel(cv, 142 + dx, 147 + dy, 108, 24, false);
    a.gtext(cv, 152 + dx, 152 + dy, typed, black);
    if app.folder_ask.is_none() && app.popup.is_none() { online::caret(cv, 153 + dx + a.text_width(typed), 153 + dy); }
    let dx = dx + m;
    cv.rect(86 + dx, 194 + dy, 96, 197, online::PINK); online::bevel(cv, 86 + dx, 194 + dy, 96, 197, false);
    a.gtext(cv, 86 + dx + (96 - a.text_width("Maps")) / 2, 201 + dy, "Maps", maroon); // ("List of Files" in the original; as in New Game's Select Map)
    cv.rect(86 + dx, 219 + dy, 94, 1, online::SLATE); cv.rect(88 + dx, 220 + dy, 94, 1, online::WHITE);
    for (i, f) in files.iter().skip(scroll).take(FROWS).enumerate() {
        let y = 224 + dy + 16 * i as i32;
        let sel = !typed.is_empty() && Editor::stem(f) == typed.to_ascii_lowercase(); // as in the Load and Save boxes
        if sel { cv.rect(99 + dx, y + 1, 60, 15, maroon); }
        a.gtext(cv, 101 + dx, y, &Editor::stem(f), if sel { online::PINK } else { black });
    }
    cv.rect(163 + dx, 221 + dy, 16, 168, online::PINK); cv.rect(162 + dx, 221 + dy, 1, 168, black); cv.rect(179 + dx, 221 + dy, 1, 168, black);
    online::bevel(cv, 163 + dx, 221 + dy, 16, 16, true); newgame::arrow(cv, 163 + dx, 221 + dy, true);
    online::bevel(cv, 163 + dx, 373 + dy, 16, 16, true); newgame::arrow(cv, 163 + dx, 373 + dy, false);
    let span = 373 - 237 - 16; let maxs = files.len().saturating_sub(FROWS).max(1);
    online::bevel(cv, 163 + dx, 237 + dy + (span * scroll.min(maxs) / maxs) as i32, 16, 16, true);
    online::button(app, cv, off(OK, (FILE_OFF.0 + m, FILE_OFF.1)), "OK", 1, true);
    online::button(app, cv, off(DRIVE, (FILE_OFF.0 + m, FILE_OFF.1)), "Drive", 0, false);
    online::button(app, cv, off(DIRECTORY, (FILE_OFF.0 + m, FILE_OFF.1)), "Directory", 0, false);
    online::button_ex(app, cv, off(CANCEL, (FILE_OFF.0 + m, FILE_OFF.1)), "Cancel", 2, false, Some((31, 14)));
    crate::filedlg::draw_over(app, cv);
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game() -> Option<String> {
        ["../../original", "../../samples/game"].iter().find(|d| std::path::Path::new(&format!("{d}/MAPBUILD.EXE")).exists() && std::path::Path::new(&format!("{d}/CAPFLAG2.EXE")).exists()).map(|s| s.to_string())
    }
    fn press(e: &mut Editor, ks: &[Key], p: (i32, i32), dir: &str) { e.input(ks, Some(p), false, false, false, false, false, dir); }
    fn click(e: &mut Editor, p: (i32, i32), dir: &str) { e.input(&[], Some(p), true, false, false, false, false, dir); e.input(&[], Some(p), false, false, false, false, false, dir); }

    #[test]
    fn draw_save_reload_exchange() {
        let Some(g) = game() else { return };
        let tmp = std::env::temp_dir().join(format!("ctf-mapedit-test-{}", std::process::id())); std::fs::create_dir_all(&tmp).unwrap();
        let dir = tmp.to_string_lossy().to_string();
        std::fs::copy(format!("{g}/CAPFLAG2.EXE"), tmp.join("CAPFLAG2.EXE")).unwrap();
        let table = ctf_formats::mapcodec::Table::from_unpacked_module(&ctf_formats::lzexe::unpack(&std::fs::read(tmp.join("CAPFLAG2.EXE")).unwrap()).unwrap()).unwrap();
        std::fs::copy(format!("{g}/MAPBUILD.EXE"), tmp.join("MAPBUILD.EXE")).unwrap();
        let mut e = Editor::open(&dir, Some(table)).expect("opens"); eprintln!("mapedit test running in {dir}");
        // pick the palette's first tile (26) and paint it on the map at the pointer
        click(&mut e, (PAL_ORIGIN.0 + 5, PAL_ORIGIN.1 + 5), &dir); assert_eq!(e.cur, 26);
        click(&mut e, (100, 100), &dir);
        let (c, r) = e.tile_at((100, 100)).unwrap(); assert_eq!((c, r), (94, 43)); assert_eq!(e.grid.get(c, r), 26); assert!(e.dirty);
        // Exchange asks first; OK does it
        press(&mut e, &[Key::E], (100, 100), &dir); assert!(matches!(e.modal, Modal::Ask(Ask::Exchange)));
        press(&mut e, &[Key::Enter], (100, 100), &dir); assert_eq!(e.grid.get(194, 43), 26); assert_eq!(e.grid.get(94, 43), ctf_formats::mapedit::GRASS);
        // File > Save as "T1"
        press(&mut e, &[Key::F10], (100, 100), &dir); press(&mut e, &[Key::Down, Key::Enter], (100, 100), &dir);
        assert!(matches!(e.modal, Modal::File { save: true, .. }));
        press(&mut e, &[Key::T, Key::Key1, Key::Enter], (100, 100), &dir);
        assert!(matches!(e.modal, Modal::None)); assert!(!e.dirty); assert_eq!(e.name, "t1");
        let saved = std::fs::read(tmp.join("T1.MAP")).unwrap();
        // Blank, then Load it back
        e.grid = Grid::blank();
        press(&mut e, &[Key::L], (100, 100), &dir); press(&mut e, &[Key::T, Key::Key1, Key::Enter], (100, 100), &dir);
        assert_eq!(e.grid.get(194, 43), 26); assert_eq!(e.grid.to_file(e.table.as_ref().unwrap()), saved);
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn trail_and_stream_match_the_original() {
        let Some(g) = game() else { return };
        let mut e = Editor::open(&g, None).expect("opens");
        // pointer over map square (102, 47): scroll is (40, 90), so x = 12 * 24 + 5, y = 24 + 7 * 24 + 5
        let p = (12 * 24 + 5, 24 + 7 * 24 + 5);
        assert_eq!(e.tile_at(p), Some((102, 47)));
        press(&mut e, &[Key::T], p, &g); assert!(e.flow.is_some());
        press(&mut e, &[Key::Right, Key::Right, Key::Down, Key::Down, Key::Right, Key::Up, Key::Left], p, &g);
        // recorded from the original MAPBUILD (Trail Mode, "from" Right, then Right Down Down Right Up Left)
        for ((c, r), t) in [((102, 47), 31), ((103, 47), 92), ((103, 48), 45), ((104, 48), 92), ((103, 49), 96), ((104, 49), 98)] { assert_eq!(e.grid.get(c, r), t, "trail tile at {c},{r}"); }
        assert_eq!(e.grid.get(103, 50), ctf_formats::mapedit::GRASS);
        press(&mut e, &[Key::Escape], p, &g); assert!(e.flow.is_none());
        // Stream: the same keys lay the same shape, with the straight pieces drawn in one of two variants
        let q = (12 * 24 + 5, 24 + 15 * 24 + 5); let (c0, r0) = e.tile_at(q).unwrap();
        press(&mut e, &[Key::S], q, &g);
        press(&mut e, &[Key::Right, Key::Right, Key::Down, Key::Down, Key::Right, Key::Up, Key::Left], q, &g);
        let want: [((usize, usize), &[u8]); 6] = [((0, 0), &[58, 78]), ((1, 0), &[79]), ((1, 1), &[39, 99]), ((2, 1), &[79]), ((1, 2), &[77]), ((2, 2), &[59])];
        for ((dc, dr), ok) in want { let t = e.grid.get(c0 + dc, r0 + dr); assert!(ok.contains(&t), "stream tile {t} at +{dc},{dr}"); }
        // a turn straight back is refused and moves nothing
        press(&mut e, &[Key::Escape], q, &g);
        let mut e2 = Editor::open(&g, None).unwrap(); press(&mut e2, &[Key::T], p, &g); press(&mut e2, &[Key::Up, Key::Down], p, &g);
        assert_eq!(e2.grid.get(102, 47), ctf_formats::mapedit::GRASS);
    }

    #[test]
    fn woods_groups_follow_mapbuild() {
        let Some(g) = game() else { return };
        let mut e = Editor::open(&g, None).expect("opens");
        let p = (12 * 24 + 5, 24 + 7 * 24 + 5); let (c, r) = e.tile_at(p).unwrap();
        press(&mut e, &[Key::Z], p, &g);
        // Z = the standard 4 in the middle and 8 around them
        let want = [(0, 0, 49), (1, 0, 50), (0, 1, 69), (1, 1, 70), (0, -1, 29), (1, -1, 30), (-1, 0, 48), (-1, 1, 68), (2, 0, 51), (2, 1, 71), (0, 2, 89), (1, 2, 90)];
        for (dc, dr, t) in want { assert_eq!(e.grid.get((c as i32 + dc) as usize, (r as i32 + dr) as usize), t); }
        press(&mut e, &[Key::I], (p.0 + 96, p.1), &g); press(&mut e, &[Key::O], (p.0 + 168, p.1), &g);
        assert_eq!((e.grid.get(c + 4, r), e.grid.get(c + 5, r + 1)), (74, 95)); assert_eq!((e.grid.get(c + 7, r), e.grid.get(c + 8, r + 1)), (32, 53));
        // at the map's edge the tiles that fall outside are skipped
        let mut e2 = Editor::open(&g, None).unwrap(); e2.woods_group(Key::W, 198, 98);
        assert_eq!((e2.grid.get(198, 98), e2.grid.get(199, 98), e2.grid.get(198, 99)), (49, ctf_formats::mapedit::BORDER, ctf_formats::mapedit::BORDER));
    }

    #[test]
    fn help_menu_opens_the_five_topics() {
        let Some(g) = game() else { return };
        let mut e = Editor::open(&g, None).expect("opens");
        let t = e.help_topics().expect("text found");
        assert_eq!(t.len(), 6);
        assert!(t[0][0].contains("Quick Start") && t[1][0].contains("Keys") && t[5][0].contains("HOME BBS"));
        e.menu_pick(2, 3, &g);
        let h = e.help.as_ref().expect("Tricks open");
        assert!(h.lines[h.top].contains("Tricks"));
        e.input(&[Key::Escape], None, false, false, false, false, false, &g);
        assert!(e.help.is_none());
    }
}
