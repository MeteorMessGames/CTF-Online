//! The original's Load / Save Commercial Game dialogs (one layout): directory + name box, "List of Files" with a scroll bar, OK / Drive / Directory / Cancel.
use crate::*;

pub enum Dlg { Leave, /** Play on the turn banner: leave this game for the waiting turn */ LeaveFor(i64), File(FileDlg), About(usize, Vec<(String, Vec<String>)>) }
pub struct FileDlg { pub save: bool, pub files: Vec<String>, pub typed: String, pub scroll: usize }

const ROWS: usize = 10;
const OK: (i32, i32, i32, i32) = (216, 202, 69, 42);
const DRIVE: (i32, i32, i32, i32) = (215, 263, 71, 23);
const DIRECTORY: (i32, i32, i32, i32) = (215, 303, 71, 23);
const CANCEL: (i32, i32, i32, i32) = (215, 346, 71, 44);

pub fn shift(r: (i32, i32, i32, i32), m: i32) -> (i32, i32, i32, i32) { (r.0 + m, r.1, r.2, r.3) }

/// "Enter Your New Disk Drive Letter" / "Enter Your New Directory" (0x12C45), over the file box.
pub fn draw_folder_ask(app: &App, cv: &mut Canvas, drive: bool, typed: &str) {
    let w = if drive { 301 } else { 391 };
    online::dialog_ex(app, cv, 34, 127, w, 229, if drive { "Enter Your New Disk Drive Letter" } else { "Enter Your New Directory" }, (0, 1));
    cv.rect(67, 175, w - 66, 59, online::PINK); online::bevel(cv, 67, 175, w - 66, 59, false);
    app.atlas.gtext(cv, if drive { 98 } else { 77 }, 204, if drive { "Drive:" } else { "Directory:" }, online::MAROON);
    let f = (142, 197, w - 193, 24);
    cv.rect(f.0, f.1, f.2, f.3, online::PINK); online::bevel(cv, f.0, f.1, f.2, f.3, false);
    let mut t = typed; while app.atlas.text_width(t) > f.2 - 22 { t = &t[t.chars().next().unwrap().len_utf8()..]; }
    app.atlas.gtext(cv, 152, 202, t, 0xFF_00_00_00);
    if app.popup.is_none() { online::caret(cv, 153 + app.atlas.text_width(t), 203); }
    online::button(app, cv, ASK_OK, "OK", 1, true);
    online::button_ex(app, cv, ASK_CANCEL, "Cancel", 2, false, Some((31, 14)));
}
/// What stands over a file box: the Drive / Directory box and a message box.
pub fn draw_over(app: &App, cv: &mut Canvas) {
    if let Some((drive, t)) = &app.folder_ask { draw_folder_ask(app, cv, *drive, t); }
    if let Some((t, l)) = &app.popup { online::message_box(app, cv, t, l, &[("OK", 1)]); }
}

/// The folder a typed directory means, seen from `cur`; None when it is not there.
fn find_folder(cur: &str, typed: &str) -> Option<String> {
    let t = typed.trim().trim_matches('"');
    if t.is_empty() { return None; }
    let p = match t.strip_prefix('~') { Some(r) if r.is_empty() || r.starts_with('/') => std::path::PathBuf::from(format!("{}{r}", home_dir())), _ => std::path::Path::new(cur).join(t) };
    if !p.is_dir() { return None; }
    std::fs::canonicalize(&p).ok().map(|p| newgame::plain_path(p.to_string_lossy().into_owned()))
}
/// The path of `name` in `dir`, whatever the case of the file that is there (a new file gets the name as given).
pub fn file_in(dir: &str, name: &str) -> String {
    let there = |n: &str| std::path::Path::new(dir).join(n).exists();
    let real = if there(name) { None } else { std::fs::read_dir(dir).ok().and_then(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).find(|n| n.eq_ignore_ascii_case(name))) };
    std::path::Path::new(dir).join(real.as_deref().unwrap_or(name)).to_string_lossy().into_owned()
}

impl App {
    /// Where Load and Save look (chosen with Drive / Directory, until the program ends); the game folder at first.
    pub fn saves_dir(&self) -> &str { self.file_dirs[0].as_deref().unwrap_or(&self.dir) }
    /// The same for the map builder.
    pub fn maps_dir(&self) -> &str { self.file_dirs[1].as_deref().unwrap_or(&self.dir) }

