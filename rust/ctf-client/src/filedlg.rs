//! The original's Load / Save Commercial Game dialogs (one layout): directory + name box, "List of Files" with a scroll bar, OK / Drive / Directory / Cancel.
use crate::*;

pub enum Dlg { Leave, File(FileDlg), About(usize, Vec<(String, Vec<String>)>) }
pub struct FileDlg { pub save: bool, pub files: Vec<String>, pub typed: String, pub scroll: usize }

const ROWS: usize = 10;
const OK: (i32, i32, i32, i32) = (216, 202, 69, 42);
const DRIVE: (i32, i32, i32, i32) = (215, 263, 71, 23);
const DIRECTORY: (i32, i32, i32, i32) = (215, 303, 71, 23);
const CANCEL: (i32, i32, i32, i32) = (215, 346, 71, 44);

fn stem(f: &str) -> String { let l = f.to_ascii_lowercase(); l.strip_suffix(".sv2").map(|s| s.to_string()).unwrap_or(l) }

pub fn draw(app: &App, cv: &mut Canvas) {
    let d = match &app.picker { Some(Dlg::File(d)) => d, Some(Dlg::About(i, pages)) => { draw_about(app, cv, &pages[*i]); return } Some(Dlg::Leave) => { online::message_box(app, cv, "Leave Current Game?", &[], &[("OK", 1), ("NO", 2)]); return } None => return };
    let (maroon, black) = (online::MAROON, 0xFF_00_00_00u32);
    online::dialog_ex(app, cv, 34, 72, 301, 339, if d.save { "Save Commercial Game" } else { "Load Commercial Game" }, (0, 1));
    cv.rect(34, 101, 301, 1, 0xFF_00_00_00);
    cv.rect(67, 120, 235, 59, online::PINK); online::bevel(cv, 67, 120, 235, 59, false);
    app.atlas.gtext(cv, 77, 127, "Directory:", maroon); app.atlas.gtext(cv, 142, 127, ".\\*.sv2", maroon);
    app.atlas.gtext(cv, 98, 149, "Name:", maroon);
    cv.rect(142, 147, 108, 24, online::PINK); online::bevel(cv, 142, 147, 108, 24, false);
    app.atlas.gtext(cv, 152, 152, &d.typed, black);
    cv.rect(86, 194, 96, 197, online::PINK); online::bevel(cv, 86, 194, 96, 197, false);
    app.atlas.gtext(cv, 100, 201, "List of Files", maroon);
    cv.rect(86, 219, 94, 1, online::SLATE); cv.rect(88, 220, 94, 1, online::WHITE);
    for (i, f) in d.files.iter().skip(d.scroll).take(ROWS).enumerate() {
        let y = 224 + 16 * i as i32;
        let sel = !d.typed.is_empty() && stem(f) == d.typed.to_ascii_lowercase();
        if sel { cv.rect(99, y + 1, 60, 15, maroon); }
        app.atlas.gtext(cv, 101, y, &stem(f), if sel { online::PINK } else { black });
    }
    cv.rect(163, 221, 16, 168, online::PINK); cv.rect(162, 221, 1, 168, black); cv.rect(179, 221, 1, 168, black);
    online::bevel(cv, 163, 221, 16, 16, true); newgame::arrow(cv, 163, 221, true);
    online::bevel(cv, 163, 373, 16, 16, true); newgame::arrow(cv, 163, 373, false);
    let span = 373 - 237 - 16; let maxs = d.files.len().saturating_sub(ROWS).max(1);
    online::bevel(cv, 163, 237 + (span * d.scroll.min(maxs) / maxs) as i32, 16, 16, true);
    online::button(app, cv, OK, "OK", 1, true);
    online::button(app, cv, DRIVE, "Drive", 0, false);
    online::button(app, cv, DIRECTORY, "Directory", 0, false);
    online::button_ex(app, cv, CANCEL, "Cancel", 2, false, Some((31, 14)));
}

impl App {
    fn list_files(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.dir).map(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_ascii_uppercase()).filter(|n| n.ends_with(".SV2") || n.ends_with(".MD2")).collect()).unwrap_or_default();
        v.sort(); v
    }
    /// Load game: choose one of the saves in the game folder.
    pub fn open_picker(&mut self) { self.picker = Some(Dlg::File(FileDlg { save: false, files: self.list_files(), typed: String::new(), scroll: 0 })); }
    pub fn open_save(&mut self) { self.picker = Some(Dlg::File(FileDlg { save: true, files: self.list_files(), typed: if self.save_name.is_empty() { String::from("SAVE1") } else { self.save_name.clone() }, scroll: 0 })); }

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
        let mut accept = false;
        if matches!(self.picker, Some(Dlg::Leave)) { for k in keys { match k { Key::Enter | Key::O => std::process::exit(0), Key::Escape | Key::N => { self.picker = None; return; } _ => {} } } return; }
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
        if matches!(self.picker, Some(Dlg::Leave)) { if online::in_rect((180, 174, 69, 42), p) { std::process::exit(0); } else if online::in_rect((289, 173, 71, 44), p) { self.picker = None; } return; }
        if matches!(self.picker, Some(Dlg::About(..))) { if online::in_rect(ABOUT_OK, p) { self.about_next(); } return; }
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
    if let Some(m) = std::fs::read(format!("{dir}/CAPFLAG2.EXE")).ok().and_then(|e| ctf_formats::lzexe::unpack(&e).ok()) {
        let key = b"Commercial Version of Capture The Flag\0";
        if let Some(at) = m.windows(key.len()).position(|w| w == key) {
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
