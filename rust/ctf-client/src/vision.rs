//! Vision Mode (Game menu / V): "shows where your opponent's men with stealth ability of X in the stance of Y would be visible to you".
//! A dialog picks the opponent's stealth and stance, then the global map shows in green every square where such an opponent could be seen by one of your people.
use super::*;

const DX: i32 = 100; const DY: i32 = 40; const DW: i32 = 301; const DH: i32 = 396;
const STEALTH: [&str; 3] = ["Excellent", "Average", "Poor"];      // attribute 2, 1, 0
const STANCE: [&str; 4] = ["Standing", "Crawling", "Walking", "Running"];
// hot-letter underlines measured on the original: (x offset from the text, width)
const STEALTH_UL: [(i32, i32); 3] = [(-1, 8), (-1, 9), (-1, 8)];
const STANCE_UL: [(i32, i32); 4] = [(-1, 8), (29, 5), (-1, 12), (-1, 8)];
const OKB: (i32, i32, i32, i32) = (152, 370, 69, 42);
const CANCELB: (i32, i32, i32, i32) = (275, 369, 71, 44);
const HELPB: (i32, i32, i32, i32) = (210, 197, 71, 23);
fn stealth_row(i: usize) -> (i32, i32, i32, i32) { (178, 120 + 20 * i as i32, 150, 18) }
fn stance_row(i: usize) -> (i32, i32, i32, i32) { (178, 265 + 20 * i as i32, 150, 18) }
pub const PANEL_OK: (i32, i32, i32, i32) = (522, 207, 69, 42);

/// (stealth attribute 0..2, stance 0..3)
#[derive(Clone, Copy)]
pub struct VisionPick { pub stealth: u8, pub stance: u8 }

fn radio(cv: &mut Canvas, x: i32, y: i32, on: bool) {
    cv.rect(x, y, 16, 16, online::PINK); online::bevel(cv, x, y, 16, 16, false);
    if on { for (a, b) in [((3i32, 8i32), (6i32, 12i32)), ((6, 12), (13, 3))] { for t in 0..2 {
        let (n, dx, dy) = ((b.0 - a.0).abs().max((b.1 - a.1).abs()), (b.0 - a.0) as f32, (b.1 - a.1) as f32);
        for s in 0..=n { let f = s as f32 / n as f32; cv.rect(x + a.0 + (dx * f) as i32, y + a.1 + (dy * f) as i32 + t, 2, 2, 0xFF_10_90_20); } } } }
}

pub fn draw_dialog(app: &App, cv: &mut Canvas) {
    let Some(p) = app.vision_dlg else { return };
    online::dialog_ex(app, cv, DX, DY, DW, DH, "Pick Who To See For This Vision Mode", (0, 1));
    online::group_box(app, cv, 163, 85, 166, 101, "Opponent's stealth");
    online::group_box(app, cv, 163, 230, 166, 121, "Opponent's stance");
    for i in 0..3 { let (x, y, _, _) = stealth_row(i); options::checkbox(cv, x, y, p.stealth == 2 - i as u8, false); let (o, w) = STEALTH_UL[i]; online::label(app, cv, x + 25, y, STEALTH[i], Some((0, o, w, 14))); }
    for i in 0..4 { let (x, y, _, _) = stance_row(i); options::checkbox(cv, x, y, p.stance == i as u8, false); let (o, w) = STANCE_UL[i]; online::label(app, cv, x + 25, y, STANCE[i], Some((0, o, w, 14))); }
    online::button(app, cv, HELPB, "Help", 0, online::in_rect(HELPB, app.mpos));
    online::button(app, cv, OKB, "OK", 1, true);
    online::button_ex(app, cv, CANCELB, "Cancel", 2, online::in_rect(CANCELB, app.mpos), Some((31, 14)));
}

