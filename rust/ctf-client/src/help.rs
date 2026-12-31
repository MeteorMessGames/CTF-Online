//! The original's Help window (0x15E73): the text comes from the player's own CAPFLAG2.EXE (tables at 0x3ED3:0xE6C), shown 21 lines at a time in the game's font
//! with PageUp / PageDown / LineUp / LineDown / Cancel. Lines starting with '<' are headings in red, with '~' sub-headings in blue. Scrolling runs on into the next topic.
use super::*;

const WIN: (i32, i32, i32, i32) = (30, 33, 426, 438);
const BOX: (i32, i32, i32, i32) = (45, 73, 396, 336);
pub const LINES: usize = 21;
const B_PAGEDOWN: (i32, i32, i32, i32) = (206, 415, 71, 23);
const B_PAGEUP: (i32, i32, i32, i32) = (106, 415, 71, 23);
const B_LINEDOWN: (i32, i32, i32, i32) = (206, 442, 71, 23);
const B_LINEUP: (i32, i32, i32, i32) = (106, 442, 71, 23);
const B_CANCEL: (i32, i32, i32, i32) = (306, 419, 71, 44);
/// the Terrain page is a picture page of its own (0x13DDF); topic number of the Help menu
pub const TERRAIN: usize = 12;
/// Playing Online: the guide (guide.rs), after the Modern Controls.
pub const ONLINE: usize = 14;

/// `last`: the scroll button used last (0 PageDown, 1 PageUp, 2 LineDown, 3 LineUp); the original draws it with the black ring (PageDown when the window opens), hovering changes nothing.
pub struct Help { pub lines: Vec<String>, pub topic: usize, pub top: usize, pub starts: Vec<usize>, pub last: u8, /** the window's title */ pub title: &'static str }

/// The 14 text topics of the original (EXE order: Quick Start ... WOW!), each a list of raw lines.
pub fn load_topics(dir: &str) -> Option<Vec<Vec<String>>> { load_pages(dir, 1..15) }
/// Pages of the same table; page 0 is the shareware's Ordering Info.
fn load_pages(dir: &str, pages: std::ops::Range<usize>) -> Option<Vec<Vec<String>>> {
    let exe = std::fs::read(crate::gamefiles::exe_path(dir)).ok()?;
    let m = lzexe::unpack(&exe).ok()?;
    let rd = |o: usize| -> Option<u16> { Some(u16::from_le_bytes([*m.get(o)?, *m.get(o + 1)?])) };
    let far = |seg: u16, off: u16| seg as usize * 16 + off as usize;
    // the shareware has its own 14 topics: no Modem, one on another game of theirs before the last two; v1.01 only the first ten
    let sw = crate::gamefiles::sw_version(&m);
    if crate::gamefiles::is_shareware(dir) && sw.is_none() { return None; }
    let (table, n) = sw.map_or((0x3ed3usize * 16 + 0xe6c, usize::MAX), |v| v.help_table());
    let mut topics = vec![];
    for i in pages.start..pages.end.min(n) {
        let arr = far(rd(table + 8 * i + 2)?, rd(table + 8 * i)?);
        let mut lines = vec![];
        for k in 0..600 {
            let (off, seg) = (rd(arr + 4 * k)?, rd(arr + 4 * k + 2)?);
            if off == 0 && seg == 0 { break; }
            let p = far(seg, off);
            let end = m[p..].iter().position(|&b| b == 0)?;
            lines.push(m[p..p + end].iter().map(|&c| c as char).collect());
        }
        topics.push(lines);
    }
    Some(topics)
}

impl Help {
    pub(crate) fn new(topics: Vec<Vec<String>>, t0: usize) -> Help {
        let mut lines = vec![]; let mut starts = vec![];
        for t in &topics { starts.push(lines.len()); lines.extend(t.iter().cloned()); }
        let top = starts[t0.min(starts.len() - 1)];
        Help { lines, topic: t0, top, starts, last: 0, title: "Help" }
    }
    /// LineDown runs on until the last line is the first on the page (measured on the original: top 676 of 677 lines)
    /// Our own section stops with its last line at the bottom.
    fn max_top(&self) -> usize { self.lines.len().saturating_sub(if self.topic == modernhelp::TOPIC { LINES } else { 1 }) }
    /// PageDown of the original: a whole page on, as long as the next page still starts inside the text (the last page may be mostly empty).
    pub(crate) fn page_down(&mut self) { if self.top + LINES < self.lines.len() { self.top = (self.top + LINES).min(self.max_top()); } }
    pub(crate) fn scroll(&mut self, d: i32) { self.top = (self.top as i32 + d).clamp(0, self.max_top() as i32) as usize; }
}

impl App {
    /// The text of Help > Quick Start (empty when the program file is missing).
    pub fn quick_start(&self) -> Vec<String> {
        let Some(mut t) = self.etext.full.as_ref().map(|f| f.topics.clone()).or_else(|| load_topics(&self.dir)) else { return vec![] };
        modernhelp::weave(&mut t, self.opts.modern); if t.is_empty() { vec![] } else { t.swap_remove(0) }
    }
    pub fn open_help(&mut self, topic: usize) {
        if topic == ONLINE { self.open_guide(); return; }
        if topic == modernhelp::TOPIC { self.help = Some(Help { topic, ..Help::new(vec![modernhelp::page()], 0) }); return; }
        if topic == TERRAIN { self.help = Some(Help { lines: vec![], topic, top: 0, starts: vec![], last: 0, title: "Help" }); return; }
        // (an online game by the full rules: the full game's topics, from the server)
        match self.etext.full.as_ref().map(|f| f.topics.clone()).or_else(|| load_topics(&self.dir)) {
            Some(mut t) => { let t0 = if topic > 3 && self.etext.full.is_none() && crate::gamefiles::is_shareware(&self.dir) { topic - 1 } else { topic }; modernhelp::weave(&mut t, self.opts.modern); self.help = Some(Help::new(t, t0)) }
            None => self.pop("Help", &["The help text is read from CAPFLAG2.EXE,", "which was not found in the game folder."]),
        }
    }