    /// And for New Game's map list.
    pub fn play_maps_dir(&self) -> &str { self.file_dirs[2].as_deref().unwrap_or(&self.dir) }

    /// The Drive (true) or Directory button of a file box was pressed.
    pub fn ask_folder(&mut self, drive: bool) {
        if drive && !cfg!(windows) { self.pop("No drive letters on this computer", &["Press Directory and type the", "whole path of the folder."]); return; }
        self.folder_ask = Some((drive, String::new()));
    }
    /// Keys and a mouse press while the Drive / Directory box is open. An empty box changes nothing, as in the original.
    pub fn folder_input(&mut self, keys: &[Key], press: Option<(i32, i32)>) {
        let shift = SHIFT.load(std::sync::atomic::Ordering::Relaxed);
        let mut accept = press.map_or(false, |p| online::in_rect(ASK_OK, p));
        if press.map_or(false, |p| online::in_rect(ASK_CANCEL, p)) { self.folder_ask = None; return; }
        let Some((drive, t)) = self.folder_ask.as_mut() else { return };
        for k in keys { match k {
            Key::Escape => { self.folder_ask = None; return; }
            Key::Enter => { accept = true; break; }
            Key::Backspace => { t.pop(); }
            k => if let Some(ch) = typed_char(*k, shift) {
                if *drive { if ch.is_ascii_alphabetic() { *t = ch.to_ascii_uppercase().to_string(); } } else if t.chars().count() < 250 { t.push(ch); }
            },
        } }
        if !accept { return; }
        let Some((drive, t)) = self.folder_ask.take() else { return };
        if t.trim().is_empty() { return; }
        let which = if self.mapedit.is_some() { 1 } else if self.picker.is_none() && self.newgame.is_some() { 2 } else { 0 };
        let cur = self.file_dirs[which].as_deref().unwrap_or(&self.dir).to_string();
        // a bare "D:" means the top of that drive
        let want = if drive { format!("{t}:\\") } else if cfg!(windows) && t.trim().len() == 2 && t.trim().ends_with(':') { format!("{}\\", t.trim()) } else { t };
        match find_folder(&cur, &want) {
            Some(d) => {
                // back in the game folder: as if never changed
                let home = std::fs::canonicalize(&self.dir).map_or(false, |h| newgame::plain_path(h.to_string_lossy().into_owned()) == d);
                self.file_dirs[which] = if home { None } else { Some(d.clone()) };
                if which == 2 { let v = if home { newgame::list_maps(&self.dir) } else { newgame::maps_in(&d) }; if let Some(n) = self.newgame.as_mut() { n.maps = v; n.scroll = 0; n.msel = None; n.typed.clear(); } }
                if let Some(e) = self.mapedit.as_mut() { e.relist(&d); }
                let files = self.list_files();
                if let Some(Dlg::File(f)) = self.picker.as_mut() { f.files = files; f.scroll = 0; }
            }
            None => self.pop("Directory does NOT exist", &[]),
        }
    }
}
const ASK_OK: (i32, i32, i32, i32) = (86, 262, 69, 42);
const ASK_CANCEL: (i32, i32, i32, i32) = (215, 261, 71, 44);

fn stem(f: &str) -> String { let l = f.to_ascii_lowercase(); l.strip_suffix(".sv2").map(|s| s.to_string()).unwrap_or(l) }