/// The right-hand panel while the result is shown.
pub fn draw_panel_text(app: &App, cv: &mut Canvas) {
    let Some(p) = app.vision_pick else { return };
    if !app.vision_on { return; }
    // (0x2913D writes VISION / MODE at the top too, but the small map then covers it)
    let grey = rgb(162, 162, 162);
    cv.rect(480, 0, 1, 480, rgb(0, 0, 0)); cv.rect(481, 0, 159, 3, grey); cv.rect(481, 3, 7, 144, grey); cv.rect(632, 3, 8, 144, grey); cv.rect(481, 147, 159, 333, grey);
    let a = &app.atlas;
    let t = "Done with vision mode?"; a.gtext(cv, 559 - a.text_width(t) / 2, 185, t, online::MAROON);
    online::button(app, cv, PANEL_OK, "OK", 1, true);
    for (k, l) in ["Vision mode shows where", "your opponent's men with", "stealth ability of", "in the stance of", "would be visible to you."].iter().enumerate() { a.gtext(cv, 487, 295 + 15 * k as i32, l, online::MAROON); }
    let yel = rgb(255, 255, 0);
    a.gtext(cv, 587, 325, STEALTH[2 - p.stealth as usize], yel); a.gtext(cv, 582, 340, STANCE[p.stance as usize], yel);
}

impl App {
    pub fn open_vision(&mut self) { self.vision_dlg = Some(self.vision_pick.unwrap_or(VisionPick { stealth: 1, stance: 3 })); }

    /// Every square the original lights up for an opponent with the chosen stealth and stance.
    pub fn show_vision(&mut self, p: VisionPick) {
        let side = self.side();
        let obs: Vec<_> = self.mine().map(|i| &self.g.persons[i]).filter(|o| o.status == Status::Free).map(|o| ((o.row, o.col), o.stance, o.attrs.vision)).collect();
        let mut cells = ctf_rules::vision_mode_cells(self.g.opts.shareware, side as u8, &obs, p.stance, p.stealth, self.g.opts.vision_pct[side], &|a, b| self.g.tile(a, b));
        // only the squares inside the water round the map go dark
        for c in 0..COLS { for r in 0..ROWS { if r == 0 || c == 0 || r == ROWS - 1 || c == COLS - 1 { cells[(c * ROWS + r) as usize] = true; } } }
        self.vision_cells = Some(cells); self.vision_pick = Some(p); self.vision_on = true; self.gmap = true;
        // the view goes to the selected person (0x2913D, before the picture is drawn)
        let q = &self.g.persons[self.sel]; self.scroll = ((q.row - VIEW / 2).clamp(-1, ROWS - VIEW), (q.col - VIEW / 2).clamp(0, COLS - VIEW));
    }
    pub fn end_vision(&mut self) { self.vision_on = false; self.vision_cells = None; self.gmap = false; }

    pub fn vision_keys(&mut self, keys: &[Key]) {
        for k in keys {
            let Some(p) = self.vision_dlg.as_mut() else { return };
            match k {
                Key::E => p.stealth = 2, Key::A => p.stealth = 1, Key::P => p.stealth = 0,
                Key::S => p.stance = 0, Key::L => p.stance = 1, Key::W => p.stance = 2, Key::R => p.stance = 3,
                Key::Enter => { let q = *p; self.vision_dlg = None; self.show_vision(q); return; }
                Key::H => { self.open_help(9); return; }
                Key::Escape | Key::C => { self.vision_dlg = None; return; } // C = Cancel (original: C closed the dialog, Crawling is L)
                Key::Down => p.stealth = p.stealth.saturating_sub(1), // original: Down moved Average -> Poor
                Key::Up => p.stealth = (p.stealth + 1).min(2),
                _ => {}
            }
        }
    }
    pub fn vision_click(&mut self, pt: (i32, i32)) {
        if online::in_rect(OKB, pt) { if let Some(q) = self.vision_dlg.take() { self.show_vision(q); } return; }
        if online::in_rect(CANCELB, pt) { self.vision_dlg = None; return; }
        if online::in_rect(HELPB, pt) { self.open_help(9); return; }
        if let Some(p) = self.vision_dlg.as_mut() {
            for i in 0..3 { if online::in_rect(stealth_row(i), pt) { p.stealth = 2 - i as u8; } }
            for i in 0..4 { if online::in_rect(stance_row(i), pt) { p.stance = i as u8; } }
        }
    }
}