    /// The shareware's advert pages: Ordering Info (a window of its own, "Registration") or a Help topic by its place in v1.4's table.
    pub fn open_advert(&mut self, topic: Option<usize>) {
        let h = match topic { None => load_pages(&self.dir, 0..1).map(|t| Help { title: "Registration", ..Help::new(t, 0) }), Some(k) => load_topics(&self.dir).map(|t| Help::new(t, k)) };
        match h { Some(h) => self.help = Some(h), None => self.pop("Help", &["The text is read from CAPTURE.EXE,", "which was not found in the game folder."]) }
    }

    pub fn help_keys(&mut self, keys: &[Key]) {
        for k in keys {
            let Some(h) = self.help.as_mut() else { return };
            if h.topic == TERRAIN && h.lines.is_empty() { if matches!(k, Key::Escape | Key::Enter | Key::O | Key::Space) { self.help = None; return; } continue; }
            match k {
                Key::Escape | Key::C => { self.help = None; return; }
                Key::Enter | Key::PageDown => { h.last = 0; h.page_down() }
                Key::PageUp => { h.last = 1; h.scroll(-(LINES as i32)) }
                Key::Down | Key::D => { h.last = 2; h.scroll(1) }
                Key::Up | Key::U => { h.last = 3; h.scroll(-1) }
                _ => {}
            }
        }
    }