pub fn draw(app: &App, cv: &mut Canvas) {
    let d = match &app.picker { Some(Dlg::File(d)) => d, Some(Dlg::About(i, pages)) => { draw_about(app, cv, &pages[*i]); return } Some(Dlg::Leave | Dlg::LeaveFor(_)) => { online::message_box(app, cv, "Leave Current Game?", &app.leave_lines(), &[("OK", 1), ("NO", 2)]); return } None => return };
    let (maroon, black) = (online::MAROON, 0xFF_00_00_00u32);
    let (path, wide) = newgame::path_line(app, app.saves_dir(), "*.sv2"); let m = wide / 2;
    online::dialog_ex(app, cv, 34, 72, 301 + wide, 339, match (d.save, app.etext.look().is_some()) { (true, false) => "Save Commercial Game", (false, false) => "Load Commercial Game", (true, true) => "Save Game", (false, true) => "Load Game" }, (0, 1));
    cv.rect(34, 101, 301 + wide, 1, 0xFF_00_00_00);
    cv.rect(67, 120, 235 + wide, 59, online::PINK); online::bevel(cv, 67, 120, 235 + wide, 59, false);
    app.atlas.gtext(cv, 77, 127, "Directory:", maroon); app.atlas.gtext(cv, 142, 127, &path, maroon);
    app.atlas.gtext(cv, 98, 149, "Name:", maroon);
    cv.rect(142, 147, 108, 24, online::PINK); online::bevel(cv, 142, 147, 108, 24, false);
    app.atlas.gtext(cv, 152, 152, &d.typed, black);
    if app.folder_ask.is_none() && app.popup.is_none() { online::caret(cv, 153 + app.atlas.text_width(&d.typed), 153); }
    cv.rect(86 + m, 194, 96, 197, online::PINK); online::bevel(cv, 86 + m, 194, 96, 197, false);
    app.atlas.gtext(cv, 100 + m, 201, "List of Files", maroon);
    cv.rect(86 + m, 219, 94, 1, online::SLATE); cv.rect(88 + m, 220, 94, 1, online::WHITE);
    for (i, f) in d.files.iter().skip(d.scroll).take(ROWS).enumerate() {
        let y = 224 + 16 * i as i32;
        let sel = !d.typed.is_empty() && stem(f) == d.typed.to_ascii_lowercase();
        if sel { cv.rect(99 + m, y + 1, 60, 15, maroon); }
        app.atlas.gtext(cv, 101 + m, y, &stem(f), if sel { online::PINK } else { black });
    }
    cv.rect(163 + m, 221, 16, 168, online::PINK); cv.rect(162 + m, 221, 1, 168, black); cv.rect(179 + m, 221, 1, 168, black);
    online::bevel(cv, 163 + m, 221, 16, 16, true); newgame::arrow(cv, 163 + m, 221, true);
    online::bevel(cv, 163 + m, 373, 16, 16, true); newgame::arrow(cv, 163 + m, 373, false);
    let span = 373 - 237 - 16; let maxs = d.files.len().saturating_sub(ROWS).max(1);
    online::bevel(cv, 163 + m, 237 + (span * d.scroll.min(maxs) / maxs) as i32, 16, 16, true);
    online::button(app, cv, shift(OK, m), "OK", 1, true);
    online::button(app, cv, shift(DRIVE, m), "Drive", 0, false);
    online::button(app, cv, shift(DIRECTORY, m), "Directory", 0, false);
    online::button_ex(app, cv, shift(CANCEL, m), "Cancel", 2, false, Some((31, 14)));
    draw_over(app, cv);
}

