//! File > Top scores: the original's "Top 20 Scores" table (FLAG.SCO in the game folder) and the name entry after a game.
use super::*;
use ctf_rules::scores::{Entry, Table, NAME_MAX};

pub struct ScoresUi { pub table: Table, pub hl: Option<usize>, pub queue: Vec<Entry>, pub name: String, pub cur: Option<u32>, pub edit_t: std::time::Instant }

const X: i32 = 19; const Y: i32 = 36; const W_: i32 = 436; const H_: i32 = 436;
const OK: (i32, i32, i32, i32) = (181, 421, 69, 42);
// 0xC143: the frame is 251 x 251 at (130,130), the buttons 73 x 46 (inclusive rectangles)
const NAME_OK: (i32, i32, i32, i32) = (170, 319, 73, 46);
const NAME_CANCEL: (i32, i32, i32, i32) = (272, 319, 73, 46);

/// 1198460 -> "1,198,460"
pub fn commas(n: u32) -> String { let d = n.to_string(); let mut s = String::new(); for (k, ch) in d.chars().enumerate() { if k > 0 && (d.len() - k) % 3 == 0 { s.push(','); } s.push(ch); } s }

fn sco_path(dir: &str) -> std::path::PathBuf {
    let found = std::fs::read_dir(dir).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.file_name().map_or(false, |f| f.to_string_lossy().eq_ignore_ascii_case("flag.sco"))));
    found.unwrap_or_else(|| std::path::Path::new(dir).join("FLAG.SCO"))
}

/// File 0xB47B: the top scores file is there but its first word is not 0x20 (this version's marker): message 208, a new file is made later.
pub fn incompatible(dir: &str) -> bool {
    match std::fs::read(sco_path(dir)) { Ok(d) => d.len() < 2 || u16::from_le_bytes([d[0], d[1]]) != 0x20, Err(_) => false }
}

impl App {
    fn load_scores(&self) -> Table { std::fs::read(sco_path(&self.dir)).map(|d| Table::parse(&d)).unwrap_or_default() }

    pub fn show_scores(&mut self) { self.scores_ui = Some(ScoresUi { table: self.load_scores(), hl: None, queue: vec![], name: String::new(), cur: None, edit_t: std::time::Instant::now() }); }

    /// After a game: offer each human side's score to the table (the original asks for a name if it makes the top 20).
    pub fn offer_scores(&mut self, list: Vec<(u64, bool)>, computer: bool) {
        let table = self.load_scores();
        let map = self.map_name.clone();
        let queue: Vec<Entry> = list.into_iter().filter(|&(s, _)| table.qualifies(s.min(u32::MAX as u64) as u32)).map(|(s, won)| Entry {
            score: s.min(u32::MAX as u64) as u32, won, computer, turns: self.turn.min(65535) as u16, easy: self.easy_game(), name: String::new(), scenario: self.scenario_idx, map: map.clone() }).collect();
        self.scores_ui = Some(ScoresUi { table, hl: None, queue, name: String::new(), cur: None, edit_t: std::time::Instant::now() });
    }

    /// The offered scores go into the table under `name`, without asking.
    pub fn keep_scores(&mut self, mut ui: ScoresUi, name: &str) {
        if ui.queue.is_empty() { return; }
        for mut e in std::mem::take(&mut ui.queue) { e.name = name.chars().take(NAME_MAX - 1).collect(); ui.table.insert(&e); }
        let _ = std::fs::write(sco_path(&self.dir), ui.table.to_bytes());
    }

    pub fn scores_keys(&mut self, keys: &[Key]) {
        let dir = self.dir.clone();
        let Some(ui) = self.scores_ui.as_mut() else { return };
        let mut close = false;
        for k in keys {
            ui.edit_t = std::time::Instant::now();
            if let Some(e) = ui.queue.first().cloned() {
                match k {
                    // Cancel: the score is dropped and, when nothing was entered, the table is not shown either (seen in the original)
                    Key::Escape => { ui.queue.remove(0); ui.name.clear(); if ui.queue.is_empty() && ui.cur.is_none() { close = true; break; } }
                    Key::Enter => {
                        let mut e = e; e.name = ui.name.clone(); ui.name.clear(); // an empty name stays empty (seen in the original)
                        ui.cur = Some(e.score); ui.hl = ui.table.insert(&e);
                        let _ = std::fs::write(sco_path(&dir), ui.table.to_bytes());
                        ui.queue.remove(0);
                    }
                    Key::Backspace => { ui.name.pop(); }
                    Key::Left => { ui.name.pop(); }
                    k => if let Some(ch) = typed_char(*k, SHIFT.load(std::sync::atomic::Ordering::Relaxed)) { if ui.name.len() < NAME_MAX - 1 { ui.name.push(ch); } },
                }
            } else if matches!(k, Key::Enter | Key::O | Key::Escape) { self.scores_ui = None; return; } // the table's OK button (0x9EC2): Enter, O, Esc
        }
        if close { self.scores_ui = None; }
    }