    pub fn help_click(&mut self, p: (i32, i32)) {
        // the message box over the window is modal: only its OK button works
        if let Some((_, l)) = &self.popup { if online::in_rect(online::box_geometry(l.len(), 1).4[0], p) { self.popup = None; } return; }
        let Some(h) = self.help.as_mut() else { return };
        if h.topic == TERRAIN && h.lines.is_empty() { if online::in_rect(TERRAIN_OK, p) { self.help = None; } return; }
        // a left click outside the Help window (0x15E73): message 317 "To leave the help system ..."
        if !online::in_rect(WIN, p) { self.pop_id(317, &[]); return; }
        if online::in_rect(B_CANCEL, p) { self.help = None; }
        else if online::in_rect(B_PAGEDOWN, p) { h.last = 0; h.page_down(); }
        else if online::in_rect(B_PAGEUP, p) { h.last = 1; h.scroll(-(LINES as i32)); }
        else if online::in_rect(B_LINEDOWN, p) { h.last = 2; h.scroll(1); }
        else if online::in_rect(B_LINEUP, p) { h.last = 3; h.scroll(-1); }
    }
}

pub fn draw_help(app: &App, cv: &mut Canvas) {
    let Some(h) = &app.help else { return };
    if h.topic == TERRAIN && h.lines.is_empty() { draw_terrain_page(app, cv); return; }
    draw_window(app, cv, h);
}

impl Help {
    /// A click inside the window on one of its buttons (shared with the map builder's Help): true when Cancel was pressed.
    pub(crate) fn click(&mut self, p: (i32, i32)) -> bool {
        if online::in_rect(B_CANCEL, p) { return true; }
        if online::in_rect(B_PAGEDOWN, p) { self.last = 0; self.page_down(); }
        else if online::in_rect(B_PAGEUP, p) { self.last = 1; self.scroll(-(LINES as i32)); }
        else if online::in_rect(B_LINEDOWN, p) { self.last = 2; self.scroll(1); }
        else if online::in_rect(B_LINEUP, p) { self.last = 3; self.scroll(-1); }
        false
    }
    /// The scroll keys of the window; true when it should close.
    pub(crate) fn key(&mut self, k: &Key) -> bool {
        match k {
            Key::Escape | Key::C => return true,
            Key::Enter | Key::PageDown => { self.last = 0; self.page_down() }
            Key::PageUp => { self.last = 1; self.scroll(-(LINES as i32)) }
            Key::Down | Key::D => { self.last = 2; self.scroll(1) }
            Key::Up | Key::U => { self.last = 3; self.scroll(-1) }
            _ => {}
        }
        false
    }
    pub(crate) fn contains(p: (i32, i32)) -> bool { online::in_rect(WIN, p) }
}

/// A line of the Help's text: '<' a heading in red, '~' a sub-heading in blue.
pub fn text_line(app: &App, cv: &mut Canvas, x: i32, y: i32, l: &str) {
    let (txt, col) = match l.chars().next() { Some('<') => (&l[1..], 0xFF_FF_00_00), Some('~') => (&l[1..], 0xFF_00_00_FF), _ => (l, 0xFF_00_00_00) };
    app.atlas.gtext(cv, x, y, txt, col);
}
pub(crate) fn draw_window(app: &App, cv: &mut Canvas, h: &Help) {
    online::dialog_ex(app, cv, WIN.0, WIN.1, WIN.2, WIN.3, h.title, (0, 1));
    cv.rect(BOX.0, BOX.1, BOX.2, BOX.3, online::PINK); online::bevel(cv, BOX.0, BOX.1, BOX.2, BOX.3, false);
    for (k, l) in h.lines.iter().skip(h.top).take(LINES).enumerate() { text_line(app, cv, 66, 83 + 15 * k as i32, l); }
    // the button used last carries the original's 2 px ring: a body one pixel smaller on every side, label 1 px lower
    let btn = |cv: &mut Canvas, r: (i32, i32, i32, i32), label: &str, ring: bool, lab: Option<(i32, i32)>| {
        let (lx, ly) = lab.unwrap_or(((r.2 - app.atlas.text_width(label)) / 2, (r.3 - 15) / 2));
        if ring { online::button_ex(app, cv, (r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), label, 0, true, Some((if lab.is_some() { lx } else { lx - 1 }, ly))); }
        else { online::button_ex(app, cv, r, label, 0, false, Some((lx, ly))); }
    };
    let l = h.last;
    btn(cv, B_PAGEUP, "PageUp", l == 1, None);
    btn(cv, B_PAGEDOWN, "PageDown", l == 0, Some((5, 4)));
    btn(cv, B_LINEUP, "LineUp", l == 3, Some((16, 4)));
    btn(cv, B_LINEDOWN, "LineDown", l == 2, None);
    online::button_ex(app, cv, B_CANCEL, "Cancel", 2, false, Some((31, 14)));
}

const TERRAIN_OK: (i32, i32, i32, i32) = (181, 421, 69, 42);

/// The Terrain page keeps the old layout until it is compared with the original (UNVERIFIED).
fn draw_terrain_page(app: &App, cv: &mut Canvas) {
    online::dialog_ex(app, cv, 19, 36, 436, 436, &app.etext.at(6094), (0, 1));
    cv.rect(34, 76, 406, 336, online::PINK); online::bevel(cv, 34, 76, 406, 336, false);
    draw_terrain(app, cv);
    online::button(app, cv, TERRAIN_OK, &app.etext.at(6536), 1, true);
}

/// "How Terrain Effects Movement": the original's picture page (tiles and names; the texts are read from CAPFLAG2.EXE, coordinates measured from the original's screen).
fn draw_terrain(app: &App, cv: &mut Canvas) {
    let (ox, oy) = (0, 31);
    let (red, blue, black) = (rgb(255, 0, 0), rgb(0, 0, 255), rgb(0, 0, 0));
    let t = |cv: &mut Canvas, id: u8, x: i32, y: i32| app.atlas.tile(cv, id, x + ox, y + oy);
    let g = |cv: &mut Canvas, x: i32, y: i32, s: &str, c: u32| app.atlas.gtext(cv, x + ox + 1, y + oy - 1, s, c);
    for (y, head, l1, l2) in [(62, &app.etext.at(6126), &app.etext.at(6141), &app.etext.at(6176)),
                              (164, &app.etext.at(6262), &app.etext.at(6278), &app.etext.at(6314)),
                              (268, &app.etext.at(6401), &app.etext.at(6416), &app.etext.at(6452))] {
        let dy = [4, 3, 0][[62, 164, 268].iter().position(|v| *v == y).unwrap()];
        g(cv, 43, y - 6 + dy, head, red);
        let hx = [129, 145, 138][[62, 164, 268].iter().position(|v| *v == y).unwrap()];
        g(cv, hx, y - 6 + dy, l1, blue); g(cv, hx, y + 9 + dy, l2, blue);
    }
    // tiles: grids of 24 px tiles at the original's positions
    t(cv, 46, 134, 94); t(cv, 46, 158, 94); t(cv, 76, 134, 118); t(cv, 31, 158, 118);
    t(cv, 56, 252, 94); t(cv, 56, 276, 94); t(cv, 37, 252, 118); t(cv, 37, 276, 118);
    t(cv, 36, 374, 94); t(cv, 36, 398, 94); t(cv, 87, 374, 118); t(cv, 87, 398, 118);
    t(cv, 66, 134, 195); t(cv, 66, 158, 195); t(cv, 80, 134, 219); t(cv, 80, 158, 219);
    t(cv, 21, 242, 195); t(cv, 23, 266, 195); t(cv, 73, 242, 219); t(cv, 34, 266, 219);
    t(cv, 81, 374, 195); t(cv, 81, 398, 195); t(cv, 82, 374, 219); t(cv, 83, 398, 219);
    t(cv, 49, 134, 296); t(cv, 50, 158, 296); t(cv, 69, 134, 320); t(cv, 70, 158, 320); t(cv, 57, 134, 344); t(cv, 58, 158, 344);
    t(cv, 20, 242, 296); t(cv, 22, 266, 296); t(cv, 53, 290, 296); t(cv, 95, 314, 296); t(cv, 26, 242, 320); t(cv, 26, 266, 320); t(cv, 84, 242, 344); t(cv, 84, 266, 344);
    t(cv, 93, 374, 320); t(cv, 93, 398, 320);
    g(cv, 63, 100, &app.etext.at(6213), black); g(cv, 63, 124, &app.etext.at(6238), black); g(cv, 193, 100, &app.etext.at(6221), black); g(cv, 207, 114, &app.etext.at(6250), black); g(cv, 323, 100, &app.etext.at(6230), black); g(cv, 328, 114, &app.etext.at(6250), black); g(cv, 67, 201, &app.etext.at(6351), black); g(cv, 77, 225, &app.etext.at(6377), black); g(cv, 200, 201, &app.etext.at(6360), black); g(cv, 200, 225, &app.etext.at(6384), black); g(cv, 304, 201, &app.etext.at(6366), black); g(cv, 304, 225, &app.etext.at(6390), black); g(cv, 77, 314, &app.etext.at(6489), black); g(cv, 77, 350, &app.etext.at(6521), black); g(cv, 184, 302, &app.etext.at(6496), black); g(cv, 200, 326, &app.etext.at(6506), black); g(cv, 200, 350, &app.etext.at(6529), black); g(cv, 312, 326, &app.etext.at(6511), black);
}

/// The original greys the menu bar while its Help window (the text pages, 0x15DFA) is open; the Terrain picture page and other dialogs leave it black.
pub fn text_help_open(app: &App) -> bool { app.help.as_ref().map_or(false, |h| !(h.topic == TERRAIN && h.lines.is_empty())) }

#[cfg(test)]
mod tests {
    use super::*;
    /// Every Help page of the shareware v1.4 opens at its own heading (CTF_SW_DIR).
    #[test]
    fn shareware_help_topics() {
        let Ok(sw) = std::env::var("CTF_SW_DIR") else { return };
        let t = load_topics(&sw).unwrap();
        let heads: Vec<String> = t.iter().map(|l| l[0].trim_start_matches('<').trim().to_lowercase()).collect();
        for (i, h) in ["quick", "movement", "mouse", "keyboard", "maps", "misc", "control", "hints", "vision", "detail", "commercial", "rescue", "home", "wow"].iter().enumerate() { assert!(heads[i].starts_with(h), "{i}: {heads:?}"); }
    }
    /// The Help text with our section in it, and the notes of the modern controls only while they are on.
    #[test]
    fn modern_controls_in_the_running_text() {
        let heads = |t: &Vec<Vec<String>>| t.iter().map(|l| l[0].trim_start_matches('<').trim().to_lowercase()).collect::<Vec<_>>();
        let dirs = [std::env::var("CTF_GAME_DIR").unwrap_or_else(|_| "../../samples/game".into()), std::env::var("CTF_SW_DIR").unwrap_or_default()];
        for d in dirs {
            let Some(t) = load_topics(&d) else { continue };
            let (mut on, mut off) = (t.clone(), t.clone()); modernhelp::weave(&mut on, true); modernhelp::weave(&mut off, false);
            let k = heads(&off).iter().position(|h| h.starts_with("modern")).unwrap(); assert!(heads(&off)[k - 1].starts_with("commercial"), "{:?}", heads(&off));
            assert_eq!(heads(&on), heads(&off)); let own = off.remove(k); off[k - 1].extend(own[modernhelp::page().len() + 1..].iter().cloned()); assert!(off == t, "the original's pages stay as they are");
            assert_eq!(on.iter().filter(|l| l.iter().any(|s| s == "~WITH MODERN CONTROLS")).count(), 5);
            let Ok(at) = Atlas::load(&d) else { continue };
            for l in on.iter().flatten() { let w = at.text_width(l.trim_start_matches(['<', '~'])); assert!(66 + w <= BOX.0 + BOX.2 - 2 || t.iter().flatten().any(|o| o == l), "{w}: {l}"); }
            for id in [501, 510, 601, 606, 607] { for l in modernhelp::tip(id).unwrap() { let w = at.text_width(l); assert!(w <= 262, "{id} {w}: {l}"); } }
        }
    }
    /// The server's text file: the full game's own words, and nothing of the title picture.
    #[test]
    fn the_full_texts_file() {
        let dir = std::env::var("CTF_GAME_DIR").unwrap_or_else(|_| "../../samples/game".into());
        let Some(f) = crate::exetext::Full::collect(&dir) else { return };
        let b = serde_json::to_vec(&f).unwrap(); let g = crate::exetext::Full::parse(&b).unwrap(); assert!(g.topics == load_topics(&dir).unwrap());
        assert!(!String::from_utf8_lossy(&b).to_uppercase().contains("LICENSE")); assert!(crate::exetext::Full::parse(b"{}").is_none());
        let Ok(sw) = std::env::var("CTF_SW_DIR") else { return };
        let full = crate::exetext::Texts::load(&dir); let mut t = crate::exetext::Texts::load(&sw); assert!(t.look().is_some());
        t.full = Some(std::rc::Rc::new(g)); assert!(t.look().is_none());
        for id in [148, 149, 440, 501, 602, 640] { assert_eq!(t.msg(id), full.msg(id), "{id}"); } assert_eq!(t.at(6452), full.at(6452));
    }
    /// Our own section: PageDown and the wheel both end with its last line at the bottom, and only the original's topics run into each other.
    #[test]
    fn modern_section_stops_at_its_end() {
        let new = || Help { topic: modernhelp::TOPIC, ..Help::new(vec![modernhelp::page()], 0) };
        let end = new().lines.len() - LINES;
        let mut h = new(); for _ in 0..9 { h.page_down(); } assert_eq!(h.top, end);
        let mut h = new(); h.wheel(-99); assert_eq!(h.top, end); h.wheel(99); assert_eq!(h.top, 0);
    }
    #[test]
    fn modern_section_fits_the_window() {
        let dir = std::env::var("CTF_GAME_DIR").unwrap_or_else(|_| "../../samples/game".into());
        let Ok(at) = Atlas::load(&dir) else { return };
        for l in modernhelp::page().into_iter().chain(modernhelp::builder_page()) { let w = at.text_width(l.trim_start_matches(['<', '~'])); assert!(66 + w <= BOX.0 + BOX.2 - 6, "{w}: {l}"); }
    }
    #[test]
    fn page_down_runs_to_a_partial_last_page_and_stops() {
        // 677 lines (the original's text): from Movement (line 38) the original shows 31 pages, the last starting at line 668 with 9 lines
        let mut h = Help { lines: vec![String::new(); 677], topic: 1, top: 38, starts: vec![0, 38], last: 0, title: "Help" };
        let mut tops = vec![h.top];
        for _ in 0..40 { h.page_down(); if *tops.last().unwrap() != h.top { tops.push(h.top); } }
        assert_eq!(tops.len(), 31);
        assert_eq!(*tops.last().unwrap(), 668);
        for _ in 0..10 { h.scroll(1); }
        assert_eq!(h.top, 676);
    }
}

impl Help {
    /// Mouse wheel: three lines a notch (positive = up). Leaves the ringed button alone.
    pub fn wheel(&mut self, notches: i32) { self.scroll(-3 * notches); }
}