impl App {
    fn list_files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.saves_dir()).map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_ascii_uppercase()).filter(|n| n.ends_with(".SV2") || n.ends_with(".MD2")).collect()).unwrap_or_default();
        v.sort(); v
    }
    /// Load game: choose one of the saves in the game folder.
    pub fn open_picker(&mut self) { self.picker = Some(Dlg::File(FileDlg { save: false, files: self.list_files(), typed: String::new(), scroll: 0 })); }
    /// Not in an online game: the server keeps it.
    pub fn no_save(&mut self) -> bool {
        let on = self.online.is_some() || self.ended.is_some();
        if on { self.pop("Online games cannot be saved", &["Your moves are kept and count."]); } on
    }
    pub fn open_save(&mut self) {
        if self.no_save() { return; }
        self.picker = Some(Dlg::File(FileDlg { save: true, files: self.list_files(), typed: if self.save_name.is_empty() { String::from("SAVE1") } else { self.save_name.clone() }, scroll: 0 }));
    }

    fn picker_accept(&mut self) {
        let Some(Dlg::File(d)) = self.picker.take() else { return };
        let name = d.typed.trim().to_string();
        if name.is_empty() { self.picker = Some(Dlg::File(d)); return; }
        // message 134: a name that carries a directory which is not there
        if let Some(cut) = name.rfind(|c| c == '/' || c == '\\') { let dir = &name[..cut]; if !dir.is_empty() && !std::path::Path::new(&dir.replace('\\', "/")).is_dir() { self.picker = Some(Dlg::File(d)); self.pop("Directory does NOT exist", &[]); return; } }
        if d.save { self.finish_save(name); return; }
        let up = name.to_ascii_uppercase();
        let file = if up.contains('.') { up } else if d.files.iter().any(|f| *f == format!("{up}.SV2")) { format!("{up}.SV2") } else { format!("{up}.MD2") };
        self.load_file(&file);
    }

    pub fn picker_keys(&mut self, keys: &[Key]) {
        if self.folder_ask.is_some() { self.folder_input(keys, None); return; }
        let mut accept = false;
        if let Some(Dlg::LeaveFor(id)) = self.picker { for k in keys { match k { Key::Enter | Key::O => { self.play_turn(id); return; } Key::Escape | Key::N => { self.picker = None; return; } _ => {} } } return; }
        if matches!(self.picker, Some(Dlg::Leave)) { for k in keys { match k { Key::Enter | Key::O => { self.leave_game(menu::Leaving::Exit); return; } Key::Escape | Key::N => { self.picker = None; return; } _ => {} } } return; }
        if matches!(self.picker, Some(Dlg::About(..))) { if keys.iter().any(|k| matches!(k, Key::Enter | Key::Space | Key::Escape)) { self.about_next(); } return; }
        {
            let Some(Dlg::File(d)) = self.picker.as_mut() else { return };
            for k in keys { match k {
                Key::Escape => { self.picker = None; return; }
                Key::Enter => accept = true,
                Key::Backspace => { d.typed.pop(); }
                // original (probed with 25 files): Up/Down step the highlighted entry and copy it into the name box; with no entry highlighted
                // (a typed name that matches no file) Up does nothing and Down takes the first; PageUp/PageDown move 9 entries; Home/End are ignored
                Key::Up | Key::Down | Key::PageUp | Key::PageDown if !d.files.is_empty() => {
                    let cur = d.files.iter().position(|f| stem(f) == d.typed.to_ascii_lowercase());
                    let n = d.files.len();
                    let i = match (k, cur) {
                        (Key::Up, Some(i)) => (i + n - 1) % n,
                        (Key::Down, Some(i)) => (i + 1) % n,
                        (Key::PageUp, Some(i)) => i.saturating_sub(ROWS - 1),
                        (Key::PageDown, Some(i)) => (i + ROWS - 1).min(n - 1),
                        (Key::Down, None) => 0,
                        _ => continue,
                    };
                    d.typed = stem(&d.files[i]);
                    if i < d.scroll { d.scroll = i; } else if i >= d.scroll + ROWS { d.scroll = i + 1 - ROWS; }
                }
                k => if let Some(ch) = key_char(*k) { if d.typed.len() < 12 { d.typed.push(ch); } },
            } }
        }
        if accept { self.picker_accept(); }
    }

    pub fn picker_click(&mut self, p: (i32, i32)) {
        if self.folder_ask.is_some() { self.folder_input(&[], Some(p)); return; }
        if let Some(Dlg::LeaveFor(id)) = self.picker { if online::in_rect(self.leave_btns()[0], p) { self.play_turn(id); } else if online::in_rect(self.leave_btns()[1], p) { self.picker = None; } return; }
        if matches!(self.picker, Some(Dlg::Leave)) { if online::in_rect(self.leave_btns()[0], p) { self.leave_game(menu::Leaving::Exit); } else if online::in_rect(self.leave_btns()[1], p) { self.picker = None; } return; }
        if matches!(self.picker, Some(Dlg::About(..))) { if online::in_rect(ABOUT_OK, p) { self.about_next(); } return; }
        // the list and the buttons stand further right when the box is widened for a long path
        let p = (p.0 - newgame::path_line(self, self.saves_dir(), "*.sv2").1 / 2, p.1);
        if matches!(self.picker, Some(Dlg::File(_))) { for (r, drive) in [(DRIVE, true), (DIRECTORY, false)] { if online::in_rect(r, p) { self.ask_folder(drive); return; } } }
        let Some(Dlg::File(d)) = self.picker.as_mut() else { return };
        if online::in_rect(CANCEL, p) { self.picker = None; return; }
        if online::in_rect(OK, p) { self.picker_accept(); return; }
        if online::in_rect((163, 221, 16, 16), p) { d.scroll = d.scroll.saturating_sub(1); }
        if online::in_rect((163, 373, 16, 16), p) { d.scroll = (d.scroll + 1).min(d.files.len().saturating_sub(ROWS)); }
        if online::in_rect((87, 224, 75, 16 * ROWS as i32), p) { let i = d.scroll + ((p.1 - 224) / 16) as usize; if let Some(f) = d.files.get(i) { d.typed = stem(f); } }
    }
}

