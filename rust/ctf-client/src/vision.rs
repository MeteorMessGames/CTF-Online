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
const PANEL_OK: (i32, i32, i32, i32) = (520, 175, 72, 44);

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
    cv.rect(480, 0, 160, 480, rgb(150, 150, 150));
    app.atlas.gtext(cv, 540, 30, "VISION", rgb(255, 255, 255)); app.atlas.gtext(cv, 548, 48, "MODE", rgb(255, 255, 255));
    app.atlas.gtext(cv, 495, 150, "Done with vision mode?", online::MAROON);
    online::button(app, cv, PANEL_OK, "OK", 1, true);
    let (red, yel) = (rgb(130, 0, 0), rgb(255, 255, 80));
    app.atlas.gtext(cv, 490, 262, "Vision mode shows where", red);
    app.atlas.gtext(cv, 490, 278, "your opponent's men with", red);
    app.atlas.gtext(cv, 490, 294, "stealth ability of", red);
    app.atlas.gtext(cv, 490, 310, STEALTH[2 - p.stealth as usize], yel);
    app.atlas.gtext(cv, 490, 326, "in the stance of", red);
    app.atlas.gtext(cv, 490, 342, STANCE[p.stance as usize], yel);
    app.atlas.gtext(cv, 490, 358, "would be visible to you.", red);
}

impl App {
    pub fn open_vision(&mut self) { self.vision_dlg = Some(self.vision_pick.unwrap_or(VisionPick { stealth: 1, stance: 3 })); }

    /// Every square where an opponent with the chosen stealth and stance could be seen by one of the current side's people.
    fn compute_vision(&mut self, p: VisionPick) {
        let side = self.side();
        let pct = self.g.opts.vision_pct[side];
        let mut cells = vec![false; (ROWS * COLS) as usize];
        for i in self.mine().collect::<Vec<_>>() {
            let o = self.g.persons[i].clone();
            if o.status != Status::Free { continue; }
            for r in (o.row - 35).max(0)..=(o.row + 35).min(ROWS - 1) { for c in (o.col - 35).max(0)..=(o.col + 35).min(COLS - 1) {
                let ix = (c * ROWS + r) as usize;
                if cells[ix] { continue; }
                if can_see_pct((o.row, o.col), o.stance, o.attrs.vision, (r, c), p.stance, p.stealth, pct, &|a, b| self.g.tile(a, b)) { cells[ix] = true; }
            } }
        }
        self.vision_cells = Some(cells); self.vision_pick = Some(p); self.vision_on = true; self.gmap = true;
    }
    pub fn end_vision(&mut self) { self.vision_on = false; self.vision_cells = None; self.gmap = false; }

    pub fn vision_keys(&mut self, keys: &[Key]) {
        for k in keys {
            let Some(p) = self.vision_dlg.as_mut() else { return };
            match k {
                Key::E => p.stealth = 2, Key::A => p.stealth = 1, Key::P => p.stealth = 0,
                Key::S => p.stance = 0, Key::L => p.stance = 1, Key::W => p.stance = 2, Key::R => p.stance = 3,
                Key::Enter => { let q = *p; self.vision_dlg = None; self.compute_vision(q); return; }
                Key::Escape | Key::C => { self.vision_dlg = None; return; } // C = Cancel (original: C closed the dialog, Crawling is L)
                Key::Down => p.stealth = p.stealth.saturating_sub(1), // original: Down moved Average -> Poor
                Key::Up => p.stealth = (p.stealth + 1).min(2),
                _ => {}
            }
        }
    }
    pub fn vision_click(&mut self, pt: (i32, i32)) {
        if online::in_rect(OKB, pt) { if let Some(q) = self.vision_dlg.take() { self.compute_vision(q); } return; }
        if online::in_rect(CANCELB, pt) { self.vision_dlg = None; return; }
        if let Some(p) = self.vision_dlg.as_mut() {
            for i in 0..3 { if online::in_rect(stealth_row(i), pt) { p.stealth = 2 - i as u8; } }
            for i in 0..4 { if online::in_rect(stance_row(i), pt) { p.stance = i as u8; } }
        }
    }
}