    pub fn scores_click(&mut self, p: (i32, i32)) {
        if self.scores_ui.as_ref().map_or(false, |u| !u.queue.is_empty()) {
            if online::in_rect(NAME_OK, p) { self.scores_keys(&[Key::Enter]); } else if online::in_rect(NAME_CANCEL, p) { self.scores_keys(&[Key::Escape]); }
            return;
        }
        if self.scores_ui.as_ref().map_or(false, |u| u.queue.is_empty()) && online::in_rect(OK, p) { self.scores_ui = None; }
    }
}

pub fn draw_scores(app: &App, cv: &mut Canvas) {
    let Some(ui) = &app.scores_ui else { return };
    let ask = ui.queue.first();
    if let Some(e) = ask {
        // the original's small "Top Scores" dialog over the board
        online::dialog_ex(app, cv, 130, 130, 251, 251, "Top Scores", (0, 1));
        cv.rect(130, 159, 251, 1, rgb(0, 0, 0)); // the body's frame starts right under the title bar here (gfx_rect from y + 0x1D)
        cv.rect(145, 175, 221, 73, online::PINK); online::bevel(cv, 145, 175, 221, 73, false);
        app.atlas.gtext(cv, 219, 187, &commas(e.score), rgb(0, 125, 0));
        app.atlas.gtext(cv, 160, 203, "Your score made the top 20!", online::MAROON);
        app.atlas.gtext(cv, 199, 219, "Enter your name", online::MAROON);
        cv.rect(175, 264, 161, 36, online::PINK); online::bevel(cv, 175, 264, 161, 36, false);
        app.atlas.gtext(cv, 190, 274, &ui.name, rgb(0, 0, 0));
        // the text cursor (0xC459 / 0xC422): a 1 x 13 bar at the end of the text, shown after each key and flipped every 50 ticks of the 145.65 Hz timer (343 ms)
        if (ui.edit_t.elapsed().as_millis() / 343) % 2 == 0 { cv.rect(190 + app.atlas.text_width(&ui.name), 275, 1, 13, rgb(0, 0, 0)); }
        let inner = |r: (i32, i32, i32, i32)| (r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2); // the Cancel button has a single black ring
        online::button_ex(app, cv, (NAME_OK.0 + 2, NAME_OK.1 + 2, NAME_OK.2 - 4, NAME_OK.3 - 4), "OK", 1, true, Some((35, 14))); // the default button has the double ring
        online::button_ex(app, cv, inner(NAME_CANCEL), "Cancel", 2, false, None);
        return;
    }
    online::dialog_ex(app, cv, X, Y, W_, H_, "Top 20 Scores", (0, 1));
    cv.rect(34, 76, 406, 336, online::PINK); online::bevel(cv, 34, 76, 406, 336, false);
    let (blue, black, red) = (0xFF_00_00_FFu32, 0xFF_00_00_00u32, 0xFF_FF_00_00u32);
    let dy = if ui.cur.is_some() { 19 } else { 0 };
    if let Some(c) = ui.cur { app.atlas.gtext(cv, 126, 83, &format!("Current Score {}", commas(c)), red); }
    app.atlas.gtext(cv, 76, 83 + dy, "Score   Won  Opp. Turns  Map  Scenario   Name/description", blue);
    for (i, e) in ui.table.entries().iter().enumerate().take(20) {
        let y = 102 + dy + 14 * i as i32;
        let c = if ui.hl == Some(i) { red } else { black };
        // the original shows scores of at least 1000, with thousands commas, right-aligned at x=121
        let digits = e.score.max(1000).to_string();
        let mut sc = String::new();
        for (k, ch) in digits.chars().enumerate() { if k > 0 && (digits.len() - k) % 3 == 0 { sc.push(','); } sc.push(ch); }
        app.atlas.gtext(cv, 41, y, &format!("{:>3}", i + 1), c);
        app.atlas.gtext(cv, 121 - app.atlas.text_width(&sc), y, &sc, c);
        app.atlas.gtext(cv, 135, y, if e.won { "Y" } else { "N" }, c);
        app.atlas.gtext(cv, 151, y, if e.computer { "Com" } else { "Hum" }, c);
        app.atlas.gtext(cv, 181, y, &format!("{:>3}", e.turns), c);
        let map = e.map.to_ascii_lowercase(); let map = map.split('.').next().unwrap_or("");
        app.atlas.gtext(cv, 207, y, map, c);
        app.atlas.gtext(cv, 267, y, &format!("{:>3}", e.scenario + 1), c);
        app.atlas.gtext(cv, 294, y, &e.name, c);
    }
    online::button(app, cv, OK, "OK", 1, true);
}