const ABOUT_OK: (i32, i32, i32, i32) = (233, 305, 69, 42);

fn draw_about(app: &App, cv: &mut Canvas, page: &(String, Vec<String>)) {
    online::dialog_ex(app, cv, 130, 130, 281, 232, &page.0, (0, 1));
    cv.rect(145, 170, 251, 121, online::PINK); online::bevel(cv, 145, 170, 251, 121, false);
    for (i, l) in page.1.iter().enumerate() { app.atlas.gtext(cv, 160, 182 + 16 * i as i32, l, online::MAROON); }
    online::button(app, cv, ABOUT_OK, "OK", 1, true);
}

/// The two credit pages of the original's About box, read from the player's own CAPFLAG2.EXE, then a page for this remake.
fn about_pages(dir: &str) -> Vec<(String, Vec<String>)> {
    let mut pages = vec![];
    if let Some(m) = std::fs::read(crate::gamefiles::exe_path(dir)).ok().and_then(|e| ctf_formats::lzexe::unpack(&e).ok()) {
        let keys: [&[u8]; 2] = [b"Commercial Version of Capture The Flag\0", b"Shareware Version of Capture The Flag\0"];
        if let Some(at) = keys.iter().find_map(|key| m.windows(key.len()).position(|w| w == *key)) {
            let strs: Vec<String> = m[at..].split(|&b| b == 0).take(14).map(|s| s.iter().map(|&c| c as char).collect()).collect();
            if strs.len() >= 14 {
                let mut l1: Vec<String> = strs[1..7].to_vec();
                l1[5] = l1[5].replace("%lu", "plenty");
                pages.push((strs[0].clone(), l1));
                pages.push((strs[7].clone(), strs[8..14].to_vec()));
            }
        }
    }
    pages.push(("About this remake".to_string(), ["A remake of Capture the Flag (1993)", "by Carr Software, with online play.", "You need your own copy of the", "original game files to run it."].iter().map(|s| s.to_string()).collect()));
    pages
}

impl App {
    pub fn open_about(&mut self) { let p = about_pages(&self.dir); self.picker = Some(Dlg::About(0, p)); }
    fn about_next(&mut self) {
        if let Some(Dlg::About(i, p)) = self.picker.as_mut() { *i += 1; if *i >= p.len() { self.picker = None; } }
    }
}

impl FileDlg {
    pub fn wheel(&mut self, notches: i32) { self.scroll = (self.scroll as i32 - 3 * notches).clamp(0, self.files.len().saturating_sub(ROWS) as i32) as usize; }
}

#[cfg(test)]
mod folder_tests {
    use super::*;
    #[test]
    fn folders_and_names() {
        let t = std::env::temp_dir().join(format!("ctf-folder-test-{}", std::process::id())); std::fs::create_dir_all(t.join("My saves")).unwrap();
        let d = t.to_string_lossy().into_owned();
        let full = |p: std::path::PathBuf| newgame::plain_path(std::fs::canonicalize(p).unwrap().to_string_lossy().into_owned());
        let sub = full(t.join("My saves"));
        assert_eq!(find_folder(&d, "My saves"), Some(sub.clone()));
        assert_eq!(find_folder("/", &format!("\"{sub}\" ")), Some(sub.clone()));
        assert_eq!(find_folder(&sub, ".."), Some(full(t.clone())));
        assert_eq!(find_folder(&d, "not there"), None); assert_eq!(find_folder(&d, "  "), None);
        std::fs::write(t.join("game1.sv2"), b"x").unwrap();
        assert!(file_in(&d, "GAME1.SV2").to_ascii_lowercase().ends_with("game1.sv2") && std::path::Path::new(&file_in(&d, "GAME1.SV2")).exists());
        assert!(file_in(&d, "NEW.SV2").ends_with("NEW.SV2"));
        assert_eq!(find_folder(&d, "game1.sv2"), None);
        let _ = std::fs::remove_dir_all(&t);
    }
}
