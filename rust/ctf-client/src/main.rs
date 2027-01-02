//! Hot-seat prototype client for the Capture the Flag remake. Reads the player's own game files at run time
//! (CAPFLAG2.EXE for the map codec table, a .MAP file for terrain); all rules come from `ctf-rules`.
// no CMD window behind the game; `console.txt` beside the program brings one up (see `console`)
#![cfg_attr(windows, windows_subsystem = "windows")]
use ctf_crt::{DisplaySettings, Filter};
use ctf_formats::{bin, lzexe, mapcodec, pcx};
use ctf_rules::game::*;
use ctf_rules::*;
use font8x8::legacy::BASIC_LEGACY;
mod gamelog;
mod modern;
mod net;
mod gamefiles;
mod sound;
mod foot;
mod opl2;
mod speaker;
mod sb;
mod vision;
mod online;
mod menu;
mod welcome;
mod titlemenu;
mod demo;
mod sysmenu;
mod tips;
mod gl;
mod present;
mod options;
mod dialogs;
mod learn;
mod exetext;
mod callout;
mod help;
mod modernhelp;
mod filedlg;
mod newgame;
mod placement;
mod wheel;
mod scores;
mod ai;
mod replaytest;
mod update;
mod addrseal;
mod mapedit; mod keep; mod alerts; mod glide;
mod social; mod global; mod guide;
mod stats;
mod bots;
use online::{Online, OnlineUi};
use minifb::{Key, KeyRepeat, MouseButton, MouseMode, Window, WindowOptions};

const W: usize = 640;
const H: usize = 480;
const TILE: i32 = 24; // the original's 24x24 tiles
const VIEW: i32 = 20; // 20 x 20 tiles = the original's 480x480 map area
/// Person slots per side (the original's files reserve 24); empty ones are `Status::Absent`.
const PER_SIDE: usize = 24;
/// The least time a callout box ("Computer Moving", "Please wait") stays on screen before the work behind it runs.
/// How long the original keeps its two callouts up. Measured in raw DOSBox Staging captures (30 frames a second, player's config, 3000 cycles): the box stays while the
/// computer works, "Please wait" for the new game's set-up 9.4 s and 5.9 s (two games), "Computer Moving" for its turn 19.6 s, 14.4 s and 14.8 s (three turns of one
/// game; a 5.9 s sample is the first). This remake computes at once, so the box is held for the typical time, with the original's progress marks running over it.
/// (shorter waits by choice: 1.5 s each instead of the original's typical 7.5 s and 15 s)
const CALLOUT_WAIT_MS: u64 = 1_500;
const CALLOUT_MOVING_MS: u64 = 1_500;
fn held(w: &Window, locked: bool, b: MouseButton) -> bool { !locked && (w.get_mouse_down(b) || b == MouseButton::Left && LATCH.with(|l| l.get()).is_some()) }
// Keys that were down when the window lost the focus: their release went to another window, and the window library then takes them for held for ever.
thread_local!(static LOST: std::cell::RefCell<(bool, Vec<Key>)> = const { std::cell::RefCell::new((false, Vec::new())) });
/// Every frame: which keys do not count until they are let go.
fn lost_keys(active: bool, down: &[Key], keys: &mut Vec<Key>) {
    LOST.with(|l| { let (was, lost) = &mut *l.borrow_mut();
        lost.retain(|k| down.contains(k));
        if *was && !active { *lost = down.to_vec(); }
        *was = active;
        keys.retain(|k| !lost.contains(k));
    })
}
fn key_down(w: &Window, k: Key) -> bool { w.is_key_down(k) && !LOST.with(|l| l.borrow().1.contains(&k)) }
/// How long a press in a menu or box shows on what it hits before it acts.
const TAP_MS: u64 = 90;
// a press that has just been shown still counts, at its own place, though the button may be up by now
thread_local!(static LATCH: std::cell::Cell<Option<(f32, f32)>> = const { std::cell::Cell::new(None) });
/// A capture on the board (0x1E5A9): both people vanish under the burst; then the winner stands there with his arms up and the loser slumped
/// (sheet cells 108 / 109 blue, 132 / 133 red) for delay_ticks(1300) while the tune plays, and only then everything is normal again.
struct CapShow { a: usize, d: usize, from: (i32, i32), at: (i32, i32), won: bool, sung: bool }
const CAP_HOLD_MS: u128 = 1_275;
/// A flag is taken: the runner on it, the view filling with flags (0.42 s), the full view before the box.
const FILL_WAIT: u64 = 700;
const FILL_MS: u64 = 420;
const FILL_HOLD: u64 = 1_000;
fn callout_min(id: u16) -> std::time::Duration { std::time::Duration::from_millis(if id == 10040 { CALLOUT_MOVING_MS } else { CALLOUT_WAIT_MS }) }
const NAMES: &str = "ABCDEFGHIJKLMNOPQRSTUVWX";

/// The title picture (TITLE.PCX in CAPFLAG.BIN) as 640x480 pixels. The picture file holds no licensee text (the original draws that
/// itself at run time from data in its program file), so the whole picture is shown.
fn load_title(dir: &str) -> Option<Vec<u32>> {
    let data = std::fs::read(crate::gamefiles::bin_path(dir)).ok()?;
    let img = pcx::decode(bin::extract(&data, "TITLE.PCX").ok()?).ok()?;
    let mut v = vec![0xFF00_0000u32; W * H];
    for y in 0..img.height.min(H - 24) { for x in 0..img.width.min(W) { v[(y + 24) * W + x] = img.palette[img.pixels[y * img.width + x] as usize % 16]; } }
    Some(v)
}

/// The shareware's sheet has the same cells as the full game's, but 25 px apart with a black and yellow line between them. Move its
/// 7 rows of 20 cells to the full game's 24 px spacing; a sheet without those lines is left alone.
fn close_sheet_gaps(px: &mut [u8], w: usize) {
    const ROWS: usize = 7;
    if w < 25 * 20 || px.len() < w * 25 * ROWS { return; }
    let line = |x: usize| (0..25 * ROWS - 1).filter(|y| matches!(px[y * w + x], 0 | 14)).count();
    if [24, 49, 74, 199].iter().any(|&x| line(x) < 150) { return; }
    let old = px.to_vec();
    for y in 0..24 * ROWS { for x in 0..24 * 20 { px[y * w + x] = old[(y + y / 24) * w + x + x / 24]; } }
}

/// The game's own sprite sheet (CAPTURE.PCX inside CAPFLAG.BIN), decoded at run time from the player's files.
struct Atlas { w: usize, px: Vec<u8>, pal: [u32; 16], gft: Vec<u8>, names: Vec<String>, /** palette index of the water round the map on the small maps */ water: u8 }
impl Atlas {
    fn load(dir: &str) -> Result<Atlas, String> {
        let data = std::fs::read(crate::gamefiles::bin_path(dir)).map_err(|e| format!("CAPFLAG.BIN not found in {dir}: {e}"))?;
        let pcx_bytes = bin::extract(&data, "CAPTURE.PCX").map_err(|e| format!("CAPTURE.PCX: {e:?}"))?;
        let img = pcx::decode(pcx_bytes).map_err(|e| format!("decode CAPTURE.PCX: {e:?}"))?;
        let gft = bin::extract(&data, "CAPTURE.GFT").map(|b| b.to_vec()).unwrap_or_default();
        // the people's names live in the program's data segment, as one run of zero-terminated strings after "blue" (24 per team)
        let names = std::fs::read(crate::gamefiles::exe_path(dir)).ok().and_then(|e| lzexe::unpack(&e).ok()).map(|m| {
            let at = m.windows(5).position(|w| w == b"Abe\0B").unwrap_or(0);
            if at == 0 { return vec![]; }
            m[at..].split(|&b| b == 0).take(48).map(|b| String::from_utf8_lossy(b).to_string()).collect::<Vec<_>>()
        }).filter(|v: &Vec<String>| v.len() == 48 && v.iter().all(|n| !n.is_empty() && n.len() < 12)).unwrap_or_default();
        let mut px = img.pixels;
        close_sheet_gaps(&mut px, img.width);
        Ok(Atlas { w: img.width, px, pal: img.palette, gft, names, water: if crate::gamefiles::is_shareware(dir) { 1 } else { 9 } })
    }
    /// Copy a 24x24 cell of the sheet to the canvas. `key`: palette index 0 (black) is transparent.
    fn blit(&self, cv: &mut Canvas, sx: usize, sy: usize, dx: i32, dy: i32, key: bool) {
        self.copy(cv, sx, sy, 24, 24, dx, dy, |c| if key && c == 0 { None } else { Some(self.pal[c as usize]) });
    }
    /// Copy a rectangle of the sheet, cut to the canvas; `colour` gives a pixel's colour, or None to leave the canvas as it is.
    #[inline]
    fn copy(&self, cv: &mut Canvas, sx: usize, sy: usize, w: usize, h: usize, dx: i32, dy: i32, colour: impl Fn(u8) -> Option<u32>) {
        let (x0, x1) = ((-dx).clamp(0, w as i32) as usize, (cv.w as i32 - dx).clamp(0, w as i32) as usize);
        let (y0, y1) = ((-dy).clamp(0, h as i32) as usize, (cv.h as i32 - dy).clamp(0, h as i32) as usize);
        if x0 >= x1 { return; }
        for y in y0..y1 {
            let (s, d) = ((sy + y) * self.w + sx, (dy + y as i32) as usize * cv.w);
            let to = &mut cv.buf[d + (dx + x0 as i32) as usize..d + (dx + x1 as i32) as usize];
            for (t, c) in to.iter_mut().zip(&self.px[s + x0..s + x1]) { if let Some(v) = colour(*c) { *t = v; } }
        }
    }
    /// Like `blit` for the animation cells, which the sheet only has in the first team's colours: `red` repaints blue -> red and yellow -> white.
    fn blit_team(&self, cv: &mut Canvas, sx: usize, sy: usize, dx: i32, dy: i32, red: bool) { self.blit_recolour(cv, sx, sy, dx, dy, red, true); }
    fn blit_recolour(&self, cv: &mut Canvas, sx: usize, sy: usize, dx: i32, dy: i32, red: bool, key: bool) {
        self.copy(cv, sx, sy, 24, 24, dx, dy, |c| if key && c == 0 { None } else { Some(self.pal[match c { 9 if red => 12, 14 if red => 15, o => o } as usize]) });
    }
    /// Copy any rectangle of the sheet (button icons etc.).
    fn blit_rect(&self, cv: &mut Canvas, sx: usize, sy: usize, w: usize, h: usize, dx: i32, dy: i32, skip: u32) {
        self.copy(cv, sx, sy, w, h, dx, dy, |c| { let v = self.pal[c as usize]; if v == skip { None } else { Some(v) } });
    }
    /// The game's own proportional bitmap font (CAPTURE.GFT): 15 rows, per-character start offsets in the header, 1 bit per pixel.
    fn glyph_span(&self, c: char) -> Option<(usize, usize)> {
        let c = c as usize;
        if !(32..127).contains(&c) || self.gft.len() < 572 { return None; }
        let w = |i: usize| u16::from_le_bytes([self.gft[2 * i], self.gft[2 * i + 1]]) as usize;
        Some((w(c + 33), w(c + 34)))
    }
    fn text_width(&self, s: &str) -> i32 { s.chars().filter_map(|c| self.glyph_span(c)).map(|(a, b)| (b - a) as i32).sum() }
    fn gtext(&self, cv: &mut Canvas, x: i32, y: i32, s: &str, col: u32) {
        let mut cx = x;
        for ch in s.chars() {
            let Some((a, b)) = self.glyph_span(ch) else { continue };
            for row in 0..15usize { for gx in a..b {
                if self.gft[572 + row * 197 + gx / 8] >> (7 - gx % 8) & 1 == 1 {
                    let (px, py) = (cx + (gx - a) as i32, y + row as i32);
                    if (0..cv.w as i32).contains(&px) && (0..cv.h as i32).contains(&py) { cv.buf[py as usize * cv.w + px as usize] = col; }
                }
            } }
            cx += (b - a) as i32;
        }
    }
    /// The minimap's 2 x 2 pattern for terrain `id`, as palette indices (top-left, top-right, bottom-left, bottom-right): the original's own table
    /// (its per-tile drawing routine, one case per id 20..=99, read off pixel by pixel; ids outside that range come out white).
    fn mini_pattern(&self, id: u8) -> [u8; 4] {
        static T: [[u8; 4]; 80] = [
            [11,  2,  2,  2], [ 2, 11,  2,  2], [11, 11, 13, 11], [11, 11,  2, 11], [ 2,  2, 11,  2],
            [ 2,  2,  2, 11], [ 6, 11, 11,  2], [11, 11,  2, 11], [11, 11,  2, 11], [11,  2,  2,  2],
            [11,  2,  2,  2], [ 6,  6, 11, 11], [ 2,  2,  2, 11], [ 2,  2, 11, 11], [10,  6,  6, 10],
            [ 3,  3,  3,  3], [ 3,  3,  3,  3], [ 5,  5,  5,  5], [11, 11,  1,  1], [11,  1, 11,  1],
            [15, 15, 15, 15], [ 9,  9,  9,  9], [11,  6,  6,  6], [15, 11, 15, 11], [ 6,  6, 11, 11],
            [11,  6, 11,  6], [11, 11, 11, 11], [ 5,  5,  5,  5], [ 2,  2, 11,  2], [ 2,  2,  2,  2],
            [ 2,  2,  2,  2], [ 2,  2,  2, 11], [11, 11,  2,  2], [11, 11, 11,  2], [10,  6,  6, 10],
            [ 5,  5,  5,  5], [ 5,  5,  5,  5], [11, 11, 11,  1], [ 1,  1, 11, 11], [ 1, 11, 11, 11],
            [ 6, 11,  6,  6], [ 6,  1, 11,  1], [11, 11,  6,  6], [ 3,  3,  3,  3], [11, 11,  6, 11],
            [11,  6,  1,  6], [ 7,  7, 11, 11], [ 6, 11,  6, 11], [ 2,  2, 11,  2], [ 2,  2,  2,  2],
            [ 2,  2,  2,  2], [ 2,  2,  2, 11], [ 0,  0,  0,  0], [ 6, 10, 10,  6], [11,  2,  2,  2],
            [ 2, 11,  2,  2], [11, 11, 11,  6], [11,  1, 11, 11], [11, 11,  1,  1], [11, 11,  1, 11],
            [11, 11,  6,  6], [ 2,  7,  2,  7], [ 6,  6,  6,  6], [ 6,  6,  6,  6], [11, 11,  1,  1],
            [ 6, 11,  6, 11], [ 6,  6, 11,  1], [ 3,  3,  3,  3], [ 6,  6, 11,  6], [ 2,  2,  2, 11],
            [ 2,  2,  2, 11], [ 6,  6, 11,  6], [11, 11,  6, 11], [ 6, 10, 10,  6], [ 2,  2, 11,  2],
            [ 2,  2, 11, 11], [11,  6, 11, 11], [ 1,  1, 11, 11], [ 6, 11, 11, 11], [ 1, 11,  1, 11],
        ];
        if id == 41 { [self.water; 4] } else if (20..=99).contains(&id) { T[id as usize - 20] } else { [15; 4] }
    }
    /// Terrain tile `id` (20..=99): column id % 20, row id / 20 of the sheet, which starts 24 px down (below the sprite strip).
    fn tile(&self, cv: &mut Canvas, id: u8, dx: i32, dy: i32) { let id = id as usize; if 24 * (id / 20) + 24 <= self.px.len() / self.w { self.blit(cv, 24 * (id % 20), 24 * (id / 20), dx, dy, false); } }
    /// Mean colour of a terrain tile (for the minimap).
    fn average(&self, id: u8) -> u32 {
        let (sx, sy) = (24 * (id as usize % 20), 24 * (id as usize / 20));
        let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
        for y in 0..24 { for x in 0..24 { let c = self.pal[self.px[(sy + y) * self.w + sx + x] as usize]; r += c >> 16 & 255; g += c >> 8 & 255; b += c & 255; } }
        rgb(r / 576, g / 576, b / 576)
    }
    /// Terrain tile drawn with a 1 px frame, as on the person card.
    fn tile_scaled(&self, cv: &mut Canvas, id: u8, dx: i32, dy: i32) { cv.frame(dx - 2, dy - 2, 28, 28, rgb(0, 0, 0)); if (20..=99).contains(&id) { self.tile(cv, id, dx, dy); } }
    /// People / flag sprites sit in the top strip, 24 px apart: 0-3 blue stand/crawl/walk/run, 4 blue prisoner, 5 blue flag, 10-13 red, 14 red prisoner, 15 red flag.
    fn sprite(&self, cv: &mut Canvas, n: usize, dx: i32, dy: i32) { self.blit(cv, 24 * n, 0, dx, dy, true); }
}

#[derive(PartialEq, Clone, Copy)]
enum Mode { Play, Pass, Won, Playback, Online }

/// A step being played on screen: the original's routine at file 0x23E6A (decoded, not measured).
/// 24 pixel steps; the sheet cells are chosen by stance: crawl and walk show a pose for 3 pixels (base, base-1, base-2, the
/// person's own cell) twice and draw every 3rd pixel, run shows base..base-4 for 4 pixels each, then the own cell, and draws every
/// 2nd pixel. Each drawn frame lasts cost * table[stance][speed] ticks of the 145.6 Hz timer (cost clamped to 1..3).
struct StepAnim { ghost: bool, who: usize, from: (i32, i32), delta: (i32, i32), stance: u8, right: bool, red: bool, own_cell: usize, ticks: u32, t0: std::time::Instant, draws: u32,
    /// the view after each frame of the animated scroll that precedes the slide (client coordinates: row, column); empty = no scroll
    sc_frames: Vec<(i32, i32)> }
impl StepAnim {
    const TICK_US: u64 = 6866; // 18.2065 Hz * 8, the rate the game programs the timer to
    /// The slide draws a frame at least this long: a 48x48 blit at the default 3000 cycles/ms costs about 3.3 ticks, which is why a run step
    /// (12 frames of 3 ticks) lasts 40 ticks in the original (measured with the game's own tick counter at DS:0x1001), while walk and crawl
    /// (8 and 11 ticks a frame) are exactly 64 and 88.
    const DRAW_FLOOR_US: u64 = 22_887;
    /// One scroll frame (view moved one square, whole map redrawn, then wait until 4 ticks after the frame began): the redraw of the 480x456
    /// map costs about 13.4 ticks at 3000 cycles/ms, so that is the frame time there (measured: 11 frames from 26 to 37 in 148 ticks).
    const SCROLL_FRAME_US: u64 = 92_000;
    /// `class` = the terrain class of the square entered (1 light, 2 medium, 3 heavy): the wait per frame is class * table[stance][speed] ticks
    /// (f_23dab: DS:0xF0EB * word[0x5079 + 10 * stance_index + 2 * speed]; 0xF0EB is the class byte set by 0x1BA0E, not the stance-scaled cost).
    fn new(ghost: bool, who: usize, from: (i32, i32), delta: (i32, i32), stance: u8, right: bool, red: bool, own_cell: usize, class: i32, slow: bool) -> StepAnim {
        // word table at DS:0x5079, index stance*5 + speed - 5 with speed 1 (fast) or 2 (Slow Animation checked)
        const DELAY: [[u32; 2]; 3] = [[11, 13], [8, 9], [3, 4]];
        let class = if (1..=3).contains(&class) { class as u32 } else { 3 };
        let ticks = class * DELAY[(stance as usize).clamp(1, 3) - 1][slow as usize];
        StepAnim { ghost, who, from, delta, stance, right, red, own_cell, ticks, t0: std::time::Instant::now(), draws: if stance == 3 { 12 } else { 8 }, sc_frames: vec![] }
    }
    fn frame_us(&self) -> u64 { (self.ticks as u64 * Self::TICK_US).max(Self::DRAW_FLOOR_US) }
    fn lead_us(&self) -> u64 { self.sc_frames.len() as u64 * Self::SCROLL_FRAME_US }
    /// microseconds into the slide proper (0 while the view is still scrolling)
    fn slide_us(&self) -> u64 { (self.t0.elapsed().as_micros() as u64).saturating_sub(self.lead_us()) }
    /// the view to show now while the scroll runs (and its end value afterwards)
    fn scroll_now(&self) -> Option<(i32, i32)> {
        if self.sc_frames.is_empty() { return None; }
        let k = (self.t0.elapsed().as_micros() as u64 / Self::SCROLL_FRAME_US) as usize;
        Some(self.sc_frames[k.min(self.sc_frames.len() - 1)])
    }
    fn scrolling(&self) -> bool { (self.t0.elapsed().as_micros() as u64) < self.lead_us() }
    pub fn done(&self) -> bool { self.t0.elapsed().as_micros() as u64 >= self.lead_us() + self.frame_us() * self.draws as u64 }
    /// (sheet x, sheet y, red?, pixel offset x, y) for the frame shown `us` microseconds into the step.
    fn pose(&self, us: u64) -> (usize, usize, bool, i32, i32) {
        let k = ((us / self.frame_us().max(1)) as u32).min(self.draws - 1) as i32;
        let run = self.stance == 3;
        let si = if run { 2 * k + 1 } else { 3 * k + 2 }; // the loop counter of the frame that draws
        // base cell: right-facing runs/walks/crawls 125/128/131 (row y 144), left-facing 114/117/120
        let base = match (self.stance, self.right) { (3, true) => 125, (2, true) => 128, (_, true) => 131, (3, false) => 114, (2, false) => 117, (_, false) => 120 };
        let back = if run { si / 4 } else { [0, 1, 2, 5][((si / 3) % 4) as usize] }; // 5 = the person's own cell
        let (ox, oy) = (self.delta.1 * (si + 1), self.delta.0 * (si + 1));
        if back == 5 || (!run && (si / 3) % 4 == 3) { return (24 * self.own_cell, 0, false, ox, oy); }
        let c = base - back as usize;
        (c % 20 * 24, c / 20 * 24, self.red, ox, oy)
    }
}

/// The original's view scroll after a step (f_0fc53 decides, f_0fff5 plans, one square per frame). `scroll` = (row, col) of the client's view
/// (the original's SCROLLR is row + 1, SCROLLC the column), `to` the square entered, `delta` the step (row, col). Returns the view after each frame
/// that actually moved it; empty when the walker stays clear of the edges. Edge bands: columns within 2 of the left edge or 3 of the right edge,
/// rows within 2 of the top or 3 of the bottom (as seen from the step's end square).
fn scroll_plan(scroll: (i32, i32), to: (i32, i32), delta: (i32, i32), view: (i32, i32)) -> Vec<(i32, i32)> {
    let (vr, vc) = view; // (20, 20) gives the original's numbers
    let (mut sr, mut sc) = (scroll.0 + 1, scroll.1);
    let (r, c, dr, dc) = (to.0, to.1, delta.0, delta.1);
    // trigger (f_0fc53 0xFD2F..0xFD81)
    if !(c < sc + 3 || c >= sc + vc - 3 || r < sr + 3 || r >= sr + vr - 4) { return vec![]; }
    let (mut l4, mut l6, mut si, mut di) = (0, 0, 0, 0);
    if sc + 3 > c && dc == -1 { l4 = -1; si = 11; }
    else if sc + 2 > c && dc != 1 { l4 = -1; si = 4; }
    else if sc + vc - 4 < c && dc == 1 { l4 = 1; si = 11; }
    else if sc + vc - 3 < c && dc != -1 { l4 = 1; si = 4; }
    if sr + 3 > r && dr == -1 { l6 = -1; di = 10; }
    else if sr + 2 > r && dr != 1 { l6 = -1; di = 4; }
    else if sr + vr - 5 < r && dr == 1 { l6 = 1; di = 10; }
    else if sr + vr - 4 < r && dr != -1 { l6 = 1; di = 4; }
    if di == 0 && si > 0 {
        if sr + 5 > r { if dr == -1 { l6 = -1; di = si; } else if dr == 0 { l6 = -1; di = 3; } }
        else if sr + vr - 7 < r { if dr == 1 { l6 = 1; di = si; } else if dr == 0 { l6 = 1; di = 3; } }
    }
    if si == 0 && di > 0 {
        if sc + 5 > c { if dc == -1 { l4 = -1; si = di; } else if dc == 0 { l4 = -1; si = 3; } }
        else if sc + vc - 7 < c { if dc == 1 { l4 = 1; si = di; } else if dc == 0 { l4 = 1; si = 3; } }
    }
    let mut out = vec![];
    for _ in 0..si.max(di) {
        let mut moved = false;
        if si > 0 { si -= 1; if l4 == -1 { if sc > 0 { moved = true; sc -= 1; } } else if sc < COLS - vc { moved = true; sc += 1; } }
        if di > 0 { di -= 1; if l6 == -1 { if sr > 0 { moved = true; sr -= 1; } } else if sr <= ROWS - vr { moved = true; sr += 1; } }
        // the client scroll row is SCROLLR - 1 (down to -1: the original shows map row 0 right under the menu bar)
        if moved { out.push(((sr - 1).min(ROWS - vr), sc)); }
    }
    out
}

struct App {
    /// squares wholly in view (rows, columns); 20 x 20 in the original picture
    view: (i32, i32),
    /// the pointer in the whole picture (`mpos` is where it is in the 640 x 480 layout), and that picture's size
    fp: (i32, i32),
    pic: (i32, i32),
    /// the pointer is at the edge of the window: (down, right), each -1, 0 or 1
    edge: (i32, i32),
    glide: glide::Glide,
    /// the window has the keyboard
    active: bool,
    /// modern controls: the square under the pointer and the route the selected person would take there (`route`)
    route_now: Option<((i32, i32), (Vec<((i32, i32), i32)>, u8))>,
    /// the setting the pointer rests on, and since when
    pub tip_at: std::cell::Cell<Option<((i32, i32, i32, i32), std::time::Instant)>>,
    /// what `route_now` was worked out for
    route_key: (usize, usize, i64, u8, i32, u8, bool, (i32, i32)),
    /// the way a walk is on: person, goal, square he should stand on, squares still to come (the next one last)
    way: Option<(usize, (i32, i32), (i32, i32), Vec<(i32, i32)>)>,
    /// (turn, side) and the squares where a walk bumped into somebody out of sight
    bumped: ((i64, u8), Vec<(i32, i32)>),
    /// modern controls: one click sent the walker all the way to `hold`; the opponents in sight at his last step
    auto: bool, auto_seen: Vec<usize>,
    /// when the walk was clicked; the last click on a person: when, where in the picture, who
    walk_since: std::time::Instant, last_pick: Option<(std::time::Instant, (i32, i32), usize)>,
    /// modern controls: somebody is selected, so a click on land walks (the panel always shows `sel`)
    picked: bool,
    g: Game,
    explored: [Vec<bool>; 2],
    /// The original's flag-seen words (DS:0xF551 / 0xF553): `flag_seen[s]` = side s's flag has been seen by the opponent. Set when the vision
    /// walker uncovers the flag (or from the start with the flag-visible option), never cleared by darkness; saved in the turn file.
    flag_seen: [bool; 2],
    sel: usize,
    scroll: (i32, i32), // top-left (row, col)
    msgs: Vec<String>,
    /// (message count, when the last one arrived), for the bottom message line
    msg_at: std::cell::Cell<(usize, std::time::Instant)>,
    mode: Mode,
    rng: Lcg,
    ai_seed: Option<u32>, ai_pref: u8, ai_step_ok: bool, ai_forced_capture: bool, ai_mp0: Option<Vec<i32>>,
    confirm: Option<(usize, usize)>,
    /// the Drive (true) or Directory box over a file box, and what is typed in it
    folder_ask: Option<(bool, String)>,
    /// folders chosen with Drive / Directory: for saved games, for the map builder
    file_dirs: [Option<String>; 3], // and New Game's map list
    /// folder of the map last played, when it is not the game folder
    map_dir: Option<String>,
    /// a message box waiting for OK: (title, lines)
    popup: Option<(String, Vec<String>)>,
    /// an online game that has ended on this board (Rematch is offered)
    ended: Option<online::Ended>,
    /// this press was on a button and has sounded
    btn_tone: bool,
    menu: Option<usize>,
    /// the open drop-down is the File menu (Alt+F) rather than the Capture menu (Alt+C)
    menu_id: u8,
    /// a bar title was pressed while another menu was open: (menu id, when)
    bar_hold: Option<(u8, std::time::Instant)>,
    /// Alt is held (set each frame)
    alt: bool,
    demo: Option<demo::Demo>,
    /// the Esc menu (selected row) and what the display looks like now, refreshed by the main loop
    sys: Option<usize>,
    alerts: alerts::Alerts,
    social: social::Social,
    sys_info: sysmenu::Info,
    sys_req: Option<sysmenu::Req>, sys_drag: bool,
    quit: bool,
    picker: Option<filedlg::Dlg>,
    opts: options::Opts,
    opts_dlg: Option<(options::Opts, usize)>,
    /// Sound choice dialog: the highlighted choice (0 PC speaker, 1 Soundblaster compatible, 2 no sound)
    sound_dlg: Option<usize>,
    vision_dlg: Option<vision::VisionPick>,
    vision_pick: Option<vision::VisionPick>,
    vision_cells: Option<Vec<bool>>,
    vision_on: bool,
    settings_dlg: bool,
    /// What the player did this turn (steps, stance changes, captures): sent with an online turn so the server can replay it
    actions: Vec<ctf_verify::Action>,
    /// the online turn being kept on the server, and no sounds while its moves are made again
    keep: Option<keep::Keep>, mute: bool,
    /// The board as it stood before this turn's first move, when the server needs it (a new game, or an arrangement turn)
    start_snapshot: Option<Vec<u8>>,
    /// Cheat mode (original DS:0xF73B): key 9 gives the selected person 99 movement points.
    cheat: bool,
    help: Option<help::Help>,
    newgame: Option<newgame::NewGame>,
    ng_prefs: Option<(usize, usize, bool, usize, usize)>,
    placing: Option<placement::Placing>,
    scores_ui: Option<scores::ScoresUi>,
    scenario_idx: u16,
    /// popup to show once the hand-over screen is dismissed
    after_pass: Option<(String, Vec<String>)>,
    /// further popups after `after_pass` (one per jail arrival: the original shows message 310 once per arrival)
    after_more: Vec<(String, Vec<String>)>,
    ai: Option<ai::Ai>,
    ai_playback: bool,
    gmap: bool,
    ln: learn::Ln,
    etext: exetext::Texts,
    /// an online game by the full rules is on the board (`text_tick`)
    full_texts: bool,
    /// callout (message number, box title) of the learn popup on screen
    popup_co: Option<(u16, String)>,
    learn_queue: Vec<learn::Item>,
    last_stance: (usize, u8),
    sound: Option<sound::Player>,
    /// capture explosion: (row, col, start) and the popup that follows it
    anim: Option<(i32, i32, std::time::Instant)>,
    step_anim: Option<StepAnim>,
    pending_slide: Option<StepAnim>,
    /// local New Games keep their old look (side 0 blue); games from files/online follow the original (side 0 = red, 1 = blue)
    flip_col: bool,
    anim_pop: Option<(String, Vec<String>)>,
    /// how a capture seen in the playback ended: heard when its burst is over, not with it
    pb_tone: Option<sound::Sfx>,
    anim_rumble: u8,
    /// number of explosion frames drawn by the original (rand() % 40 + 20, cosmetic only)
    anim_frames: u32,
    /// mouse hold-to-move: the destination square while the left button is held
    hold: Option<(i32, i32)>,
    /// the title picture shown until a key or click
    title: Option<Vec<u32>>,
    tmenu: Option<titlemenu::TitleMenu>,
    /// the guide for online play; it is to come up; what its last page leads to (a key of the games window)
    guide: Option<guide::Guide>, guide_due: bool, guide_then: Option<Key>,
    /// where each viewer last saw each enemy person (drawn as a "?" once it is out of sight): [viewer side][person]
    last_seen: [Vec<Option<(i32, i32)>>; 2],
    /// The computer player's memory of the opponent's people (the original's person fields P.4/P.6, P.8/P.10, P.12).
    ai_mem: ai::AiMem,
    /// in the demo: the other computer's memory
    ai_mem2: ai::AiMem,
    spotted: Vec<usize>,
    /// whistles still to sound, and when the next one may
    whistles: u32, whistle_at: Option<std::time::Instant>,
    frame: u32,
    end_ask: bool,
    /// Playback's confirm boxes (0xCB06): 1 = "End playback mode?", 2 = "No more sightings, end playback mode?".
    pb_ask: u8,
    /// playback panel: last clicked button (0 PLAY, 1 REWIND, 2 CANCEL, 3 HELP; drawn with the thick outline), whether the menu bar has been enabled by a Help window, last person shown (slot, row, col)
    pb_btn: Option<usize>, pb_bar: bool, pb_last: Option<(usize, i32, i32)>, pb_trail: Vec<(i32, i32)>, pb_cap: Option<(i32, i32, u8, usize)>, pb_mark: u8, pb_focus: Option<(i32, i32)>,
    letter_ask: bool, move_dlg: bool, gm_frame: Option<(i32, i32)>, gm_info: bool, won_fill: Option<usize>, fill_t: Option<std::time::Instant>, flag_queue: Vec<u32>, panel_hold: Option<(usize, Person)>, held_scores: Option<scores::ScoresUi>, eog: u8, won_view: (i32, i32), eog_stats: (i32, i32, bool), eog_keep: Option<Vec<bool>>,
    /// mouse position in game pixels and button state, for button hover / pressed looks
    mpos: (i32, i32),
    mdown: bool,
    /// the map square under the pointer as the top bar shows it (kept while the pointer is off the map)
    mtile: std::cell::Cell<(i32, i32)>,
    palette: [u32; 256],
    atlas: Atlas,
    board_art: std::cell::RefCell<modern::Board>,
    /// the save this game was loaded from (carries the fields the engine doesn't model)
    base: Option<ctf_formats::save::Save>,
    /// each side's view grid as last saved/loaded (terrain where uncovered, 72 black, person/flag markers); the side
    /// that is not moving keeps the view it had when its turn ended
    views: [Option<Vec<u8>>; 2],
    map_name: String,
    dir: String,
    /// file-name prompt for F5 (typed text), None when closed
    player_name: String,
    update: Option<update::UpdateUi>,
    upd: update::UpdNet,
    /// the name of the game file last loaded (the Save dialog offers it, as the original does)
    save_name: String,
    mapedit: Option<mapedit::Editor>,
    cap_show: Option<CapShow>,
    /// "End Your Turn?" has come up by itself this turn (it does so once, when the last movement point is gone)
    end_offered: bool,
    /// where the pointer was on the GLOBAL MAP in the last frame (the view frame follows its movement)
    gm_mouse: Option<(i32, i32)>,
    /// an unfinished game against the computer is being left: what follows "Look At Other Side?" and the review
    leaving: Option<menu::Leaving>,
    /// which of the 48 names each person has: a computer's team gets them shuffled in every new game (0x22550; bytes 0xF7BE.. of the original, kept in saved games)
    name_of: [u8; 48],
    /// facing of each person (true = right) - part of the sprite id the file stores at person[17]
    facing: Vec<bool>,
    /// move log (10-byte records the opponent can replay): this turn's, and the finished turn's still to be written to a turn file
    log: Vec<[u8; 10]>,
    pending: Vec<[u8; 10]>,
    /// persons that already moved this turn (the first logged step is preceded by a start record)
    started: Vec<bool>,
    /// self-test: where everybody really was at each entry of the log
    log_truth: Option<Vec<Vec<Person>>>,
    /// the last step or stance change of this turn was seen by the other side
    log_open: bool,
    /// the stance box (0xDBEE): kind 0 = select / move position, 1 = last chance to change stance, 3 = not enough movement points; the step it interrupts
    move_kind: u8, move_pending: Option<Dir>,
    /// persons whose "last chance" box was shown this turn (P.28)
    warned: Vec<bool>,
    /// playback: message 149 was shown already; the boxes still to show one after the other
    pb_freed: bool, pb_boxes: Vec<(String, Vec<String>)>,
    /// boxes of the original's start-up checks (options file, top scores file), shown one after the other
    startup_boxes: Vec<(String, Vec<String>)>, boot_box: bool, startup_up: bool, pending_step: Option<Dir>, prisoner_done: bool,
    /// the callout box on screen (message number 10040 "Computer Moving" / 10041 "Please wait") and the work that waits until it has been shown once
    callout_box: Option<u16>, defer_end_turn: bool, defer_run: bool, defer_start: Option<newgame::NewGame>, callout_since: std::time::Instant, show_callouts: bool, start_go: bool,
    /// playback of the opponent's finished turn (the log carried by a turn file)
    viewer_log: Vec<[u8; 10]>,
    play_next: usize,
    /// playback: the entry whose "is the next person you saw move" box (message 114) was shown, and whether to run it once the box is closed
    /// The original's DS:0xF770 / 0xF772 (settings +59 / +61, 1 = yes): the opponent has had somebody arrive in side s's jail and sees it on its maps.
    jail_seen: [bool; 2],
    pb_announced: Option<usize>,
    /// modern controls: PLAY goes on by itself until it is clicked again
    pb_run: bool,
    /// the playback of an online turn starts by itself as soon as nothing is in front of it
    pb_auto: bool,
    /// how the last step of a mouse walk ended when it was no plain step (a rescue, a flag that must be captured again)
    walk_ev: Option<(Dir, Event)>,
    pb_resume: bool,
    /// how often a person was picked (the original's DS:0x10C8, which paces the Learnmode tips)
    sel_count: u32,
    /// opponent people seen so far during playback: (row, col, sprite index), by file slot
    ghosts: Vec<Option<(i32, i32, usize)>>,
    /// people as they stood when the last turn ended, before the next side's start-of-turn processing (prison
    /// countdown, arrivals, movement points): a turn file carries that state, the original applies it when it opens the file
    pre_turn: Option<Vec<Person>>,
    /// turn number as the original keeps it (f0bf): it rises when side 1's turn starts
    turn: u16,
    ui: OnlineUi,
    /// the online game this board belongs to (None: hot-seat / local files)
    online: Option<Online>,
}

/// Offset of the "Prison" game option (DS:0xF76B) inside the 75-byte settings block that starts at DS:0xF735.
const PRISON_FLAG: usize = 0x36;

fn rgb(r: u32, g: u32, b: u32) -> u32 { 0xFF00_0000 | (r.min(255) << 16) | (g.min(255) << 8) | b.min(255) }

fn palette() -> [u32; 256] {
    let mut p = [rgb(255, 0, 255); 256];
    for id in 0..=255u8 {
        let j = ((id as u32 * 37) % 17) as i32 - 8; // small per-id jitter so different tiles look different
        let f = |v: i32| (v + j).clamp(0, 255) as u32;
        p[id as usize] = match TILE_CLASS.as_bytes().get(id as usize) {
            Some(b'L') => rgb(f(104), f(150), f(58)),
            Some(b'M') => rgb(f(78), f(124), f(48)),
            Some(b'H') => rgb(f(40), f(88), f(40)),
            Some(b'W') => rgb(f(48), f(92), f(200)),
            Some(b'X') => rgb(f(120), f(104), f(74)),
            _ => rgb(f(90), f(70), f(50)),
        };
    }
    p
}

fn base_mp(attr: u8) -> i32 { [10, 20, 30][attr as usize % 3] }

/// `defenders[side]`: how many of a side's people are set up around its own flag; the rest stand on the dividing line
/// (observed in the original's "Automatic set up": 7 + 6 for a human, and the computer sets up by its persona).
fn new_game(terrain: Vec<u8>, seed: u32, opts: Options, defenders: [usize; 2], scenario: Option<&ctf_rules::scenario::Scenario>) -> Game { new_game_hand(terrain, seed, opts, defenders, scenario, [false; 2], [None; 2]) }

/// The original's attribute dice (rand % 3 for each of the four) for one person.
fn roll_attrs(rng: &mut Lcg) -> Attrs { Attrs { agility: (rng.next() % 3) as u8, movement: (rng.next() % 3) as u8, stealth: (rng.next() % 3) as u8, vision: (rng.next() % 3) as u8 } }

/// New layout for rules >= 3: flags, jails and people exactly as the original's setup routines place them (ctf_rules::place::setup).
/// `defenders` fixes how many people of a team start at home (the team's attacker count follows); the persona and attacker spread
/// of a computer team are the AI profile's business (`Profile` hook below). `hand[side]`: the Placement option's fixed layout.
fn new_game_v3(terrain: Vec<u8>, seed: u32, opts: Options, defenders: [usize; 2], scenario: Option<&ctf_rules::scenario::Scenario>, hand: [bool; 2], personas: [Option<usize>; 2]) -> Game {
    use ctf_rules::place::{setup, Profile};
    let counts = scenario.map(|s| s.counts).unwrap_or([13, 13]);
    let mut rng = Lcg(seed);
    let tile = |r: i32, c: i32| terrain[(c * ROWS + r) as usize];
    // a computer team follows its opponent's table row (persona, attacker spread and share); other teams the human default
    let profiles = [0, 1].map(|s| if opts.shareware && personas[s].is_none() { Profile::shareware() } else { match personas[s] { Some(p) => Profile::for_persona(p), None => Profile::with_attackers(counts[s].saturating_sub(defenders[s].min(counts[s])), counts[s]) } });
    let layout = setup(&tile, counts, profiles, hand, &mut rng);
    let mut persons: Vec<Person> = vec![];
    for side in 0..2 {
        for k in 0..PER_SIDE {
            if k >= counts[side] || k >= layout.people[side].len() {
                persons.push(Person { row: 500, col: 500, mp: 0, stance: 0, attrs: Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 }, failed_attempts: 0, status: Status::Absent, home: (500, 500) });
                continue;
            }
            let (r, c) = (layout.people[side][k].row, layout.people[side][k].col);
            let mut a = roll_attrs(&mut rng);
            if let Some(sc) = scenario { a = Attrs { agility: sc.attrs[side][k].agility.min(2), movement: sc.attrs[side][k].movement.min(2), stealth: sc.attrs[side][k].stealth.min(2), vision: sc.attrs[side][k].vision.min(2) }; }
            persons.push(Person { row: r, col: c, mp: 0, stance: 0, attrs: a, failed_attempts: 0, status: Status::Free, home: (r, c) });
        }
    }
    for p in persons.iter_mut().take(PER_SIDE).filter(|p| p.status == Status::Free) { p.mp = ctf_rules::base_speed_rs(opts.shareware, p.attrs.movement) * opts.move_pct[0] / 100; }
    let mut g = Game::new(terrain, persons, PER_SIDE, layout.flags, opts);
    g.jails = layout.jails;
    g.placed_defenders = [0, 1].map(|s| Some(layout.people[s].iter().take(counts[s]).filter(|p| !matches!(p.role, ctf_rules::place::Role::Attacker(_))).count()));
    g
}

fn new_game_hand(terrain: Vec<u8>, seed: u32, opts: Options, defenders: [usize; 2], scenario: Option<&ctf_rules::scenario::Scenario>, hand: [bool; 2], personas: [Option<usize>; 2]) -> Game {
    // rules >= 3: the original's own placement; older stored games keep the layout code below
    if opts.rules >= 3 { return new_game_v3(terrain, seed, opts, defenders, scenario, hand, personas); }
    let counts = scenario.map(|s| s.counts).unwrap_or([13, 13]);
    let mut rng = Lcg(seed);
    let mut persons: Vec<Person> = vec![];
    let mut taken: Vec<(i32, i32)> = vec![];
    let free = |terrain: &Vec<u8>, taken: &Vec<(i32, i32)>, r: i32, c: i32| {
        if !(0..ROWS).contains(&r) || !(0..COLS).contains(&c) { return false; }
        let id = terrain[(c * ROWS + r) as usize];
        let cl = move_class(id);
        cl != 0 && cl <= 3 && !taken.contains(&(r, c))
    };
    // flags and jails follow the original's setup rules (ctf_rules::place, game::pick_jail)
    let mut flags = [(0, 0); 2];
    for s in 0..2u8 {
        let tile = |r: i32, c: i32| terrain[(c * ROWS + r) as usize];
        flags[s as usize] = ctf_rules::place::place_flag(&tile, &|r, c| free(&terrain, &taken, r, c), s, &mut rng);
        taken.push(flags[s as usize]);
    }
    let jails = if opts.prison { [ctf_rules::game::pick_jail(0, flags[0], &mut rng), ctf_rules::game::pick_jail(1, flags[1], &mut rng)] } else { [(0, 0); 2] };
    for side in 0..2 {
        let (lo, hi) = if side == 0 { (2, 98) } else { (102, 198) };
        for k in 0..PER_SIDE {
            if k >= counts[side] {
                persons.push(Person { row: 500, col: 500, mp: 0, stance: 0, attrs: Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 }, failed_attempts: 0, status: Status::Absent, home: (500, 500) });
                continue;
            }
            let (r, c) = if k < defenders[side].min(counts[side]) {
                // around the own flag, inside the own half
                loop {
                    let (r, c) = (flags[side].0 + rng.next() % 41 - 20, flags[side].1 + rng.next() % 41 - 20);
                    if c >= lo && c < hi && free(&terrain, &taken, r, c) { taken.push((r, c)); break (r, c); }
                }
            } else {
                // on the dividing line (columns 98/99 for the left side, 100/101 for the right)
                loop {
                    let (r, c) = (rng.next() % ROWS, if side == 0 { 98 + rng.next() % 2 } else { 100 + rng.next() % 2 });
                    if free(&terrain, &taken, r, c) { taken.push((r, c)); break (r, c); }
                }
            };
            let mut a = Attrs { agility: (rng.next() % 3) as u8, movement: (rng.next() % 3) as u8, stealth: (rng.next() % 3) as u8, vision: (rng.next() % 3) as u8 };
            if let Some(sc) = scenario { a = Attrs { agility: sc.attrs[side][k].agility.min(2), movement: sc.attrs[side][k].movement.min(2), stealth: sc.attrs[side][k].stealth.min(2), vision: sc.attrs[side][k].vision.min(2) }; }
            // every person of the original starts standing (stance 0); games stamped with rules < 3 start running
            persons.push(Person { row: r, col: c, mp: 0, stance: if opts.rules >= 3 { 0 } else { 3 }, attrs: a, failed_attempts: 0, status: Status::Free, home: (r, c) });
        }
    }
    for p in persons.iter_mut().take(PER_SIDE).filter(|p| p.status == Status::Free) { p.mp = ctf_rules::base_speed_rs(opts.shareware, p.attrs.movement) * opts.move_pct[0] / 100; }
    let mut g = Game::new(terrain, persons, PER_SIDE, flags, opts);
    g.jails = jails;
    g
}

impl App {
    fn side(&self) -> usize { self.g.side as usize }
    /// People of the side to move that exist (scenarios can have fewer than 24).
    fn roster_count(&self) -> usize { self.mine().filter(|&i| self.g.persons[i].status != Status::Absent).count() }
    /// Height of one roster card: 54, or 42 for more than 18 people so that four rows fit.
    fn roster_pitch(&self) -> i32 { if self.roster_count() > 18 { 42 } else { 55 } }
    fn mine(&self) -> std::ops::Range<usize> { self.side() * PER_SIDE..(self.side() + 1) * PER_SIDE }
    fn pop(&mut self, title: &str, lines: &[&str]) { self.popup = Some((title.to_string(), lines.iter().map(|s| s.to_string()).collect())); }
    /// The box of original message `id`, text read from the player's CAPFLAG2.EXE with `args` filled into its `%d` / `%s` in reading order (no box when the file is missing).
    fn pop_id(&mut self, id: u16, args: &[String]) {
        let Some(l) = self.etext.msg(id) else { return };
        let mut l = exetext::fill(&l, args);
        let title = l.remove(0);
        self.popup = Some((title, l));
    }
    /// The original's end-of-game score (routine 0xb5dc) for `side`, as popup lines.
    fn score_input(&self, side: usize, winner: usize, turn: u32) -> ScoreInput {
        let half = |s: usize| -> std::ops::Range<i32> { if s == 1 { 1..99 } else { 100..198 } };
        let unseen = |viewer: usize, cols: std::ops::Range<i32>| -> u32 {
            let mut n = 0; for c in cols { for r in 1..99 { if !self.explored[viewer][(c * ROWS + r) as usize] { n += 1; } } } n };
        let foe = 1 - side;
        // the flag-visible option sets the word from the start of the game
        let seen = |s: usize| self.flag_seen[s] || self.g.opts.flag_visible[1 - s];
        ScoreInput { uncovered_enemy_squares: 10000 - unseen(side, half(side)), hidden_own_squares: unseen(foe, half(foe)), found_enemy_flag: seen(foe),
            enemy_missed_my_flag: !seen(side), won: winner == side, turns: turn, easy: self.easy_game() }
    }
    /// The shareware's Easy level: the computer's team has 6 people instead of 8.
    pub fn easy_game(&self) -> bool { self.g.opts.shareware && self.g.persons[..PER_SIDE].iter().filter(|p| p.status != Status::Absent).count() == 6 }
    fn score_lines(&self, side: usize, winner: usize, turn: u32) -> Vec<String> {
        let half = |s: usize| -> std::ops::Range<i32> { if s == 1 { 1..99 } else { 100..198 } };
        let unseen = |viewer: usize, cols: std::ops::Range<i32>| -> u32 {
            let mut n = 0; for c in cols { for r in 1..99 { if !self.explored[viewer][(c * ROWS + r) as usize] { n += 1; } } } n };
        let foe = 1 - side;
        let uncovered = 10000 - unseen(side, half(side));
        let hidden = unseen(foe, half(foe));
        let i = self.score_input(side, winner, turn);
        vec![format!("Squares uncovered: {}", uncovered), format!("Squares hidden from enemy: {}", hidden), format!("SCORE: {}", score(&i))]
    }
    fn game_over(&mut self, winner: usize, human: Option<usize>, title: &str, lines: &[&str]) {
        if self.demo.is_some() { self.mode = Mode::Won; return; }
        self.mode = Mode::Won;
        let t = self.turn as u32;
        self.msg(lines[0].to_string());
        // the original fills the whole view with the captured flag, then says only who won
        self.won_fill = Some(winner); self.eog = 0;
        let f = self.g.flags[1 - winner]; self.won_view = (f.0, f.1);
        self.pop(title, lines);
        let list: Vec<(u64, bool)> = (0..2).filter(|&s| human.map_or(true, |m| m == s)).map(|s| (score(&self.score_input(s, winner, t)), s == winner)).collect();
        let computer = self.ai.is_some();
        self.offer_scores(list, computer);
        self.held_scores = self.scores_ui.take();
    }
    /// After the win box: "Look At Other Side?", the end-of-game review, then the score table.
    fn eog_keys(&mut self, keys: &[Key]) {
        for k in keys { match (self.eog, k) {
            (1, Key::Enter | Key::O) => { self.sfx(sound::Sfx::Click); self.eog = 2; self.won_fill = None; self.eog_show(); }
            // NO skips the review and goes straight to the name entry; the original keeps the flag-pattern fill behind it (seen live)
            (1, Key::Escape | Key::N) => { self.sfx(sound::Sfx::Click); self.eog = 3; self.scores_ui = self.held_scores.take(); }
            // the review loop (0x17B06): Return shows the whole map (it closes again with Return or any other key), the arrows scroll 8 squares,
            // E, O, V and Esc leave; every other key (Space too) does nothing
            (2, _) if self.gmap => self.gmap = false,
            (2, Key::Enter) => self.gmap = true,
            (2, Key::I) => self.name_under_pointer(),
            (2, Key::Escape | Key::E | Key::O | Key::V) => { self.sfx(sound::Sfx::Click); self.gmap = false; self.eog_finish(4) }
            (2, Key::Up | Key::NumPad8) => self.scroll.0 = (self.scroll.0 - 8).max(-1),
            (2, Key::Down | Key::NumPad2) => self.scroll.0 = (self.scroll.0 + 8).min(ROWS - self.view.0),
            (2, Key::Left | Key::NumPad4) => self.scroll.1 = (self.scroll.1 - 8).max(0),
            (2, Key::Right | Key::NumPad6) => self.scroll.1 = (self.scroll.1 + 8).min(COLS - self.view.1),
            _ => {}
        } }
    }
    /// Key I (0x239F5): the name of the person on the square under the pointer; a question mark names the person last seen there.
    fn name_under_pointer(&mut self) {
        let Some((r, c)) = self.tile_under().filter(|_| self.mpos.0 < 480 && self.mpos.1 >= 24) else { return };
        let (side, all) = (self.side(), self.mode == Mode::Won);
        let vis = self.visible_enemies();
        let there = |i: usize| { let p = &self.g.persons[i]; p.status == Status::Free && (p.row, p.col) == (r, c) && (all || self.g.side_of(i) as usize == side || vis.contains(&i)) };
        let marked = |i: usize| !all && self.g.side_of(i) as usize != side && self.g.persons[i].status == Status::Free && !vis.contains(&i) && self.explored[side][(c * ROWS + r) as usize] && self.last_seen[side][i] == Some((r, c));
        let ids = 0..self.g.persons.len();
        if let Some(i) = ids.clone().find(|&i| there(i)).or_else(|| ids.clone().find(|&i| marked(i))) { let n = self.name(i); self.pop(&n, &[]); }
    }
    fn eog_click(&mut self, p: (i32, i32)) {
        match self.eog {
            1 => { let r = online::box_geometry(2, 2).4; if online::in_rect(r[0], p) { self.eog_keys(&[Key::Enter]); } else if online::in_rect(r[1], p) { self.eog_keys(&[Key::Escape]); } }
            2 if self.ended.is_some() && online::in_rect(online::REVIEW_AGAIN, p) => self.rematch_here(),
            2 => if online::in_rect((520, 205, 72, 45), p) { self.eog_keys(&[Key::E]); },
            _ => {}
        }
    }
    fn eog_show(&mut self) {
        self.gmap = true; // the review begins with the whole map (0x17B06)
        let side = self.side();
        let opp = 1 - side;
        let f = self.g.flags[side];
        // 0x23235: the squares still black among 98 x 98, taken from 10000
        let black = |v: usize, c0: i32| (c0..c0 + 98).flat_map(|c| (1..99).map(move |r| (c * ROWS + r) as usize)).filter(|&k| !self.explored[v][k]).count() as i32;
        let first = |s: usize| if s == 1 { 1 } else { 100 };
        self.eog_stats = ((10000 - black(side, first(side))) / 100, (10000 - black(opp, first(opp))) / 100, self.explored[opp][(f.1 * ROWS + f.0) as usize]);
        self.eog_keep = Some(self.explored[side].clone()); // (a won online turn is sent with what was really uncovered)
        for v in self.explored[side].iter_mut() { *v = true; }
        self.scroll = (self.mid_row(self.won_view.0), self.mid_col(self.won_view.1));
    }
    /// How much of the view the captured flags fill: from the top row down once the runner has stood on the flag for a moment.
    fn filled(&self) -> f32 { self.fill_t.map_or(1.0, |t| ((t.elapsed().as_millis() as f32 - FILL_WAIT as f32) / FILL_MS as f32).clamp(0.0, 1.0)) }
    /// The flags are still filling in, or have just done so: the box waits.
    fn filling(&self) -> bool { self.fill_t.map_or(false, |t| (t.elapsed().as_millis() as u64) < FILL_WAIT + FILL_MS + FILL_HOLD) }
    /// The box on screen is the one that ends an online game.
    fn end_box(&self) -> bool { self.mode == Mode::Won && self.ended.is_some() && self.eog == 0 && self.popup.is_some() }
    /// The score table after a game has closed. The original goes back to its title picture with the File menu open (0x1029A: the game-over
    /// word DS:PERS52.8 leads to 0x22AAD and 0x18C83 with 'F'). A won online game sends its last turn, which is what tells the server and the opponent.
    fn leave_finished_game(&mut self) {
        let side = self.side();
        if let Some(e) = self.eog_keep.take() { self.explored[side] = e; }
        self.eog = 0; self.won_fill = None; self.gmap = false;
        if let Some(l) = self.leaving.take() { self.leave_on(l); return; }
        let ended = self.ended.take(); if ended.map_or(false, |e| e.lost) { self.after_loss(); return; }
        if self.online.is_some() { self.end_turn(); return; }
        self.anim = None; self.cap_show = None; self.step_anim = None; self.pending_slide = None; self.panel_hold = None; self.hold = None;
        self.ai = None; self.mode = Mode::Pass; self.viewer_log.clear(); self.ghosts = vec![None; 50];
        self.title = load_title(&self.dir); self.tmenu = Some(titlemenu::TitleMenu::new()); self.open_file_menu_quiet();
    }
    /// Where the original puts the "Select <name>'s movement position" box (0xDBEE): beside the person, kept on the board.
    fn move_box(&self) -> (i32, i32) {
        let p = &self.g.persons[self.sel];
        let x = ((p.col - self.scroll.1) * 24 - 0x55).clamp(1, self.pic.0 - 160 - 238 - 2);
        // the original's SCROLLR is the client's scroll row + 1: (row - SCROLLR) * 24 + 0x18 = (row - scroll) * 24
        let mut y = ((p.row - self.scroll.0) * 24 - 0x2c).clamp(0x19, self.pic.1 - 86 - 2);
        // "Last chance to change stance" sits below the person, or above when there is no room (0xDCD3)
        if self.move_kind == 1 { y = if y <= 0xc8 { y + 0x64 } else { y - 0x4b }; }
        (x, y)
    }
    fn move_rects(&self) -> ([(i32, i32, i32, i32); 4], (i32, i32, i32, i32), (i32, i32, i32, i32)) {
        let (x, y) = self.move_box();
        ([0, 1, 2, 3].map(|k| (x + 12 + 35 * k, y + 40, 30, 31)), (x + 154, y + 30, 72, 24), (x + 154, y + 58, 72, 24))
    }
    /// The next person of the side, as the original picks him (see `next_of`).
    fn next_person(&self) -> Option<usize> {
        let first = self.side() * PER_SIDE;
        let n = self.mine().rev().find(|&i| self.g.persons[i].status != Status::Absent)? + 1 - first;
        next_of(self.side(), n, self.sel, &|i| Some(&self.g.persons[i]).filter(|p| p.status == Status::Free).map(|p| (p.col, p.mp as i32)))
    }
    fn step_person(&mut self, back: bool) {
        self.learn_select();
        if !back { if let Some(n) = self.next_person() { self.select(n); return; } }
        let ids: Vec<usize> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free).collect();
        if let Some(pos) = ids.iter().position(|&i| i == self.sel) { let n = if back { ids[(pos + ids.len() - 1) % ids.len()] } else { ids[(pos + 1) % ids.len()] }; self.select(n); } else if let Some(&n) = ids.first() { self.select(n); }
    }
    /// Close the stance box. `first` / `second` = which button was pressed (NEXT / PREV, CONTINUE / EXIT, CENTER / EXIT), None = closed by a stance button, Esc or a click outside.
    fn move_close(&mut self, first: Option<bool>) {
        let (kind, pending) = (self.move_kind, self.move_pending.take());
        self.move_dlg = false; self.move_kind = 0;
        match (kind, first) {
            (0, Some(true)) => self.step_person(false),
            (0, Some(false)) => self.step_person(true),
            // 0xDBEE returns 0 for CONTINUE / Enter: the interrupted step is made now
            (1, Some(true)) => if let Some(d) = pending { self.warned[self.sel] = true; self.step_now(d); },
            // CENTER (A6 == 3): the view centres on the selected person
            (3, Some(true)) => { let p = &self.g.persons[self.sel]; self.scroll = (self.mid_row(p.row), self.mid_col(p.col)); }
            _ => {}
        }
    }
    /// A stance button of the box. In "Last chance" and "Not enough points" a new stance ends the person's move: on to the next one, points left or not (0x114AD).
    fn move_stance(&mut self, st: u8) {
        let (who, warned) = (self.sel, self.move_kind != 0);
        self.move_pending = None; self.set_stance(st); self.move_close(None);
        if warned && self.popup.is_none() && self.sel == who { self.go_next(); }
    }
    fn move_keys(&mut self, keys: &[Key]) {
        for k in keys {
            if !self.move_dlg { break; }
            let kind = self.move_kind;
            match k {
                Key::Key1 => self.move_stance(2),
                Key::Key2 => self.move_stance(1),
                Key::Key3 => self.move_stance(0),
                Key::Key4 => self.move_stance(3),
                Key::Escape => { self.move_close(None); }
                Key::Enter => self.move_close(Some(true)),
                Key::N if kind == 0 => self.move_close(Some(true)),
                Key::P if kind == 0 => self.move_close(Some(false)),
                Key::C if kind != 0 => self.move_close(Some(true)),
                Key::E if kind != 0 => self.move_close(Some(false)),
                _ => {}
            }
        }
    }
    fn move_click(&mut self, p: (i32, i32)) {
        let (st, next, prev) = self.move_rects();
        let (x, y) = self.move_box();
        if let Some(k) = st.iter().position(|r| online::in_rect(*r, p)) { self.move_stance([2u8, 1, 0, 3][k]); }
        else if online::in_rect(next, p) { self.move_close(Some(true)); }
        else if online::in_rect(prev, p) { self.move_close(Some(false)); }
        else if !online::in_rect((x, y, 238, 86), p) { self.move_close(None); }
    }
    /// "Press first letter of person to select" (the L key): the next letter picks the person whose name starts with it.
    fn letter_keys(&mut self, keys: &[Key]) {
        for k in keys {
            // the original (0x19748): the box waits for one key; a letter picks that person, any other key (Esc, digits, Enter ...) just closes it
            if matches!(k, Key::LeftShift | Key::RightShift | Key::LeftCtrl | Key::RightCtrl | Key::LeftAlt | Key::RightAlt | Key::LeftSuper | Key::RightSuper | Key::CapsLock) { continue; }
            self.letter_ask = false;
            let Some(ch) = key_char(*k).filter(|c| c.is_ascii_alphabetic()) else { continue };
            let want = ch.to_ascii_uppercase().to_string();
            let Some(i) = self.mine().find(|&i| self.g.persons[i].status != Status::Absent && self.letter(i).to_ascii_uppercase() == want) else { continue };
            match self.g.persons[i].status {
                Status::Free => { self.select(i); self.learn_select(); }
                _ => self.away_box(i),
            }
            break;
        }
    }
    /// 0x1EBB2: a captive or a person on the way back cannot be selected (message 0x96; 0x94 with a prison, 0x139 without).
    fn away_box(&mut self, i: usize) {
        match self.g.persons[i].status {
            Status::Returning { turns } => {
                let (t, w) = if self.g.opts.prison { ("Person is returning", "Can't select returning person until he") } else { ("Person is caught", "Can't select caught person until he") };
                self.pop(t, &[w, &format!("returns in {turns} turn(s) to your side.")]);
            }
            _ => { let n = self.name(i); self.pop(&format!("{n} is a prisoner"), &[]); }
        }
    }
    fn eog_finish(&mut self, to: u8) { self.eog = to; self.won_fill = None; self.scores_ui = self.held_scores.take(); }
    /// The black message banner is never drawn (the original has none), so a message nobody can see is dropped; every state the original does announce has its own box.
    fn msg(&mut self, _s: impl Into<String>) {}
    fn name(&self, p: usize) -> String { self.atlas.names.get(self.name_of.get(p).map_or(p, |&n| n as usize)).cloned().unwrap_or_else(|| format!("{}", NAMES.chars().nth(p % PER_SIDE).unwrap())) }
    /// The roster letter: the first letter of the person's name.
    fn letter(&self, p: usize) -> String { self.name(p).chars().next().map(|c| c.to_string()).unwrap_or_default() }

    /// Darkness (original 0x1b6e8, at the start of the side's turn): everything the side had uncovered on the enemy half is forgotten,
    /// terrain and the opponent's markers alike; the people's current view is then cast again by `update_explored`.
    fn apply_darkness(&mut self) {
        let side = self.side();
        if !self.g.opts.darkness[side] { return; }
        // Guards of the original (0x1b6f6/0x1b700): not while a new game is being set up (DS:0xF099 = 1 inside 0x1278E) and not for a
        // computer-controlled side (DS:0xF04B = that side's TEAM+32 flag, copied at each turn start by 0x16e76/0x1ba05).
        if self.ai.as_ref().map_or(false, |a| a.side == side) { return; }
        let cols = if side == 0 { 100..199 } else { 1..100 };
        for c in cols { for r in 1..99 { self.explored[side][(c * ROWS + r) as usize] = false; } }
        // only the enemy half goes dark: question marks on the own half stay
        let far = |c: i32| if side == 0 { c >= 100 } else { c < 100 };
        for m in self.last_seen[side].iter_mut() { if m.map_or(false, |(_, c)| far(c)) { *m = None; } }
    }

    fn update_explored(&mut self) {
        let side = self.side();
        // the original never hides a side's own half (its grid holds all of it from the new game on)
        let own = if side == 0 { 0..100 * ROWS as usize } else { 100 * ROWS as usize..200 * ROWS as usize };
        self.explored[side][own].fill(true);
        // the test switches are read once, not for every ray
        let (ray_new, watch) = (std::env::var_os("CTF_RAYNEW").is_some(), std::env::var_os("CTF_WATCH").map(|w| w.to_string_lossy().to_string()));
        for i in self.mine() {
            let p = self.g.persons[i].clone();
            if p.status != Status::Free { continue; }
            let range = if std::env::var_os("CTF_OLDVIEW").is_some() { sight_range(p.stance, p.attrs.vision, 0, 1).clamp(6, 35) } else { view_cap_pct_rs(self.g.opts.shareware, p.stance, p.attrs.vision, self.g.opts.vision_pct[side]) };
            let (r0, c0) = (p.row, p.col);
            if !(0..ROWS).contains(&r0) || !(0..COLS).contains(&c0) { continue; }
            self.explored[side][(c0 * ROWS + r0) as usize] = true;
            if std::env::var_os("CTF_FULLREVEAL").is_some() {
                for rr in (r0 - range).max(0)..=(r0 + range).min(ROWS - 1) { for cc in (c0 - range).max(0)..=(c0 + range).min(COLS - 1) {
                    let i = (cc * ROWS + rr) as usize; if self.explored[side][i] { continue; }
                    if reveal_cells((r0, c0), range, (rr, cc), &|a, b| self.g.tile(a, b)).contains(&(rr, cc)) { self.explored[side][i] = true; }
                } }
            }
            let mut ring = vec![];
            if std::env::var_os("CTF_RINGOLD").is_some() {
                for d in -range..=range { ring.push((r0 - range, c0 + d)); ring.push((r0 + range, c0 + d)); ring.push((r0 + d, c0 - range)); ring.push((r0 + d, c0 + range)); }
            } else {
                // 0x28d76: the rectangle around the person is clamped to the map (rows 1..98, columns 1..198) before the rays to its edge are cast
                let (top, bot, mut left, mut right) = ((r0 - range).max(1), (r0 + range).min(98), (c0 - range).max(1), (c0 + range).min(198));
                // rules >= 6: and cut at the dividing line, so only the enemy half is looked at (the own half is always known)
                if self.g.opts.rules >= 6 { if side == 0 { left = left.max(100); } else { right = right.min(99); } if left > right { continue; } }
                let skip = std::env::var("CTF_SKIPEDGE").ok();
                let skipb = skip.as_deref() == Some("1");
                for c in left..=right { if !(skipb && r0 - range < 1) { ring.push((top, c)); } if !(skipb && r0 + range > 98) { ring.push((bot, c)); } }
                for r in top..=bot { if !(skipb && c0 - range < 1) { ring.push((r, left)); } if !(skipb && c0 + range > 198) { ring.push((r, right)); } }
            }
            for (r, c) in ring {
                if !ray_new {
                    let (g, seen) = (&self.g, &mut self.explored[side]);
                    ctf_rules::reveal_walk((r0, c0), range, (r, c), |a, b| g.tile(a, b), |rr, cc| {
                        if (0..ROWS).contains(&rr) && (0..COLS).contains(&cc) {
                            let ix = (cc * ROWS + rr) as usize;
                            if let Some(w) = &watch { if !seen[ix] && *w == format!("{rr},{cc}") { eprintln!("   WATCH ({rr},{cc}) revealed by p{i} at ({},{}) stance {} range {} ray to ({r},{c})", p.row, p.col, p.stance, range); } }
                            seen[ix] = true;
                        }
                    });
                    continue;
                }
                // the original's ray walker (0x28a84..0x28cf9): an unseen square is paid for BEFORE it is uncovered and stays dark when the
                // range would go negative (except the very first square); a seen square is paid for afterwards and ends the ray when the range is below 1
                let mut rng = range;
                for (n, (rr, cc)) in sight_line((r0, c0), (r, c)).into_iter().enumerate() {
                    if rr <= 0 || rr >= ROWS - 1 || cc <= 0 || cc >= COLS - 1 { break; }
                    let ix = (cc * ROWS + rr) as usize;
                    let cost = match vision_class(self.g.tile(rr, cc)) { 2 => 7, 3 => 12, _ => 1 };
                    rng -= cost;
                    if !self.explored[side][ix] {
                        if rng < 0 && n > 0 { break; }
                        self.explored[side][ix] = true;
                    } else if rng < 1 { break; }
                }
            }
        }
        if self.g.opts.rules >= 3 {
            // original: the option only sets the flag-seen word from the start (f_1278e); the flag square itself stays unexplored
            for s in 0..2 { if self.g.opts.flag_visible[s] { self.flag_seen[1 - s] = true; } }
        } else if self.g.opts.flag_visible[side] { let f = self.g.flags[1 - side]; self.explored[side][(f.1 * ROWS + f.0) as usize] = true; }
        { let f = self.g.flags[1 - side]; if self.explored[side][(f.1 * ROWS + f.0) as usize] { self.flag_seen[1 - side] = true; } }
        self.learn_flag();
        self.ai_sight_update();
        if self.ai.as_ref().map_or(true, |a| a.side != side) {
            let vis = self.visible_enemies();
            for e in 0..self.g.persons.len() {
                if self.g.side_of(e) as usize == side { continue; }
                let p = &self.g.persons[e];
                if vis.contains(&e) { self.last_seen[side][e] = Some((p.row, p.col)); }
                else if p.status != Status::Free { self.last_seen[side][e] = None; }
            }
            // a remembered square that one of our people stands next to is known to be empty now
            let mine: Vec<(i32, i32)> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free).map(|i| (self.g.persons[i].row, self.g.persons[i].col)).collect();
            for e in 0..self.g.persons.len() { if let Some((r, c)) = self.last_seen[side][e] { if !vis.contains(&e) && mine.iter().any(|&(a, b)| (a - r).abs() <= 1 && (b - c).abs() <= 1) { self.last_seen[side][e] = None; } } }
        }
    }

    /// Does `side` know where the opponent's flag is (square uncovered, or from rules version 3 the flag-seen word, which the flag-visible option sets)?
    pub(crate) fn enemy_flag_known(&self, side: usize) -> bool {
        let f = self.g.flags[1 - side];
        self.explored[side][(f.1 * ROWS + f.0) as usize] || (self.g.opts.rules >= 3 && self.flag_seen[1 - side])
    }

    /// File slot of person `i` (the file reserves 24 per side).
    fn slot(i: usize) -> usize { i }

    /// Is `side` drawn with the red cells (10..19)? The original's side 0 is red.
    /// What the map shows at a square: in a playback the original draws the team's saved visible grid (DS:0x9133, loaded from the file), not the true terrain.
    fn shown_tile(&self, r: i32, c: i32) -> u8 {
        if self.mode == Mode::Playback && self.demo.is_none() { if let Some(v) = &self.views[self.side()] { if let Some(&x) = v.get((c * ROWS + r) as usize) { if x != 72 { return if x < 20 { self.g.tile(r, c) } else { x }; } } } }
        self.g.tile(r, c)
    }
    fn is_red(&self, side: usize) -> bool { (side == 0) != self.flip_col }
    /// First cell of `side`'s family on the sheet: 0 blue, 10 red.
    fn fam(&self, side: usize) -> usize { if self.is_red(side) { 10 } else { 0 } }
    /// The cell the original shows for person `i` standing on a square (its person[17]): the stance cell, and for a person who
    /// is walking/crawling/running the one that faces the way it last moved (blue: right 5+st, left st; red: right 10+st, left 15+st).
    fn cell(&self, i: usize) -> usize {
        let (side, st) = (self.g.side_of(i) as usize, self.g.persons[i].stance as usize % 4);
        let fam = self.fam(side);
        if st == 0 { fam } else if self.facing[i] { fam + st + if fam == 0 { 5 } else { 0 } } else { st + if fam == 0 { 0 } else { 15 } }
    }

    /// Sprite id the original keeps at person[17]: stance + 10/15 (side 0 right/left) or +5/+0 (side 1 right/left).
    fn sprite(&self, i: usize) -> u8 {
        let right = self.facing[i];
        let base = match (i < PER_SIDE, right) { (true, true) => 10, (true, false) => 15, (false, true) => 5, (false, false) => 0 };
        if self.g.persons[i].stance == 0 { return if i < PER_SIDE { 10 } else { 0 }; }
        self.g.persons[i].stance + base
    }

    /// Does any free opposing person see person `i`? (the original logs a move only then)
    fn seen_by_enemy(&self, i: usize) -> bool {
        let enemy = 1 - self.g.side_of(i) as usize;
        if self.g.opts.rules >= 3 {
            // f_258ed: the flag shortcut, the box, the sight test (target square uncovered in the enemy's own view) and the "runner within 2" shortcut
            return self.g.mover_seen_by_enemy(i, Some(&self.known_for(enemy)));
        }
        (enemy * PER_SIDE..(enemy + 1) * PER_SIDE).any(|o| self.g.persons[o].status == Status::Free && self.g.visible_persons(o).contains(&i))
    }

    /// The original's "grid / far map are not 72" test for a square, in `side`'s view: its own half is always uncovered, the other half only where uncovered.
    fn known_for(&self, side: usize) -> impl Fn(i32, i32) -> bool + '_ {
        move |r, c| self.g.on_side(side as u8, c) || (0..ROWS).contains(&r) && (0..COLS).contains(&c) && self.explored[side][(c * ROWS + r) as usize]
    }

    /// The enemies person `o` sees now (rules version >= 3: the box and the uncovered-square gate apply; the target's own half counts as uncovered).
    fn seen_from(&self, o: usize) -> Vec<usize> {
        let side = self.g.side_of(o) as usize;
        self.g.visible_persons_known(o, Some(&self.known_for(side)))
    }

    /// The original logs a stance change the other side sees.
    fn log_stance(&mut self, who: usize) {
        if self.seen_by_enemy(who) { let sp = self.sprite(who); self.log_record(who, sp, 0x45, who, 0); self.started[who] = true; self.log_open = true; }
        else { self.log_lost(who); }
    }

    /// A step or stance change the other side does not see: when the one before it was seen and the last entry is his, that entry is written once more
    /// with the question mark (9 blue, 19 red) in place of his picture. The replay then shows the mark where he went out of sight.
    fn log_lost(&mut self, who: usize) {
        if !std::mem::take(&mut self.log_open) || self.log.len() >= 650 { return; }
        let Some(mut r) = self.log.last().copied().filter(|r| r[3] == Self::slot(who) as u8) else { return };
        r[0] = if self.g.side == 1 { 9 } else { 19 };
        self.log.push(r);
        if let Some(t) = self.log_truth.as_mut() { t.push(self.g.persons.clone()); }
    }

    /// Start of `side`'s turn: question marks from earlier turns go, and every opponent of whom the turn just finished shows a
    /// sighting gets one on the square where he was last seen, unless he is in view. They stay on the board during the replay.
    fn mark_last_seen(&mut self, side: usize) {
        if self.demo.is_some() || self.ai.as_ref().map_or(false, |a| a.side == side) { return; }
        for e in 0..self.g.persons.len() { if self.g.side_of(e) as usize != side { self.last_seen[side][e] = None; } }
        let mut from: Vec<Option<(i32, i32)>> = vec![None; self.g.persons.len()];
        for r in &self.pending {
            let who = if r[2] >= 0x45 { r[3] } else if r[2] < 50 { r[3] } else { continue } as usize;
            if who >= self.g.persons.len() || self.g.side_of(who) as usize == side || self.g.persons[who].status != Status::Free { continue; }
            // a capture or escape is recorded on the other person's square; the one who tried it stands where the file has him
            let spot = |r: &[u8; 10]| (u16::from_le_bytes([r[6], r[7]]) as i32, u16::from_le_bytes([r[4], r[5]]) as i32);
            let at = if r[2] < 50 {
                // or, when he stood on somebody's square and stepped aside after the try, on the square he tried it from
                let (p, v) = (&self.g.persons[who], spot(r));
                from[who].filter(|&(a, b)| (a - v.0).abs().max((b - v.1).abs()) == 1).unwrap_or((p.row, p.col))
            } else { from[who] = Some(spot(r)); spot(r) };
            // no mark while he stands on ground this side has not uncovered
            let now = { let p = &self.g.persons[who]; (p.col * ROWS + p.row) as usize };
            self.last_seen[side][who] = if self.g.flags[side] != at && self.explored[side].get(now) == Some(&true) { Some(at) } else { None };
        }
    }

    /// Append a log record about person `shown` (its current cell), done by `actor`.
    fn log_record(&mut self, shown: usize, sprite: u8, code: u8, actor: usize, e: u16) {
        if self.log.len() >= 650 { return; }
        let p = &self.g.persons[shown];
        // on a flag the file shows the flag marker (side 0's flag 15, side 1's flag 5) as the tile under
        let flag = (0..2).find(|&k| self.g.flags[k] == (p.row, p.col));
        let under = if let Some(k) = flag { if k == 0 { 15 } else { 5 } }
            else if (0..ROWS).contains(&p.row) && (0..COLS).contains(&p.col) { self.g.terrain[(p.col * ROWS + p.row) as usize] } else { 0 };
        let mut r = [0u8; 10];
        r[0] = sprite; r[1] = under; r[2] = code; r[3] = Self::slot(actor) as u8;
        r[4..6].copy_from_slice(&(p.col as u16).to_le_bytes());
        r[6..8].copy_from_slice(&(p.row as u16).to_le_bytes());
        r[8..10].copy_from_slice(&e.to_le_bytes());
        self.log.push(r);
        if let Some(t) = self.log_truth.as_mut() { t.push(self.g.persons.clone()); }
    }

    /// Show the next logged event of the opponent's turn.
    fn playback_next(&mut self) {
        let Some(r) = self.viewer_log.get(self.play_next).copied() else { if self.demo.is_none() { self.pb_ask = 2; } return };
        // message 114 (0x25C9A): a different person than the last entry's moves next
        let prev = if self.play_next > 0 { self.viewer_log.get(self.play_next - 1).map(|p| p[3]) } else { None };
        if r[2] != 0x44 && prev != Some(r[3]) && self.pb_announced != Some(self.play_next) && self.demo.is_none() {
            self.pb_announced = Some(self.play_next); self.pb_resume = true;
            let n = self.name(r[3] as usize);
            let (col, row) = (u16::from_le_bytes([r[4], r[5]]) as i32, u16::from_le_bytes([r[6], r[7]]) as i32);
            self.pb_focus = Some((row, col));
            // the original centres the view on the very first sighting before its box
            if self.play_next == 0 { self.scroll = ((row - 12).clamp(-1, ROWS - self.view.0), self.mid_col(col)); }
            // (only the very first sighting is drawn behind its box; later ones appear when the box is closed)
            if self.play_next == 0 && r[0] < 20 && self.foe_start(r[3] as usize).is_none() {
                // a capture or an escape (code < 50) shows a plain standing person (sheet cell 0) at the spot; a move shows the marker's own sprite
                // (not over the one it is about: he is still on the board)
                if r[2] < 50 { if self.g.persons.get(r[2] as usize).map_or(true, |_| self.pb_place(r[2] as usize).flatten().is_none() && self.g.person_at(row, col) != Some(r[2] as usize)) { self.ghosts[r[3] as usize % 50] = Some((row, col, 0)); } }
                else { self.ghosts[r[3] as usize % 50] = Some((row, col, r[0] as usize)); }
            }
            self.pop(&format!("{n} is the next person you saw move"), &[]);
            return;
        }
        // (who made a capture stays in view after it)
        if let (Some(c), Some(a)) = (self.pb_cap.take(), prev) { if self.demo.is_none() { self.ghosts[a as usize % 50] = Some((c.0, c.1, c.3)); } }
        self.play_next += 1;
        let (code, actor) = (r[2], r[3] as usize);
        let col = u16::from_le_bytes([r[4], r[5]]) as i32;
        let row = u16::from_le_bytes([r[6], r[7]]) as i32;
        if let Some((_, r0, c0)) = self.pb_last { if (r0, c0) != (row, col) { self.pb_trail.push((r0, c0)); } }
        self.pb_last = Some((actor, row, col)); self.pb_mark = if code == 0x44 { 10 } else { 0 };
        let stance_of = |id: u8| -> usize { match id { 0..=3 => id as usize, 5..=8 => id as usize - 5, 10..=13 => id as usize - 10, 15..=18 => id as usize - 15, _ => 0 } };
        let name = |slot: usize| NAMES.chars().nth(slot % 24).unwrap_or('?');
        if code == 0x44 {
            // file 0x25C9A: a freed person is redrawn where he stood; message 149 comes once per playback, then 148 for him
            if self.demo.is_none() {
                let mut boxes: Vec<(String, Vec<String>)> = vec![];
                let mut add = |app: &App, id: u16, args: &[String]| if let Some(l) = app.etext.msg(id) { let mut l = exetext::fill(&l, args); let title = l.remove(0); boxes.push((title, l)); };
                if !self.pb_freed { self.pb_freed = true; add(self, 149, &[]); }
                let turns = match self.g.persons.get(actor).map(|p| p.status) { Some(Status::Returning { turns }) | Some(Status::Travelling { turns }) => turns as i32, _ => 0 };
                add(self, 148, &[self.name(actor), turns.to_string()]);
                self.pb_boxes.extend(boxes);
            }
            if r[0] < 20 { self.ghosts[actor % 50] = Some((row, col, r[0] as usize)); }
            else { self.ghosts[actor % 50] = Some((row, col, 100 + r[0] as usize)); } // the cheering picture of the record
            if self.play_next == 1 { self.scroll = ((row - 12).clamp(-1, ROWS - self.view.0), self.mid_col(col)); }
            let (sr, sc) = self.scroll;
            if row < sr + 4 || row >= sr + self.view.0 - 4 { self.scroll.0 = self.mid_row(row); }
            if col < sc + 4 || col >= sc + self.view.1 - 4 { self.scroll.1 = self.mid_col(col); }
            return;
        }
        // the freed people of the entries before are gone when the turn goes on
        if prev.is_some() && self.viewer_log[self.play_next - 2][2] == 0x44 { for k in 0..self.play_next - 1 { let q = self.viewer_log[k]; if q[2] == 0x44 { self.ghosts[q[3] as usize % 50] = None; } } }
        let (slot, captured, verb) = if code < 50 { (code as usize, r[0] == 4 || r[0] == 14, "") } else { (actor, false, "moves") };
        if slot >= 50 { return; }
        let side = if slot < 24 { 0 } else { 1 };
        if captured {
            self.ghosts[slot] = None; self.ghosts[actor % 50] = None; // (the first sighting drawn behind the box goes)
            // the capturing person is drawn where he stands, on the ground under him (his own square, one beside the record)
            if let Some(p) = self.g.persons.get(actor) { let sp = self.base.as_ref().and_then(|b| b.persons.get(actor)).map(|q| q[17] as usize).filter(|&v| v < 20).unwrap_or_else(|| self.cell(actor)); let at = self.captor_at(self.play_next - 1).unwrap_or((p.row, p.col)); self.pb_cap = Some((at.0, at.1, self.g.tile(at.0, at.1), sp)); }
            self.sfx(sound::Sfx::Noise);
            self.start_anim(row, col); self.pb_tone = Some(sound::Sfx::Fail);
            self.msg(format!("{} was captured by {} at row {row}, col {col}", name(slot), name(actor)));
            // message 213 (0x25C9A)
            if self.demo.is_none() {
                let turns = match self.g.persons[slot].status { Status::Returning { turns } | Status::Travelling { turns } => turns as i32, _ => 0 };
                self.anim_pop = Some((format!("{} WAS captured!", self.name(slot)), vec![format!("Will return in {turns} turn(s)")]));
            }
        } else {
            let old = self.ghosts[slot];
            let cell = if code < 50 { if self.is_red(side) { 100 + 6 * 20 + 12 } else { 100 + 5 * 20 + 8 } } // the escapee's arms-up picture, sheet row 5 / 6
            else if r[0] < 20 { r[0] as usize } else { side * 10 + stance_of(r[0]) };
            self.ghosts[slot] = Some((row, col, cell));
            if code < 50 { self.sfx(sound::Sfx::Noise); }
            if code == 0x45 && !matches!(r[0], 9 | 19) { self.sfx(sound::Sfx::Stance); } // a sighting of somebody on the spot: the stance thud
            if code < 50 { self.msg(format!("{} resisted a capture by {}", name(slot), name(actor))); } else if matches!(r[0], 9 | 19) { self.msg(format!("{} went out of sight at row {row}, col {col}", name(slot))); } else { self.msg(format!("{} {verb} to row {row}, col {col}", name(slot))); }
            if code < 50 {
                if actor != slot { self.ghosts[actor % 50] = None; } // (the sighting stood-in goes)
                // message 105 (0x25C9A)
                if self.demo.is_none() { self.anim_pop = Some((format!("{} ESCAPED capture!", self.name(slot)), vec![])); }
                if let Some(p) = self.g.persons.get(actor) { let sp = self.base.as_ref().and_then(|b| b.persons.get(actor)).map(|q| q[17] as usize).filter(|&v| v < 20).unwrap_or_else(|| self.cell(actor)); let at = self.captor_at(self.play_next - 1).unwrap_or((p.row, p.col)); self.pb_cap = Some((at.0, at.1, self.g.tile(at.0, at.1), sp)); }
                self.start_anim(row, col); self.pb_tone = Some(sound::Sfx::Success);
            }
            else if let Some((or, oc)) = match code {
                // a step's entry says which way it went, so the first one a person is seen with slides too; a question mark just appears
                0x46..=0x5C if !matches!(r[0], 9 | 19) => { let k = code as i32 - 0x46; Some((row - (k % 10 - 1), col - (k / 10 - 1))) }
                _ => old.map(|o| (o.0, o.1)),
            } {
                // a step the player saw: slide the person exactly like the original's own step does (same routine)
                let (dr, dc) = (row - or, col - oc);
                if (dr != 0 || dc != 0) && dr.abs() <= 1 && dc.abs() <= 1 && r[0] < 20 && self.explored[self.side()][(oc * ROWS + or) as usize] {
                    let st = stance_of(r[0]) as u8;
                    let right = matches!(r[0], 5..=8 | 10..=13);
                    let class = move_class(self.g.tile(row, col)) as i32;
                    self.pending_slide = Some(StepAnim::new(true, slot, (or, oc), (dr, dc), st.max(1), right, r[0] >= 10, r[0] as usize, class, self.opts.slow));
                }
            }
        }
        // what the player saw: uncover the ground around the event, show it
        let (sr, sc) = self.scroll;
        if row < sr + 4 || row >= sr + self.view.0 - 4 { self.scroll.0 = self.mid_row(row); }
        if col < sc + 4 || col >= sc + self.view.1 - 4 { self.scroll.1 = self.mid_col(col); }
        if let Some(mut a) = self.pending_slide.take() {
            let (y, x) = (a.from.0 - self.scroll.0, a.from.1 - self.scroll.1);
            if (0..self.view.0).contains(&y) && (0..self.view.1).contains(&x) { a.t0 = std::time::Instant::now(); self.step_anim = Some(a); }
        }
    }

    fn playback_rewind(&mut self) { self.pb_cap = None; self.pb_focus = None; self.pb_last = None; self.pb_trail.clear(); self.play_next = 0; self.pb_announced = None; self.pb_freed = false; self.pb_boxes.clear(); self.ghosts = vec![None; 50]; self.msg("Rewound to the beginning".to_string()); }

    /// Nothing seen of the other side's turn (message 309, 0x25C9A): the box, then the turn begins at once.
    pub fn playback_empty(&mut self) { self.mode = Mode::Playback; self.pop("Playback Mode empty", &["Your team was unable to OBSERVE any", "moves made by the other team."]); }

    fn playback_cancel(&mut self) {
        self.pb_trail.clear(); self.pb_cap = None; self.pb_focus = None;
        if let Some(e) = self.ended.clone().filter(|e| e.lost) { self.ghosts = vec![None; 50]; self.loss_shown(e.id); return; }
        self.ghosts = vec![None; 50]; self.mode = Mode::Play; self.msg(turn_text(self.side()));
        // what the turn change had still to say (jail arrivals, people back from capture ...) comes after the playback
        if self.demo.is_none() { self.learn_turn_start(); if let Some(p) = self.after_pass.take() { self.popup = Some(p); } }
    }

    /// Facing and the file's move log from the loaded save (a turn file's log is the opponent's finished turn).
    fn init_from_base(&mut self, turn_file: bool) {
        if let Some(b) = &self.base { self.name_of = online::names_in(&b.order); }
        let Some(b) = &self.base else { for i in PER_SIDE..2 * PER_SIDE { self.facing[i] = false; } return };
        for i in 0..2 * PER_SIDE {
            let off = b.persons[Self::slot(i)][17].wrapping_sub(self.g.persons[i].stance);
            self.facing[i] = if i < PER_SIDE { off != 15 } else { off != 0 };
        }
        let n = (b.f0af as usize).min(650);
        let recs: Vec<[u8; 10]> = (0..n).map(|k| b.objects[k * 10..k * 10 + 10].try_into().unwrap()).collect();
        if turn_file { self.pending = recs; } else { self.log = recs; }
        // a saved game against the computer (team record byte 32 = 1) goes on against it
        if turn_file { return; }
        if let Some(s) = (0..2).find(|&s| b.teams[s].raw[32] == 1) {
            let (persona, def) = ((b.teams[s].raw[33] as usize).min(ai::PERSONAS.len() - 1), b.teams[s].raw[36] as usize);
            self.ai = Some(ai::Ai::new(s, persona, def));
        }
    }

    fn visible_enemies(&self) -> Vec<usize> {
        let mut v = vec![];
        for i in self.mine() { if self.g.persons[i].status == Status::Free { for e in self.seen_from(i) { if !v.contains(&e) { v.push(e); } } } }
        v
    }

    /// The enemies drawn on the maps: the seen ones, plus all of them with the "people visible" option (rules >= 3; the original only draws them).
    /// The ground drawn for `side`: what it has uncovered, or in Vision Mode only what is lit there.
    fn ground(&self, side: usize) -> &Vec<bool> { if self.vision_on { if let Some(v) = &self.vision_cells { return v; } } &self.explored[side] }
    fn drawn_enemies(&self) -> Vec<usize> { if self.reviewing() { return (0..self.g.persons.len()).filter(|&i| self.g.side_of(i) as usize != self.side() && self.g.persons[i].status == Status::Free).collect(); } let mut v = self.g.drawn_persons(self.side(), &self.enemies_then()); v.retain(|&e| !self.playback_hides(e)); v }
    /// The opponents in view; during a playback without those only somebody sees who came back when the turn began (he is not there yet, see `pb_place`).
    fn enemies_then(&self) -> Vec<usize> {
        let mut v = self.visible_enemies();
        if self.mode != Mode::Playback || self.demo.is_some() || v.is_empty() { return v; }
        let there: Vec<usize> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free && self.pre_turn.as_ref().and_then(|p| p.get(i)).map_or(true, |p| p.status == Status::Free)).collect();
        v.retain(|e| there.iter().any(|&i| self.seen_from(i).contains(e))); v
    }
    /// "Look At Other Side?" was answered OK: everybody on the board shows, on the maps too.
    fn reviewing(&self) -> bool { self.mode == Mode::Won && (self.eog == 2 || self.eog == 4) }
    /// During a playback the opponents it is about are not drawn where they ended up (0x2763B clears their +38 and the board drawing 0xEB6C then
    /// shows only the ground); the playback itself draws them where they were seen.
    fn playback_hides(&self, e: usize) -> bool { self.mode == Mode::Playback && self.demo.is_none() && self.g.side_of(e) as usize != self.side() && self.viewer_log.iter().any(|r| r[3] as usize == e || (r[2] < 50 && r[2] as usize == e)) }

    /// During a playback the board still stands as before the turn that is shown (as in the demo): who on it is not where the finished turn left him.
    /// None: as on the board, Some(None): not there, Some(Some): there, with this cell.
    fn pb_place(&self, i: usize) -> Option<Option<(i32, i32, usize)>> {
        if self.mode != Mode::Playback || self.demo.is_some() { return None; }
        if self.g.side_of(i) as usize == self.side() && self.ghosts[i % 50].is_some() { return Some(None); } // the playback has its own picture of him (arms up after an escape)
        playback_place(&self.g, self.pre_turn.as_deref(), &self.viewer_log, self.play_next, self.side(), i)
            .map(|q| q.map(|(r, c)| (r, c, if self.g.side_of(i) as usize == self.side() { self.cell(i) } else { self.fam(1 - self.side()) + 4 })))
            .or_else(|| self.foe_start(i).map(Some))
    }
    /// An opponent whose first entry in the playback is a capture (or a try): it was seen, but no step to it, so he stood there all along, in view of the watching team.
    /// He is on the board from the start, not only after his fight. (Of a first step the file does not tell where the turn began: he may have come from the dark.)
    fn foe_start(&self, i: usize) -> Option<(i32, i32, usize)> {
        let side = self.side();
        if self.mode != Mode::Playback || self.demo.is_some() || self.g.side_of(i) as usize == side || self.ghosts[i % 50].is_some() { return None; }
        let k = self.viewer_log.iter().position(|r| r[3] as usize == i || r[2] < 50 && r[2] as usize == i)?;
        let r = self.viewer_log[k];
        if k < self.play_next || r[3] as usize != i || r[2] >= 50 { return None; }
        let at = self.captor_at(k)?;
        self.explored[side].get((at.1 * ROWS + at.0) as usize).copied().unwrap_or(false).then(|| (at.0, at.1, self.fam(1 - side)))
    }
    /// Where the one who tried the capture of record `k` stood: his next step starts there, else he is still there. None: not known.
    fn captor_at(&self, k: usize) -> Option<(i32, i32)> {
        let r = self.viewer_log.get(k)?; let a = r[3] as usize; let v = record_at(r);
        let at = self.viewer_log[k + 1..].iter().find(|q| q[3] == r[3] && q[2] >= 0x45 && !matches!(q[0], 9 | 19)).map(step_from).or_else(|| self.g.persons.get(a).map(|p| (p.row, p.col)))?;
        ((at.0 - v.0).abs().max((at.1 - v.1).abs()) <= 1).then_some(at)
    }

    /// During a playback a question mark waits until the last sighting of its person has been shown (the original draws all of them from the start;
    /// shown only when sight is lost).
    fn mark_to_come(&self, e: usize) -> bool { self.mode == Mode::Playback && self.demo.is_none() && self.viewer_log.iter().skip(self.play_next).any(|r| r[3] as usize == Self::slot(e) || (r[2] < 50 && r[2] as usize == Self::slot(e))) }

    fn center_on(&mut self, p: usize) { if off_board(&self.g.persons[p]) { return; }
        let pr = &self.g.persons[p];
        let (r, c) = (pr.row, pr.col);
        if r < self.scroll.0 + 4 || r >= self.scroll.0 + self.view.0 - 4 { self.scroll.0 = self.mid_row(r); }
        if c < self.scroll.1 + 4 || c >= self.scroll.1 + self.view.1 - 4 { self.scroll.1 = self.mid_col(c); }
    }

    /// After a step the original scrolls the view one square per frame (f_0fff5, called from f_0fc53 before the person's square changes). Returns the
    /// view after each frame (client coordinates) for a step of person `p` from `from` by `delta`, made while the view was at `scroll0`.
    fn follow(&self, p: usize, delta: (i32, i32), scroll0: (i32, i32)) -> Vec<(i32, i32)> {
        let pr = &self.g.persons[p];
        scroll_plan(scroll0, (pr.row, pr.col), delta, self.view)
    }

    /// The engine's refusal wording, as the original's box where the original has one (message 312).
    fn illegal_box(&mut self, s: &str) {
        if s == MUST_RUN { self.pop("Must be running to capture", &[]); }
        if s.starts_with("Not enough movement points to move off") { self.pop("Not enough movement points", &["to move off of the person you want", "to move on top of."]); }
    }
    fn select(&mut self, p: usize) { self.sel = p; self.picked = true; self.confirm = None; self.center_on(p); self.sfx(sound::Sfx::Beep); self.sel_count += 1; }
    /// "The beep just sounded is to alert you that another opponent was just discovered": the whistle for each enemy seen for the first time this turn.
    /// The original keeps the flag per ENEMY (his +12, file 0x27A32): set when somebody of the team starts to see him (that beeps), cleared when nobody sees him any more,
    /// so he beeps again when he is found again. Measured in the original: two people next to one enemy beep once; seeing him, losing him and seeing him again beeps twice.
    fn check_spotted(&mut self, _who: usize) {
        let now = self.visible_enemies();
        let new = now.iter().filter(|e| !self.spotted.contains(e)).count() as u32;
        self.spotted = now;
        if new > 0 { self.whistles += new; self.whistle_due(); self.learn_whistle(); }
    }
    /// One whistle for each opponent just discovered: the second follows after delay_ticks(325), every further one after delay_ticks(225).
    fn whistle_due(&mut self) {
        let now = std::time::Instant::now();
        if self.whistles == 0 || self.whistle_at.map_or(false, |t| now < t) { return; }
        let gap = if self.whistle_at.map_or(true, |t| now.duration_since(t).as_millis() > 100) { 316 } else { 220 };
        self.whistles -= 1; self.whistle_at = Some(now + std::time::Duration::from_millis(gap));
        self.sfx(sound::Sfx::Whistle);
    }
    /// The enemies in view at the start of a turn (no beep for what is already there).
    fn init_spotted(&mut self) { self.spotted = self.visible_enemies(); }

    /// Load the effect tables from the player's own CAPFLAG2.EXE the first time sound is wanted.
    fn init_sound(&mut self) {
        if self.sound.is_some() || std::env::var_os("CTF_NOSOUND").is_some() { return; }
        let bank = std::fs::read(crate::gamefiles::exe_path(&self.dir)).ok().and_then(|e| lzexe::unpack(&e).ok()).and_then(|m| sound::Bank::from_module(&gamefiles::with_full_sound_layout(m)));
        let (mode, vol) = (self.opts.sound, self.opts.volume); self.sound = bank.map(|b| { let mut p = sound::Player::new(b); p.set_mode(mode); p.set_volume(vol); p });
    }
    pub fn sfx(&mut self, s: sound::Sfx) { if self.btn_tone && matches!(s, sound::Sfx::Click) { return; } if self.mute { return; } if std::env::var_os("CTF_SFXLOG").is_some() { eprintln!("sfx {}", match s { sound::Sfx::Click => "click", sound::Sfx::Chat => "chat", _ => "other" }); } self.init_sound(); if let Some(p) = &self.sound { p.play(s); } }
    pub fn open_sound(&mut self) { self.sound_dlg = Some(self.opts.sound as usize); }
    pub fn set_sound_mode(&mut self, m: u8) {
        self.opts.sound = m; let _ = self.opts.save();
        self.init_sound();
        if let Some(p) = self.sound.as_mut() { p.set_mode(m); }
        self.msg(["Sound: PC speaker", "Sound: Soundblaster compatible", "Sound off"][m as usize % 3]);
        self.sfx(sound::Sfx::Beep);
    }

    /// Holding the left button on a square walks the selected person towards it until it arrives or runs out of points (HELP.TXT, Mouse Commands).
    fn hold_step(&mut self) {
        let Some(goal) = self.hold else { return };
        if self.step_anim.is_some() { return; } // the next step waits for the slide, as in the original
        let who = self.sel;
        let (pos, scroll0) = ((self.g.persons[who].row, self.g.persons[who].col), self.scroll);
        if pos == goal || self.g.persons[who].mp <= 0 || self.tile_screen(pos).is_none() { self.hold = None; return; }
        // the next square is the goal and a foe stands on it: the walker makes a plain step there (0x21B56), which opens the capture box
        let (dr, dc) = (goal.0 - pos.0, goal.1 - pos.1);
        if dr.abs().max(dc.abs()) == 1 && self.visible_enemies().iter().any(|&e| self.g.persons[e].status == Status::Free && (self.g.persons[e].row, self.g.persons[e].col) == goal) {
            self.hold = None;
            self.do_step(ai::walk_keys(dc, dr)[0]);
            return;
        }
        self.ai_pref = 0; self.walk_ev = None;
        let before = self.g.persons[who].clone();
        match if self.opts.modern { self.way_step(who, goal) } else { self.ai_step(who, goal) } {
            Some(false) => {
                let now = (self.g.persons[who].row, self.g.persons[who].col);
                let frames = self.follow(who, (now.0 - pos.0, now.1 - pos.1), scroll0);
                self.check_spotted(who); self.learn_cost(); self.after_move();
                if self.sel != who { self.hold = None; } // the next person does not walk on in his place
                if self.auto { let now = self.visible_enemies(); if !self.g.stacked(who) { if now.iter().any(|e| !self.auto_seen.contains(e)) { self.hold = None; } self.auto_seen = now; } } // (never stop on somebody else's square)
                self.start_slide(who, pos, (now.0 - pos.0, now.1 - pos.1), frames);
            }
            Some(true) => { self.hold = None; }
            // a rescue or a flag: the same as after a key step
            None => { self.hold = None; if let Some((d, ev)) = self.walk_ev.take() { self.step_result(who, d, pos, scroll0, before, ev); } }
        }
    }
    /// Modern controls: the square under the pointer, when a click there would send the selected person walking.
    fn route_wanted(&self) -> Option<(i32, i32)> {
        if !self.opts.modern || !self.picked || self.demo.is_some() || self.hold.is_some() || self.step_anim.is_some() || !self.play_free() || self.placing.is_some() || self.fp.1 < 24 { return None; }
        let p = &self.g.persons[self.sel];
        if p.status != Status::Free || self.tile_screen((p.row, p.col)).is_none() { return None; }
        let q = self.tile_under()?;
        if self.mine().any(|i| self.g.persons[i].status == Status::Free && (self.g.persons[i].row, self.g.persons[i].col) == q) { None } else { Some(q) }
    }
    /// Modern controls, during a walk: the squares still to come with the points they cost from here, as `route` gives them.
    fn walk_route(&self) -> Option<((i32, i32), (Vec<((i32, i32), i32)>, u8))> {
        if !self.opts.modern || self.demo.is_some() || self.hold.is_none() { return None; }
        let (who, goal, _, rest) = self.way.as_ref()?; let last = *rest.first()?; if *who != self.sel { return None; }
        let st = match self.g.persons[*who].stance { 0 => 3, s => s }; let mut c = 0;
        let way = rest.iter().rev().map(|&q| { c += ctf_rules::step_cost_rs(self.g.opts.shareware, st, ctf_rules::move_class(self.g.tile(q.0, q.1))) as i32; (q, c) }).collect();
        Some((*goal, (way, if last == *goal { 0 } else { 2 })))
    }
    fn movers_left(&self) -> usize { self.mine().filter(|&i| self.g.persons[i].status == Status::Free && self.g.persons[i].mp > 0).count() }
    /// The next person of the side with movement points left, after the selected one (or that one, while nobody is selected).
    fn next_mover(&self) -> Option<usize> {
        let ids: Vec<usize> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free && self.g.persons[i].mp > 0).collect();
        ids.iter().find(|&&i| i > self.sel || (i == self.sel && !self.picked)).or(ids.first()).copied()
    }
    /// message 321
    fn not_on_screen(&mut self) { self.pop("Selected Person Has To Be On Screen", &["Press the C button to get the selected", "person on screen to allow movement."]); }
    fn tile_screen(&self, p: (i32, i32)) -> Option<(i32, i32)> { let (y, x) = (p.0 - self.scroll.0, p.1 - self.scroll.1); if (0..self.view.0).contains(&y) && (0..self.view.1).contains(&x) { Some((x, y)) } else { None } }

    /// The player picks a stance for the selected person (recorded for the server's replay).
    fn set_stance(&mut self, st: u8) {
        if self.placing.is_some() { self.placing_stance(st); return; }
        let who = self.sel;
        if self.g.persons[who].status != Status::Free || self.keep_waits() { return; }
        // message 201 (0x11227 checks the points before it compares the stances)
        if self.g.persons[who].mp <= 0 && self.mode == Mode::Play && self.demo.is_none() { self.pop("Can't change movement stance", &["No movement points left."]); return; }
        // 0x238EA on a stacked person (rules >= 3): after the change he must still afford a step off; otherwise message 414
        if self.stack_locked() && who == self.sel && self.g.persons[who].stance != st && st <= 3 {
            let (cost, mv) = if st == 0 { (2, 3) } else { (1, st) };
            if !self.g.can_step_off(who, mv, self.g.persons[who].mp - cost) { self.pop_id(414, &[]); return; }
        }
        if self.g.set_stance(who, st) { self.actions.push(ctf_verify::Action::Stance { person: who as u8, stance: st }); self.update_explored(); self.log_stance(who); if self.mode == Mode::Play && self.demo.is_none() { self.check_spotted(who); } }
    }

    /// Begin the original's step animation for a step `who` just made from `from` by `delta`: first the view scrolls (`frames`, one square a
    /// frame, the person on no square), then the person slides. The terrain class of the square entered sets the frame time.
    fn start_slide(&mut self, who: usize, from: (i32, i32), delta: (i32, i32), frames: Vec<(i32, i32)>) {
        if self.mode != Mode::Play { if let Some(l) = frames.last() { self.scroll = *l; } return; }
        let st = self.g.persons[who].stance;
        let (side, own) = (self.g.side_of(who) as usize, self.cell(who));
        let class = move_class(self.g.tile(self.g.persons[who].row, self.g.persons[who].col)) as i32;
        let mut a = StepAnim::new(false, who, from, delta, st, self.facing[who], self.is_red(side), own, class, self.opts.slow);
        a.sc_frames = frames;
        self.step_anim = Some(a);
    }

    /// A key step (0x114AD). Rules >= 3, the human's turn: a step that would use up the person's last movement points first asks "Last chance to change
    /// stance" (once per person and turn, 0xDBEE kind 1); a step the person cannot pay for (points left, but fewer than it costs) opens the "Not enough
    /// movement points to move" box (kind 3) in place of the plain refusal.
    /// Rules >= 3: the selected person stands on another person (DS:0x100D). The original then runs a restricted loop (0x10F48): only the stance keys and buttons, the
    /// arrows and the mouse walk work; everything else answers with message 311 until he has stepped off.
    fn stack_locked(&self) -> bool {
        self.g.opts.rules >= 3 && self.mode == Mode::Play && self.demo.is_none() && !self.ai_active() && self.placing.is_none() && self.sel < self.g.persons.len()
            && self.g.persons[self.sel].status == Status::Free && self.g.stacked(self.sel)
    }
    fn stacked_notice(&mut self) { let n = self.name(self.sel); self.pop_id(311, &[n]); }
    /// Whether the play screen takes keys itself (no box, menu or dialog open).
    /// The end-of-game review with nothing over the board.
    fn review_free(&self) -> bool { self.mode == Mode::Won && self.eog == 2 && !self.gmap && !self.dialog_up() && self.menu.is_none() && self.sys.is_none() && self.confirm.is_none() }
    fn play_free(&self) -> bool {
        self.mode == Mode::Play && self.title.is_none() && self.popup.is_none() && self.confirm.is_none() && self.menu.is_none() && !self.end_ask && self.opts_dlg.is_none() && self.sound_dlg.is_none()
            && self.vision_dlg.is_none() && !self.settings_dlg && self.help.is_none() && self.newgame.is_none() && !self.gmap && !self.letter_ask && !self.move_dlg && self.picker.is_none()
            && self.scores_ui.is_none() && !self.vision_on && self.scores_ui.is_none() && self.sys.is_none() && self.pb_ask == 0
    }
    /// Keys while stacked: the digits and the eight movement keys act, every other key (and Shift / Ctrl arrows) says message 311.
    fn locked_keys(&mut self, keys: &[Key], big: bool) {
        for k in keys {
            if matches!(k, Key::LeftShift | Key::RightShift | Key::LeftCtrl | Key::RightCtrl | Key::LeftAlt | Key::RightAlt | Key::LeftSuper | Key::RightSuper | Key::CapsLock) { continue; }
            if self.popup.is_some() || !self.stack_locked() { break; }
            match k {
                Key::Key1 => self.set_stance(0), Key::Key2 => self.set_stance(1), Key::Key3 => self.set_stance(2), Key::Key4 => self.set_stance(3), // the stack loop takes the digit as the stance number (normal play: buttons left to right)
                Key::Up | Key::NumPad8 if !big => self.do_step(Dir::N), Key::Down | Key::NumPad2 if !big => self.do_step(Dir::S),
                Key::Left | Key::NumPad4 if !big => self.do_step(Dir::W), Key::Right | Key::NumPad6 if !big => self.do_step(Dir::E),
                Key::Home | Key::NumPad7 if !big => self.do_step(Dir::NW), Key::PageUp | Key::NumPad9 if !big => self.do_step(Dir::NE),
                Key::End | Key::NumPad1 if !big => self.do_step(Dir::SW), Key::PageDown | Key::NumPad3 if !big => self.do_step(Dir::SE),
                _ => self.stacked_notice(),
            }
        }
    }

    fn do_step(&mut self, d: Dir) {
        if self.keep_waits() { return; }
        self.picked = true;
        let who = self.sel;
        if self.g.opts.rules >= 3 && self.mode == Mode::Play && self.demo.is_none() && self.popup.is_none() && !self.ai_active() && self.g.persons[who].status == Status::Free && self.placing.is_none() && !self.move_dlg {
            let mut g2 = self.g.clone();
            let mp = g2.persons[who].mp;
            match g2.step(who, d) {
                Event::Moved { .. } if g2.persons[who].mp <= 0 && !self.warned[who] => {
                    self.warned[who] = true; self.hold = None;
                    self.move_dlg = true; self.move_kind = 1; self.move_pending = Some(d);
                    return;
                }
                Event::NoPoints { .. } if mp > 0 => {
                    self.warned[who] = true; self.hold = None; // (this box uses up the last chance too)
                    self.move_dlg = true; self.move_kind = 3; self.move_pending = None;
                    return;
                }
                _ => {}
            }
        }
        self.step_now(d);
    }

    /// (not while an online turn is played over from its kept moves)
    fn fill_start(&mut self) { self.fill_t = (!self.mute).then(std::time::Instant::now); }
    fn step_now(&mut self, d: Dir) {
        if self.keep_waits() { return; }
        let who = self.sel;
        let (from, scroll0) = ((self.g.persons[who].row, self.g.persons[who].col), self.scroll);
        let before = self.g.persons[who].clone();
        // message 102: the square holds an enemy prisoner of the mover's own jail (rules >= 3, Learnmode)
        let onto_prisoner = self.g.opts.rules >= 3 && self.g.persons.iter().enumerate().any(|(i, q)| q.status == Status::Jailed && self.g.side_of(i) != self.g.side && q.row == from.0 + d.delta().0 && q.col == from.1 + d.delta().1 && self.g.on_side(self.g.side, q.col));
        // the box comes first (0x1DD27 runs before the step is made); the step follows when it is closed
        if onto_prisoner && !self.prisoner_done && self.prisoner_due() && matches!(self.g.clone().step(who, d), Event::Moved { .. }) { self.learn_prisoner(); self.pending_step = Some(d); return; }
        let ev = self.step_core(who, d);
        self.step_result(who, d, from, scroll0, before, ev);
    }
    /// Legacy prisoner-arrival bit for save compatibility only.
    fn jail_known(&self, s: usize) -> bool { self.jail_seen[s] || self.g.opts.prison && self.g.persons[(1 - s) * PER_SIDE..(2 - s) * PER_SIDE].iter().any(|p| p.status == Status::Jailed) }
    fn jail_visible(&self, side: usize, owner: usize) -> bool {
        self.g.opts.prison && (side == owner || jail_explored(&self.explored[side], self.g.jails[owner]))
    }
    fn jails_on_maps(&self, side: usize) -> Vec<(i32, i32)> { if self.g.opts.prison { [1usize, 0].into_iter().filter(|&s| self.jail_visible(side, s)).map(|s| self.g.jails[s]).collect() } else { vec![] } }

    /// What a step brings with it on the screen: boxes, sounds, records for the other side's playback, the next person.
    fn step_result(&mut self, who: usize, d: Dir, from: (i32, i32), scroll0: (i32, i32), before: Person, ev: Event) {
        match ev {
            Event::Moved { .. } => {
                let frames = self.follow(who, d.delta(), scroll0); self.check_spotted(who); self.learn_cost(); self.after_move(); self.start_slide(who, from, d.delta(), frames); }
            Event::Blocked { .. } => {
                let (dr, dc) = d.delta(); let (nr, nc) = (from.0 + dr, from.1 + dc);
                let vis = self.visible_enemies();
                let foe = (0..self.g.persons.len()).find(|&e| self.g.side_of(e) != self.g.side && self.g.persons[e].status == Status::Free && self.g.persons[e].row == nr && self.g.persons[e].col == nc && vis.contains(&e));
                match foe { Some(e) if self.g.on_side(self.g.side, nc) => {
                    // the original's validator: an occupied square asks for its points first, then runs the capture routine
                    let need = self.g.capture_need(who, e);
                    if self.capture_mp(who) < need { let n = self.name(who); self.pop(&format!("{n} can't move in that direction"), &["Not enough movement points left."]); }
                    else { self.ask_capture(who, e); }
                }
                // message 308 (0x1DD27): a foe on the far side of the white line; Learnmode says so, three times at most
                Some(_) if self.opts.learn && self.learn_n(&["cap_far1", "cap_far2", "cap_far3"], "Can't capture on enemy side", &["Can only capture opponents on your", "side of the white line."]) => {}
                _ => self.msg("Can't move in that direction") }
            }
            Event::NoPoints { .. } if self.g.opts.rules >= 2 => {
                // the original's modal box (seen live): the run cost of the square being entered
                let (dr, dc) = d.delta(); let class = move_class(self.g.tile(from.0 + dr, from.1 + dc)).clamp(1, 3);
                let need = step_cost_rs(self.g.opts.shareware, 3, class);
                let n = self.name(who);
                self.pop(&format!("{n} can't move in that direction"), &[&format!("{n} doesn't have enough"), &format!("movement points.  Need {need} movement"), "points to run into desired square."]);
            }
            Event::NoPoints { .. } => self.msg("No movement points left"),
            Event::FlagCaptured { side, result } => {
                match result {
                    FlagResult::Win => { self.sfx(sound::Sfx::Tune); self.fill_start(); let human = self.ai.as_ref().map(|a| 1 - a.side).or(self.online.as_ref().map(|_| side as usize)); self.game_over(side as usize, human, "You WON the game!", &["You captured the flag!"]); if let Some(online::Online::Game { id }) = self.online { self.ended = Some(online::Ended { id, lost: false }); } }
                    FlagResult::MoreNeeded { remaining } if self.g.opts.rules >= 2 => {
                        // original (file 0x22BB5..0x22E0A): the view fills with the captured flag, then message 440 names who comes back and when
                        self.sfx(sound::Sfx::Tune);
                        let turns = if let Status::Returning { turns } = self.g.persons[who].status { turns } else { 0 };
                        self.won_fill = Some(side as usize); self.fill_start();
                        self.msg(format!("Flag captured! {remaining} more time(s) to win"));
                        let nm = self.name(who);
                        self.pop_id(440, &[remaining.to_string(), nm, turns.to_string()]);
                        // the person card keeps showing him where he stood, minus the step's cost, until the box is closed (the original moves him off afterwards)
                        let (nr, nc) = (from.0 + d.delta().0, from.1 + d.delta().1);
                        let standing = before.stance == 0;
                        let cost = step_cost_rs(self.g.opts.shareware, if standing { 3 } else { before.stance }, move_class(self.g.tile(nr, nc))) as i32 + standing as i32;
                        self.panel_hold = Some((who, Person { mp: before.mp - cost, stance: 3, ..before }));
                    }
                    FlagResult::MoreNeeded { remaining } => { self.sfx(sound::Sfx::Tune); self.msg(format!("Flag captured! {remaining} more time(s) to win")); self.pop("You Captured the Flag!", &["Need to capture your opponent's flag", &format!("{remaining} more time(s) to win.")]); }
                }
            }
            Event::Rescued { returning, .. } => {
                let mut lines = vec![];
                for (i, t) in &returning { lines.push(format!("{} will take {} turns to return", self.name(*i), t)); }
                let r: Vec<&str> = lines.iter().map(|s| s.as_str()).collect();
                self.msg("You freed everyone!");
                self.pop("You freed everyone!", &r);
                let s = self.side();
                self.sel = self.mine().find(|&i| self.g.persons[i].status == Status::Free).unwrap_or(s * PER_SIDE); self.picked = false;
            }
            Event::Illegal(s) => self.illegal_box(s),
            _ => {}
        }
    }

    /// Message 307 for `side` (prison games): where the jail is.
    fn prison_notice(&mut self, side: usize) {
        let (r, c) = self.g.jails[side];
        self.after_pass = Some(("Top left corner of your prison is".into(), vec![format!("Column {c}, Row {r}.  Look at yellow"), "square on the global map.".into()]));
    }

    /// One step with the move-log bookkeeping, but no screen effects (shared by the player and the computer).
    fn step_core(&mut self, who: usize, d: Dir) -> Event {
        let (old_row, old_col, stood) = (self.g.persons[who].row, self.g.persons[who].col, self.g.persons[who].stance == 0);
        self.actions.push(ctf_verify::Action::Step { person: who as u8, dir: ctf_verify::dir_index(d) });
        let held: Vec<(usize, (i32, i32))> = (0..self.g.persons.len()).filter(|&i| self.g.persons[i].status == Status::Jailed).map(|i| (i, (self.g.persons[i].row, self.g.persons[i].col))).collect();
        let ev = self.g.step(who, d);
        self.confirm = None;
        if let Event::Rescued { returning, .. } = &ev {
            // a record (code 0x44) for every freed person at the place where he stood, the computer's rescues too; the other team sees them
            // in its playback (messages 149 / 148)
            if self.g.opts.rules >= 3 {
                let sprite = if self.g.side_of(who) == 1 { 0x6c } else { 0x84 };
                for (i, _) in returning {
                    let (r, c) = held.iter().find(|j| j.0 == *i).map_or((old_row, old_col), |j| j.1);
                    if self.log.len() >= 650 { break; }
                    let under = if (0..ROWS).contains(&r) && (0..COLS).contains(&c) { self.g.terrain[(c * ROWS + r) as usize] } else { 0 };
                    let mut rec = [0u8; 10];
                    rec[0] = sprite; rec[1] = under; rec[2] = 0x44; rec[3] = Self::slot(*i) as u8;
                    rec[4..6].copy_from_slice(&(c as u16).to_le_bytes()); rec[6..8].copy_from_slice(&(r as u16).to_le_bytes());
                    self.log.push(rec);
                    if let Some(t) = self.log_truth.as_mut() { t.push(self.g.persons.clone()); }
                }
            }
        }
        if let Event::Rescued { returning, .. } = &ev { for (i, _) in returning { if let Some(h) = held.iter().find(|h| h.0 == *i) { self.demo_note(demo::Kind::Freed(*i, h.1)); } } }
        match ev {
            Event::Moved { .. } => {
                let (dr, dc) = d.delta();
                if stood {
                    // getting up to run is a stance change of its own, seen from the square he leaves
                    let new = (self.g.persons[who].row, self.g.persons[who].col);
                    self.g.persons[who].row = old_row; self.g.persons[who].col = old_col;
                    self.log_stance(who);
                    self.g.persons[who].row = new.0; self.g.persons[who].col = new.1;
                }
                if dc != 0 { self.facing[who] = dc > 0; } // (after the stance change: he gets up facing the way he stood)
                if self.seen_by_enemy(who) {
                    let (sp, code) = (self.sprite(who), (0x47 + (dc + 1) * 10 + dr) as u8);
                    self.log_record(who, sp, code, who, (332 + 4 * dr + dc) as u16);
                    self.log_open = true;
                } else { self.log_lost(who); }
                self.started[who] = true;
                self.ai_clear_marks(who); // before the new view is worked out, as in the original
                self.update_explored();
                self.demo_note(demo::Kind::Step { who, from: (old_row, old_col), delta: (dr, dc) });
            }
            // (the step onto the flag that wins)
            Event::FlagCaptured { result: FlagResult::Win, .. } if self.demo.is_some() => {
                let (dr, dc) = d.delta(); if dc != 0 { self.facing[who] = dc > 0; }
                self.demo_note(demo::Kind::Step { who, from: (old_row, old_col), delta: (dr, dc) });
            }
            _ => {}
        }
        ev
    }

    /// The original's capture explosion (0x24EBF): 20 + rand() % 40 frames, a new sprite pair every frame.
    fn start_anim(&mut self, row: i32, col: i32) {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        // the original takes the frame count from its shared rand() stream: 20 + rand() % 40 (the same in a playback, where it also moves the stream on)
        // online the stream belongs to the turn the server replays: a capture watched in the playback must not move it on
        self.anim_frames = if self.mode == Mode::Playback && self.online.is_none() { 20 + (self.rng.next() % 40) as u32 } else { 20 + (nanos / 1000) % 40 };
        self.anim = Some((row, col, std::time::Instant::now())); self.pb_tone = None;
    }
    /// One explosion frame lasts delay_ticks(40 * 1 or 2 when Slow Animation is on) = 5 or 11 ticks of the 145.65 Hz timer.
    fn anim_frame_us(&self) -> u64 { let ticks: u64 = if self.opts.slow { 80 / 7 } else { 40 / 7 }; ticks * 6866 }
    /// Stepping onto a visible foe on the mover's own half opens the capture box (the original's 0x1DD27 runs from the step).
    fn ask_capture(&mut self, a: usize, d: usize) {
        // a standing person breaks into a run for it (0xF93B: one point, stance 3; given back when the box is answered NO)
        if !matches!(self.g.persons[a].stance, 0 | 3) { self.pop("Must be running to capture", &[]); return; }
        if self.capture_mp(a) < self.g.capture_need(a, d) { return; }
        self.confirm = Some((a, d));
    }
    /// An addition (the original has no such thing): once nobody on the team has movement points left, "End Your Turn?" opens by itself.
    fn offer_end_turn(&mut self) {
        if self.mode != Mode::Play || self.title.is_some() || self.demo.is_some() || self.ai_active() || self.placing.is_some() { return; }
        let free: Vec<i32> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free).map(|i| self.g.persons[i].mp as i32).collect();
        if free.iter().any(|&m| m > 0) { self.end_offered = false; return; }
        if free.is_empty() || self.end_offered || self.gmap || self.step_anim.is_some() || self.cap_show.is_some() || self.sys.is_some() || self.end_ask || !self.flag_queue.is_empty() || !self.after_more.is_empty() || !self.learn_idle() { return; }
        self.end_offered = true; self.end_ask = true;
    }
    /// The points person `a` has left for a capture: one fewer when he must first break into a run.
    fn capture_mp(&self, a: usize) -> i32 { self.g.persons[a].mp as i32 - (self.g.persons[a].stance == 0) as i32 }
    fn capture_odds(&self, a: usize, d: usize) -> u32 { if self.g.persons[a].stance != 0 { return self.g.capture_chance(a, d); } let mut g = self.g.clone(); g.set_stance(a, 3); g.capture_chance(a, d) }
    /// The capture box was answered OK (Enter, O or the button).
    fn do_capture(&mut self) {
        if self.keep_waits() { return; }
        let Some((a, d)) = self.confirm.take() else { return };
        self.sfx(sound::Sfx::Noise);
        if self.g.persons[a].stance == 0 && self.g.set_stance(a, 3) { self.actions.push(ctf_verify::Action::Stance { person: a as u8, stance: 3 }); self.log_stance(a); }
        let at = (self.g.persons[d].row, self.g.persons[d].col);
        let from = (self.g.persons[a].row, self.g.persons[a].col);
        let res = self.capture_core(a, d);
        if let Event::Captured { .. } | Event::CaptureFailed { .. } = res { self.cap_show = Some(CapShow { a, d, from, at, won: matches!(res, Event::Captured { .. }), sung: false }); }
        if matches!(res, Event::Captured { .. } | Event::CaptureFailed { .. }) { self.learn_capture_done(); }
        match res {
            Event::Captured { return_turns, .. } => { self.msg(format!("Captured! {return_turns} turn(s) to travel back")); let n = self.name(d);
                // the original's two wordings (0xD3 in a prison game, 0x13B without a prison; the latter seen live)
                self.anim_pop = Some(if self.g.opts.prison { (format!("You captured {n}!"), vec![format!("{return_turns} turns to travel to your prison.")]) }
                    else { ("You captured your opponent!".to_string(), vec![format!("It will take {return_turns} turn(s) for him to"), "travel back to his side.".to_string()]) });
                self.start_anim(at.0, at.1); }
            Event::CaptureFailed { percent, .. } => { self.msg("Failed capture attempt!");
                // message 406 (0x1DD27 shows it in Learnmode only; "ESCAPED capture!" is the playback's wording for the other side)
                self.anim_pop = if self.opts.learn { Some(("Failed capture attempt!".to_string(), vec!["Unable to capture your opponent.  No".to_string(), "movement points left.  (Your chance".to_string(), format!("of success was {percent}%)")])) } else { None };
                self.start_anim(at.0, at.1); }
            Event::Illegal(s) => self.illegal_box(s),
            _ => {}
        }
    }

    /// The capture itself with the move-log bookkeeping (shared by the player and the computer).
    fn capture_core(&mut self, a: usize, d: usize) -> Event {
        let seen = self.seen_by_enemy(a);
        let (dspr, aside) = (self.sprite(d), self.g.side_of(a));
        // the record shows the defender where it stood, so write it before it is parked in prison
        let before = (self.g.persons[d].row, self.g.persons[d].col);
        self.actions.push(ctf_verify::Action::Capture { attacker: a as u8, defender: d as u8 });
        // the computer too must have the points to run onto the opponent's square (0xFA6B); without them there is no try and no roll
        if self.ai_forced_capture && self.g.opts.rules >= 4 && self.g.persons[a].mp < self.g.capture_need(a, d) { self.actions.pop(); return Event::Illegal("no movement points left"); }
        let res = if self.ai_forced_capture && self.g.persons[a].mp < 3 {
            // the computer's capture has no 3-point gate (recorded: a try with 1 point left); the odds still come from the points it has
            struct Fixed(i32); impl Rng for Fixed { fn next(&mut self) -> i32 { self.0 } }
            let real = self.g.capture_chance(a, d);
            let roll = self.rng.next() % 100;
            let mp = self.g.persons[a].mp;
            self.g.persons[a].mp = 3;
            let r = self.g.capture(a, d, &mut Fixed(if roll < real as i32 { 0 } else { 99 }));
            if self.g.persons[a].mp == 3 { self.g.persons[a].mp = mp; }
            r
        } else { self.g.capture(a, d, &mut self.rng) };
        let after = (self.g.persons[d].row, self.g.persons[d].col);
        if seen && matches!(res, Event::Captured { .. } | Event::CaptureFailed { .. }) {
            self.g.persons[d].row = before.0; self.g.persons[d].col = before.1;
            let spr = if matches!(res, Event::Captured { .. }) { 4 + 10 * aside } else { dspr };
            // original f_1dd27: the victim's sprite id P.17 = 4 if the capturing side is 0, else 0xE (4 + 10 * captor side)
            self.log_record(d, spr, Self::slot(d) as u8, a, 0);
            self.g.persons[d].row = after.0; self.g.persons[d].col = after.1;
        }
        self.started[a] = true;
        if let Event::Captured { .. } | Event::CaptureFailed { .. } = res { self.demo_note(demo::Kind::Capture { a, d, from: (self.g.persons[a].row, self.g.persons[a].col), at: before, won: matches!(res, Event::Captured { .. }) }); }
        res
    }

    /// One side's view grid in the save layout: terrain where uncovered (72 = black), markers on top:
    /// people (their sprite id, see `sprite`), the own flag (15 / 5). The file also has a rare 9 whose meaning is unknown.
    fn build_view(&self, side: usize) -> Vec<u8> {
        let mut v: Vec<u8> = (0..self.g.terrain.len()).map(|k| if self.explored[side][k] { self.g.terrain[k] } else { 72 }).collect();
        let at = |r: i32, c: i32| (c * ROWS + r) as usize;
        let (fr, fc) = self.g.flags[side];
        v[at(fr, fc)] = if side == 0 { 15 } else { 5 };
        for i in side * PER_SIDE..(side + 1) * PER_SIDE {
            let p = &self.g.persons[i];
            if p.status != Status::Free { continue; }
            for e in self.seen_from(i) { let q = &self.g.persons[e]; v[at(q.row, q.col)] = self.sprite(e); }
        }
        for i in side * PER_SIDE..(side + 1) * PER_SIDE {
            let p = &self.g.persons[i];
            if p.status == Status::Free { v[at(p.row, p.col)] = self.sprite(i); }
        }
        v
    }

    /// Write the current state in the original's .MD2/.SV2 layout. A game loaded from a save keeps the fields the
    /// engine does not model; a new game starts from `Save::fresh`.
    fn build_save(&self, is_sv: bool) -> Vec<u8> {
        use ctf_formats::save::Save;
        let mut sv = match &self.base {
            Some(b) => b.clone_save(),
            None => {
                let o = &self.g.opts;
                let mut sv = Save::fresh(&self.map_name, [o.capture_pct[0] as u16, o.capture_pct[1] as u16], [o.move_pct[0] as u16, o.move_pct[1] as u16]);
                sv.set_options(&ctf_formats::save::BlockOptions {
                    capture_pct: [o.capture_pct[0] as u16, o.capture_pct[1] as u16], move_pct: [o.move_pct[0] as u16, o.move_pct[1] as u16],
                    flag_captures: [o.flag_captures_needed[0] as u16, o.flag_captures_needed[1] as u16], darkness: o.darkness,
                    vision_pct: [o.vision_pct[0] as u16, o.vision_pct[1] as u16], flag_visible: o.flag_visible, people_visible: o.people_visible,
                    prison: o.prison, cheat: self.cheat,
                    computer: { let mut c = [None; 2]; if let Some(a) = &self.ai { c[a.side] = Some(a.persona as u8); } c }, scenario: self.scenario_idx });
                if let Some(a) = &self.ai {
                    // attackers/defenders as the original counts them, and the persona's attackers percent (Wildman 100 ... Lee: the drawn share)
                    let n = self.g.persons[a.side * PER_SIDE..(a.side + 1) * PER_SIDE].iter().filter(|p| p.status != Status::Absent).count();
                    let def = a.defenders.min(n);
                    sv.set_computer(a.side, a.persona as u8, (n - def) as u8, def as u8, ((n - def) * 100 / n.max(1)) as u8);
                }
                // the original writes these two flags as 1 in a turn file and 0 in a saved game
                sv.settings[1] = !is_sv as u8; sv.settings[2] = !is_sv as u8;
                sv
            }
        };
        // turn file: the side that just played (the board is for the other side); saved game: the side to move
        let file_side = if is_sv { self.g.side } else { 1 - self.g.side } as u16;
        let present = |s: usize| self.g.persons[s * PER_SIDE..(s + 1) * PER_SIDE].iter().filter(|p| p.status != Status::Absent).count().max(1);
        sv.set_side_counts(file_side, present(0), present(1));
        sv.order = self.name_of;
        // move log: a turn file carries the finished turn's log (for the opponent's playback), a saved game the running one
        let log = if is_sv { &self.log } else { &self.pending };
        sv.objects.iter_mut().for_each(|b| *b = 0);
        for (k, r) in log.iter().enumerate().take(650) { sv.objects[k * 10..k * 10 + 10].copy_from_slice(r); }
        sv.f0af = log.len().min(650) as u16; sv.mid[14] = sv.f0af;
        sv.f0bf = if is_sv || self.g.side == 0 { self.turn } else { self.turn.saturating_sub(1) };
        // a turn file holds the next side's people as they were before its turn processing (movement points 0)
        let mut persons = self.g.persons.clone();
        if !is_sv { if let Some(pre) = &self.pre_turn {
            let n = PER_SIDE; let s = self.g.side as usize;
            for i in s * n..(s + 1) * n { persons[i] = pre[i].clone(); persons[i].mp = 0; }
            // the turn change has already counted down the way of the mover's own captives to the jail; whoever opens the file does that
            for i in (1 - s) * n..(2 - s) * n { if matches!(pre[i].status, Status::Travelling { .. }) { persons[i] = pre[i].clone(); } }
        } }
        for (i, p) in persons.iter().enumerate() {
            if p.status == Status::Absent { continue; }
            let slot = i; // the file reserves 24 slots per side, as do we
            let under = if (0..ROWS).contains(&p.row) && (0..COLS).contains(&p.col) { self.g.terrain[(p.col * ROWS + p.row) as usize] } else { sv.persons[slot][13] };
            let marker = self.sprite(i);
            if self.base.is_none() {
                sv.set_person(slot, p.row as u16, p.col as u16, under, p.mp.clamp(0, 255) as u8, p.stance,
                    [p.attrs.movement, p.attrs.stealth, p.attrs.vision, p.attrs.agility], marker);
            } else {
                let r = &mut sv.persons[slot];
                let moved = r[0..2] != (p.row as u16).to_le_bytes() || r[2..4] != (p.col as u16).to_le_bytes();
                r[0..2].copy_from_slice(&(p.row as u16).to_le_bytes());
                r[2..4].copy_from_slice(&(p.col as u16).to_le_bytes());
                if moved { r[13] = under; } // the file's value for a person that did not move is not always the true terrain
                r[14] = p.mp.clamp(0, 255) as u8;
                r[16] = p.stance;
                r[17] = marker;
                let x = &mut sv.extras[slot];
                for o in [1usize, 12] { x[o..o + 2].copy_from_slice(&(p.row as u16).to_le_bytes()); x[o + 2..o + 4].copy_from_slice(&(p.col as u16).to_le_bytes()); }
            }
            let r = &mut sv.persons[slot];
            r[22] = p.failed_attempts.min(255) as u8;
            r[21] = 0; r[23] = 0;
            match p.status {
                Status::Returning { turns } => { if r[24] == 0 { r[24] = 1; } r[25] = turns; }
                Status::Travelling { turns } => { r[24] = 0; r[21] = 1; r[23] = turns; }
                Status::Jailed => { r[24] = 0; r[21] = 1; }
                _ => { r[24] = 0; }
            }
        }
        for s in 0..2 { sv.mid[6 + s] = self.flag_seen[s] as u16; }
        for s in 0..2 { sv.mid[2 + s] = self.g.jails[s].1 as u16; sv.mid[4 + s] = self.g.jails[s].0 as u16; }
        sv.settings[PRISON_FLAG] = self.g.opts.prison as u8;
        for s in 0..2 { if self.jail_known(s) { sv.settings[59 + 2 * s..61 + 2 * s].copy_from_slice(&[1, 0]); } }
        // captures still needed against side 0's / side 1's flag (+42/+44), captures the owner has not been told about (+46/+48)
        for s in 0..2 { sv.settings[42 + 2 * s..44 + 2 * s].copy_from_slice(&(self.g.flag_remaining[s] as u16).to_le_bytes()); sv.settings[46 + 2 * s..48 + 2 * s].copy_from_slice(&(self.g.flag_hits[s] as u16).to_le_bytes()); }
        for s in 0..2 { let (r, c) = self.g.flags[s]; let u = self.g.terrain[(c * ROWS + r) as usize]; sv.set_flag(s, r as u16, c as u16, u); }
        sv.mid[0] = self.scroll.1 as u16; sv.mid[1] = self.scroll.0 as u16;
        let mover = self.side();
        let mine = self.build_view(mover);
        let other = self.views[1 - mover].clone().unwrap_or_else(|| self.build_view(1 - mover));
        let (v0, v1) = if mover == 0 { (mine, other) } else { (other, mine) };
        // layer A is the view of the side named in the file's side field, layer B the other one
        if file_side == 1 { sv.layer_a = v1; sv.layer_b = v0; } else { sv.layer_a = v0; sv.layer_b = v1; }
        // the original encoder's exact layer bytes when the game's own pair table is at hand
        match load_pair_table(&self.dir) { Some(t) => sv.write_with(&t), None => sv.write() }
    }

    fn save_file(&mut self, path: &str) -> bool {
        let bytes = self.build_save(path.to_ascii_lowercase().ends_with(".sv2"));
        match std::fs::write(path, bytes) {
            Ok(()) => { let m = format!("Saved {path}"); self.msg(m); if path.to_ascii_uppercase().ends_with(".MD2") { self.pop("What To Do Next", &["This Play By E-Mail (PBEM) game has", "been saved.  It should now be sent", "to your opponent to be continued."]); } }
            Err(e) => {
                self.msg(format!("Save failed: {e}"));
                // messages 322 (PBEM turn file) and 301 (game file)
                if path.to_ascii_uppercase().ends_with(".MD2") { self.pop("PBEM was not saved!", &["The PBEM (Play by E-Mail) saved game", "was not SAVED!"]); }
                else { self.pop("ERROR! Game was not saved!", &["If running from CD-ROM press DRIVE", "button to change drive."]); }
                return false;
            }
        }
        true
    }

    /// Prompt result -> full path; a name without extension becomes .SV2 (saved game), .MD2 makes a turn file. An existing file is written over, as in the original.
    pub fn finish_save(&mut self, name: String) {
        let name = name.trim().to_string();
        if name.is_empty() { return; }
        if self.no_save() { return; }
        let file = if name.contains('.') { name } else { format!("{name}.SV2") };
        let path = filedlg::file_in(self.saves_dir(), &file.to_ascii_uppercase());
        if self.save_file(&path) { self.save_name = std::path::Path::new(&path).file_stem().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default(); }
    }

    fn end_turn(&mut self) {
        // rules >= 3, the window version: ending a turn against the computer first shows the "Computer Moving" callout (0x1B307) while the computer plays
        if self.show_callouts && self.g.opts.rules >= 3 && !self.defer_run && self.demo.is_none() && self.mode != Mode::Won && self.etext.msg(10040).is_some() && self.ai.as_ref().map_or(false, |a| a.side == 1 - self.side()) {
            self.callout_box = Some(10040); self.defer_end_turn = true; self.callout_since = std::time::Instant::now();
            return;
        }
        self.defer_run = false;
        let old = self.side();
        self.views[old] = Some(self.build_view(old));
        self.pending = std::mem::take(&mut self.log);
        self.pre_turn = Some(self.g.persons.clone());
        self.started = vec![false; 2 * PER_SIDE];
        self.warned = vec![false; 2 * PER_SIDE];
        self.g.end_turn(&mut self.rng);
        for s in 0..2 { self.jail_seen[s] = self.jail_known(s); }
        if self.g.side == 1 { self.turn += 1; }
        // online the notices stay in the turn file (flag_hits) for the opponent's client to show when it opens the file; taking them here would also make the file differ from the server's replay
        self.flag_queue = if self.ai_active() || self.online.is_some() { vec![] } else { self.g.take_flag_notices() };
        self.mode = Mode::Pass;
        self.confirm = None;
        let first = self.mine().find(|&i| self.g.persons[i].status == Status::Free).unwrap_or(self.side() * PER_SIDE);
        self.sel = first; self.picked = false;
        self.mark_last_seen(self.side());
        self.apply_darkness();
        self.update_explored();
        self.ai_turn_start_memory();
        self.center_on(first);
        self.msgs.clear();
        self.msg(turn_text(self.side()));
        if !self.ai_active() {
            let s = self.side();
            let mut pops: Vec<(String, Vec<String>)> = vec![];
            if self.g.opts.prison {
                if self.g.jails_freed[s] { pops.push(("Your jail".into(), vec!["Everyone in your jail was freed!".into()])); }
                // message 310, once per arrival (file 0x1B307 loops on DS:0xF7AC)
                if self.g.opts.rules >= 2 { for _ in &self.g.jail_arrivals { pops.push(("New arrival in your jail!".into(), vec!["One of your captive opponents just".into(), "arrived in your jail.".into()])); } }
                else if !self.g.jail_arrivals.is_empty() { pops.push(("Your jail".into(), vec!["New arrival in your jail!".into()])); }
                self.g.jails_freed[s] = false;
            }
            // message 306 (0x1B849), once per person who came back from capture
            for &i in &self.g.returned { pops.push(("Good news!".into(), vec![format!("{} has arrived back to your", self.name(i)), "side!".into()])); }
            // message 305 (0x1B91E): nobody on the team can move
            if self.mine().all(|i| self.g.persons[i].status != Status::Free) && self.g.winner.is_none() { pops.push(("You can't move this turn".into(), vec!["Your whole team is captive or coming".into(), "back from rescues.".into()])); }
            if self.g.opts.prison && pops.is_empty() && self.turn == 1 && s == 1 { self.prison_notice(1); }
            else if !pops.is_empty() { self.after_pass = Some(pops.remove(0)); self.after_more = pops; }
        }
        // hot seat: the new side plays back what it saw of the turn that just ended (the original does so even when nothing was seen)
        if self.online.is_none() && self.demo.is_none() && self.ai.is_none() { self.viewer_log = self.pending.clone(); self.ai_playback = true; }
        if self.online.is_some() { self.send_turn(); }
        if self.ai_active() {
            self.ai_turn();
            if self.mode != Mode::Won {
                self.end_turn();
                self.viewer_log = self.pending.clone();
                self.ai_playback = true;
            }
        }
    }

    /// Mouse clicks on the side panel: stance buttons, roster, minimap.
    /// Modern controls: the End Turn button under the team list.
    /// The End Turn button of the modern controls; in an online match it leaves room for Chat.
    /// The six buttons under the team list of shareware v1.4: End Turn, Map, Next, Help, Prev, Vision.
    /// Not with more than the shareware's 8 a side (a scenario can have 24): that list needs the whole panel.
    pub fn small_team(&self) -> bool { self.etext.sw.is_some() && self.roster_count() <= 8 }
    fn six(&self) -> bool { self.small_team() && self.mode == Mode::Play && self.placing.is_none() && self.demo.is_none() && self.title.is_none() }
    fn six_at(p: (i32, i32)) -> Option<usize> { (0..6).find(|&k| online::in_rect(SIX(k), p)) }
    fn six_act(&mut self, k: usize) {
        self.sfx(sound::Sfx::Click);
        match k {
            0 => self.learn_end_turn(),
            1 => self.gmap = true,
            2 | 4 => self.step_person(k == 4),
            3 => self.open_help_menu(),
            _ => self.open_vision(),
        }
    }
    fn end_btn(&self) -> Option<(i32, i32, i32, i32)> {
        if self.six() { return None; }
        if !self.opts.modern || self.mode != Mode::Play || self.placing.is_some() || self.demo.is_some() || self.title.is_some() { return None; }
        Some((486, 435, if self.chat_btn().is_some() { 88 } else { 148 }, 25))
    }
    fn click_panel(&mut self, x: i32, y: i32) {
        if x < 480 { return; }
        if self.six() { if let Some(k) = Self::six_at((x, y)) { if self.step_anim.is_none() && self.anim.is_none() { self.six_act(k); } return; } }
        if self.end_btn().map_or(false, |b| online::in_rect(b, (x, y))) { self.sfx(sound::Sfx::Click); self.learn_end_turn(); return; }
        if self.chat_btn().map_or(false, |b| online::in_rect(b, (x, y))) { if self.step_anim.is_none() && self.anim.is_none() { self.sfx(sound::Sfx::Click); self.board_chat(); } return; }
        if (226..257).contains(&y) {
            let k = (x - 493) / 35;
            if (0..4).contains(&k) && (x - 493) % 35 < 31 { self.set_stance([2u8, 1, 0, 3][k as usize]); }
        } else if (260..430).contains(&y) {
            let (cx, cy) = ((x - 488) / 24, (y - 260) / self.roster_pitch());
            let k = (cy * 6 + cx) as usize;
            if cx >= 0 && cx < 6 && k < self.roster_count() { let i = self.side() * PER_SIDE + k; if self.g.persons[i].status == Status::Free { self.select(i); self.learn_select(); } else if self.mode == Mode::Play { self.away_box(i); } }
        } else if (151..222).contains(&y) && self.mode == Mode::Play && self.placing.is_none() {
            self.learn_panels(); // the three explanations of the panel (0x2288C), with Learnmode or without
        } else if (4..146).contains(&y) && (489..631).contains(&x) {
            if self.opts.modern && self.mode == Mode::Play && self.placing.is_none() {
                let (wr, wc) = self.small_map_at(); let (r, c) = (wr + (y - 4) * self.mini() / 142, wc + (x - 489) * self.mini() / 142);
                self.scroll = (self.mid_row(r), self.mid_col(c)); return;
            }
            // the original only explains the LOCAL MAP here (the view is moved with the GLOBAL MAP, on the right mouse button)
            if self.mode == Mode::Play { self.pop("LOCAL MAP", &["The LOCAL MAP is centered on your", "current person.  It's for display only.", "To change the playing area press the", "RIGHT mouse button to bring up the", "GLOBAL MAP."]); }
        }
    }

    /// Squares across the small map, by the chosen zoom.
    fn mini(&self) -> i32 { options::MINI[(self.opts.mini as usize).min(options::MINI.len() - 1)] }
    /// The square at the small map's top left corner: the selected person is in the middle (in a playback the person seen last), but the map stops at the edge of the field
    /// (the original goes on and shows blue there).
    fn small_map_at(&self) -> (i32, i32) {
        let seen = if self.mode == Mode::Playback && self.demo.is_none() { self.pb_last.map(|l| (l.1, l.2)).or(self.pb_focus) } else { None };
        let q = &self.g.persons[self.sel];
        let (r, c) = seen.unwrap_or(if off_board(q) { (self.scroll.0 + self.view.0 / 2, self.scroll.1 + self.view.1 / 2) } else { (q.row, q.col) });
        let n = self.mini(); ((r - n / 2).clamp(0, ROWS - n), (c - n / 2).clamp(0, COLS - n))
    }

    /// The square under the pointer; None off the field.
    fn tile_under(&self) -> Option<(i32, i32)> {
        let (x, y) = self.fp; let g = self.glide_px();
        if x < 0 || y < 0 || x >= self.pic.0 - 160 || y >= self.pic.1 { return None; }
        let (r, c) = (self.scroll.0 + (y + g.0).div_euclid(TILE), self.scroll.1 + (x + g.1).div_euclid(TILE));
        if r < ROWS && c < COLS { Some((r, c)) } else { None }
    }
    fn mid_row(&self, r: i32) -> i32 { (r - self.view.0 / 2).clamp(-1, ROWS - self.view.0) }
    fn mid_col(&self, c: i32) -> i32 { (c - self.view.1 / 2).clamp(0, COLS - self.view.1) }
    /// Whether something with rows or buttons is open that shows a press before it acts.
    fn taps(&self) -> bool {
        if self.boot_box || self.demo.is_some() { return false; }
        if let Some(e) = &self.mapedit { return self.popup.is_some() || self.folder_ask.is_some() || e.boxed() || e.on_button(self.mpos); }
        self.menu.is_some() || self.sys.is_some() || self.mode == Mode::Online || self.boxed() && !self.gmap || self.banner_at().is_some() || self.end_btn().map_or(false, |b| online::in_rect(b, self.mpos)) || self.six() && Self::six_at(self.mpos).is_some()
    }
    /// Whether a box or dialog in the middle of the picture has the mouse.
    fn boxed(&self) -> bool { self.dialog_up() || self.mode == Mode::Pass || (self.mode == Mode::Won && self.eog == 1) }
    /// The pointer is on Rematch in the review; it works with the whole map open too, OK does not (as in the original).
    fn again_under(&self, p: (i32, i32)) -> bool { self.mode == Mode::Won && self.eog == 2 && self.ended.is_some() && online::in_rect(online::REVIEW_AGAIN, p) }
    /// Under the whole map of the original controls and beside a box: the buttons of the panel beside it do nothing until it is answered.
    fn board_box(&self) -> bool { self.guide.is_none() && self.mapedit.is_none() && self.title.is_none() && self.mode != Mode::Online && (self.popup.is_some() || self.confirm.is_some() || self.letter_ask || self.pb_ask != 0 || self.end_ask || self.demo_asks() || (self.mode == Mode::Won && self.eog == 1) || (self.gmap && !self.vision_on && !(self.opts.modern && self.mode == Mode::Won))) }
    fn dialog_up(&self) -> bool {
        self.guide.is_some() || self.popup.is_some() || self.confirm.is_some() || self.letter_ask || self.pb_ask != 0 || self.end_ask || self.opts_dlg.is_some() || self.sound_dlg.is_some() || self.vision_dlg.is_some()
            || self.settings_dlg || self.help.is_some() || self.newgame.is_some() || self.scores_ui.is_some() || self.picker.is_some() || self.folder_ask.is_some() || self.update.is_some() || self.demo.is_some()
            || (self.gmap && !self.vision_on)
    }
    fn wide(&self) -> bool { self.pic.0 != W as i32 }
    /// A point of a wide picture in the 640 x 480 layout of what is drawn there; (-1, -1) where that has nothing.
    fn locate(&self, p: (i32, i32)) -> (i32, i32) {
        let (w, h) = self.pic;
        if w == W as i32 { return p; }
        let mid = (p.0 - (w - W as i32) / 2, p.1 - (h - H as i32) / 2);
        let mid = if (0..W as i32).contains(&mid.0) && (0..H as i32).contains(&mid.1) { mid } else { (-1, -1) };
        if self.guide_up() || self.mapedit.is_some() || self.mode == Mode::Online || self.sys.is_some() { mid }
        else if self.menu.is_some() { p }
        else if self.boxed() { mid }
        else if p.0 >= w - 160 { (p.0 - (w - W as i32), p.1) }
        else { (p.0.min(479), p.1.min(479)) }
    }
}

/// Modern controls: a press shorter than this is a click that walks all the way; two clicks within `DOUBLE_MS` are a double click.
const CLICK_MS: u128 = 300;
const DOUBLE_MS: u128 = 400;
/// What a left click on the field does with the modern controls; `own` = the player's person on that square.
#[derive(Debug, PartialEq)]
enum Click { Select(usize), Deselect, Camera, Walk }
fn modern_click(own: Option<usize>, sel: usize, picked: bool) -> Click {
    match own { Some(i) if picked && i == sel => Click::Deselect, Some(i) => Click::Select(i), None if picked => Click::Walk, None => Click::Camera }
}

struct Canvas { buf: Vec<u32>, w: usize, h: usize }
impl Canvas {
    fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        let (x0, x1) = (x.max(0), (x + w).min(self.w as i32));
        if x0 >= x1 { return; }
        for yy in y.max(0)..(y + h).min(self.h as i32) { let o = yy as usize * self.w; self.buf[o + x0 as usize..o + x1 as usize].fill(c); }
    }
    /// Lay a picture over this one from its column `from` on; its empty pixels (0) leave this one as it is.
    fn over(&mut self, l: &Canvas, dx: i32, dy: i32, from: usize) {
        for y in 0..l.h { let ty = y as i32 + dy; if ty < 0 || ty >= self.h as i32 { continue; }
            for x in from..l.w { let (tx, c) = (x as i32 + dx, l.buf[y * l.w + x]); if c != 0 && tx >= 0 && tx < self.w as i32 { self.buf[ty as usize * self.w + tx as usize] = c; } } }
    }
    fn frame(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) { self.rect(x, y, w, 1, c); self.rect(x, y + h - 1, w, 1, c); self.rect(x, y, 1, h, c); self.rect(x + w - 1, y, 1, h, c); }
    fn text2(&mut self, x: i32, y: i32, s: &str, c: u32) {
        for (i, ch) in s.chars().enumerate() {
            let g = BASIC_LEGACY.get(ch as usize).copied().unwrap_or([0; 8]);
            for (ry, row) in g.iter().enumerate() { for rx in 0..8 { if row >> rx & 1 == 1 { self.rect(x + i as i32 * 16 + rx * 2, y + ry as i32 * 2, 2, 2, c); } } }
        }
    }
    fn text(&mut self, x: i32, y: i32, s: &str, c: u32) {
        for (i, ch) in s.chars().enumerate() {
            let g = BASIC_LEGACY.get(ch as usize).copied().unwrap_or([0; 8]);
            for (ry, row) in g.iter().enumerate() { for rx in 0..8 { if row >> rx & 1 == 1 {
                let (px, py) = (x + i as i32 * 8 + rx, y + ry as i32);
                if (0..self.w as i32).contains(&px) && (0..self.h as i32).contains(&py) { self.buf[py as usize * self.w + px as usize] = c; }
            } } }
        }
    }
}

// Use the viewer's exploration grid, never the legacy prisoner-arrival bit.
fn jail_explored(grid: &[bool], (row, col): (i32, i32)) -> bool {
    (0..=ROWS - JAIL_ROWS).contains(&row) && (0..=COLS - JAIL_COLS).contains(&col)
        && (col..col + JAIL_COLS).all(|c| {
            let start = (c * ROWS + row) as usize;
            grid[start..start + JAIL_ROWS as usize].iter().all(|&seen| seen)
        })
}

#[test]
fn jail_requires_every_tile() {
    let mut grid = vec![false; (ROWS * COLS) as usize];
    for at @ (r, c) in [(3, 14), (ROWS - JAIL_ROWS, COLS - JAIL_COLS)] {
        let cells: Vec<_> = (c..c + JAIL_COLS).flat_map(|x|
            (r..r + JAIL_ROWS).map(move |y| (x * ROWS + y) as usize)).collect();
        assert_eq!(cells.len(), 72);
        for &i in &cells { grid[i] = true; }
        assert!(jail_explored(&grid, at));
        for &i in &cells {
            grid[i] = false;
            assert!(!jail_explored(&grid, at));
            grid[i] = true;
        }
    }
    assert!(!jail_explored(&grid, (ROWS - 1, COLS - 1)));
}

fn draw(app: &App, cv: &mut Canvas, filter: Filter, integer: bool) {
    app.board_art.borrow_mut().clear();
    if cv.w != W { draw_wide(app, cv); return; }
    draw_game(app, cv, filter, integer);
    alerts::draw(app, cv);
    sysmenu::draw(app, cv);
}

fn draw_game(app: &App, cv: &mut Canvas, filter: Filter, integer: bool) {
    if let Some(g) = app.guide.as_ref().filter(|_| app.guide_up()) { guide::draw(app, cv, g); return; }
    if app.boot_box { cv.buf.iter_mut().for_each(|p| *p = 0xFF_00_00_00); boot_box_frame(cv); return; }
    if app.mapedit.is_some() { mapedit::draw(app, cv); return; } // (before the title picture: it can be opened from there)
    if let Some(t) = &app.title { cv.buf[..W * H].copy_from_slice(t); if app.newgame.is_none() && !app.startup_up { titlemenu::draw(app, cv); } options::draw_options(app, cv); sound::draw_sound_dialog(app, cv); scores::draw_scores(app, cv); filedlg::draw(app, cv); demo::draw(app, cv); newgame::draw_new_game(app, cv); help::draw_help(app, cv); update::draw(app, cv); if let Some((t, l)) = &app.popup { online::message_box(app, cv, t, l, &[("OK", 1)]); } draw_callout(app, cv); if app.sys.is_none() { tips::draw(app, cv); } return; }
    if app.mode == Mode::Online { online::draw_online(app, cv); if app.sys.is_none() { tips::draw(app, cv); } update::draw(app, cv); return; }
    cv.buf.iter_mut().for_each(|p| *p = rgb(30, 30, 36));
    let side = app.side();
    let white = rgb(240, 240, 240);
    if app.mode == Mode::Pass {
        // an in-game screen with the board and panel hidden, so the next player sees nothing of the last one's view
        // the original shows plain meadow with only the box on it
        for ty in 0..(H as i32 + 23) / 24 { for tx in 0..(W as i32 + 23) / 24 { app.atlas.tile(cv, 46, tx * 24, ty * 24); } }
        if app.ai_playback { draw_playback_panel(app, cv, true); draw_topbar(app, cv); }
        draw_pass(app, cv);
        return;
    }
    glide::draw(app, cv, side);
    draw_topbar(app, cv);
    draw_panel(app, cv, filter, integer);
    draw_boxes(app, cv, false);
    draw_side(app, cv);
    draw_won(app, cv);
}

fn draw_pass(app: &App, cv: &mut Canvas) {
    let side = app.side();
    let title = if app.ai_playback { if app.ai.is_some() { "Begin your turn with playback mode".to_string() } else { format!("Begin {} team's turn with playback mode", if side == 0 { "Red" } else { "Blue" }) } } else { format!("Begin {}", turn_text(side)) };
    online::message_box(app, cv, &title, &[], &[("OK", 1)]);
}

/// The panels that take the side panel's place at the end of a game and in a playback.
fn draw_side(app: &App, cv: &mut Canvas) {
    if app.placing.is_some() && app.mode == Mode::Play { draw_placement_box(app, cv); }
    if app.mode == Mode::Won && (app.eog == 2 || app.eog == 4) { draw_eog_panel(app, cv); }
    if app.mode == Mode::Playback && app.demo.is_none() { draw_playback_panel(app, cv, false); }
}
fn draw_won(app: &App, cv: &mut Canvas) {
    if app.mode == Mode::Won && app.demo.is_none() {
        if app.popup.is_none() && app.eog == 1 { online::message_box(app, cv, "Look At Other Side?", &["Do you want to look at where your".to_string(), "opponent had his flag and people?".to_string()], &[("OK", 1), ("NO", 2)]); }
    }
}

/// The board in a picture of any size: the field fills it up to the side panel at the right edge; boxes sit in the middle of the field.
fn draw_wide(app: &App, cv: &mut Canvas) {
    let (w, h) = (cv.w as i32, cv.h as i32);
    let board = !app.guide_up() && app.mapedit.is_none() && app.title.is_none() && app.mode != Mode::Online && !app.boot_box;
    let mut l = Canvas { buf: vec![0; W * H], w: W, h: H };
    if !board {
        // the 640 x 480 screens stay as they are, in the middle of dimmed meadow
        for ty in 0..=h / TILE { for tx in 0..=w / TILE { app.atlas.tile(cv, 46, tx * TILE, ty * TILE); } }
        for p in cv.buf.iter_mut() { *p = 0xFF_00_00_00 | (*p >> 1 & 0x7F_7F_7F); }
        draw_game(app, &mut l, Filter::Off, false); sysmenu::draw(app, &mut l);
        cv.over(&l, (w - 640) / 2, (h - 480) / 2, 0); return;
    }
    let side = app.side();
    if app.mode == Mode::Pass { for ty in 0..=h / TILE { for tx in 0..=w / TILE { app.atlas.tile(cv, 46, tx * TILE, ty * TILE); } } }
    else { cv.buf.fill(rgb(0, 0, 0)); glide::draw(app, cv, side); }
    draw_topbar(app, cv);
    // the side panel, its pattern running down to the bottom
    let grey = app.vision_on || (app.mode == Mode::Playback && app.demo.is_none()) || (app.mode == Mode::Pass && app.ai_playback) || (app.mode == Mode::Won && (app.eog == 2 || app.eog == 4));
    let (gold, pink) = if grey { (rgb(162, 162, 162), rgb(162, 162, 162)) } else { (rgb(170, 138, 0), rgb(215, 194, 194)) }; let x0 = w - 160;
    for y in 0..h { for x in x0..w { cv.buf[(y * w + x) as usize] = if (x - x0 + y) & 1 == 0 { gold } else { pink }; } cv.buf[(y * w + x0) as usize] = rgb(0, 0, 0); }
    let (dx, dy) = ((w - 640) / 2, (h - 480) / 2);
    if app.mode == Mode::Pass {
        if app.ai_playback { draw_playback_panel(app, &mut l, true); cv.over(&l, w - 640, 0, 480); l.buf.fill(0); }
        draw_pass(app, &mut l); cv.over(&l, dx, dy, 0);
    } else {
        draw_panel(app, &mut l, Filter::Off, false); draw_side(app, &mut l); vision::draw_panel_text(app, &mut l);
        cv.over(&l, w - 640, 0, 480); l.buf.fill(0);
        draw_move_box(app, cv);
        draw_boxes(app, &mut l, true); draw_won(app, &mut l); cv.over(&l, dx, dy, 0);
        if app.demo.as_ref().map_or(false, |d| d.beside_panel()) { l.buf.fill(0); demo::draw_callouts(app, &mut l); cv.over(&l, w - 640, 0, 0); }
        // the menus hang from the bar
        if let Some(s) = app.menu { menu::draw_menu(app, cv, s); }
    }
    alerts::draw(app, cv);
    l.buf.fill(0); sysmenu::draw(app, &mut l); cv.over(&l, dx, dy, 0);
}

/// The size of a wide picture for a window: (width, height, whole scale or 0 to fill). None where the window is no wider than 4:3.
fn wide_size(dw: usize, dh: usize) -> Option<(usize, usize, u32)> {
    if dh == 0 || dw * 3 <= dh * 4 { return None; }
    let k = dh / H;
    let (w, h, k) = if k >= 2 { (dw / k, dh / k, k as u32) } else { ((dw * H + dh / 2) / dh, H, 0) };
    if w > W { Some((w, h, k)) } else { None }
}
/// The picture of this moment and how it is put in the window. The title (and the online screens over it) keep their 640 x 480 picture.
fn picture(app: &App, set: &DisplaySettings, win: (usize, usize)) -> (usize, usize, ctf_crt::Crt) {
    let own = app.boot_box || (app.mapedit.is_none() && (app.title.is_some() || (app.mode == Mode::Online && app.ui.bg.is_some())));
    match wide_size(win.0, win.1) {
        Some((w, h, k)) if set.wide && !own => { let mut c = set.to_crt(); c.scale = k; c.integer = false; (w, h, c) }
        _ => (W, H, set.to_crt()),
    }
}
/// Which edge of the window a point is at: (down, right), each -1, 0 or 1.
fn edge_of(x: f32, y: f32, dw: usize, dh: usize) -> (i32, i32) {
    let m = (dh as f32 / 54.0).max(8.0);
    let side = |p: f32, n: usize, first: f32| if p < first { -1 } else if p >= n as f32 - m { 1 } else { 0 };
    (side(y, dh, m / 2.0), side(x, dw, m)) // (thinner at the top, where the menus are)
}
/// The pointer in the 640 x 480 layout of what is under it.
fn pointer(win: &Window, set: &DisplaySettings, app: &mut App) -> Option<(i32, i32)> {
    let (ww, wh) = win.get_size();
    let (px, py, dw, dh) = sysmenu::part(ww, wh, app.opts.fullscreen, set.res);
    let (w, h, crt) = picture(app, set, (dw, dh));
    app.pic = (w as i32, h as i32);
    let at = LATCH.with(|l| l.get()).or_else(|| win.get_mouse_pos(MouseMode::Discard));
    // in fullscreen the pointer may slip on to a second monitor: that still pushes at the edge, as long as the game has the keyboard
    let push = at.or_else(|| if app.opts.fullscreen && app.active { win.get_mouse_pos(MouseMode::Pass) } else { None });
    app.edge = push.map_or((0, 0), |(x, y)| edge_of(x, y, ww, wh));
    // in the black around a smaller fullscreen picture there is nothing to point at
    let at = at.map(|(x, y)| (x - px as f32, y - py as f32)).filter(|p| (dw, dh) == (ww, wh) || p.0 >= 0.0 && p.1 >= 0.0 && p.0 < dw as f32 && p.1 < dh as f32);
    // whole scales leave a few pixels at the right and the bottom: there the pointer counts as on the wide picture's edge
    let at = at.map(|(x, y)| if w == W { (x, y) } else { let r = crt.fit_rect(dw as i32, dh as i32, w as i32, h as i32); (x.clamp(r.x0 as f32, (r.x0 + r.w - 1) as f32), y.clamp(r.y0 as f32, (r.y0 + r.h - 1) as f32)) });
    let p = at.and_then(|(x, y)| crt.map_point(dw as i32, dh as i32, w as i32, h as i32, x, y)).map(|(a, b)| (a as i32, b as i32));
    app.fp = p.unwrap_or((-1, -1));
    p.map(|p| app.locate(p)).filter(|p| app.mapedit.is_none() || p.0 >= 0)
}
/// Before drawing: the canvas gets the picture's size, and the view the squares that a board in this window shows (its middle stays put).
fn fit(win: &Window, set: &DisplaySettings, app: &mut App, cv: &mut Canvas) -> ctf_crt::Crt {
    let size = { let s = win.get_size(); let p = sysmenu::part(s.0, s.1, app.opts.fullscreen, set.res); (p.2, p.3) };
    let (w, h, crt) = picture(app, set, size);
    app.pic = (w as i32, h as i32);
    if (cv.w, cv.h) != (w, h) { *cv = Canvas { buf: vec![0; w * h], w, h }; }
    let view = wide_size(size.0, size.1).filter(|_| set.wide).map_or((VIEW, VIEW), |(w, h, _)| (h as i32 / TILE, (w as i32 - 160) / TILE));
    if view != app.view && size.1 > 0 { app.scroll.0 += (app.view.0 - view.0) / 2; app.scroll.1 += (app.view.1 - view.1) / 2; app.view = view; }
    if app.view != (VIEW, VIEW) || app.scroll.0 > ROWS - VIEW || app.scroll.1 > COLS - VIEW { app.scroll = (app.scroll.0.clamp(-1, ROWS - app.view.0), app.scroll.1.clamp(0, COLS - app.view.1)); }
    crt
}

/// Captured and returning people are parked at (500, 500) or (600, 600), off the map.
fn off_board(p: &Person) -> bool { !(0..ROWS).contains(&p.row) || !(0..COLS).contains(&p.col) }
/// `at`: the square at the top left; `shift`: how much further left and up the pointer's picture starts (glide.rs).
/// The playing field, as many squares as the canvas holds left of the side panel (partly visible ones too).
fn draw_field(app: &App, cv: &mut Canvas, side: usize, at: (i32, i32), shift: (i32, i32)) {
    let mut art = app.board_art.borrow_mut();
    art.begin(app.opts.modern_graphics, shift);
    let (fw, fh) = (cv.w as i32 - 160, cv.h as i32);
    let (vr, vc) = ((fh + TILE - 1) / TILE, (fw + TILE - 1) / TILE);
    let vis = app.drawn_enemies();
    for y in 0..vr { for x in 0..vc {
        let (r, c) = (at.0 + y, at.1 + x);
        if r < 0 || r >= ROWS || c >= COLS { continue; } // the scroll row -1 (map row 0 right under the menu bar) leaves one row under the bar
        if app.ground(side)[(c * ROWS + r) as usize] || app.placement_sees(side, c) {
            // any id is a cell of the tile sheet (column id % 20, row id / 20), as in the original
            // ids below 20 are the person cells of the sheet (keyed over meadow), 100..119 the animation cells; in the viewer's team colours (the original recolours cells 5, 6, 10..19 of the row)
            let id = app.shown_tile(r, c) as usize; let red = app.is_red(side);
            if id < 20 { art.tile(&app.atlas, cv, 46, x * TILE, y * TILE); app.atlas.blit_recolour(cv, 24 * id, 0, x * TILE, y * TILE, red, true); }
            else if (100..120).contains(&id) { let col = id % 20; app.atlas.blit_recolour(cv, 24 * col, 24 * (id / 20), x * TILE, y * TILE, red && matches!(col, 5 | 6 | 10..=19), false); }
            else { art.tile(&app.atlas, cv, id as u8, x * TILE, y * TILE); }
        } else { cv.rect(x * TILE, y * TILE, TILE, TILE, rgb(0, 0, 0)); }
    } }
    if app.opts.grid {
        for k in 0..=vr.max(vc) { for t in 0..fw.max(fh) {
            for (x, y) in [(k * TILE, t), (t, k * TILE)] { if x < fw && y < fh { let i = y as usize * cv.w + x as usize; let p = cv.buf[i]; cv.buf[i] = rgb((p >> 16 & 255) / 2, (p >> 8 & 255) / 2, (p & 255) / 2); } }
        } }
    }
    let on = |r: i32, c: i32| -> Option<(i32, i32)> { let (y, x) = (r - at.0, c - at.1); if (0..vr).contains(&y) && (0..vc).contains(&x) { Some((x * TILE, y * TILE)) } else { None } };
    for s in 0..2 {
        let (fr, fc) = app.g.flags[s];
        if (s == side || app.explored[side][(fc * ROWS + fr) as usize] || (app.g.opts.rules >= 3 && app.flag_seen[s])) && !(s == side && app.carried() == Some(placement::Carry::Flag)) {
            if let Some((x, y)) = on(fr, fc) { art.sprite(&app.atlas, cv, app.fam(s) + 5, x, y); }
        }
    }
    if app.g.opts.prison {
        for s in 0..2usize {
            let (jr, jc) = app.g.jails[s];
            if !app.jail_visible(side, s) { continue; }
            if let (Some((x0, y0)), Some((x1, y1))) = (on(jr.max(at.0), jc.max(at.1)), on((jr + JAIL_ROWS - 1).min(at.0 + vr - 1), (jc + JAIL_COLS - 1).min(at.1 + vc - 1))) {
                cv.frame(x0, y0, x1 + TILE - x0, y1 + TILE - y0, rgb(255, 220, 0));
            }
        }
    }
    if let Some((goal, (way, end))) = &app.route_now {
        // a dot on every square of the route, red from where the movement points run out; a label with what the walk costs
        let me = &app.g.persons[app.sel];
        let (white, red, dark) = (rgb(255, 255, 255), rgb(255, 60, 40), rgb(0, 0, 0));
        for (q, c) in way { if let Some((x, y)) = on(q.0, q.1) {
            let (x, y, col) = (x + TILE / 2, y + TILE / 2, if *c > me.mp { red } else { white });
            cv.rect(x - 4, y - 3, 8, 6, dark); cv.rect(x - 3, y - 4, 6, 8, dark);
            cv.rect(x - 2, y - 3, 4, 6, col); cv.rect(x - 3, y - 2, 6, 4, col);
        } }
        let total = way.last().map_or(0, |w| w.1);
        let s = match end { 1 => "No way there".to_string(), _ => format!("{total} of {}", me.mp) };
        let col = if *end == 1 || total > me.mp { red } else { white };
        let goal = if *end == 2 { way.last().map_or(*goal, |w| w.0) } else { *goal }; // black ground: the square the way ends at
        if let Some((x, y)) = on(goal.0, goal.1) {
            cv.frame(x, y, TILE, TILE, col);
            let w = s.len() as i32 * 8 + 8;
            let left = (goal.1 < me.col && x - w - 4 >= 0) || x + TILE + 4 + w > fw; // on the side the route does not come from
            let tx = if left { x - w - 4 } else { x + TILE + 4 };
            cv.rect(tx, y + 4, w, 16, dark); cv.frame(tx, y + 4, w, 16, col); cv.text(tx + 4, y + 8, &s, col);
        }
    }
    let burst_on = app.anim.map_or(false, |(_, _, t0)| ((t0.elapsed().as_micros() as u64 / app.anim_frame_us().max(1)) as u32) < app.anim_frames);
    for (i, p) in app.g.persons.iter().enumerate() {
        let s = app.g.side_of(i) as usize;
        // under a capture's burst its two people, and whoever stands right of the victim, are off the board
        if let Some(cs) = &app.cap_show { if i == cs.a || i == cs.d || (burst_on && (p.row, p.col) == (cs.at.0, cs.at.1 + 1)) { continue; } }
        if let Some(at) = app.pb_place(i) {
            if let Some((r, c, cell)) = at { if app.explored[side][(c * ROWS + r) as usize] { if let Some((x, y)) = on(r, c) { art.sprite(&app.atlas, cv, cell, x, y); } } }
            continue;
        }
        if p.status == Status::Jailed && (s == side || app.explored[side][(p.col * ROWS + p.row) as usize]) {
            if let Some((x, y)) = on(p.row, p.col) { art.sprite(&app.atlas, cv, app.fam(s) + 4, x, y); }
            continue;
        }
        if p.status != Status::Free { continue; }
        if s != side && !vis.contains(&i) {
            if let Some((r, c)) = app.last_seen[side][i].filter(|_| !app.mark_to_come(i)).filter(|&(r, c)| app.explored[side][(c * ROWS + r) as usize]).filter(|&q| !app.ghosts.iter().flatten().any(|g| (g.0, g.1) == q)) { if let Some((x, y)) = on(r, c) { art.sprite(&app.atlas, cv, app.fam(s) + 9, x, y); } }
            continue;
        }
        if app.step_anim.as_ref().map_or(false, |a| !a.ghost && a.who == i) { continue; }
        if let Some((x, y)) = on(p.row, p.col) {
            art.sprite(&app.atlas, cv, app.cell(i), x, y);
            if i == app.sel && app.mode != Mode::Playback && (!app.opts.modern || app.picked || app.placing.is_some()) { cv.frame(x, y, TILE, TILE, rgb(255, 255, 255)); }
        }
    }
    if let Some(item) = app.carried() {
        let (mx, my) = app.fp;
        let spr = match item { placement::Carry::Flag => app.fam(side) + 5, placement::Carry::Person(_) => app.fam(side) + 3 };
        art.sprite(&app.atlas, cv, spr, mx + shift.0 - TILE / 2, my + shift.1 - TILE / 2);
    }
    if let Some(a) = &app.step_anim {
        // while the view scrolls the person is on no square at all (the original has already cleared its old square and not yet entered the new one)
        if !a.scrolling() {
            if let Some((x, y)) = on(a.from.0, a.from.1) { art.step(&app.atlas, cv, a, x, y); }
        }
    }
    if let Some((ar, ac, t0)) = app.anim {
        // the explosion sprites sit under the people on the sheet (y 120, four frames of 48x24)
        let n = (t0.elapsed().as_micros() as u64 / app.anim_frame_us().max(1)) as u32;
        let frame = (n % 4) as usize;
        if n < app.anim_frames { if let Some((x, y)) = on(ar, ac) { app.atlas.blit_rect(cv, 48 * frame, 120, 48, 24, x, y, app.atlas.pal[0]); } }
    }
    if let Some(cs) = app.cap_show.as_ref().filter(|_| !burst_on) {
        for (who, at, win) in [(cs.d, cs.at, !cs.won), (cs.a, cs.from, cs.won)] {
            let id = match (app.is_red(app.g.side_of(who) as usize), win) { (false, true) => 108, (false, false) => 109, (true, true) => 132, (true, false) => 133 };
            if let Some((x, y)) = on(at.0, at.1) { app.atlas.blit(cv, 24 * (id % 20), 24 * (id / 20), x, y, true); }
        }
    }
    // while the capture burst plays in a playback only the ground shows under it
    let bursting = app.mode == Mode::Playback && app.anim.map_or(false, |(_, _, t0)| ((t0.elapsed().as_micros() as u64 / app.anim_frame_us().max(1)) as u32) < app.anim_frames);
    for (slot, g) in app.ghosts.iter().enumerate().filter_map(|(k, g)| g.as_ref().map(|g| (k, g))) {
        if app.step_anim.as_ref().map_or(false, |a| a.ghost && a.who == slot) { continue; }
        if bursting && g.2 >= 100 { continue; }
        if app.mode == Mode::Playback && app.demo.is_none() && !app.explored[side][(g.1 * ROWS + g.0) as usize] { continue; } // nobody on black ground
        if let Some((x, y)) = on(g.0, g.1) { if g.2 >= 100 { app.atlas.blit(cv, 24 * ((g.2 - 100) % 20), 24 * ((g.2 - 100) / 20), x, y, true); } else { art.sprite(&app.atlas, cv, g.2, x, y); } if app.pb_bar && app.viewer_log.first().map_or(false, |r| r[3] as usize == slot) { cv.frame(x, y, TILE, TILE, rgb(255, 255, 255)); } }
    }
    if let Some((r, c, t, cell)) = app.pb_cap.filter(|c| (0..ROWS).contains(&c.0) && (0..COLS).contains(&c.1) && app.explored[side][(c.1 * ROWS + c.0) as usize]) { if let Some((x, y)) = on(r, c) { if (20..=99).contains(&t) { art.tile(&app.atlas, cv, t, x, y); } if !bursting || app.anim.map_or(true, |b| r != b.0 || !(b.1..=b.1 + 1).contains(&c)) { art.sprite(&app.atlas, cv, cell, x, y); } } }
    if let (Some(fs), Some((w, _)), true) = (app.won_fill, &app.panel_hold, app.filled() == 0.0) { let f = app.g.flags[1 - fs]; if let Some((x, y)) = on(f.0, f.1) { art.sprite(&app.atlas, cv, app.fam(app.g.side_of(*w) as usize) + 3, x, y); } } // (he is off the board already)
    if let Some(fs) = app.won_fill { for r in 0..(vr as f32 * app.filled()).ceil() as i32 { for c in 0..vc { art.sprite(&app.atlas, cv, app.fam(fs) + 5, c * TILE, r * TILE); } } }
}
fn record_at(r: &[u8; 10]) -> (i32, i32) { (u16::from_le_bytes([r[6], r[7]]) as i32, u16::from_le_bytes([r[4], r[5]]) as i32) }
/// The square a step's record starts from (a stance change: where he is).
fn step_from(r: &[u8; 10]) -> (i32, i32) { let (row, col) = record_at(r); if (0x46..=0x5C).contains(&r[2]) { let k = r[2] as i32 - 0x46; (row - (k % 10 - 1), col - (k / 10 - 1)) } else { (row, col) } }
/// See `App::pb_place`. `pre`: everybody just before the watching team's turn began (also in the turn file).
fn playback_place(g: &Game, pre: Option<&[Person]>, log: &[[u8; 10]], next: usize, side: usize, i: usize) -> Option<Option<(i32, i32)>> {
    let own = g.side_of(i) as usize == side;
    for (k, q) in log.iter().enumerate().skip(next) {
        let (c, r) = (u16::from_le_bytes([q[4], q[5]]) as i32, u16::from_le_bytes([q[6], q[7]]) as i32);
        if !(0..ROWS).contains(&r) || !(0..COLS).contains(&c) { continue; }
        // his capture is still to come: he stands where it will happen; a captive who will be freed is still in the prison
        // (the last of the freed is the one who freed them: he walks in)
        if own && q[2] as usize == i && matches!(q[0], 4 | 14) || !own && q[2] == 0x44 && q[3] as usize == i && log.get(k + 1).map_or(false, |n| n[2] == 0x44) { return Some(Some((r, c))); }
    }
    // somebody who came back, or arrived in the prison, when the turn changed was not there yet
    let now = g.persons[i].status;
    if (own && now == Status::Free || now == Status::Jailed) && pre.and_then(|p| p.get(i)).map_or(false, |p| p.status != now) { return Some(None); }
    None
}
/// The playback panel (grey, texts from the player's CAPFLAG2.EXE): title, explanation, PLAY / REWIND / CANCEL / HELP with their help lines, and the person last shown.
pub const PB_BUTTONS: [(i32, i32, i32, i32); 4] = [(521, 221, 71, 23), (521, 288, 71, 23), (521, 339, 71, 23), (521, 390, 71, 23)];
fn draw_playback_panel(app: &App, cv: &mut Canvas, begin: bool) {
    let (grey, white, maroon, black, blue) = (rgb(162, 162, 162), rgb(255, 255, 255), rgb(130, 0, 0), rgb(0, 0, 0), rgb(0, 0, 255));
    if begin { cv.rect(480, 0, 1, 480, black); cv.rect(481, 0, 159, 480, grey); } else { cv.rect(481, 149, 159, 331, grey); cv.rect(481, 0, 7, 149, grey); cv.rect(633, 0, 7, 149, grey); }
    if !begin { cv.rect(488, 0, 145, 3, grey); cv.rect(632, 3, 1, 144, grey); cv.rect(481, 147, 159, 2, grey); }
    let a = &app.atlas;
    let m = |id: u16| app.etext.msg(id).unwrap_or_default();
    let ctr = |cv: &mut Canvas, y: i32, s: &str, c: u32| a.gtext(cv, (1120 - a.text_width(s)) / 2, y, s, c);
    if begin { for (k, l) in m(10011).iter().enumerate() { a.gtext(cv, 560 - a.text_width(l) / 2 + if k == 0 { -1 } else { 1 }, 60 + 18 * k as i32, l, white); } }
    for (k, l) in m(10012).iter().enumerate() { a.gtext(cv, 490, 160 + 15 * k as i32, l, black); }
    let labels = m(10010);
    let helps: [Vec<String>; 3] = [m(10013), m(10014), m(10015)];
    for (k, r) in PB_BUTTONS.iter().enumerate() {
        let label = labels.get(k).map(|s| s.as_str()).unwrap_or("");
        let tw = a.text_width(label);
        let lx = (r.2 - tw) / 2 - (k == 1 || k == 2) as i32;
        // the default / last clicked button: a 2 px black ring round a body one pixel smaller on every side, label 1 px lower
        if app.pb_btn == Some(k) || (app.pb_btn.is_none() && k == 0) { online::button_ex(app, cv, (r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), label, 0, true, Some((lx - 1, 4))); }
        else { online::button_ex(app, cv, *r, label, 0, false, Some((lx, (r.3 - 15) / 2))); }
        if k < 3 { for (j, l) in helps[k].iter().enumerate() { ctr(cv, r.1 + 26 + 13 * j as i32, l, maroon); } }
    }
    if let Some((slot, row, col)) = app.pb_last {
        // the colour of the team whose moves these are (the watcher's opponent)
        let c = if app.is_red(1 - app.side().min(1)) { rgb(255, 0, 0) } else { blue };
        a.gtext(cv, 520, 430, &app.name(slot), c);
        a.gtext(cv, 495, 445, &format!("row, col = {row}, {col}"), c);
    }
}

/// The box over the small map while a team is arranged (0x93D9; 0x8C4E while somebody is carried).
fn draw_placement_box(app: &App, cv: &mut Canvas) {
    let (white, slate, grey) = (rgb(255, 255, 255), rgb(69, 81, 89), rgb(162, 162, 162)); let a = &app.atlas;
    for y in 3..147 { for x in 486..634 { cv.buf[y as usize * W + x as usize] = if (x + y) & 1 == 0 { rgb(170, 138, 0) } else { rgb(215, 194, 194) }; } }
    cv.rect(485, 10, 151, 136, slate); cv.rect(487, 12, 149, 134, white); cv.rect(487, 12, 147, 132, grey);
    cv.buf[11 * W + 635] = white; cv.buf[144 * W + 486] = white; cv.buf[145 * W + 485] = white; cv.buf[145 * W + 486] = white; // the corners
    if app.carried().is_some() {
        let yel = rgb(255, 255, 0); a.gtext(cv, 492, 60, "Click left mouse button", yel); a.gtext(cv, 504, 75, "to put person down", yel); return;
    }
    a.gtext(cv, 512, 22, "TEAM PLACEMENT", white); a.gtext(cv, 544, 35, "MODE", white);
    let t = "Done with placement?"; a.gtext(cv, 493 + (143 - a.text_width(t)) / 2, 74, t, rgb(0, 0, 0));
    online::button_ex(app, cv, placement::OK, "OK", 1, true, Some((35, 14)));
    let d = (app.mdown && online::in_rect(placement::OK, app.mpos)) as i32; cv.rect(558, 122 + d, 8, 1, slate);
}

fn draw_eog_panel(app: &App, cv: &mut Canvas) {
    let (grey, white, maroon) = (rgb(162, 162, 162), rgb(255, 255, 255), rgb(130, 0, 0));
    cv.rect(481, 0, 159, 480, grey); cv.rect(480, 0, 1, 480, rgb(0, 0, 0));
    let a = &app.atlas;
    a.gtext(cv, 524, 45, "END OF GAME", white); a.gtext(cv, 547, 63, "MODE", white);
    let c = |cv: &mut Canvas, y: i32, s: &str| a.gtext(cv, 481 + (158 - a.text_width(s)) / 2, y, s, maroon);
    c(cv, 110, "Game is over.  Your"); c(cv, 125, "opponent's flag and"); c(cv, 140, "players are now visible.");
    c(cv, 185, "Done with your review?");
    // (0x17B06: the frame's outer edge is 520..592, 205..250; the O is underlined)
    online::button_ex(app, cv, (522, 207, 69, 42), "OK", 1, true, Some((35, 14)));
    let d = (app.mdown && online::in_rect((522, 207, 69, 42), app.mpos)) as i32;
    cv.rect(556, 235 + d, 8, 1, rgb(170, 138, 0));
    if app.ended.is_some() { online::button(app, cv, online::REVIEW_AGAIN, "Rematch", 0, online::in_rect(online::REVIEW_AGAIN, app.mpos)); }
    let (p1, p2, found) = app.eog_stats;
    let yel = rgb(255, 255, 0); let pc = |cv: &mut Canvas, y: i32, p: i32, rest: &str| { a.gtext(cv, 491, y, &format!("{p}%"), yel); a.gtext(cv, if p == 100 { 531 } else { 520 }, y, rest, maroon); };
    pc(cv, 340, p1, "of opponents"); a.gtext(cv, 490, 355, "side explored by you.", maroon);
    pc(cv, 390, p2, "of your side"); a.gtext(cv, 490, 405, "explored by your", maroon); a.gtext(cv, 490, 420, "opponent and he", maroon);
    a.gtext(cv, 591, 420, if found { "did" } else { "didn't" }, yel); a.gtext(cv, 490, 435, "find your flag.", maroon);
    for (i, s) in ["Persons returning from", "being captured are not", "shown."].iter().enumerate() { a.gtext(cv, 490, 280 + 15 * i as i32, s, maroon); }
}

/// The original's top bar over the first row of the map: the three menus, the turn counter and the pointer and view coordinates.
fn draw_topbar(app: &App, cv: &mut Canvas) {
    let (black, white) = (rgb(0, 0, 0), rgb(255, 255, 255));
    let fw = cv.w as i32 - 160; cv.rect(0, 0, fw, 23, white); cv.rect(0, 23, fw, 1, black);
    let open = app.menu.map(|_| app.menu_id);
    let dim = app.placing.is_some() || ((app.mode == Mode::Playback || app.mode == Mode::Pass) && !app.pb_bar) || (app.mode == Mode::Won && (app.eog == 2 || app.eog == 4)) || help::text_help_open(app) || app.vision_dlg.is_some() || app.vision_on || (app.newgame.is_some() && app.title.is_none());
    for (id, x0, w, label) in [(0u8, 0, 48, "File"), (1, 48, 80, "Commands"), (2, 128, 48, "Help")] {
        let sel = open == Some(id);
        if sel { cv.rect(x0, 0, w, 23, black); }
        let c = if dim { rgb(162, 162, 162) } else if sel { white } else { black };
        menu::tall_text(cv, x0 + 8, 4, label, c);
        cv.rect(x0 + 7, 17, 9, 1, c); // the hot letter (the first) is underlined
    }
    if app.placing.is_none() { menu::tall_text(cv, 193, 4, &format!("TURN {}", app.turn), if app.side() == 0 { rgb(255, 0, 0) } else { rgb(0, 0, 255) }); }
    if app.mode == Mode::Pass { return; }
    if let Some(p) = app.tile_under() { app.mtile.set(p); }
    let (mr, mc) = if app.mtile.get() == (0, 0) { app.scroll } else { app.mtile.get() };
    if app.demo.is_none() { menu::tall_text(cv, 266, 4, &format!("Mouse {},{}", mr, mc), rgb(0, 125, 0)); } // (the original's demo has no pointer)
    menu::tall_text(cv, 374, 4, &format!("Screen {},{}", app.scroll.0 + 1, app.scroll.1), rgb(170, 138, 0));
}

/// One stance button at (bx, by), 30x31 px, as the original draws it: raised (white top/left bevel, slate bottom/right) or pressed (black frame, slate inner edge).
fn stance_button(cv: &mut Canvas, bx: i32, by: i32, pressed: bool) {
    let (black, white, slate, gray) = (rgb(0, 0, 0), rgb(255, 255, 255), rgb(69, 81, 89), rgb(162, 162, 162));
    if !pressed {
        cv.rect(bx + 1, by, 28, 1, black); cv.rect(bx + 1, by + 30, 28, 1, black);
        cv.rect(bx, by + 1, 1, 29, black); cv.rect(bx + 29, by + 1, 1, 29, black);
        cv.rect(bx + 1, by + 1, 28, 29, gray);
        cv.rect(bx + 1, by + 1, 28, 1, white); cv.rect(bx + 1, by + 2, 27, 1, white);
        cv.rect(bx + 1, by + 1, 1, 28, white); cv.rect(bx + 2, by + 1, 1, 27, white);
        cv.rect(bx + 2, by + 28, 27, 1, slate); cv.rect(bx + 1, by + 29, 28, 1, slate);
        cv.rect(bx + 28, by + 2, 1, 28, slate); cv.rect(bx + 27, by + 3, 1, 25, slate);
    } else {
        cv.rect(bx + 1, by, 28, 1, black); cv.rect(bx, by + 1, 30, 1, black);
        cv.rect(bx, by + 2, 2, 27, black); cv.rect(bx + 28, by + 2, 2, 27, black);
        cv.rect(bx, by + 29, 30, 1, black); cv.rect(bx + 1, by + 30, 28, 1, black);
        cv.rect(bx + 2, by + 2, 26, 1, slate); cv.rect(bx + 2, by + 2, 1, 27, slate);
        cv.rect(bx + 3, by + 3, 25, 26, gray);
    }
}

/// The original's 160 px side panel: minimap, person card, stance buttons, roster.
fn draw_panel(app: &App, cv: &mut Canvas, _filter: Filter, _integer: bool) {
    let mut icons = modern::Board::icons(app.opts.modern_graphics);
    let side = app.side();
    let (team_c, white, black) = (if app.is_red(side) { rgb(255, 0, 0) } else { rgb(0, 0, 255) }, rgb(255, 255, 255), rgb(0, 0, 0));
    let pink = rgb(215, 194, 194); let slate = rgb(69, 81, 89); let gold = rgb(170, 138, 0);
    for (y, row) in cv.buf.chunks_exact_mut(W).take(H).enumerate() { let (a, b) = if y & 1 == 0 { (gold, pink) } else { (pink, gold) }; for p in row[480..].chunks_exact_mut(2) { p[0] = a; p[1] = b; } }
    for y in 0..H as i32 { cv.buf[y as usize * W + 480] = black; } // the black edge between map and panel
    // minimap: a black frame round a 142 x 142 window of the map, two pixels a tile, centred on the selected person; unexplored ground is black
    cv.rect(488, 3, 144, 144, black);
    let (mx, my, mw, mh) = (489, 4, 142, 142);
    let pbm = app.mode == Mode::Playback && app.demo.is_none();
    let (wr, wc) = app.small_map_at(); let n = app.mini(); let z = |t: i32| (t * mw).div_euclid(n); let ds = (mw / n).max(3);
    let px = |i: u8| app.atlas.pal[i as usize];
    // every square is a pattern of 2 x 2 dots: at the original's 71 squares one dot is one pixel, else the nearest one
    for y in 0..mh { for x in 0..mw {
        let (hy, hx) = (y * 2 * n / mh, x * 2 * n / mw); let (r, c) = (wr + hy / 2, wc + hx / 2);
        let i = if r < 0 || c < 0 || r >= ROWS || c >= COLS { app.atlas.water } else if !app.ground(side)[(c * ROWS + r) as usize] { 0 } else { app.atlas.mini_pattern(app.shown_tile(r, c))[(hy % 2 * 2 + hx % 2) as usize] };
        cv.buf[(my + y) as usize * W + (mx + x) as usize] = px(i);
    } }
    // the view: a white frame (the original inverts what is under it, palette index XOR 15)
    let (bx, by) = (mx + z(app.scroll.1 - wc) - 1, my + z(app.scroll.0 - wr) + 1);
    let dot = |cv: &mut Canvas, x: i32, y: i32| if x >= mx - 1 && y >= my - 1 && x < mx + mw + 1 && y < my + mh + 1 { cv.buf[y as usize * W + x as usize] = white; };
    if !app.vision_on { // (Vision Mode's small map has no frame)
        let (fw, fh) = (z(app.view.1) + 2, z(app.view.0));
        for x in bx..bx + fw { dot(cv, x, by); dot(cv, x, by + fh - 1); }
        for y in by + 1..by + fh - 1 { dot(cv, bx, y); dot(cv, bx + fw - 1, y); }
    }
    let mm = |r: i32, c: i32| (mx + z(c - wc), my + z(r - wr));
    for fs in 0..2usize { let (fr, fc) = app.g.flags[fs]; if (fs == side && !pbm) || ((0..ROWS).contains(&fr) && (0..COLS).contains(&fc) && app.explored[side][(fc * ROWS + fr) as usize]) {
        let (x, y) = mm(fr, fc);
        if x >= mx && y >= my && x < mx + mw - 2 && y < my + mh - 2 { cv.rect(x, y, ds.min(mx + mw - 2 - x), ds.min(my + mh - 2 - y), rgb(255, 255, 0)); }
    } }
    // the jails: a yellow frame of 13 x 13 px (six squares)
    for (r, c) in app.jails_on_maps(side) { let (x, y) = mm(r, c); let q = z(6); for k in 0..=q { for (px_, py_) in [(x + k, y), (x + k, y + q), (x, y + k), (x + q, y + k)] { if px_ >= mx && py_ >= my && px_ < mx + mw && py_ < my + mh { cv.rect(px_, py_, 1, 1, px(14)); } } } }
    let foe_c = if app.is_red(side) { rgb(0, 0, 255) } else { rgb(255, 0, 0) };
    // (playback marks the logged people in their own team's colour)
    // playback: an opponent the team once saw is marked by a hollow ring where it was last seen (the saved pair at +4/+6), unless the log shows it
    if pbm { if let Some(b) = &app.base { for i in 0..48usize { if app.g.side_of(i) as usize == side { continue; }
        let q = &b.persons[i]; let (lr, lc) = (u16::from_le_bytes([q[4], q[5]]) as i32, u16::from_le_bytes([q[6], q[7]]) as i32);
        if lr <= 0 || lc <= 0 || lr >= ROWS || lc >= COLS { continue; }
        if app.viewer_log.iter().any(|r| r[3] as usize == i || (r[2] < 50 && r[2] as usize == i)) { continue; }
        let (x, y) = mm(lr, lc);
        if x - 1 >= mx && y - 1 >= my && x + 4 < mx + mw && y + 4 < my + mh { let red = rgb(255, 0, 0); cv.rect(x - 1, y - 1, 5, 1, red); cv.rect(x - 1, y + 3, 5, 1, red); cv.rect(x - 1, y, 1, 3, red); cv.rect(x + 3, y, 1, 3, red); }
    } } }
    if pbm { for g in app.pb_trail.iter() { let (x, y) = mm(g.0, g.1); if x >= mx && y >= my && x < mx + mw - 2 && y < my + mh - 2 { cv.rect(x, y, ds.min(mx + mw - 2 - x), ds.min(my + mh - 2 - y), foe_c); } }
        for (i, g) in app.ghosts.iter().enumerate().filter_map(|(i, g)| g.as_ref().map(|g| (i, g))).filter(|(_, g)| app.explored[side][(g.1 * ROWS + g.0) as usize]) { let (x, y) = mm(g.0, g.1); if x >= mx && y >= my && x < mx + mw - 2 && y < my + mh - 2 { cv.rect(x, y, ds.min(mx + mw - 2 - x), ds.min(my + mh - 2 - y), if i < app.g.persons.len() && app.g.side_of(i) as usize == side { team_c } else { foe_c }); } }
        if let Some((r, c)) = app.pb_last.map(|l| (l.1, l.2)).or(app.pb_focus) { let (x, y) = mm(r, c); if x >= mx && y >= my && x < mx + mw - 2 && y < my + mh - 2 { cv.rect(x, y, ds.min(mx + mw - 2 - x), ds.min(my + mh - 2 - y), white); } } }
    for d in if pbm { vec![] } else if app.reviewing() { app.drawn_enemies() } else { app.visible_enemies() } { let p = &app.g.persons[d]; let (x, y) = mm(p.row, p.col);
        if x >= mx && y >= my && x < mx + mw - 2 && y < my + mh - 2 { cv.rect(x, y, ds.min(mx + mw - 2 - x), ds.min(my + mh - 2 - y), foe_c); } }
    for i in app.mine().collect::<Vec<_>>() { let p = &app.g.persons[i];
        let Some(at) = app.pb_place(i).map_or((p.status == Status::Free).then_some((p.row, p.col)), |q| q.map(|q| (q.0, q.1))) else { continue };
        if !pbm || ((0..ROWS).contains(&at.0) && (0..COLS).contains(&at.1) && app.explored[side][(at.1 * ROWS + at.0) as usize]) {
        let (x, y) = mm(at.0, at.1);
        if x >= mx && y >= my && x < mx + mw - 2 && y < my + mh - 2 { if pbm { for dy in 0..ds.min(my + mh - 2 - y) { for dx in 0..ds.min(mx + mw - 2 - x) { let i = (y + dy) as usize * W + (x + dx) as usize; // where the view frame lies under the dot the original shows grey
            cv.buf[i] = if cv.buf[i] == rgb(130, 0, 0) { rgb(69, 81, 89) } else { team_c }; } } } else { cv.rect(x, y, ds.min(mx + mw - 2 - x), ds.min(my + mh - 2 - y), if i == app.sel { white } else { team_c }); } }
    } }
    // person card: a sunken box (slate top/left, white bottom/right)
    cv.rect(485, 150, 151, 1, slate); cv.rect(485, 151, 150, 1, slate); cv.rect(485, 150, 2, 73, slate); cv.rect(487, 152, 147, 70, pink);
    cv.rect(486, 222, 150, 1, white); cv.rect(485, 223, 151, 1, white); cv.rect(634, 152, 1, 72, white); cv.rect(635, 151, 1, 73, white);
    let p = match &app.panel_hold { Some((i, hp)) if *i == app.sel => hp, _ => &app.g.persons[app.sel] };
    app.atlas.gtext(cv, 494, 152, &app.name(app.sel), team_c);
    icons.sprite(&app.atlas, cv, app.cell(app.sel), 488, 167);
    let full = ctf_rules::base_speed_rs(app.g.opts.shareware, p.attrs.movement) * app.g.opts.move_pct[app.g.side_of(app.sel) as usize] / 100;
    menu::tall_text(cv, 491, 191, &format!("{:>2}", p.mp), if p.mp < full { gold } else { black });
    let bars = [(p.attrs.agility, rgb(255, 0, 0), "A"), (p.attrs.movement, rgb(255, 255, 0), "M"), (p.attrs.stealth, rgb(130, 0, 0), "S"), (p.attrs.vision, rgb(255, 223, 190), "V")];
    for ty in [167, 176, 185] { cv.rect(519, ty, 4, 1, black); }
    for (k, (lv, c, l)) in bars.iter().enumerate() {
        let h = 1 + 9 * (*lv as i32 + 1); let x = 524 + k as i32 * 12;
        cv.rect(x, 195 - h, 3, h, *c);
        let w = app.atlas.text_width(l); app.atlas.gtext(cv, x + 2 - w / 2, 195, l, *c);
    }
    let cls = |r: i32, c: i32| step_cost_rs(app.g.opts.shareware, p.stance, move_class(app.g.tile(r, c)));
    let dirs = [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 0), (0, 1), (1, -1), (1, 0), (1, 1)];
    for (k, (dr, dc)) in dirs.iter().enumerate() {
        let (cx, cy) = ([581, 602, 625][k % 3], [152, 174, 194][k / 3]);
        if k == 4 {
            cv.rect(592, 168, 24, 24, black);
            // a person standing on another one (rules >= 3): the original shows the tile it recorded when it stepped there (person[13]), which is the other person's marker cell
            let other = if app.g.opts.rules >= 3 && app.g.persons[app.sel].status == Status::Free { (0..app.g.persons.len()).find(|&o| o != app.sel && app.g.persons[o].status == Status::Free && app.g.persons[o].row == p.row && app.g.persons[o].col == p.col) } else { None };
            if (20..=99).contains(&app.g.tile(p.row, p.col)) { icons.tile(&app.atlas, cv, app.g.tile(p.row, p.col), 592, 168); }
            if let Some(o) = other { icons.sprite(&app.atlas, cv, app.cell(o), 592, 168); }
            cv.frame(592, 168, 24, 24, black);
            continue;
        }
        let v = cls(p.row + dr, p.col + dc);
        menu::tall_text(cv, cx, cy, &if v > 9 { String::new() } else { v.to_string() }, white);
    }
    if !off_board(p) { app.atlas.gtext(cv, 498, 207, &format!("row {}, column {}", p.row, p.col), rgb(0, 125, 0)); }
    // stance buttons
    for k in 0..4usize {
        let x = 493 + k as i32 * 35;
        let sel = p.stance as usize == [2, 1, 0, 3][k];
        stance_button(cv, x, 226, sel);
        let d = if sel { 1 } else { 0 };
        icons.sprite(&app.atlas, cv, app.fam(side) + [2usize, 1, 0, 3][k], x + 3 + d, 226 + 3 + d);
    }
    // roster: a sunken box too; each person is a letter with four attribute bars, a sprite and the movement points
    cv.rect(485, 258, 150, 1, slate); cv.rect(485, 259, 149, 1, slate); cv.rect(634, 259, 1, 1, white); let rb = if app.six() { 375 } else { 430 }; cv.rect(485, 258, 2, rb - 258, slate); cv.rect(487, 260, 146, rb - 261, pink);
    cv.rect(486, rb - 1, 149, 1, white); cv.rect(485, rb, 150, 1, white); cv.rect(633, 260, 2, rb - 260, white);
    let present = app.roster_count();
    let pitch = app.roster_pitch();
    for (k, i) in app.mine().filter(|&i| app.g.persons[i].status != Status::Absent).enumerate() {
        let q = match &app.panel_hold { Some((h, hp)) if *h == i => hp, _ => &app.g.persons[i] };
        let (x, y) = (488 + (k as i32 % 6) * 24, 260 + (k as i32 / 6) * pitch);
        menu::tall_text(cv, x + 1, y, &app.letter(i), team_c);
        let a = q.attrs; let bh = |v: u8| [3, 7, 12][(v as usize).min(2)];
        for (j, (v, c)) in [(a.agility, rgb(255, 0, 0)), (a.movement, rgb(255, 255, 0)), (a.stealth, rgb(130, 0, 0)), (a.vision, rgb(255, 223, 190))].iter().enumerate() { cv.rect(x + 10 + j as i32 * 3, y + 12 - bh(*v), 3, bh(*v), *c); }
        if q.status == Status::Free { icons.sprite(&app.atlas, cv, app.cell(i), x, y + 15); }
       
        // on the way home: the cheering cell, as the original's prison games have it (file 0x1AC70); its games without prison show the bars here, the
        // remake shows the cheering cell there too, by choice
        else if matches!(q.status, Status::Returning { .. }) && (app.g.opts.rules >= 2 || app.g.opts.prison) { let (sx, sy) = if app.is_red(side) { (288, 144) } else { (192, 120) }; app.atlas.blit_rect(cv, sx, sy, 24, 24, x, y + 15, app.atlas.pal[0]); }
        else { icons.sprite(&app.atlas, cv, app.fam(side) + 4, x, y + 15); }
        if i == app.sel { cv.frame(x, y + 15, 24, 24, white); }
        // large teams use short cards without the movement points (they are on the person card above)
        if present <= 18 { let mpv = if q.status == Status::Free { q.mp } else { 0 }; let fullq = ctf_rules::base_speed_rs(app.g.opts.shareware, q.attrs.movement) * app.g.opts.move_pct[app.g.side_of(i) as usize] / 100; menu::tall_text(cv, x + 3, y + 39, &format!("{:>2}", mpv), if app.g.opts.rules < 2 { if mpv < fullq { gold } else { black } } else if mpv == fullq { black } else if mpv == 0 { rgb(255, 223, 190) } else { gold }); }
    }
    if let Some(b) = app.chat_btn() { online::button_ex(app, cv, b, &app.chat_label(), 0, false, None); }
    if app.six() {
        for (k, l) in ["End Turn", "Map", "Next", "Help", "Prev", "Vision"].iter().enumerate() { online::button_ex(app, cv, SIX(k), l, 0, false, Some(((72 - app.atlas.text_width(l)) / 2 - 1, 4))); }
        if app.opts.modern { let n = app.movers_left(); let s = match n { 0 => "nobody can move".to_string(), 1 => "1 can still move".into(), n => format!("{n} can still move") }; app.atlas.gtext(cv, 485 + (150 - app.atlas.text_width(&s)) / 2, 464, &s, black); }
    }
    if let Some(b) = app.end_btn() {
        let n = app.movers_left();
        online::button_ex(app, cv, b, "End Turn", 0, n == 0, None);
        let s = match n { 0 => "nobody can move".to_string(), 1 => "1 can still move".into(), n => format!("{n} can still move") };
        app.atlas.gtext(cv, 485 + (150 - app.atlas.text_width(&s)) / 2, 463, &s, black);
    }
}

#[allow(non_snake_case)] fn SIX(k: usize) -> (i32, i32, i32, i32) { (487 + (k as i32 % 2) * 78, 381 + (k as i32 / 2) * 30, 71, 23) }

/// The "movement position" box beside the selected person.
fn draw_move_box(app: &App, cv: &mut Canvas) {
    let mut icons = modern::Board::icons(app.opts.modern_graphics);
    if app.move_dlg && app.popup.is_none() {
        let (x, y) = app.move_box();
        let name = app.name(app.sel);
        let (title_id, btn_id) = match app.move_kind { 1 => (10034, 10030), 3 => (10035, 10031), _ => (10033, 10032) };
        let title = app.etext.msg(title_id).map(|l| exetext::fill(&l, &[name])).and_then(|l| l.into_iter().next()).unwrap_or_default();
        let btn = app.etext.msg(btn_id).unwrap_or_else(|| vec![String::new(); 2]);
        online::dialog_ex(app, cv, x, y, 238, 86, &title, (0, 1));
        let (st, next, prev) = app.move_rects();
        let p = &app.g.persons[app.sel];
        for (k, r) in st.iter().enumerate() {
            let sel = p.stance as usize == [2, 1, 0, 3][k];
            stance_button(cv, r.0, r.1, sel);
            let d = if sel { 1 } else { 0 };
            icons.sprite(&app.atlas, cv, app.fam(app.side()) + [2usize, 1, 0, 3][k], r.0 + 3 + d, r.1 + 3 + d);
        }
        online::button_ex(app, cv, next, &btn[0], 0, false, None); online::button_ex(app, cv, prev, &btn[1], 0, false, None);
    }
}

/// Everything that opens over the board: message boxes, dialogs and menus.
fn draw_boxes(app: &App, cv: &mut Canvas, wide: bool) {
    // a message line over the bottom of the map only while a message is fresh (the original shows none: its news comes as pop-ups)
    { let n = app.msgs.len(); if app.msg_at.get().0 != n { app.msg_at.set((n, std::time::Instant::now())); } }
    if let Some((a, d)) = app.confirm {
        let lines = vec!["The probability of capturing your".to_string(), format!("opponent is {}%.  Go ahead and try?", app.capture_odds(a, d))];
        online::message_box(app, cv, "Probability", &lines, &[("OK", 1), ("NO", 2)]);
    }
    if !wide { draw_move_box(app, cv); }
    if app.letter_ask && app.popup.is_none() { if let Some(l) = app.etext.msg(10042) { callout_frame(app, cv, &l[0]); } }
    draw_callout(app, cv);
    if let Some((t, l)) = app.popup.as_ref().filter(|_| !app.filling()) { if app.end_box() { online::end_box(app, cv, t, l); } else { online::message_box(app, cv, t, l, &[("OK", 1)]); } if let Some((co, ct)) = &app.popup_co { if ct == t { callout::draw(cv, *co); if matches!(*co, 319 | 505 | 506 | 507) { app.atlas.sprite(cv, app.fam(app.side()), 210, 132); } } } }
    if app.end_ask { menu::draw_end_ask(app, cv); }
    if app.pb_ask != 0 { online::message_box(app, cv, &app.etext.msg(if app.pb_ask == 1 { 10003 } else { 10001 }).and_then(|v| v.into_iter().next()).unwrap_or_default(), &[], &[("OK", 1), ("NO", 2)]); }
    options::draw_options(app, cv); sound::draw_sound_dialog(app, cv); if !wide { vision::draw_panel_text(app, cv); } vision::draw_dialog(app, cv);
    dialogs::draw_gmap(app, cv);
    dialogs::draw_settings(app, cv);
    newgame::draw_new_game(app, cv);
    help::draw_help(app, cv);
    if app.newgame.is_some() || app.help.is_some() { if let Some((t, l)) = &app.popup { online::message_box(app, cv, t, l, &[("OK", 1)]); } }
    if app.popup.is_none() { scores::draw_scores(app, cv); }
    if let Some(s) = app.menu.filter(|_| !wide) { menu::draw_menu(app, cv, s); }
    filedlg::draw(app, cv);
    update::draw(app, cv);
    demo::draw(app, cv);
    if app.sys.is_none() { tips::draw(app, cv); }
}

/// The original's callout box (0x1BAF9): a 281 x 61 frame at (130, 130) with the text centred in a sunken panel.
/// The message box of the original's start-up (OPTIONS.FLG unreadable / out of date, 0x168F3), measured in a raw DOSBox Staging capture: it is drawn before the game's
/// own colours and fonts are loaded, so it is made of the sixteen default colours (white, cyan, light green, brown dither, black) and carries no text and no tick.
/// 281 x 102 at (130, 130); the title bar and the OK button are plain bevels.
pub fn boot_box_frame(cv: &mut Canvas) {
    const K: u32 = 0xFF_00_00_00; const W_: u32 = 0xFF_FF_FF_FF; const C: u32 = 0xFF_00_AA_AA; const G: u32 = 0xFF_55_FF_55; const B: u32 = 0xFF_AA_55_00;
    let mut px = |x: i32, y: i32, c: u32| { cv.buf[y as usize * W + x as usize] = c; };
    for dy in 0..102i32 { for dx in 0..281i32 {
        let c = match dy {
            0 => W_,
            1 => if dx <= 279 { W_ } else { C },
            2..=26 => if dx < 2 { W_ } else if dx >= 279 { C } else { G },
            27 => if dx == 0 { W_ } else { C },
            28 => C,
            _ => if dx == 0 || dx == 280 { K } else if (dx + dy) & 1 == 0 { B } else { G },
        };
        px(130 + dx, 130 + dy, c);
    } }
    // the OK button (x 231..=303, y 172..=217)
    for y in 172..=217i32 { for x in 231..=303i32 {
        let c = match y {
            172 | 217 => if (232..=302).contains(&x) { Some(K) } else { None },
            173 | 216 => Some(K),
            _ => if x <= 232 || x >= 302 { Some(K) } else {
                Some(match y {
                    174 => W_,
                    175 => if x == 301 { C } else { W_ },
                    176..=213 => if x <= 234 { W_ } else if x >= 300 { C } else { G },
                    214 => if x == 233 { W_ } else { C },
                    _ => C,
                })
            }
        };
        if let Some(c) = c { px(x, y, c); }
    } }
}

/// The progress marks of the two callouts (file 0x1F228 and the new-game set-up): "Computer Moving" adds a 10 x 3 px red stroke every so often, bottom up, at x 330 (ten
/// of them); "Please wait" has a black-framed 6 x 20 px thermometer at x 350..357 that fills from the bottom. Here both run over the time the box is held.
fn callout_progress(cv: &mut Canvas, id: u16, elapsed: std::time::Duration) {
    const RED: u32 = 0xFF_FF_00_00; const K: u32 = 0xFF_00_00_00;
    let frac = (elapsed.as_millis() as f64 / callout_min(id).as_millis() as f64).clamp(0.0, 1.0);
    if id == 10040 {
        let steps = ((frac * 9.0) as i32).min(8); // (eight strokes fill the sunken panel, y 148..172; ten ran over its edge)
        for k in 0..steps { cv.rect(330, 169 - 3 * k, 10, 3, RED); }
    } else if id == 10041 {
        cv.rect(350, 149, 8, 1, K); cv.rect(350, 170, 8, 1, K); cv.rect(350, 149, 1, 22, K); cv.rect(357, 149, 1, 22, K);
        let h = (frac * 20.0) as i32;
        if h > 0 { cv.rect(351, 170 - h, 6, h, RED); }
    }
}

/// The callout on screen, if any (also over the title picture, where a new game is set up).
fn draw_callout(app: &App, cv: &mut Canvas) { if let Some(id) = app.callout_box { if let Some(l) = app.etext.msg(id) { callout_frame(app, cv, &l[0]); callout_progress(cv, id, app.callout_since.elapsed()); } } }
fn callout_frame(app: &App, cv: &mut Canvas, s: &str) {
    cv.rect(130, 130, 281, 61, 0xFF_00_00_00);
    for yy in 131..190 { for xx in 131..410 { cv.buf[yy as usize * W + xx as usize] = if (xx + yy) & 1 == 0 { 0xFF_AA_8A_00 } else { online::PINK }; } }
    cv.rect(145, 145, 251, 31, online::PINK); online::bevel(cv, 145, 145, 251, 31, false);
    app.atlas.gtext(cv, 145 + (251 - app.atlas.text_width(s)) / 2, 153, s, online::MAROON);
}

/// The original's wording for whose turn it is (side 0 holds the red people Abe, Bob ... and moves first).
pub fn turn_text(side: usize) -> String { format!("{} team's turn", if side == 0 { "Red" } else { "Blue" }) }

fn rec_at(t: &serde_json::Value, turn_idx: usize, i: usize) -> (i32, i32) {
    let h = t["log"][turn_idx]["persons"][i].as_str().unwrap();
    let b: Vec<u8> = (0..h.len() / 2).map(|j| u8::from_str_radix(&h[2 * j..2 * j + 2], 16).unwrap()).collect();
    (u16::from_le_bytes([b[0], b[1]]) as i32, u16::from_le_bytes([b[2], b[3]]) as i32)
}

fn load_pair_table(dir: &str) -> Option<mapcodec::Table> {
    let exe = std::fs::read(crate::gamefiles::exe_path(dir)).ok()?;
    mapcodec::Table::from_unpacked_module(&lzexe::unpack(&exe).ok()?).ok().map(|t| gamefiles::map_table(dir, t))
}

/// A refused file as one error string: title, then the dialog lines, separated by newlines.
fn parse_error(e: ctf_formats::save::Error) -> String {
    match e.version_dialog() { Some((t, l)) => format!("{t}\n{}", l.join("\n")), None => format!("parse: {e:?}") }
}

fn load_terrain(dir: &str, map: &str) -> Result<Vec<u8>, String> { load_terrain_from(dir, dir, map) }
/// The map `map` of the folder `from`, read with the tables of the game in `dir`.
fn load_terrain_from(dir: &str, from: &str, map: &str) -> Result<Vec<u8>, String> {
    let exe = std::fs::read(crate::gamefiles::exe_path(dir)).map_err(|e| format!("CAPFLAG2.EXE not found in {dir}: {e}"))?;
    let module = lzexe::unpack(&exe).map_err(|e| format!("cannot unpack CAPFLAG2.EXE: {e:?}"))?;
    let table = mapcodec::Table::from_unpacked_module(&module).map_err(|e| format!("map table: {e:?}"))?;
    if map.eq_ignore_ascii_case(gamefiles::BUILTIN_MAP) {
        // the shareware game's one map is inside its picture archive, as a layer after one version byte
        let bin = std::fs::read(gamefiles::bin_path(dir)).map_err(|e| format!("{}: {e}", gamefiles::BUILTIN_MAP))?;
        let fld = ctf_formats::bin::extract(&bin, "CAPTURE.FLD").map_err(|e| format!("CAPTURE.FLD: {e:?}"))?;
        return mapcodec::decode_layer(fld, 1, &table).map(|(l, _)| l).map_err(|e| format!("BAD: decode {map}: {e:?}"));
    }
    // (a folder unpacked on Linux can have its names in small letters)
    let name = if std::path::Path::new(from).join(map).exists() { map.to_string() } else { newgame::maps_in(from).into_iter().find(|m| m.eq_ignore_ascii_case(map)).unwrap_or_else(|| map.to_string()) };
    let data = std::fs::read(std::path::Path::new(from).join(name)).map_err(|e| format!("{map}: {e}"))?;
    // the original's messages 101 (first byte is not its map version) and 113 (the 10000 squares do not decode cleanly) are told apart by the prefix
    mapcodec::decode_map(&data, &gamefiles::map_table(dir, table)).map_err(|e| if matches!(e, mapcodec::Error::BadMagic(_)) { format!("OLD: decode {map}: {e:?}") } else { format!("BAD: decode {map}: {e:?}") })
}

/// A game loaded from the original's .MD2/.SV2 file: the engine state plus what each side has already uncovered.
struct Loaded { pre_turn: Option<Vec<Person>>, turn: u16, game: Game, explored: [Vec<bool>; 2], flag_seen: [bool; 2], base: ctf_formats::save::Save, views: [Option<Vec<u8>>; 2], map_name: String, flag_notices: Vec<u32>, cheat: bool }

fn load_save(dir: &str, file: &str) -> Result<Loaded, String> {
    let path = if std::path::Path::new(file).exists() { file.to_string() } else { format!("{dir}/{file}") };
    let data = std::fs::read(&path).map_err(|e| format!("{path}: {e}"))?;
    let own = std::path::Path::new(&path).parent().map(|p| p.to_string_lossy().into_owned()).filter(|p| !p.is_empty());
    load_save_bytes(dir, own.as_deref(), &data, file.to_ascii_lowercase().ends_with(".md2"))
}

/// Build the engine state from the bytes of a turn file (`is_turn_file`) or saved game.
/// Its map comes from the game folder, the save's own folder (`own`) or a folder maps were played from.
fn load_save_bytes(dir: &str, own: Option<&str>, data: &[u8], is_turn_file: bool) -> Result<Loaded, String> {
    let mut dirs: Vec<String> = own.map(String::from).into_iter().collect(); dirs.extend(newgame::map_folders());
    let terrain = find_save_map(dir, &dirs, data);
    load_save_with(dir, data, is_turn_file, terrain, None)
}

/// The map a saved game was played on. The file only has the map's name, so among several of that name the one that fits the ground the
/// two sides have uncovered best is taken (the game folder's when they fit alike). None: only the game folder is left to try.
fn find_save_map(dir: &str, more: &[String], data: &[u8]) -> Option<Vec<u8>> {
    let core = ctf_formats::save::parse_core(data).ok()?;
    let name = core.info.map_name.clone();
    if name.eq_ignore_ascii_case(gamefiles::BUILTIN_MAP) { return None; }
    let mut cands: Vec<Vec<u8>> = vec![];
    // (the file keeps 19 letters of the name)
    for d in std::iter::once(dir).chain(more.iter().map(|s| s.as_str())) {
        if let Some(f) = newgame::maps_in(d).into_iter().find(|f| f.eq_ignore_ascii_case(&name) || name.len() == 19 && f.to_ascii_lowercase().starts_with(&name.to_ascii_lowercase())) { if let Ok(t) = load_terrain_from(dir, d, &f) { if !cands.contains(&t) { cands.push(t); } } }
    }
    if cands.len() < 2 { return cands.pop(); }
    let module = lzexe::unpack(&std::fs::read(gamefiles::exe_path(dir)).ok()?).ok()?;
    let sv = ctf_formats::save::parse(data, &gamefiles::map_table(dir, mapcodec::Table::from_unpacked_module(&module).ok()?)).ok()?;
    cands.into_iter().min_by_key(|t| off_map(&sv, t)) // (the first of equals)
}
/// How many uncovered squares of a save do not show this map's ground.
fn off_map(sv: &ctf_formats::save::Save, t: &[u8]) -> usize { [&sv.layer_a, &sv.layer_b].iter().map(|l| l.iter().zip(t).filter(|(a, b)| **a != 72 && a != b).count()).sum() }

/// `terrain`/`opts` come from the server for online games (the map is then not needed in the game folder).
fn load_save_with(dir: &str, data: &[u8], is_turn_file: bool, terrain: Option<Vec<u8>>, opts: Option<Options>) -> Result<Loaded, String> {
    use ctf_formats::save;
    let exe = std::fs::read(crate::gamefiles::exe_path(dir)).map_err(|e| format!("CAPFLAG2.EXE: {e}"))?;
    let module = lzexe::unpack(&exe).map_err(|e| format!("unpack: {e:?}"))?;
    let table = mapcodec::Table::from_unpacked_module(&module).map_err(|e| format!("table: {e:?}"))?;
    let mut sv = save::parse(data, &gamefiles::map_table(dir, table.clone())).map_err(parse_error)?;
    let core = save::parse_core(data).map_err(parse_error)?;
    let map_name = core.info.map_name.clone();
    let terrain = match terrain {
        Some(t) => t,
        None => {
            let find = |n: &str| std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).find(|f| f.eq_ignore_ascii_case(n));
            let builtin = map_name.eq_ignore_ascii_case(gamefiles::BUILTIN_MAP) && gamefiles::is_shareware(dir);
            let map_file = if builtin { Some(gamefiles::BUILTIN_MAP.to_string()) } else { find(&map_name) }.ok_or(format!("map {map_name} not found in {dir}"))?;
            load_terrain(dir, &map_file)?
        }
    };
    // saves of the shareware folder up to 0.9.41 were packed with the shareware's own pairs
    if gamefiles::is_shareware(dir) { if let Ok(old) = save::parse(data, &table) { if off_map(&old, &terrain) < off_map(&sv, &terrain) { sv = old; } } }
    // the file has no word for the rule set: a local game goes by the shareware's numbers with the shareware's files, and with its map and people
    let sw = gamefiles::is_shareware(dir) || map_name.eq_ignore_ascii_case(gamefiles::BUILTIN_MAP) && ctf_verify::has_shareware_people(&core);
    let l = if opts.is_some() { ctf_verify::load(&core, terrain, is_turn_file, opts) } else { ctf_verify::load_local(&core, terrain, is_turn_file, sw) };
    let (game, turn, pre_turn, flag_notices, cheat) = (l.game, l.turn, l.pre_turn, l.flag_notices, l.cheat);
    // each side's uncovered cells: layer A / B, 72 = black. Pick the order so the mover's people stand on uncovered ground.
    let seen = |l: &Vec<u8>| -> Vec<bool> { l.iter().map(|&v| v != 72).collect() };
    let (la, lb) = (seen(&sv.layer_a), seen(&sv.layer_b));
    let mover = game.side as usize * PER_SIDE;
    let score = |l: &Vec<bool>| (mover..mover + PER_SIDE).filter(|&i| { let p = &game.persons[i]; p.row < ROWS && p.col < COLS && l[(p.col * ROWS + p.row) as usize] }).count();
    // swap: layer A belongs to side 1
    // (everybody of the mover may stand on ground both sides know: then the file's own word counts, layer A is the view of the side it names. A guess here once gave a player the opponent's map.)
    let a_is_mover = match score(&la).cmp(&score(&lb)) { std::cmp::Ordering::Equal => (core.info.side & 1) as u8 == game.side, o => o.is_gt() };
    let swap = a_is_mover == (game.side == 1);
    let explored = if swap { [lb, la] } else { [la, lb] };
    let views = if swap { [Some(sv.layer_b.clone()), Some(sv.layer_a.clone())] } else { [Some(sv.layer_a.clone()), Some(sv.layer_b.clone())] };
    // the file's flag-seen words (mid[6], mid[7]); files written by earlier builds never set them, so also count a flag the opponent's uncovered map shows
    let flag_seen = [0usize, 1].map(|s| { let f = game.flags[s]; sv.mid[6 + s] != 0 || explored[1 - s][(f.1 * ROWS + f.0) as usize] });
    Ok(Loaded { pre_turn, turn, game, explored, flag_seen, base: sv, views, map_name, flag_notices, cheat })
}

/// Shift held this frame (read by the name entry, which keeps the case that was typed).
static SHIFT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The character a key types into a text field on a US keyboard (the original's name entry accepts every printable ASCII character).
fn typed_char(k: Key, shift: bool) -> Option<char> {
    let i = k as usize;
    if (Key::A as usize..=Key::Z as usize).contains(&i) { let c = (b'a' + (i - Key::A as usize) as u8) as char; return Some(if shift { c.to_ascii_uppercase() } else { c }); }
    if (Key::Key0 as usize..=Key::Key9 as usize).contains(&i) { let d = i - Key::Key0 as usize; return Some(if shift { ")!@#$%^&*(".chars().nth(d).unwrap() } else { char::from_digit(d as u32, 10).unwrap() }); }
    let (a, b) = match k { Key::Space => (' ', ' '), Key::Period => ('.', '>'), Key::Comma => (',', '<'), Key::Minus => ('-', '_'), Key::Equal => ('=', '+'), Key::Slash => ('/', '?'),
        Key::Semicolon => (';', ':'), Key::Apostrophe => ('\'', '"'), Key::LeftBracket => ('[', '{'), Key::RightBracket => (']', '}'), Key::Backslash => ('\\', '|'), Key::Backquote => ('`', '~'), _ => return None };
    Some(if shift { b } else { a })
}

fn key_char(k: Key) -> Option<char> {
    let letters = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
    let i = k as usize;
    if (Key::A as usize..=Key::Z as usize).contains(&i) { return letters.chars().nth(i - Key::A as usize); }
    if (Key::Key0 as usize..=Key::Key9 as usize).contains(&i) { return char::from_digit((i - Key::Key0 as usize) as u32, 10); }
    match k { Key::Period => Some('.'), Key::Minus => Some('-'), _ => None }
}

/// The user's home folder: HOME, or USERPROFILE on Windows (settings, options and the online login live in `<home>/.config`).
pub fn home_dir() -> String { std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")).unwrap_or_else(|_| ".".into()) }
fn settings_path() -> String { let d = format!("{}/.config", home_dir()); let _ = std::fs::create_dir_all(&d); format!("{d}/ctf-remake-display.txt") }

/// Report a startup problem where the player will see it: a dialog on Windows (a double-clicked program has no console).
fn fatal(msg: &str) -> ! {
    eprintln!("{msg}");
    #[cfg(windows)]
    unsafe {
        extern "system" { fn MessageBoxW(h: *mut std::ffi::c_void, text: *const u16, caption: *const u16, flags: u32) -> i32; }
        let w = |s: &str| s.encode_utf16().chain([0u16]).collect::<Vec<u16>>();
        MessageBoxW(std::ptr::null_mut(), w(msg).as_ptr(), w("Capture the Flag").as_ptr(), 0x10);
    }
    std::process::exit(1)
}

/// `console.txt` beside the program brings up a CMD window with the program's messages.
#[cfg(windows)]
fn console() {
    if std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("console.txt").exists())) != Some(true) { return; }
    unsafe { extern "system" { fn AllocConsole() -> i32; } AllocConsole(); }
}

fn main() {
    #[cfg(windows)]
    console();
    sysmenu::real_pixels(); sysmenu::prefer_x11();
    if addrseal::cli() { return; }
    let args: Vec<String> = std::env::args().collect();
    // no arguments (double-clicked): use the "game" folder beside the program
    let default_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("game").display().to_string())).unwrap_or_else(|| "game".into());
    let dir = args.get(1).unwrap_or(&default_dir);
    let start_online = args.get(2).map(|a| a.eq_ignore_ascii_case("online")).unwrap_or(false);
    let map = args.get(2).filter(|a| !a.eq_ignore_ascii_case("online")).cloned().unwrap_or_else(|| { let l = newgame::list_maps(dir); l.iter().find(|m| m.eq_ignore_ascii_case("BADLAND1.MAP")).or(l.first()).cloned().unwrap_or_else(|| "BADLAND1.MAP".into()) });
    let seed: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(12345);
    let atlas = match Atlas::load(dir) { Ok(a) => a, Err(e) => fatal(&format!("{e}\n\nThis program needs your own copy of the original game. Copy its files (CAPFLAG2.EXE, CAPFLAG.BIN and the .MAP files) into the folder: {}", std::fs::canonicalize(dir).map(|p| p.display().to_string()).unwrap_or(dir.to_string()))) };
    let lower = map.to_ascii_lowercase();
    let (game, explored, flag_seen, base, views, map_name, pre_turn, turn) = if lower.ends_with(".md2") || lower.ends_with(".sv2") {
        match load_save(dir, &map) { Ok(l) => (l.game, l.explored, l.flag_seen, Some(l.base), l.views, l.map_name, l.pre_turn, l.turn), Err(e) => fatal(&e) }
    } else {
        let terrain = match load_terrain(dir, &map) { Ok(t) => t, Err(e) => fatal(&e) };
        (new_game(terrain, seed, Options::default(), [7, 7], None), [vec![false; 20000], vec![false; 20000]], [false; 2], None, [None, None], map.to_ascii_lowercase(), None, 1)
    };
    let first = { let s = game.side as usize; (s * PER_SIDE..(s + 1) * PER_SIDE).find(|&i| game.persons[i].status == Status::Free).unwrap_or(s * PER_SIDE) };
    let (opts0, opts_err) = options::Opts::load_checked_in(dir);
    let save_name = if lower.ends_with(".md2") || lower.ends_with(".sv2") { std::path::Path::new(&map).file_stem().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default() } else { String::new() };
    let mut app = App { board_art: Default::default(), view: (VIEW, VIEW), fp: (-1, -1), pic: (W as i32, H as i32), edge: (0, 0), glide: Default::default(), active: true, auto: false, route_now: None, route_key: Default::default(), tip_at: Default::default(), way: None, bumped: Default::default(), auto_seen: vec![], walk_since: std::time::Instant::now(), last_pick: None, picked: false, mapedit: None, cap_show: None, end_offered: false, gm_mouse: None, leaving: None, name_of: std::array::from_fn(|i| i as u8), eog_keep: None, update: None, upd: update::UpdNet::new(), save_name, g: game, explored, flag_seen, sel: first, scroll: (0, 0), msgs: vec![], mode: Mode::Pass,
        fill_t: None, guide: None, guide_due: false, guide_then: None, ended: None, btn_tone: false, keep: None, mute: false, alerts: Default::default(), social: Default::default(), rng: Lcg(seed ^ 0x9e37), ai_seed: None, whistles: 0, whistle_at: None, ai_pref: 0, ai_step_ok: true, ai_forced_capture: false, ai_mp0: None, ai_mem2: Default::default(), ai_mem: Default::default(), confirm: None, folder_ask: None, file_dirs: [None, None, None], map_dir: None, popup: None, menu: None, menu_id: 1, bar_hold: None, alt: false, demo: None, sys: None, sys_info: sysmenu::Info::default(), sys_req: None, sys_drag: false, quit: false, picker: None, opts: opts0, opts_dlg: None, sound_dlg: None, vision_dlg: None, vision_pick: None, vision_cells: None, vision_on: false, settings_dlg: false, actions: vec![], start_snapshot: None, cheat: false, help: None, newgame: None, ng_prefs: None, pb_ask: 0, placing: None, scores_ui: None, scenario_idx: 0, after_pass: None, ai: None, ai_playback: false, gmap: false, ln: Default::default(), etext: exetext::Texts::load(&dir), popup_co: None, learn_queue: vec![], last_stance: (usize::MAX, 0), sound: None, anim: None, step_anim: None, pending_slide: None, flip_col: false, anim_pop: None, anim_rumble: 0, anim_frames: 40, hold: None, tmenu: None, title: if std::env::var_os("CTF_NOTITLE").is_some() || std::env::var_os("CTF_AITRACE").is_some() { None } else { load_title(&dir) }, last_seen: [vec![None; 50], vec![None; 50]], spotted: vec![], frame: 0, end_ask: false, letter_ask: false, move_dlg: false, gm_frame: None, gm_info: false, won_fill: None, flag_queue: vec![], after_more: vec![], panel_hold: None, held_scores: None, eog: 0, won_view: (0, 0), eog_stats: (0, 0, false), mpos: (-1, -1), mdown: false, mtile: std::cell::Cell::new((0, 0)), msg_at: std::cell::Cell::new((0, std::time::Instant::now())), palette: palette(), atlas, base, views, map_name, dir: dir.clone(), player_name: String::new(),
        facing: vec![true; 2 * PER_SIDE], log: vec![], pending: vec![], log_truth: None, started: vec![false; 2 * PER_SIDE], log_open: false, move_kind: 0, move_pending: None, warned: vec![false; 2 * PER_SIDE], pb_freed: false, pb_boxes: vec![], startup_boxes: vec![], boot_box: false, startup_up: false, pending_step: None, prisoner_done: false, callout_box: None, defer_end_turn: false, defer_run: false, defer_start: None, callout_since: std::time::Instant::now(), show_callouts: false, start_go: false,
        pb_btn: None, pb_bar: false, pb_last: None, pb_trail: vec![], pb_cap: None, pb_mark: 0, pb_focus: None,
        viewer_log: vec![], play_next: 0, full_texts: false, pb_tone: None, jail_seen: [false; 2], pb_announced: None, pb_run: false, pb_auto: false, walk_ev: None, pb_resume: false, sel_count: 0, ghosts: vec![None; 50], pre_turn, turn, ui: OnlineUi::load(), online: None };
    if gamefiles::is_shareware(&app.dir) { app.ui.map = gamefiles::BUILTIN_MAP.to_string(); }
    app.init_from_base(lower.ends_with(".md2"));
    app.boot_box = opts_err.is_some(); // 119 / 120 (OPTIONS.FLG): the original draws them before its fonts and colours are set up, so the box is empty (see boot_box_frame)
    for id in [if scores::incompatible(&app.dir) { 208 } else { 0 }] {
        if id == 0 { continue; }
        if let Some(l) = app.etext.msg(id) { let mut l = l; let title = l.remove(0); app.startup_boxes.push((title, l)); }
    }
    if lower.ends_with(".md2") && !app.pending.is_empty() { app.viewer_log = app.pending.clone(); app.mode = Mode::Pass; app.ai_playback = true; }
    app.update_explored(); app.init_spotted(); app.center_on(first); app.msg(turn_text(app.side()));
    if let Some(v) = std::env::var_os("CTF_SCORETEST") { app.mode = Mode::Play; app.offer_scores(vec![(v.to_string_lossy().parse().unwrap_or(1_500_000), true)], true); }
    if let Some(out) = std::env::var_os("CTF_ANIMDUMP") {
        // dump the step animation of the selected person (CTF_ANIMDUMP=dir, CTF_ANIMDUMP_KEYS="4 Right ...") as PPM frames
        let out = std::path::PathBuf::from(out);
        eprintln!("pending {} log {}", app.pending.len(), app.log.len());
        app.popup = None; app.title = None; app.mode = Mode::Play;
        let who = app.mine().find(|&i| app.g.persons[i].status == Status::Free).unwrap(); app.sel = who;
        app.g.persons[who].mp = 99; app.center_on(who);
        let mut n = 0;
        for spec in std::env::var("CTF_ANIMDUMP_KEYS").unwrap_or("Right".into()).split_whitespace() {
            match if spec.starts_with("MapModern") { "MapEditModern" } else { spec } { "1" => app.set_stance(2), "2" => app.set_stance(1), "3" => app.set_stance(0), "4" => app.set_stance(3),
                "PlayStep" => {
                    // synthetic log: person 13 (red, running right) seen at (r,c), then one step right, then one step up
                    let (r0, c0) = (app.g.persons[who].row, app.g.persons[who].col);
                    let rec = |code: u8, r: i32, c: i32| { let mut v = [0u8; 10]; v[0] = 13; v[2] = code; v[3] = 1; v[4..6].copy_from_slice(&(c as u16).to_le_bytes()); v[6..8].copy_from_slice(&(r as u16).to_le_bytes()); v };
                    app.viewer_log = vec![rec(0x45, r0, c0), rec(0x47 + 20, r0, c0 + 1), rec(0x47 + 10 - 1, r0 - 1, c0 + 1)];
                    app.mode = Mode::Playback; app.play_next = 0;
                    for _ in 0..3 {
                        app.playback_next();
                        let (fu, dr) = app.step_anim.as_ref().map_or((1, 0), |a| (a.frame_us(), a.draws));
                        for k in 0..dr.max(1) as u64 {
                            if let Some(a) = app.step_anim.as_mut() { a.t0 = std::time::Instant::now() - std::time::Duration::from_micros(k * fu + fu / 2); }
                            let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                            draw(&app, &mut cv, Filter::Off, false);
                            let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                            for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                            std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                        }
                        app.step_anim = None;
                    }
                }
                "EscMenu" => {
                    app.open_sys(); app.sys_info = sysmenu::Info { size: "Fill Window", res: "Native".into(), filter: "CRT", full: false };
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.sys = None;
                }
                "MenuFile" | "MenuCap" | "MenuHelp" => {
                    if spec == "MenuFile" { app.open_file_menu() } else { app.open_menu(); if spec == "MenuHelp" { app.menu_id = 2; } }
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.menu = None;
                }
                // screens for the pixel comparison against the original: a dialog opened, drawn, closed again
                "UpdateAsk" | "UpdateDl" | "UpdateDone" | "UpdateGate" | "EndAsk" | "NewGame" | "NewGame1" | "NewGame0" | "MapPick" | "SaveDlg" | "LoadDlg" | "LoadDrive" | "LoadDir" | "OrderInfo" | "Rescue" | "WOW" | "HomeBBS" | "OrderPrint" | "FileMenu" | "TitleMenu" | "Login" | "LoginTitle" => {
                    if let Ok(d) = std::env::var("CTF_SHOWDIR") { app.dir = d; }
                    if spec == "UpdateGate" {
                        // the version gate: starting an online game with an old build brings up the update screen (needs CTF_BUILD below the published build and CTF_SERVER)
                        app.mode = Mode::Online; app.ui.screen = online::Screen::NewGame; app.gated(update::Gate::New);
                        for _ in 0..60 { std::thread::sleep(std::time::Duration::from_millis(100)); app.update_poll(); if app.update.is_some() { break; } }
                        eprintln!("gate: update screen {} required {}", app.update.is_some(), app.update.as_ref().map_or(false, |u| u.required));
                    } else if spec.starts_with("Update") { let mut u = update::sample(); match spec { "UpdateDl" => u.phase = update::Phase::Downloading(62), "UpdateDone" => u.phase = update::Phase::Ready, _ => {} } app.update = Some(u); } else if spec == "EndAsk" { app.end_ask = true } else if spec == "SaveDlg" { app.open_save() } else if spec == "LoadDlg" { app.open_picker() }
                    else if spec == "LoadDrive" { app.open_picker(); app.folder_ask = Some((true, "D".into())) } else if spec == "LoadDir" { app.open_picker(); app.folder_ask = Some((false, std::env::var("CTF_SHOWASK").unwrap_or_default())) }
                    else if spec == "FileMenu" { app.open_file_menu() } else if spec == "OrderInfo" { app.open_advert(None) } else if spec == "Rescue" { app.open_advert(Some(11)) } else if spec == "HomeBBS" { app.open_advert(Some(12)) } else if spec == "WOW" { app.open_advert(Some(13)) }
                    else if spec == "OrderPrint" { app.file_act(menu::FileAct::Print) }
                    else if spec.starts_with("Login") { app.mode = Mode::Online; app.ui.screen = online::Screen::Login; app.ui.bg = load_title(&app.dir); app.ui.to_title = spec == "LoginTitle"; app.ui.name = "PLAYER".into(); app.ui.password = "********".into(); app.ui.status.clear(); }
                    else { app.open_new_game(false); if let Some(g) = app.newgame.as_mut() { match spec { "NewGame1" => g.page = 1, "NewGame0" => g.page = 0, "MapPick" => { g.page = 0; g.sub = 4; if let Ok(d) = std::env::var("CTF_SHOWDIR") { app.dir = d; } } _ => {} } } }
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.end_ask = false; app.newgame = None; app.picker = None; app.update = None; app.folder_ask = None; app.help = None; app.popup = None; app.menu = None; app.mode = Mode::Play;
                }
                h if h.starts_with("HelpP") => {
                    // HelpP<topic>.<pages down>
                    let (t, p) = h[5..].split_once('.').unwrap(); app.open_help(t.parse().unwrap());
                    if let Some(h) = app.help.as_mut() { for _ in 0..p.parse::<usize>().unwrap() { h.page_down(); } }
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.help = None;
                }
                h if h.starts_with("Help") && h[4..].parse::<usize>().is_ok() => {
                    app.open_help(h[4..].parse().unwrap());
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.help = None;
                }
                "Base" | "Options" | "Sound" | "Vision" | "Status" | "Settings" | "Scores" | "Eog" => {
                    match spec { "Options" => app.open_options(), "Sound" => app.open_sound(), "Vision" => app.open_vision(), "Status" => app.show_status(), "Settings" => app.show_settings(), "Scores" => app.show_scores(), "Eog" => { app.mode = Mode::Won; app.eog = 2; app.won_view = (50, 100); app.eog_show(); } _ => {} }
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.opts_dlg = None; app.sound_dlg = None; app.vision_dlg = None; app.popup = None; app.settings_dlg = false; app.scores_ui = None;
                }
                // Vision Mode with the people of a recorded shareware game (CTF_VISION=state.json,stealth,stance), against its screenshot
                "VisionOn" => {
                    let a = std::env::var("CTF_VISION").unwrap(); let mut it = a.split(','); let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(it.next().unwrap()).unwrap()).unwrap();
                    let (st, sn): (u8, u8) = (it.next().unwrap().parse().unwrap(), it.next().unwrap().parse().unwrap());
                    app.g.side = 1; app.sel = PER_SIDE; for p in app.g.persons.iter_mut() { p.status = Status::Absent; } app.g.opts.shareware = true;
                    for (k, q) in v["people"].as_array().unwrap().iter().enumerate() {
                        let p = &mut app.g.persons[PER_SIDE + k]; p.row = q["row"].as_i64().unwrap() as i32; p.col = q["col"].as_i64().unwrap() as i32; p.stance = (q["stance"].as_u64().unwrap() % 5) as u8;
                        p.attrs.vision = q["attrs"][2].as_u64().unwrap() as u8; p.status = Status::Free;
                    }
                    app.center_on(PER_SIDE); app.show_vision(vision::VisionPick { stealth: st, stance: sn });
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.end_vision();
                }
                "MapEdit" | "MapEditGlobal" | "MapEditFile" | "MapEditAsk" | "MapEditTrail" | "MapEditTrail2" | "MapEditVerify" | "MapEditHelpMenu" | "MapEditCmd" | "MapEditBrush" | "MapEditHelp" | "MapEditHelp2" | "MapEditModern" => {
                    let menu = spec.strip_prefix("MapModernSys"); // MapModernSys0 / 1: the Game Menu over it, Original / Modern
                    if let Some(m) = menu { app.opts.modern = m == "1"; app.open_sys(); app.sys = Some(sysmenu::CONTROLS); app.sys_info = sysmenu::Info { size: "Fill Window", res: "Native".into(), filter: "CRT", full: false }; }
                    let mut e = mapedit::Editor::open(&app.dir, load_pair_table(&app.dir)).unwrap_or_else(|w| panic!("{w}"));
                    let d = app.dir.clone(); e.preview(spec, &d); if menu.is_some() { e.set_modern(app.opts.modern); }
                    app.mapedit = Some(e);
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.mapedit = None; app.sys = None;
                }
                "OnlineLobby" | "OnlineBrowse" => {
                    app.mode = Mode::Online; app.ui.bg = load_title(&app.dir); app.ui.name = "PLAYER".into(); app.ui.status.clear(); app.ui.busy = None;
                    app.ui.screen = if spec == "OnlineLobby" { online::Screen::Lobby } else { online::Screen::Browse };
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.mode = Mode::Play;
                }
                "OnlineNew" | "OnlineView" | "OnlineNewFull" => {
                    app.ui.sw_rules = spec != "OnlineNewFull";
                    app.mode = Mode::Online; app.ui.screen = online::Screen::NewGame; app.ui.map = if gamefiles::is_shareware(&app.dir) { gamefiles::BUILTIN_MAP.to_string() } else { "BADLAND1.MAP".to_string() };
                    app.ui.bg = load_title(&app.dir);
                    if spec == "OnlineView" { let mp = app.ui.map.clone(); app.ui.prev = load_terrain(&app.dir, &mp).ok(); }
                    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                    draw(&app, &mut cv, Filter::Off, false);
                    let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                    for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                    std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                    app.mode = Mode::Play;
                }
                "Hold3" => {
                    // mouse-hold walk to a square 3 to the right: every step must slide
                    let (r0, c0) = (app.g.persons[who].row, app.g.persons[who].col);
                    app.hold = Some((r0, c0 + 3));
                    let mut steps = 0;
                    for _ in 0..6 {
                        app.hold_step();
                        let Some(a) = app.step_anim.as_ref() else { continue };
                        steps += 1;
                        let (fu, dr) = (a.frame_us(), a.draws);
                        for k in 0..dr as u64 {
                            if let Some(a) = app.step_anim.as_mut() { a.t0 = std::time::Instant::now() - std::time::Duration::from_micros(k * fu + fu / 2); }
                            let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                            draw(&app, &mut cv, Filter::Off, false);
                            let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                            for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                            std::fs::write(out.join(format!("{n:03}.ppm")), f).unwrap(); n += 1;
                        }
                        app.step_anim = None;
                    }
                    eprintln!("hold: {steps} animated steps, now at col {} (from {c0})", app.g.persons[who].col);
                }
                "Right" | "Left" | "Up" | "Down" => {
                    let dump = |app: &App, n: &mut usize| {
                        let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
                        draw(app, &mut cv, Filter::Off, false);
                        let mut f = format!("P6\n{W} {H}\n255\n").into_bytes();
                        for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
                        std::fs::write(out.join(format!("{:03}.ppm", *n)), f).unwrap(); *n += 1;
                    };
                    dump(&app, &mut n); // before the step
                    app.do_step(match spec { "Right" => Dir::E, "Left" => Dir::W, "Up" => Dir::N, _ => Dir::S });
                    let (fu, dr) = app.step_anim.as_ref().map_or((1, 0), |a| (a.frame_us(), a.draws));
                    for k in 0..dr as u64 {
                        if let Some(a) = app.step_anim.as_mut() { a.t0 = std::time::Instant::now() - std::time::Duration::from_micros(k * fu + fu / 2); }
                        dump(&app, &mut n);
                    }
                    app.step_anim = None;
                    dump(&app, &mut n); // after
                }
                _ => {}
            }
        }
        return;
    }
    if std::env::var_os("CTF_UPDATETEST").is_some() { update::selftest(&app.ui.client.base); return; }
    if std::env::var_os("CTF_STATTEST").is_some() { stats::stat_test(&mut app); return; }
    if std::env::var_os("CTF_AGAINTEST").is_some() { online::again_test(&mut app); return; }
    if std::env::var_os("CTF_MAPTEST").is_some() { replaytest::maps(&mut app); return; }
    if std::env::var_os("CTF_WAYTEST").is_some() { replaytest::ways(&mut app); return; }
    if std::env::var_os("CTF_DEMOPICS").is_some() { replaytest::demo_pics(&mut app); return; }
    if std::env::var_os("CTF_PLAYTEST").is_some() { replaytest::plays(&mut app); return; }
    if std::env::var_os("CTF_DEMOTEST").is_some() { replaytest::demos(&mut app); return; }
    if std::env::var_os("CTF_FOGTEST").is_some() { replaytest::fog(&mut app); return; }
    if std::env::var_os("CTF_REPLAYTEST").is_some() { replaytest::run(&mut app, dir); return; }
    if std::env::var_os("CTF_SELFTEST").is_some() {
        // regenerate each side's view from the engine state and compare with the loaded file's layers
        for side in 0..2 {
            let mine = app.build_view(side);
            let orig = app.views[side].clone().unwrap_or_default();
            let diff: Vec<usize> = (0..orig.len()).filter(|&k| mine[k] != orig[k] && orig[k] != 13).collect();
            println!("side {side}: {} cells differ{}", diff.len(), diff.iter().take(6).map(|&k| format!(" ({},{}: ours {} file {})", k % ROWS as usize, k / ROWS as usize, mine[k], orig[k])).collect::<String>());
        }
        return;
    }
    if let Some(path) = std::env::var_os("CTF_AITRACE") {
        // replay the starting position recorded from the original (tools/ctfai.py) and let our computer player play the original's side 0
        let t: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&path).expect("trace")).expect("json");
        let letter = t["opponent"].as_str().unwrap_or("g");
        let cs: usize = t["cside"].as_u64().unwrap_or(0) as usize; // the computer's side in the recording (tools/ctfai.py CTFAI_BLUE=1 records it as Blue = 1)
        let persona = "wstprmgl".find(letter).unwrap_or(6) /* order Wildman Stonewall Tortoise Patton Tripwire McClellan Grant Lee; an unknown letter (c) leaves the dialog default, Grant */;
        let tn: [usize; 2] = { let d = b64(t["log"][0]["ds"].as_str().unwrap()); let w = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize; let c = |v: usize| if (1..=24).contains(&v) { v } else { 13 }; [c(w(0xF0A1)), c(w(0xF09F))] };
        let rec = |k: &str, i: usize| -> Vec<u8> { let h = t["log"][0][k][i].as_str().unwrap(); (0..h.len() / 2).map(|j| u8::from_str_radix(&h[2 * j..2 * j + 2], 16).unwrap()).collect() };
        let map_file = t["map"].as_str().unwrap_or("ORCHARD1.MAP").to_string();
        let terrain = load_terrain(&app.dir, &map_file).expect("map");
        let terrain = match t["terrain"].as_str() {
            Some(h) => { let v: Vec<u8> = (0..h.len() / 2).map(|j| u8::from_str_radix(&h[2 * j..2 * j + 2], 16).unwrap()).collect();
                println!("terrain from trace: {} of {} cells equal ORCHARD1", v.iter().zip(terrain.iter()).filter(|(a, b)| a == b).count(), v.len()); v }
            None => terrain };
        let (mut persons, mut roles) = (vec![], vec![]);
        for i in 0..2 * PER_SIDE {
            let b = rec("persons", i);
            let u = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as i32;
            if (i % 24) < tn[i / 24] {
                roles.push(rec("extras", i)[11]);
                persons.push(Person { row: u(0), col: u(2), mp: b[14] as i32, stance: b[16].min(3), attrs: Attrs { movement: b[29].min(2), stealth: b[30].min(2), vision: b[31].min(2), agility: b[32].min(2) },
                    failed_attempts: 0, status: Status::Free, home: (u(0), u(2)) });
            } else {
                roles.push(0);
                persons.push(Person { row: 500, col: 500, mp: 0, stance: 0, attrs: Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 }, failed_attempts: 0, status: Status::Absent, home: (500, 500) });
            }
        }
        let fl = |i: usize| { let b = rec("persons", i); (u16::from_le_bytes([b[0], b[1]]) as i32, u16::from_le_bytes([b[2], b[3]]) as i32) };
        let defenders = roles[cs * 24..cs * 24 + tn[cs]].iter().filter(|&&r| r < 30).count();
        println!("trace: opponent {letter} persona {persona}, {defenders} defenders, flags {:?} {:?}", fl(48), fl(49));
        if std::env::var_os("CTF_AIDEBUG").is_some() { for r in [28, 32, 63, 68] { println!("row {r}: {:?}", (96..132).map(|c| move_class(terrain[(c * ROWS + r) as usize])).collect::<Vec<_>>()); } }
        // the recording's terrain has ground (46) under the people and the flags when it was taken; the flags' tiles come back from the map file
        let mut terrain = terrain;
        if let Ok(map) = load_terrain(&app.dir, &map_file) { for f in [fl(48), fl(49)] { let k = (f.1 * ROWS + f.0) as usize; if k < terrain.len() && terrain[k] == 46 && map[k] >= 19 { terrain[k] = map[k]; } }
            // ... and so does the ground under everybody's first square, when the recording was made on this very map
            let odd: Vec<usize> = (0..terrain.len().min(map.len())).filter(|&k| terrain[k] != map[k] && (1..99).contains(&(k % 100)) && (100..19900).contains(&k)).collect();
            if odd.len() <= 100 { for k in odd { if terrain[k] == 46 && map[k] >= 19 { terrain[k] = map[k]; } } } }
        // the options as the recorded game had them (settings block DS:0xF735: darkness +32/+33, dusk +50/+52, flag/people visible +55..58, prison +54)
        let mut opts = if t["sw"].as_bool() == Some(true) { Options::shareware() } else { Options::default() };
        opts.rules = std::env::var("CTF_AIRULES").ok().and_then(|v| v.parse().ok()).unwrap_or(ctf_rules::game::RULES_VERSION);
        { let ds0 = b64(t["log"][0]["ds"].as_str().unwrap()); let st = &ds0[0xF735..0xF735 + 75];
          let vis = |o: usize| { let v = u16::from_le_bytes([st[o], st[o + 1]]) as i32; if v == 0 { 100 } else { v.clamp(1, 100) } };
          opts.darkness = [st[32] != 0, st[33] != 0]; opts.vision_pct = [vis(50), vis(52)];
          opts.flag_visible = [st[56] == 1, st[55] == 1]; opts.people_visible = [st[58] == 1, st[57] == 1]; }
        app.g = Game::new(terrain, persons, PER_SIDE, [fl(48), fl(49)], opts);
        app.g.side = (1 - cs) as u8; app.turn = 1;
        app.explored = [vec![false; 20000], vec![false; 20000]];
        app.ai = Some(ai::Ai::new(cs, persona, defenders));
        if let Some(v) = std::env::var_os("CTF_AISEED") { app.rng = Lcg(v.to_string_lossy().parse().unwrap_or(1)); }
        if let Some(v) = std::env::var_os("CTF_AIVIS") {
            // vision check: put side 0 where the original had it after turn N (and standing), uncover, and report what covers the human flag
            let n: usize = v.to_string_lossy().parse().unwrap_or(4);
            for i in 0..13 { let b = (0..).map(|_| ()).next().map(|_| rec_at(&t, n, i)).unwrap(); app.g.persons[i].row = b.0; app.g.persons[i].col = b.1; app.g.persons[i].stance = std::env::var("CTF_AIVIS_STANCE").ok().and_then(|v| v.parse().ok()).unwrap_or(0); }
            app.g.side = 0; app.update_explored();
            let f = app.g.flags[1];
            println!("after turn {n}: flag {:?} explored by side 0: {}", f, app.explored[0][(f.1 * ROWS + f.0) as usize]);
            for i in 7..13 { let p = &app.g.persons[i]; let r = sight_range(0, p.attrs.vision, 0, 1); println!("  p{i} at ({},{}) vision {} range {}", p.row, p.col, p.attrs.vision, r); }
            return;
        }
        if std::env::var_os("CTF_AIDIFF").is_some() {
            // differential test: feed the original's state before its AI turn k and its rand() seed, compare every AI person's end position with the original's state k+1
            let unz = |k: &str, e: &serde_json::Value| -> Vec<u8> { b64(e[k].as_str().unwrap()) };
            let logv: Vec<serde_json::Value> = t["log"].as_array().unwrap().iter().filter(|e| e["side"].as_u64().map_or(true, |sd| sd as usize == 1 - cs)).cloned().collect(); // only dumps taken at the human's turn (a dump mid-way through the computer's move is no start state)
            let (mut same, mut total, mut fine, mut hsame, mut htotal, mut skipped) = (0, 0, 0, 0, 0, 0);
            for k in 0..logv.len() - 1 {
                let (a, b) = (&logv[k], &logv[k + 1]);
                if a.get("ds").is_none() || a.get("seed").is_none() || b.get("ds").is_none() { continue; }
                // the recorder sometimes saved the next state before the computer had played: same turn number and nobody on another square (points may be refilled already). A new turn number always counts.
                let stood = |i: usize| -> bool { let sq = |e: &serde_json::Value| e["persons"][i].as_str().unwrap()[..8].to_string(); sq(a) == sq(b) };
                if a.get("after").is_none() && a["turn"] == b["turn"] && (0..2 * PER_SIDE).all(stood) { skipped += 1; println!("turn {k}->{}: skipped: computer had not played", k + 1); continue; }
                // `after` = the persons at the end of the computer's turn (the next entry also holds the human's captures)
                let b = if a.get("after").is_some() { serde_json::json!({ "persons": a["after"], "far": b["far"] }) } else { b.clone() };
                let b = &b;
                let ph = |e: &serde_json::Value, i: usize| -> (i32, i32, i32, u8) { let h = e["persons"][i].as_str().unwrap(); let v: Vec<u8> = (0..h.len() / 2).map(|j| u8::from_str_radix(&h[2 * j..2 * j + 2], 16).unwrap()).collect(); (u16::from_le_bytes([v[0], v[1]]) as i32, u16::from_le_bytes([v[2], v[3]]) as i32, v[14] as i32, v[16]) };
                let has_mp0 = a.get("mp0").and_then(|v| v.as_array()).map_or(false, |v| v.iter().map(|x| x.as_i64().unwrap_or(0) as i32).sum::<i32>() >= 20) && std::env::var_os("CTF_NOMP0").is_none();
                app.flag_seen = [false; 2]; // the recordings stop before anybody has found a flag (explored squares are fed below)
                if t["sw"].as_bool() == Some(true) { let d = unz("ds", a); app.flag_seen = [d[0xF551] == 1, d[0xF553] == 1]; } // the shareware states carry the two "flag seen" words
                let far = unz("far", a); let vis = unz("ds", a)[0x9133..0x9133 + 20000].to_vec(); let ds = unz("ds", a);
                app.explored = if cs == 0 { [far.iter().map(|&c| c != 72).collect(), vis.iter().map(|&c| c != 72).collect()] } else { [vis.iter().map(|&c| c != 72).collect(), far.iter().map(|&c| c != 72).collect()] };
                for i in 0..2 * PER_SIDE { if i % PER_SIDE < tn[i / PER_SIDE] { let (r, c, mp, st) = ph(a, i); let cnt = { let o = 0xE305 + i * 0x43; ds[o + 25] }; let fa = { let o = 0xE305 + i * 0x43; ds[o + 22] }; let p = &mut app.g.persons[i]; p.row = r; p.col = c; p.mp = mp; p.stance = st.min(3); p.failed_attempts = if has_mp0 { 0 } else { fa as u32 }; p.status = if r >= 100 { Status::Returning { turns: cnt.max(1) } } else { Status::Free }; } }
                // prison traces: captives, returning people and the jails as the original has them (+21 captive, +23 travel counter, +24/+25 returning)
                if t["prison"].as_bool() == Some(true) {
                    app.g.opts.prison = true;
                    let w = |o: usize| u16::from_le_bytes([ds[o], ds[o + 1]]) as i32;
                    app.g.jails = [(w(0xf595), w(0xf599)), (w(0xf597), w(0xf59b))];
                    for i in 0..2 * PER_SIDE { if i % PER_SIDE < tn[i / PER_SIDE] { let o = 0xE305 + i * 0x43; let p = &mut app.g.persons[i];
                        p.status = if ds[o + 24] != 0 { Status::Returning { turns: ds[o + 25] } } else if ds[o + 21] == 1 { if p.col < 500 { Status::Jailed } else { Status::Travelling { turns: ds[o + 23] } } } else { Status::Free }; } }
                }
                // the trace's terrain has ground (46) where a person stood when it was recorded; person[13] holds the tile under each person
                for i in 0..2 * PER_SIDE { if i % PER_SIDE < tn[i / PER_SIDE] { let o = 0xE305 + i * 0x43; let (r, c) = (i16::from_le_bytes([ds[o], ds[o + 1]]) as usize, i16::from_le_bytes([ds[o + 2], ds[o + 3]]) as usize); let u = ds[o + 13]; if r < ROWS as usize && c < COLS as usize && u >= 19 { app.g.terrain[c * ROWS as usize + r] = u; } } }
                { // the computer's memory of the human's people as the original had it at the start of its turn (P.4/P.6 = last sighting, P.12 = in view)
                  let n = 2 * PER_SIDE; app.ai_mem = ai::AiMem { head: (0..n).map(|i| { let h = b["persons"][i].as_str().unwrap(); u16::from_str_radix(&h[54..56], 16).unwrap() << 8 | u16::from_str_radix(&h[52..54], 16).unwrap() }).collect(), fresh: false, side: Some(cs), seen: vec![None; n], q: vec![None; n], vis: vec![false; n] };
                  if std::env::var_os("CTF_NOAIMEM").is_none() { for i in (1 - cs) * PER_SIDE..(2 - cs) * PER_SIDE { if i % PER_SIDE < tn[i / PER_SIDE] { let h = a["persons"][i].as_str().unwrap(); let v: Vec<u8> = (0..h.len() / 2).map(|j| u8::from_str_radix(&h[2 * j..2 * j + 2], 16).unwrap()).collect();
                      let w = |o: usize| i16::from_le_bytes([v[o], v[o + 1]]) as i32;
                      if w(6) != 0 { app.ai_mem.seen[i] = Some((w(4), w(6))); } app.ai_mem.vis[i] = v[12] == 1; } } } }
                let mut ai = ai::Ai::new(cs, persona, defenders);
                for i in cs * PER_SIDE..cs * PER_SIDE + tn[cs] { let e = &ds[0xdfb3 + i * 17..0xdfb3 + i * 17 + 17]; ai.sector[i] = if e[0] < 16 { Some(e[0] as usize) } else { None }; ai.exploring[i] = e[5] == 1;
                    ai.rescue[i] = e[0] == 0x62; ai.defender.resize(2 * PER_SIDE, false); ai.defender[i] = e[11] < 30;
                    ai.goal[i] = if e[0] < 16 || e[0] == 0x63 || e[0] == 0x62 { Some((u16::from_le_bytes([e[1], e[2]]) as i32, u16::from_le_bytes([e[3], e[4]]) as i32)) } else { None }; }
                for i in cs * PER_SIDE..cs * PER_SIDE + tn[cs] { let e = &ds[0xdfb3 + i * 17..0xdfb3 + i * 17 + 17]; ai.dmode[i] = e[10]; ai.dgoal[i] = Some((u16::from_le_bytes([e[1], e[2]]) as i32, u16::from_le_bytes([e[3], e[4]]) as i32));
                    app.g.persons[i].home = (u16::from_le_bytes([e[12], e[13]]) as i32, u16::from_le_bytes([e[14], e[15]]) as i32); }
                if t["prison"].as_bool() == Some(true) { ai.teams = Some((ds[0xdf61 + 35] as i32, ds[0xdf61 + 36] as i32)); }
                { // the human's capture tries in the recording drew from the same stream before the computer's turn began
                    let mut sd = a["seed"].as_u64().unwrap() as u32; let mut l = Lcg(sd);
                    for _ in 0..a.get("pre").and_then(|v| v.as_u64()).unwrap_or(0) { l.next(); }
                    // the computer's turn-start refill (file 0x1B307) rolls once per failed capture try on each of its people; their points are fed as recorded
                    if has_mp0 && std::env::var_os("CTF_NOREFILLDRAWS").is_none() { for i in cs * PER_SIDE..(cs + 1) * PER_SIDE { let fa = ds[0xE305 + i * 0x43 + 22] as i8; for _ in 0..fa.max(0) { l.next(); } } }
                    sd = l.0;
                    app.ai = Some(ai); app.g.side = (1 - cs) as u8; app.ai_seed = Some(sd); app.rng = Lcg(sd); }
                // the turn-start refill draws its rolls when the failed captures happen in the original, so feed the refilled points as recorded
                app.ai_mp0 = a.get("mp0").and_then(|v| v.as_array()).map(|v| v.iter().map(|x| x.as_i64().unwrap_or(0) as i32).collect::<Vec<_>>()).filter(|v| v.iter().sum::<i32>() >= 20 && std::env::var_os("CTF_NOMP0").is_none());
                if std::env::var_os("CTF_AIDEBUGMP").is_some() { eprintln!("  failed attempts fed: {:?} rng {}", (0..13).map(|i| app.g.persons[i].failed_attempts).collect::<Vec<_>>(), app.rng.0); }
                app.end_turn();
                let bad: Vec<(usize, String)> = (0..2 * PER_SIDE).filter(|i| i % PER_SIDE < tn[i / PER_SIDE]).filter_map(|i| { let o = ph(b, i); let m = (app.g.persons[i].row, app.g.persons[i].col); if (o.0, o.1) != m && !(o.0 >= 500 && (app.g.persons[i].status != Status::Free || m.1 == 100)) { Some((i, format!("p{i}: orig ({},{}) ours {:?} (start {:?})", o.0, o.1, m, (ph(a, i).0, ph(a, i).1)))) } else { None } }).collect();
                { let ofar = unz("far", b); let (mut miss, mut extra) = (vec![], 0); for c in 0..200usize { for r in 0..100usize { let o = ofar[c * 100 + r] != 72; let m = app.explored[cs][c * 100 + r]; if o && !m { miss.push((r, c)); } if m && !o { extra += 1; if std::env::var_os("CTF_SHOWEXTRA").is_some() { eprintln!("    extra ({r},{c})"); } } } }
                  println!("   map after turn: {} cells the original has seen that ours lacks, {} the other way{}", miss.len(), extra, if miss.is_empty() { String::new() } else { format!(" e.g. {:?}", miss.iter().take(8).collect::<Vec<_>>()) }); }
                if let Some(f) = std::env::var_os("CTF_DUMPMAP") { let v: Vec<u8> = app.explored[0].iter().map(|&x| x as u8).collect(); let _ = std::fs::write(format!("{}{}", f.to_string_lossy(), k), v); }
                let ours = bad.iter().filter(|(i, _)| i / PER_SIDE == cs).count(); let human = bad.len() - ours;
                total += tn[cs]; same += tn[cs] - ours; htotal += tn[1 - cs]; hsame += tn[1 - cs] - human;
                // same square, but other points left or another stance
                let rest: Vec<String> = (cs * PER_SIDE..cs * PER_SIDE + tn[cs]).filter(|i| !bad.iter().any(|b| b.0 == *i)).filter_map(|i| { let o = ph(b, i); let p = &app.g.persons[i]; if o.0 < 100 && (o.2, o.3) != (p.mp, p.stance) { Some(format!("p{i}: points, stance orig {:?} ours {:?}", (o.2, o.3), (p.mp, p.stance))) } else { None } }).collect();
                fine += tn[cs] - ours - rest.len();
                println!("turn {k}->{}: computer {} of {}, human {} of {} (captures, own moves)", k + 1, tn[cs] - ours, tn[cs], tn[1 - cs] - human, tn[1 - cs]);
                for l in &rest { println!("   {l}"); }
                for (_, l) in &bad { println!("   {l}"); }
                if t["prison"].as_bool() == Some(true) { let eb = logv[k + 1]["ds"].as_str().map(b64).unwrap(); let (mut om, mut mm) = (vec![], vec![]); for i in 0..13 { if eb[0xdfb3 + i * 17] == 0x62 { om.push(i); } if app.ai.as_ref().map_or(false, |a| a.rescue[i]) { mm.push(i); } } println!("   rescue mode (0x62): original {om:?} ours {mm:?}"); }
            }
            println!("TOTAL {same}/{total} squares, {fine}/{total} with points and stance, human {hsame}/{htotal}, skipped {skipped}");
            return;
        }
        let maxt = if std::env::var_os("CTF_AISEED").is_some() { 30 } else { 10 };
        for t in 1..=maxt {
            let before: Vec<(i32, i32)> = (0..13).map(|i| (app.g.persons[i].row, app.g.persons[i].col)).collect();
            app.end_turn();
            let mv: Vec<(usize, i32, i32)> = (0..13).filter(|&i| (app.g.persons[i].row, app.g.persons[i].col) != before[i]).map(|i| (i, app.g.persons[i].row - before[i].0, app.g.persons[i].col - before[i].1)).collect();
            println!("STAT turn {t} people 13 moved {} avgdist {:.1} maxdist {} avgadv {:.1}", mv.len(), mv.iter().map(|m| m.1.abs().max(m.2.abs())).sum::<i32>() as f32 / mv.len().max(1) as f32, mv.iter().map(|m| m.1.abs().max(m.2.abs())).max().unwrap_or(0), mv.iter().map(|m| m.2).sum::<i32>() as f32 / mv.len().max(1) as f32);
            println!("  {:?}", mv);
            if std::env::var_os("CTF_AIDEBUG").is_some() { let f = app.g.flags[1]; println!("  flag {:?} explored {} ; row around: {:?}", f, app.explored[0][(f.1 * ROWS + f.0) as usize], (f.1 - 8..f.1 + 1).map(|c| app.explored[0][(c * ROWS + f.0) as usize] as u8).collect::<Vec<_>>()); }
            if app.mode == Mode::Won { println!("END turn {t}"); break; }
        }
        return;
    }
    if let Some(f) = std::env::var_os("CTF_DARKDIFF") {
        // differential check of Darkness against the original: state before the end of turn 1 (visible grid g1) and after the human's turn-2 start (g2)
        let t: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        let hx = |k: &str| -> Vec<u8> { let h = t[k].as_str().unwrap(); (0..h.len() / 2).map(|j| u8::from_str_radix(&h[2 * j..2 * j + 2], 16).unwrap()).collect() };
        let rays_only = std::env::var_os("CTF_RAYDIFF").is_some();
        let (far, g1, g2, pr) = if rays_only { (hx("far0"), hx("g0"), hx("g0"), hx("p0")) } else { (hx("far"), hx("g1"), hx("g2"), hx("p2")) };
        let side = t["side"].as_u64().unwrap() as usize;
        let terrain: Vec<u8> = far.iter().zip(&g1).map(|(&x, &y)| { let v = if x != 72 { x } else { y }; if v < 19 { 46 } else { v } }).collect();
        let mut persons = vec![];
        for i in 0..2 * PER_SIDE {
            let b = &pr[i * 0x43..i * 0x43 + 0x43]; let u = |o: usize| u16::from_le_bytes([b[o], b[o + 1]]) as i32;
            if i / PER_SIDE == side && i % PER_SIDE < 13 { persons.push(Person { row: u(0), col: u(2), mp: b[14] as i32, stance: b[16].min(3), attrs: Attrs { movement: b[29].min(2), stealth: b[30].min(2), vision: b[31].min(2), agility: b[32].min(2) }, failed_attempts: 0, status: Status::Free, home: (u(0), u(2)) }); }
            else { persons.push(Person { row: 500, col: 500, mp: 0, stance: 0, attrs: Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 }, failed_attempts: 0, status: Status::Absent, home: (500, 500) }); }
        }
        let mut opts = Options::default(); opts.darkness = [true, true];
        app.g = Game::new(terrain, persons, PER_SIDE, [(50, 50), (50, 150)], opts);
        app.g.side = side as u8; app.ai = None;
        app.explored = [vec![false; 20000], vec![false; 20000]];
        app.explored[side] = if rays_only { vec![false; 20000] } else { g1.iter().map(|&c| c != 72).collect() };
        if t["dark"].as_u64() == Some(1) && !rays_only { app.apply_darkness(); } app.update_explored();
        let (mut miss, mut extra, mut same) = (vec![], vec![], 0);
        for c in 0..200usize { for r in 0..100usize { if rays_only && ((side == 1) == (c >= 100)) { continue; } let o = g2[c * 100 + r] != 72; let m = app.explored[side][c * 100 + r]; if o && !m { miss.push((r, c)); } else if m && !o { extra.push((r, c)); } else if o { same += 1; } } }
        if std::env::var_os("CTF_DARKLIST").is_some() { println!("MISS {:?}", miss); println!("EXTRA {:?}", extra); }
        println!("darkness diff: {same} cells seen by both, {} only the original, {} only ours; e.g. {:?} {:?}", miss.len(), extra.len(), miss.iter().take(6).collect::<Vec<_>>(), extra.iter().take(6).collect::<Vec<_>>());
        return;
    }
    if let Some(v) = std::env::var_os("CTF_AISIM") {
        // headless check of the computer player: it plays red against a human who only passes
        let persona: usize = v.to_string_lossy().parse().unwrap_or(6);
        let mut drng = Lcg(5);
        app.ai = Some(ai::Ai::new(1, persona, ai::defenders_for(persona, &mut drng, 13, ctf_rules::game::RULES_VERSION)));
        let t0 = std::time::Instant::now();
        for t in 1..=80 {
            let before: Vec<(i32, i32)> = (PER_SIDE..2 * PER_SIDE).map(|i| (app.g.persons[i].row, app.g.persons[i].col)).collect();
            app.end_turn();
            // metrics comparable with tools/ctfai_stats.py on the original's traces: people that moved, distance (Chebyshev) and advance towards the enemy half (columns)
            let mv: Vec<(i32, i32)> = (PER_SIDE..2 * PER_SIDE).zip(&before).filter(|(i, _)| app.g.persons[*i].status == Status::Free)
                .map(|(i, b)| ((app.g.persons[i].row - b.0).abs().max((app.g.persons[i].col - b.1).abs()), b.1 - app.g.persons[i].col)).filter(|m| m.0 > 0).collect();
            println!("STAT turn {t} moved {} avgdist {:.1} maxdist {} avgadv {:.1}", mv.len(), mv.iter().map(|m| m.0).sum::<i32>() as f32 / mv.len().max(1) as f32, mv.iter().map(|m| m.0).max().unwrap_or(0), mv.iter().map(|m| m.1).sum::<i32>() as f32 / mv.len().max(1) as f32);
            let free = (PER_SIDE..2 * PER_SIDE).filter(|&i| app.g.persons[i].status == Status::Free).count();
            let seen = app.explored[1].iter().enumerate().filter(|(k, &e)| e && (*k as i32 / ROWS) < 100).count();
            println!("turn {t}: mode_won={} red free {free} explored {}% of blue side, {:?}", app.mode == Mode::Won, seen / 100, t0.elapsed());
            if app.mode == Mode::Won { if let Some((t, l)) = &app.popup { println!("{t}: {l:?}"); } break; }
        }
        return;
    }
    // the server operator's file for /api/texts, from the full game in the game folder
    if let Some(p) = std::env::var_os("CTF_TEXTDUMP") {
        let b = exetext::Full::collect(&app.dir).and_then(|f| serde_json::to_vec(&f).ok()).expect("the full game's texts"); std::fs::write(p, b).expect("written"); return;
    }
    if start_online { app.open_online(); } else { app.login_on_open(); }
    let mut settings = std::fs::read_to_string(settings_path()).map(|t| DisplaySettings::from_text(&t)).unwrap_or_default();
    let mut space = sysmenu::Space::now();
    let mut window = sysmenu::make_window(app.opts.fullscreen, &space, settings.res_in(space.max(false)));
    let mut was_full = app.opts.fullscreen; let mut full_key = sysmenu::FullKey::default();
    let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
    if std::env::var_os("CTF_GLCHECK").is_some() { present::check(&mut window); return; }
    let mut screen = present::Screen::new(&window);
    if std::env::var_os("CTF_DEMO_AUTO").is_some() { app.start_demo(); }
    if std::env::var_os("CTF_SYS").is_some() { app.open_sys(); }
    app.show_callouts = true;
    let mut mouse_was_down = false;
    gamelog::start();
    app.update_check_start();
    let mut right_was_down = false;
    let mut foot_t0: Option<std::time::Instant> = None; let mut foot_k: i32 = 0; // sub-step (of the slide's 24) up to which the footfalls have been played
    let (mut pb_step, mut pb_slid) = (std::time::Instant::now(), false); // the playback's last step by PLAY, and whether it slid
    let mut swallow = false; // a click that closed a dialog must not also act on the board underneath
    let mut locked = false;
    let mut tap_was = false;
    if args.len() < 3 && std::env::var_os("CTF_NOTITLE").is_none() { welcome::play(&mut app, &mut window, &mut screen, &settings, &mut cv); }
    while window.is_open() {
        let mut keys = window.get_keys_pressed(KeyRepeat::Yes);
        { let (active, down) = (window.is_active(), window.get_keys()); app.active = active;
          // the repeats of a key held down since before must not answer a box: Enter on the games list closed "Playback Mode empty" unseen
          if app.popup.is_some() { let first = window.get_keys_pressed(KeyRepeat::No); keys.retain(|k| first.contains(k)); }
          lost_keys(active, &down, &mut keys); }
        LATCH.with(|l| l.set(None));
        // the flags fill the view after a capture; a new key or click goes straight to the box and does nothing else
        if app.demo.is_none() && app.filling() {
            let down = window.get_mouse_down(MouseButton::Left) || window.get_mouse_down(MouseButton::Right);
            let fresh = !window.get_keys_pressed(KeyRepeat::No).is_empty() || down && !tap_was;
            if fresh && app.fill_t.map_or(false, |t| t.elapsed().as_millis() > 400) { app.fill_t = None; } // (the taps of the walk itself do not count)
            tap_was = down; mouse_was_down = down; right_was_down = window.get_mouse_down(MouseButton::Right); locked = down; swallow = down;
            app.hold = None; app.auto = false; app.step_anim = None;
            app.keep_tick();
            let crt = fit(&window, &settings, &mut app, &mut cv);
            draw(&app, &mut cv, settings.filter, settings.integer_scale);
            serve_shot(&app, &cv);
            screen.show_game(&mut window, &crt, &cv, &app.board_art.borrow(), |w, h| sysmenu::part(w, h, app.opts.fullscreen, settings.res));
            continue;
        }
        // a press in a menu or box first shows on what it hits (row lit, button down), then acts
        let press = held(&window, locked, MouseButton::Left);
        app.btn_tone = false;
        let taps = app.taps();
        if press && !tap_was && app.callout_box.is_none() && app.cap_show.is_none() && !app.boot_box && (app.demo.is_none() || app.demo_asks()) {
            if let (Some(at), Some(p)) = (window.get_mouse_pos(MouseMode::Discard), pointer(&window, &settings, &mut app)) {
                let crt = fit(&window, &settings, &mut app, &mut cv);
                online::set_tap(Some(if app.banner_at().is_some() { app.fp } else { app.update.as_ref().map_or(p, |_| app.update_pointer(p)) }));
                for _ in 0..2 { draw(&app, &mut cv, settings.filter, settings.integer_scale); } // (the first round finds out whether a button is hit)
                let hit = online::btn_hit() && !(p.0 >= 480 && app.board_box() && !app.again_under(p)); online::set_tap(None);
                if hit { app.sfx(sound::Sfx::Click); app.btn_tone = true; } // all buttons sound here, once
                if taps {
                let t0 = std::time::Instant::now();
                screen.show_game(&mut window, &crt, &cv, &app.board_art.borrow(), |w, h| sysmenu::part(w, h, app.opts.fullscreen, settings.res));
                std::thread::sleep(std::time::Duration::from_millis(TAP_MS).saturating_sub(t0.elapsed()));
                keys.extend(window.get_keys_pressed(KeyRepeat::No)); { let (active, down) = (window.is_active(), window.get_keys()); lost_keys(active, &down, &mut keys); }
                LATCH.with(|l| l.set(Some(at)));
                }
            }
        }
        tap_was = press;
        if !keys.is_empty() { online::typed_now(); }
        app.social_active(!keys.is_empty() || press || window.get_mouse_down(MouseButton::Right), window.get_mouse_pos(MouseMode::Discard));
        // as this frame's press finds them: a box or Help window that the press itself opens must not take it too
        let (help_open, box_open) = (app.help.is_some(), app.popup.is_some() || app.confirm.is_some());
        // under "Computer Moving" / "Please wait" nothing takes the mouse or the keys; a button held then counts again only once it is let go
        if app.callout_box.is_some() || app.cap_show.is_some() { keys.clear(); locked = true; }
        else if !window.get_mouse_down(MouseButton::Left) && !window.get_mouse_down(MouseButton::Right) { locked = false; }
        if let Some((_, wy)) = window.get_scroll_wheel().filter(|_| !locked) { app.mouse_wheel(wy.round() as i32 + if wy != 0.0 && (wy.round() as i32) == 0 { wy.signum() as i32 } else { 0 }); }
        if app.boot_box { if keys.iter().any(|k| matches!(k, Key::Enter | Key::NumPadEnter | Key::Escape | Key::Space)) { app.boot_box = false; } keys.clear(); swallow = true; }
        app.alt = key_down(&window, Key::LeftAlt) || key_down(&window, Key::RightAlt);
        keys.retain(|k| *k != Key::F11);
        if full_key.pressed(key_down(&window, Key::F11), std::time::Instant::now()) { app.opts.fullscreen = !app.opts.fullscreen; let _ = app.opts.save(); }
        if app.opts.fullscreen != was_full { was_full = app.opts.fullscreen; screen.close(); space = sysmenu::Space::now(); window = sysmenu::make_window(was_full, &space, settings.res_in(space.max(false))); screen = present::Screen::new(&window); full_key.reopened(std::time::Instant::now()); }
        if let Some(a) = app.step_anim.as_ref() {
            if a.done() { if let Some(l) = a.sc_frames.last() { app.scroll = *l; } }
            else if let Some(v) = a.scroll_now() { app.scroll = v; }
        }
        if app.step_anim.as_ref().map_or(false, |a| a.done()) { app.step_anim = None; }
        // the footfalls of the original's step slide: at sub-steps 9 and 21 of its 24 (file 0x24724 / 0x2471A)
        if let Some(a) = app.step_anim.as_ref() {
            let sub = (a.slide_us() * 24 / (a.frame_us() * a.draws as u64).max(1)) as i32;
            let sub = if a.scrolling() { -1 } else { sub };
            if foot_t0 != Some(a.t0) { foot_t0 = Some(a.t0); foot_k = 0; }
            let mut fire = false;
            for mark in [9, 21] { if foot_k <= mark && sub >= mark { fire = true; foot_k = mark + 1; } }
            if fire { app.sfx(sound::Sfx::Foot); }
        } else { foot_k = 0; }
        app.whistle_due();
        if app.auto && !keys.is_empty() { app.hold = None; app.auto = false; keys.retain(|k| *k != Key::Escape); } // any key ends a walk that goes on by itself, Esc does nothing else
        if app.step_anim.is_some() { keys.clear(); } // keys pressed during a step are dropped, as in the original
        if app.mapedit.is_some() && app.sys.is_none() {
            let ks = std::mem::take(&mut keys);
            let pt = pointer(&window, &settings, &mut app);
            if let Some(p) = pt { app.mpos = p; }
            let (l, r) = (held(&window, locked, MouseButton::Left), held(&window, locked, MouseButton::Right));
            let sh = key_down(&window, Key::LeftShift) || key_down(&window, Key::RightShift);
            let ct = key_down(&window, Key::LeftCtrl) || key_down(&window, Key::RightCtrl);
            let dir = app.maps_dir().to_string();
            SHIFT.store(sh, std::sync::atomic::Ordering::Relaxed);
            if app.popup.is_some() || app.folder_ask.is_some() {
                // a message or the Drive / Directory box over the builder's file box
                let press = if l && !mouse_was_down { app.sfx(sound::Sfx::Click); pt } else { None };
                if let Some((_, t)) = &app.popup {
                    let ok = online::box_geometry(t.len(), 1).4[0];
                    if press.map_or(false, |p| online::in_rect(ok, p)) || ks.iter().any(|k| matches!(k, Key::Enter | Key::O | Key::Escape)) { app.popup = None; }
                } else { app.folder_input(&ks, press); }
                if let Some(e) = app.mapedit.as_mut() { e.left_was = l; e.eat = true; }
            }
            else if app.mapedit.is_some() { let due = app.edge_due(); let e = app.mapedit.as_mut().unwrap();
                app.frame = app.frame.wrapping_add(1);
                e.edge = due;
                e.input(&ks, pt, l, r, sh, ct, app.alt, &dir);
                let sys = std::mem::take(&mut e.want_sys);
                if e.done { app.mapedit = None; } else if sys { app.open_sys(); }
            }
            if let Some(drive) = app.mapedit.as_mut().and_then(|e| e.want_folder.take()) { app.ask_folder(drive); }
            let shift = newgame::path_line(&app, app.maps_dir(), "*.map").1 / 2;
            if let Some(e) = app.mapedit.as_mut() { e.file_shift = shift; }
            mouse_was_down = l; right_was_down = r;
            if app.mapedit.is_some() {
                let crt = fit(&window, &settings, &mut app, &mut cv);
                draw(&app, &mut cv, settings.filter, settings.integer_scale);
                screen.show_game(&mut window, &crt, &cv, &app.board_art.borrow(), |w, h| sysmenu::part(w, h, app.opts.fullscreen, settings.res));
                continue;
            }
        }
        if app.update.is_some() {
            let ks = std::mem::take(&mut keys);
            let down = held(&window, locked, MouseButton::Left);
            let pt = pointer(&window, &settings, &mut app);
            if let Some(p) = pt { app.mpos = app.update_pointer(p); }
            let click = if down && !mouse_was_down { app.sfx(sound::Sfx::Click); pt } else { None };
            app.update_input(&ks, click);
            mouse_was_down = down;
        }
        // a message box over the file box, the New Game boxes or a Help window comes first: only its OK button (or O, Enter, Esc) works
        if app.mode != Mode::Online && app.popup.is_some() && (app.picker.is_some() || app.newgame.is_some() || app.help.is_some()) {
            let pt = pointer(&window, &settings, &mut app);
            let ok = online::box_geometry(app.popup.as_ref().map_or(0, |p| p.1.len()), 1).4[0];
            let down = held(&window, locked, MouseButton::Left);
            if down && !mouse_was_down && pt.map_or(false, |p| online::in_rect(ok, p)) || keys.iter().any(|k| matches!(k, Key::Enter | Key::O | Key::Escape)) { app.popup = None; app.sfx(sound::Sfx::Click); }
            if down { swallow = true; }
            mouse_was_down = down; keys.clear();
        }
        if app.picker.is_some() {
            SHIFT.store(key_down(&window, Key::LeftShift) || key_down(&window, Key::RightShift), std::sync::atomic::Ordering::Relaxed);
            let ks = std::mem::take(&mut keys); app.picker_keys(&ks);
        }
        // F12 opens the Esc menu on the online screens as well (there Esc means back)
        if app.sys.is_none() && app.guide.is_none() && (app.title.is_some() || app.mode == Mode::Online) && app.demo.is_none() && app.popup.is_none() && app.picker.is_none() && keys.contains(&Key::F12) { app.open_sys(); keys.clear(); }
        if app.sys.is_some() {
            let down = held(&window, locked, MouseButton::Left);
            let pt = pointer(&window, &settings, &mut app);
            app.sys_input(&keys, pt.unwrap_or((-1, -1)), down, down && !mouse_was_down);
            mouse_was_down = down; keys.clear();
        }
        if let Some(r) = app.sys_req.take() {
            match r {
                sysmenu::Req::Filter(d) => settings.filter = if d < 0 { settings.filter.prev() } else { settings.filter.next() },
                sysmenu::Req::Size(d) => settings.step_size(d),
                sysmenu::Req::Res(d) => {
                    space = sysmenu::Space::now(); let max = space.max(was_full); settings.step_res(d, max, space.max(true));
                    if !was_full && !sysmenu::resize(&mut window, &space, settings.res_in(max)) { screen.close(); window = sysmenu::make_window(false, &space, settings.res_in(max)); screen = present::Screen::new(&window); }
                }
                sysmenu::Req::Fullscreen => app.opts.fullscreen = !app.opts.fullscreen,
            }
            let _ = std::fs::write(settings_path(), settings.to_text());
            let _ = app.opts.save();
        }
        app.sys_info = sysmenu::Info { size: settings.size_label(), res: settings.res_label(space.max(app.opts.fullscreen)), filter: match settings.filter { Filter::Off => "Off", Filter::Sharp => "Sharp", Filter::Crt => "CRT", Filter::CrtStrong => "CRT Strong" }, full: app.opts.fullscreen };
        if app.quit { break; }
        if app.mapedit.is_some() {
            // the Game Menu over the map builder: nothing below it gets this press
            app.mpos = pointer(&window, &settings, &mut app).unwrap_or((-1, -1)); app.mdown = mouse_was_down;
            right_was_down = held(&window, locked, MouseButton::Right);
            let modern = app.opts.modern;
            if let Some(e) = app.mapedit.as_mut() { e.set_modern(modern); e.left_was = mouse_was_down; e.right_was = right_was_down; e.eat = true; }
            let crt = fit(&window, &settings, &mut app, &mut cv);
            draw(&app, &mut cv, settings.filter, settings.integer_scale);
            screen.show_game(&mut window, &crt, &cv, &app.board_art.borrow(), |w, h| sysmenu::part(w, h, app.opts.fullscreen, settings.res));
            continue;
        }
        let front = alerts::in_front(&mut window);
        let said = app.social_tick(front);
        if let Some(t) = app.alerts_tick(front).or(said) { alerts::notify(&window, &t); }
        if app.guide_up() {
            // the guide has the screen, the mouse and the keys to itself; the network goes on
            let (down, pt) = (held(&window, locked, MouseButton::Left), pointer(&window, &settings, &mut app));
            app.mpos = pt.unwrap_or((-1, -1)); app.mdown = down;
            app.guide_input(&keys, pt.filter(|_| down && !mouse_was_down));
            mouse_was_down = down; swallow = down; right_was_down = held(&window, locked, MouseButton::Right);
            app.online_poll(); app.update_poll();
            let crt = fit(&window, &settings, &mut app, &mut cv);
            draw(&app, &mut cv, settings.filter, settings.integer_scale);
            serve_shot(&app, &cv);
            screen.show_game(&mut window, &crt, &cv, &app.board_art.borrow(), |w, h| sysmenu::part(w, h, app.opts.fullscreen, settings.res));
            continue;
        }
        if app.banner_up() && held(&window, locked, MouseButton::Left) && !mouse_was_down {
            pointer(&window, &settings, &mut app);
            if app.banner_click() { mouse_was_down = true; swallow = true; }
        }
        if app.demo.is_some() {
            let down = held(&window, locked, MouseButton::Left);
            let pt = pointer(&window, &settings, &mut app);
            let click = if down && !mouse_was_down { pt.or(Some((0, 0))) } else { None };
            app.demo_input(&keys, click);
            app.demo_tick();
            mouse_was_down = down; keys.clear();
        }
        // New Game from the title runs its dialogs over the title picture (their keys and clicks are handled further down, in Play mode)
        if app.title.is_some() && app.newgame.is_none() && app.help.is_none() && app.mode == Mode::Play { app.mode = Mode::Pass; }
        // (not while a chosen game waits to start: the File menu opened then stayed open unseen and took the first turn's keys)
        if app.title.is_some() && app.newgame.is_none() && app.help.is_none() && app.scores_ui.is_none() && app.defer_start.is_none() && app.demo.is_none() {
            if app.tmenu.is_none() { app.tmenu = Some(titlemenu::TitleMenu::new()); app.open_file_menu_quiet(); }
            if app.picker.is_some() {
                let down = held(&window, locked, MouseButton::Left);
                let pt = pointer(&window, &settings, &mut app);
                if down && !mouse_was_down { app.sfx(sound::Sfx::Click); if let Some(p) = pt { app.picker_click(p); } }
                keys.clear();
            }
            else if app.popup.is_some() {
                let pt = pointer(&window, &settings, &mut app);
                let ok = online::box_geometry(app.popup.as_ref().map_or(0, |p| p.1.len()), 1).4[0];
                let clicked = held(&window, locked, MouseButton::Left) && !mouse_was_down && pt.map_or(false, |p| online::in_rect(ok, p));
                if clicked || keys.contains(&Key::Enter) || keys.contains(&Key::Escape) || keys.contains(&Key::Space) { app.popup = None; app.sfx(sound::Sfx::Click); keys.clear(); }
            }
            else {
                let down = held(&window, locked, MouseButton::Left);
                let pt = pointer(&window, &settings, &mut app);
                app.title_input(&keys, pt, down, mouse_was_down);
            }
            mouse_was_down = held(&window, locked, MouseButton::Left); keys.clear();
        }
        if app.play_free() && app.stack_locked() {
            let big = key_down(&window, Key::LeftShift) || key_down(&window, Key::RightShift) || key_down(&window, Key::LeftCtrl) || key_down(&window, Key::RightCtrl);
            let ks = std::mem::take(&mut keys); app.locked_keys(&ks, big);
        }
        // a walk that goes on by itself ends with any key or click, and when a box opens; Esc and the click do nothing else
        if app.auto {
            let (l, right) = (held(&window, locked, MouseButton::Left) && !mouse_was_down, held(&window, locked, MouseButton::Right) && !right_was_down);
            let second = l && app.walk_since.elapsed().as_millis() < DOUBLE_MS; // the second half of a double click
            if !app.play_free() || right || (l && !second) || !keys.is_empty() { app.hold = None; app.auto = false; }
            if l { mouse_was_down = true; }
            if right { right_was_down = true; }
            keys.retain(|k| *k != Key::Escape);
        }
        if keys.contains(&Key::F12) && !app.letter_ask && !app.move_dlg && app.popup.is_none() && app.confirm.is_none() && app.menu.is_none() && !app.end_ask && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && app.help.is_none() && app.newgame.is_none() && !app.gmap && app.placing.is_none() && app.scores_ui.is_none() && app.mode != Mode::Playback && app.mode != Mode::Online { app.open_sys(); keys.clear(); }
        // Esc opens the Esc menu while playing, F10 the File menu (in the original both open File)
        if (keys.contains(&Key::Escape) || keys.contains(&Key::F10)) && !app.letter_ask && !app.move_dlg && app.popup.is_none() && app.confirm.is_none() && app.menu.is_none() && !app.end_ask && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && app.help.is_none() && app.newgame.is_none() && !app.gmap && app.placing.is_none() && app.scores_ui.is_none() && app.mode != Mode::Playback && app.mode != Mode::Online && app.mode == Mode::Play && app.title.is_none() && app.sys.is_none() { if keys.contains(&Key::F10) { app.open_file_menu(); } else { app.open_sys(); } keys.clear(); }
        app.online_poll(); app.guide_tick();
        app.text_tick();
        app.update_poll();
        let shift = key_down(&window, Key::LeftShift) || key_down(&window, Key::RightShift);
        SHIFT.store(shift, std::sync::atomic::Ordering::Relaxed);
        let ctrl = key_down(&window, Key::LeftCtrl) || key_down(&window, Key::RightCtrl);
        if keys.contains(&Key::F6) && app.play_free() && app.step_anim.is_none() && app.anim.is_none() && app.board_foe().is_some() { app.board_chat(); keys.clear(); }
        if keys.contains(&Key::F2) && matches!(app.mode, Mode::Play | Mode::Pass) { app.open_online(); keys.retain(|k| *k != Key::F2); }
        if app.mode == Mode::Play && app.popup.is_none() && app.confirm.is_none() && !app.end_ask && app.menu.is_none() && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && app.help.is_none() && app.newgame.is_none() && !app.gmap && app.placing.is_none()
            && (key_down(&window, Key::LeftAlt) || key_down(&window, Key::RightAlt)) && keys.contains(&Key::C) { app.open_menu(); keys.clear(); }
        if app.mode == Mode::Play && app.title.is_none() && app.popup.is_none() && app.confirm.is_none() && !app.end_ask && app.menu.is_none() && app.picker.is_none() && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && app.help.is_none() && app.newgame.is_none() && !app.gmap
            && (key_down(&window, Key::LeftAlt) || key_down(&window, Key::RightAlt)) && keys.contains(&Key::F) { app.open_file_menu(); keys.clear(); }
        if app.mode == Mode::Play && app.title.is_none() && app.popup.is_none() && app.confirm.is_none() && !app.end_ask && app.menu.is_none() && app.picker.is_none() && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && app.help.is_none() && app.newgame.is_none() && !app.gmap && app.placing.is_none()
            && app.alt && keys.contains(&Key::H) { app.open_help_menu(); keys.clear(); }
        { let p = app.mpos; let d = held(&window, locked, MouseButton::Left); app.bar_tick(p, d); }
        if app.gmap && !app.vision_on && app.mode == Mode::Play && !app.opts.modern && app.demo.is_none() {
            app.gmap_follow();
            app.gmap_keys(&keys, shift || ctrl);
            keys.clear();
        }
        if app.gmap && app.mode == Mode::Won && app.eog == 2 && app.popup.is_none() && !app.opts.modern { app.gmap_follow(); app.gmap_keys(&keys, shift || ctrl); keys.clear(); }
        if app.mode == Mode::Playback && app.demo.is_none() && app.viewer_log.is_empty() && app.popup.is_none() { app.playback_cancel(); }
        if !app.gmap { app.gm_mouse = None; }
        if app.gmap && !app.vision_on && app.mode == Mode::Play && app.opts.modern && app.demo.is_none() {
            // the original's GLOBAL MAP keyboard mode (HELP.TXT): arrows move the selection frame (Shift/Ctrl: 8 squares), Return closes and shows the frame's area,
            // Space toggles the team info (movement points and letters); any other key just closes
            let big = shift || ctrl;
            let mut f = app.gm_frame.unwrap_or(app.scroll);
            for k in &keys { match k {
                Key::Up => f.0 -= if big { 8 } else { 1 }, Key::Down => f.0 += if big { 8 } else { 1 },
                Key::Left => f.1 -= if big { 8 } else { 1 }, Key::Right => f.1 += if big { 8 } else { 1 },
                Key::Space => app.gm_info = !app.gm_info,
                Key::Enter => { app.scroll = (f.0.clamp(-1, ROWS - app.view.0), f.1.clamp(0, COLS - app.view.1)); app.gmap = false; app.gm_frame = None; app.learn_map_closed(); break; }
                Key::LeftShift | Key::RightShift | Key::LeftCtrl | Key::RightCtrl | Key::LeftAlt | Key::RightAlt | Key::LeftSuper | Key::RightSuper | Key::CapsLock | Key::NumLock | Key::ScrollLock | Key::Unknown => {}
                _ => { app.gmap = false; app.gm_frame = None; app.learn_map_closed(); break; }
            } }
            if app.gmap { app.gm_frame = Some((f.0.clamp(-1, ROWS - app.view.0), f.1.clamp(0, COLS - app.view.1))); }
            keys.clear();
        }
        if app.help.is_some() { let ks = std::mem::take(&mut keys); app.help_keys(&ks); }
        if app.newgame.is_some() { let ks = std::mem::take(&mut keys); app.newgame_keys(&ks); }
        if app.move_dlg && app.mode == Mode::Play && app.popup.is_none() { let ks = std::mem::take(&mut keys); app.move_keys(&ks); }
        if app.letter_ask && app.mode == Mode::Play && app.popup.is_none() { let ks = std::mem::take(&mut keys); app.letter_keys(&ks); }
        if app.mode == Mode::Won && app.popup.is_none() && app.eog >= 3 && app.scores_ui.is_none() && app.demo.is_none() { app.leave_finished_game(); mouse_was_down = true; }
        if app.mode == Mode::Won && app.popup.is_none() && app.eog == 0 && app.held_scores.is_some() && app.demo.is_none() { app.eog = 1; }
        if app.mode == Mode::Won && app.popup.is_none() && (app.eog == 1 || app.eog == 2) { let ks = std::mem::take(&mut keys); app.eog_keys(&ks); }
        if app.popup.is_none() && app.scores_ui.is_some() { let ks = std::mem::take(&mut keys); app.scores_keys(&ks); }
        if app.help.is_some() { let ks = std::mem::take(&mut keys); app.help_keys(&ks); }
        if app.settings_dlg { let ks = std::mem::take(&mut keys); app.settings_keys(&ks); }
        if app.opts_dlg.is_some() { let ks = std::mem::take(&mut keys); app.options_keys(&ks); }
        if app.sound_dlg.is_some() { let ks = std::mem::take(&mut keys); app.sound_keys(&ks); }
        if app.vision_dlg.is_some() { let ks = std::mem::take(&mut keys); app.vision_keys(&ks); }
        if app.vision_on { if keys.iter().any(|k| matches!(k, Key::Enter | Key::Escape | Key::Space)) { app.end_vision(); } keys.clear(); }
        if app.menu.is_some() { let ks = std::mem::take(&mut keys); app.menu_keys(&ks); }
        if app.end_ask { let ks = std::mem::take(&mut keys); app.end_ask_keys(&ks); }
        if let Some((_, _, t0)) = app.anim { let ms = t0.elapsed().as_millis(); let burst_ms = (app.anim_frames as u64 * app.anim_frame_us() / 1000) as u128; let end_ms = burst_ms + if app.cap_show.is_some() { CAP_HOLD_MS } else { 0 };
            if ms >= burst_ms { if let Some(t) = app.pb_tone.take() { if let Some(p) = &app.sound { p.stop_noise(); } app.sfx(t); }
                if let Some(cs) = app.cap_show.as_mut().filter(|c| !c.sung) { cs.sung = true; let won = cs.won; if let Some(p) = &app.sound { p.stop_noise(); } app.sfx(if won { sound::Sfx::Success } else { sound::Sfx::Fail }); } }
            if ms < burst_ms && ((ms > 450 && app.anim_rumble == 0) || (ms > 1000 && app.anim_rumble == 1)) { app.anim_rumble += 1; app.sfx(sound::Sfx::Rumble); } if ms >= end_ms { app.anim_rumble = 0; app.anim = None; app.cap_show = None; if let Some(p) = &app.sound { p.stop_noise(); } if let Some((t, l)) = app.anim_pop.take() { app.popup = Some((t, l)); } } else { keys.clear(); } }
        if app.popup.is_none() && app.mode == Mode::Play && app.demo.is_none() { if app.won_fill.is_some() { app.won_fill = None; app.panel_hold = None; app.sel = app.mine().find(|&i| app.g.persons[i].status == Status::Free).unwrap_or(app.side() * PER_SIDE); app.center_on(app.sel); } if !app.flag_queue.is_empty() { let n = app.flag_queue.remove(0); app.sfx(sound::Sfx::Error); app.pop("Your flag was captured!", &["You will lose when your flag is", &format!("captured {n} more time(s)"), ""]); } }
        if app.popup.is_some() {
            // the original's OK box (0x9EC2): O, Enter or Esc press the button; Space and every other key are ignored
            if keys.iter().any(|k| matches!(k, Key::Enter | Key::O | Key::Escape)) { app.popup = None; app.sfx(sound::Sfx::Click); }
            keys.clear();
        } else if app.confirm.is_some() {
            // the capture box is modal (0xCB06): Enter or O = OK, N or Esc = NO, nothing else counts
            let ks = std::mem::take(&mut keys);
            for k in ks { match k { Key::Enter | Key::O => { app.sfx(sound::Sfx::Click); app.do_capture(); break; } Key::Escape | Key::N => { app.sfx(sound::Sfx::Click); app.confirm = None; app.learn_capture_declined(); break; } _ => {} } }
        }
        // the pass box is an ordinary OK box (0x9EC2): O, Enter, Esc or a click on the button; other keys and clicks do nothing
        if app.mode == Mode::Pass && app.title.is_none() && app.help.is_none() && app.picker.is_none() { if keys.iter().any(|k| matches!(k, Key::Enter | Key::O | Key::Escape)) || held(&window, locked, MouseButton::Left) && !mouse_was_down && online::in_rect(online::box_geometry(0, 1).4[0], app.mpos) {
            if held(&window, locked, MouseButton::Left) { swallow = true; } // the click that leaves this screen must not also walk someone
            if app.ai_playback { app.ai_playback = false; app.playback_rewind(); app.mode = Mode::Playback; if !app.viewer_log.is_empty() { app.playback_next(); app.pb_run = app.opts.modern; pb_step = std::time::Instant::now(); pb_slid = app.step_anim.is_some(); } if app.viewer_log.is_empty() { app.playback_empty(); } } else { app.mode = Mode::Play; app.learn_turn_start(); if let Some(p) = app.after_pass.take() { app.popup = Some(p); } } } }
        else if app.mode == Mode::Online { app.online_typed(&keys, shift); }
        else if app.mode == Mode::Playback {
            for k in &keys {
                if app.pb_ask != 0 {
                    // the confirm box is modal: Enter or O = OK, N or Esc = NO
                    match k { Key::Enter | Key::O => { app.pb_ask = 0; app.playback_cancel(); break; } Key::Escape | Key::N => app.pb_ask = 0, _ => {} }
                    continue;
                }
                match k {
                    Key::Space | Key::Enter | Key::P => app.playback_next(),
                    Key::R => app.playback_rewind(),
                    Key::Escape | Key::C => app.pb_ask = 1,
                    _ => {}
                }
            }
        }
        else if app.mode == Mode::Play && app.placing.is_some() {
            for k in &keys { match k {
                Key::Enter | Key::O => app.placing_finish(),
                Key::Up => app.scroll.0 = (app.scroll.0 - 8).max(-1), Key::Down => app.scroll.0 = (app.scroll.0 + 8).min(ROWS - app.view.0),
                Key::Left => app.scroll.1 = (app.scroll.1 - 8).max(0), Key::Right => app.scroll.1 = (app.scroll.1 + 8).min(COLS - app.view.1),
                _ => {}
            } }
        }
        else if app.mode == Mode::Play {
            for k in &keys { match k {
                // the original's keyboard (checked key by key against the original): digits 1-4 set the stance, Space/N and P select the next/previous
                // person, E ends the turn, Enter/M the whole map, G the grid, H/F1 help, L select by letter, O options, S save, V vision; every other key shows "Press H key for help"
                Key::Key1 => app.set_stance(2), Key::Key2 => app.set_stance(1),
                Key::Key3 => app.set_stance(0), Key::Key4 => app.set_stance(3),
                Key::Space | Key::N | Key::P => app.step_person(*k == Key::P),
                // modern controls: the next person who can still move
                Key::Tab if app.opts.modern => if !app.alt { if let Some(n) = app.next_mover() { app.select(n); } }
                Key::E => { app.learn_end_turn(); }
                Key::Enter | Key::M => { app.gmap = true; }
                Key::G => { app.opts.grid = !app.opts.grid; let _ = app.opts.save(); }
                Key::O => app.open_options(),
                Key::S => if app.etext.look().is_some() { app.open_sound() } else { app.open_save() },
                Key::L => app.letter_ask = true,
                Key::C => { let p = &app.g.persons[app.sel]; app.scroll = (app.mid_row(p.row), app.mid_col(p.col)); }
                Key::I => app.name_under_pointer(),
                Key::V => app.open_vision(),
                Key::H | Key::F1 => app.open_help_menu(),
                Key::Key9 => if app.cheat && app.online.is_none() { app.g.persons[app.sel].mp = 99; },
                // as in the original: arrows (and Home/PgUp/End/PgDn, or the keypad) move the person, Ctrl+arrows scroll the view 8 squares
                Key::Up | Key::NumPad8 if ctrl || shift => app.scroll.0 = (app.scroll.0 - 8).max(-1), Key::Down | Key::NumPad2 if ctrl || shift => app.scroll.0 = (app.scroll.0 + 8).min(ROWS - app.view.0),
                Key::Left | Key::NumPad4 if ctrl || shift => app.scroll.1 = (app.scroll.1 - 8).max(0), Key::Right | Key::NumPad6 if ctrl || shift => app.scroll.1 = (app.scroll.1 + 8).min(COLS - app.view.1),
                Key::Up | Key::NumPad8 => app.do_step(Dir::N), Key::Down | Key::NumPad2 => app.do_step(Dir::S),
                Key::Left | Key::NumPad4 => app.do_step(Dir::W), Key::Right | Key::NumPad6 => app.do_step(Dir::E),
                Key::Home | Key::NumPad7 => app.do_step(Dir::NW), Key::PageUp | Key::NumPad9 => app.do_step(Dir::NE),
                Key::End | Key::NumPad1 => app.do_step(Dir::SW), Key::PageDown | Key::NumPad3 => app.do_step(Dir::SE),
                Key::Escape | Key::F2 | Key::F9 | Key::F10 | Key::F11 | Key::F12 | Key::LeftShift | Key::RightShift | Key::LeftCtrl | Key::RightCtrl | Key::LeftAlt | Key::RightAlt | Key::LeftSuper | Key::RightSuper | Key::CapsLock => {}
                _ => app.pop("Press H key for help", &[]),
            } if app.mode != Mode::Play { break; } }
        }
        for k in &keys { match k {
            Key::F9 => { settings.filter = settings.filter.next(); let _ = std::fs::write(settings_path(), settings.to_text()); }
            _ => {}
        } }
        app.frame = app.frame.wrapping_add(1);
        if app.popup.is_none() { app.startup_up = false; if let Some(d) = app.pending_step.take() { if app.mode == Mode::Play { app.prisoner_done = true; app.step_now(d); app.prisoner_done = false; } } }
        if app.popup.is_none() && !app.startup_boxes.is_empty() { app.popup = Some(app.startup_boxes.remove(0)); app.startup_up = true; }
        if app.popup.is_none() && app.mode == Mode::Playback && !app.pb_boxes.is_empty() { app.popup = Some(app.pb_boxes.remove(0)); }
        if app.pb_resume && app.popup.is_none() { app.pb_resume = false; if app.mode == Mode::Playback { app.playback_next(); } }
        app.offer_end_turn();
        if app.popup.is_none() && app.mode == Mode::Play && app.anim.is_none() && !app.after_more.is_empty() { app.popup = Some(app.after_more.remove(0)); }
        if app.popup.is_none() && app.help.is_none() && !app.learn_queue.is_empty() { let (t, l, co) = app.learn_queue.remove(0); app.popup_co = co.map(|c| (c, t.clone())); app.popup = Some((t, l)); app.sfx(sound::Sfx::Intro); }
        app.learn_tick();
        if app.mode == Mode::Play { let cur = (app.sel, app.g.persons[app.sel].stance); if cur.0 == app.last_stance.0 && cur.1 != app.last_stance.1 { app.sfx(sound::Sfx::Stance); app.learn_stance(cur.1); } app.last_stance = cur; }
        if app.opts.modern { let e = if app.play_free() || app.review_free() { app.edge } else { (0, 0) }; app.glide_on(e); }
        else if app.opts.edge && app.mode == Mode::Play && app.frame % app.opts.scroll_frames() == 0 && app.popup.is_none() && app.menu.is_none() && !app.end_ask && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() {
            // the original's edges are the field's; the modern controls use the window's (glide.rs)
            let (px, py) = app.fp; let (x1, y1) = (app.pic.0 - 160, app.pic.1 - 30);
            let (dy, dx) = if px >= 0 && px < x1 && py >= 0 && py < y1 {
                (if py < 3 { -1 } else { (py >= y1 - 3) as i32 }, if px < 3 { -1 } else { (px >= x1 - 3) as i32 })
            } else { (0, 0) };
            app.scroll = (if dy == 0 { app.scroll.0 } else { (app.scroll.0 + dy).clamp(-1, ROWS - app.view.0) }, if dx == 0 { app.scroll.1 } else { (app.scroll.1 + dx).clamp(0, COLS - app.view.1) });
        }
        app.mdown = held(&window, locked, MouseButton::Left);
        app.mpos = pointer(&window, &settings, &mut app).unwrap_or((-1, -1));
        if app.mode == Mode::Playback && app.help.is_some() { app.pb_bar = true; }
        let down = held(&window, locked, MouseButton::Left);
        let modal_now = app.boot_box || app.popup.is_some() || app.confirm.is_some() || app.letter_ask || app.pb_ask != 0 || app.end_ask || app.menu.is_some() || app.opts_dlg.is_some() || app.sound_dlg.is_some() || app.vision_dlg.is_some()
            || app.settings_dlg || app.help.is_some() || app.newgame.is_some() || app.scores_ui.is_some() || app.picker.is_some() || app.gmap || app.vision_on || app.sys.is_some();
        if down && !mouse_was_down && modal_now { swallow = true; }
        if !down { swallow = false; }
        // PLAY goes on for as long as the button is held (0x25C9A polls the button, not the click): the next step follows
        // the slide, or 300 ms where nothing slides; a box ends it until the button is pressed anew
        if app.mode == Mode::Playback && app.demo.is_none() && down && mouse_was_down && !swallow && app.pb_btn == Some(0) && online::in_rect(PB_BUTTONS[0], app.mpos) {
            if modal_now || !app.pb_boxes.is_empty() || app.anim_pop.is_some() { swallow = true; }
            else if app.step_anim.is_none() && app.anim.is_none() && pb_step.elapsed().as_millis() >= if pb_slid { 150 } else { 300 } {
                app.playback_next(); pb_step = std::time::Instant::now(); pb_slid = app.step_anim.is_some();
            }
        }
        // an online turn: its playback begins without a click (modern controls play on, the original ones show the first box as in a game on one computer)
        if app.pb_auto && app.mode != Mode::Playback { app.pb_auto = false; }
        if app.pb_auto && !down && !modal_now { app.pb_auto = false; if app.play_next == 0 { app.playback_next(); app.pb_run = app.opts.modern; pb_step = std::time::Instant::now(); pb_slid = app.step_anim.is_some(); } }
        // modern controls: one click on PLAY plays on by itself; every box waits for its OK, another click on PLAY or any other button stops it
        if app.pb_run {
            if app.mode != Mode::Playback || app.demo.is_some() || app.pb_ask != 0 || app.help.is_some() || app.play_next == 0 && !modal_now && !app.pb_resume { app.pb_run = false; }
            else if !down && !modal_now && !app.pb_resume && app.pb_boxes.is_empty() && app.anim_pop.is_none() && app.step_anim.is_none() && app.anim.is_none() && pb_step.elapsed().as_millis() >= if pb_slid { 150 } else { 300 } {
                app.playback_next(); pb_step = std::time::Instant::now(); pb_slid = app.step_anim.is_some();
            }
        }
        if down && !mouse_was_down && app.mode == Mode::Playback && !help_open {
            {
                if let Some((sx, sy)) = pointer(&window, &settings, &mut app) {
                    if app.pb_ask != 0 {
                        let r = online::box_geometry(0, 2).4;
                        if online::in_rect(r[0], (sx as i32, sy as i32)) { app.pb_ask = 0; app.playback_cancel(); } else if online::in_rect(r[1], (sx as i32, sy as i32)) { app.pb_ask = 0; }
                    } else if let Some(lines) = app.popup.as_ref().map(|p| p.1.len()) {
                        // OK of "... is the next person you saw move" and the other boxes of the playback
                        if box_open && online::in_rect(online::box_geometry(lines, 1).4[0], (sx as i32, sy as i32)) { app.popup = None; app.sfx(sound::Sfx::Click); }
                    } else if app.help.is_none() {
                        match PB_BUTTONS.iter().position(|r| online::in_rect(*r, (sx as i32, sy as i32))) { Some(0) if app.pb_run => app.pb_run = false, Some(0) => { app.pb_btn = Some(0); app.pb_run = app.opts.modern; app.playback_next(); pb_step = std::time::Instant::now(); pb_slid = app.step_anim.is_some(); } Some(1) => { app.pb_btn = Some(1); app.playback_rewind() } Some(2) => { app.pb_btn = Some(2); app.pb_ask = 1 } Some(3) => { app.pb_btn = Some(3); app.open_help(6) } _ => {} }
                    }
                }
            }
        }
        if down && !mouse_was_down && app.mode == Mode::Online {
            {
                if let Some((sx, sy)) = pointer(&window, &settings, &mut app) { app.online_click(sx as i32, sy as i32); if app.mode != Mode::Online { swallow = true; } }
            }
        }
        if down && !mouse_was_down && (app.mode == Mode::Online || (app.mode == Mode::Won && app.scores_ui.is_some() && app.popup.is_none()) || ((app.mode == Mode::Play || help_open || app.title.is_some()) && (app.picker.is_some() || app.scores_ui.is_some() || app.newgame.is_some() || app.help.is_some() || app.settings_dlg || app.opts_dlg.is_some() || app.sound_dlg.is_some() || app.vision_dlg.is_some() || app.end_ask))) { app.sfx(sound::Sfx::Click); } // buttons click like the game's popups
        if app.demo.is_some() {}
        else if app.mode != Mode::Online && app.help.is_some() { if down && !mouse_was_down && help_open { app.help_click(app.mpos); } }
        else if app.picker.is_some() { if down && !mouse_was_down { app.picker_click(app.mpos); } }
        else if app.mode == Mode::Won && app.popup.is_some() { if down && !mouse_was_down { let n = app.popup.as_ref().map_or(0, |p| p.1.len()); if app.end_box() { if online::in_rect(online::again_rect(n), app.mpos) { app.rematch_here(); } else if online::in_rect(online::box_geometry(n, 2).4[0], app.mpos) { app.popup = None; app.sfx(sound::Sfx::Click); } } else if online::in_rect(online::box_geometry(n, 1).4[0], app.mpos) { app.popup = None; app.sfx(sound::Sfx::Click); } } }
        else if app.mode == Mode::Won && app.popup.is_none() && (app.eog == 1 || app.eog == 2) {
            if app.gmap && !app.opts.modern && !app.again_under(app.mpos) { if down && !mouse_was_down { app.gm_info = !app.gm_info; } else if held(&window, locked, MouseButton::Right) && !right_was_down { app.gmap_close(); } }
            // Modern controls: a click on the whole map goes there, as during the game
            else if down && !mouse_was_down && app.gmap && dialogs::on_gmap(app.mpos) { app.gmap_click(app.mpos); }
            else if down && !mouse_was_down { app.eog_click(app.mpos); }
            // the review (0x17B06): a right click shows the whole map, or closes it
            else if app.eog == 2 && held(&window, locked, MouseButton::Right) && !right_was_down { app.gmap = !app.gmap; }
        }
        else if app.scores_ui.is_some() { if down && !mouse_was_down { app.scores_click(app.mpos); } }
        else if app.mode == Mode::Play && app.newgame.is_some() { if down && !mouse_was_down { app.newgame_click(app.mpos); } }
        else if app.mode == Mode::Play && app.gmap && !app.vision_on { if !app.opts.modern { if down && !mouse_was_down { app.gm_info = !app.gm_info; } else if held(&window, locked, MouseButton::Right) && !right_was_down { app.gmap_close(); } } else if down && !mouse_was_down { app.gmap_click(app.mpos); } else if held(&window, locked, MouseButton::Right) && !right_was_down { app.gmap = false; app.gm_frame = None; app.learn_map_closed(); } }
        else if app.mode == Mode::Play && app.settings_dlg { if down && !mouse_was_down { app.settings_click(app.mpos); } }
        else if app.mode == Mode::Play && app.opts_dlg.is_some() { if down && !mouse_was_down { app.options_click(app.mpos); } }
        else if app.mode == Mode::Play && app.sound_dlg.is_some() { if down && !mouse_was_down { app.sound_click(app.mpos); } }
        else if app.mode == Mode::Play && app.vision_dlg.is_some() { if down && !mouse_was_down { app.vision_click(app.mpos); } }
        else if app.mode == Mode::Play && app.vision_on { if down && !mouse_was_down && online::in_rect(vision::PANEL_OK, app.mpos) { app.end_vision(); } }
        else if app.mode == Mode::Play && app.menu.is_some() { app.menu_mouse(app.mpos, down && !mouse_was_down); }
        else if app.mode == Mode::Play && app.end_ask { if down && !mouse_was_down { app.end_ask_click(app.mpos); } }
        else if app.mode == Mode::Play && app.title.is_none() && app.sys.is_none() && !app.vision_on && held(&window, locked, MouseButton::Right) && app.popup.is_none() && app.confirm.is_none() && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && !app.gmap && app.placing.is_none() && !right_was_down { if app.stack_locked() { app.stacked_notice(); } else if app.opts.modern && app.picked { app.picked = false; app.sfx(sound::Sfx::Click); } else { app.gmap = true; } }  // the original shows the whole map on a right press (no menu)
        right_was_down = held(&window, locked, MouseButton::Right);
        if down && !mouse_was_down && app.move_dlg && app.mode == Mode::Play { app.move_click(app.fp); swallow = true; app.hold = None; }
        if down && !mouse_was_down && !swallow && !modal_now && app.mode == Mode::Play && app.mpos.1 >= 0 && app.mpos.1 < 23 && app.mpos.0 >= 0 && app.mpos.0 < 176 {
            // a click on the top bar opens the menu under the pointer
            if let Some(id) = App::bar_title_at(app.mpos) { if app.stack_locked() { app.stacked_notice(); } else { app.open_bar(id); } }
        }
        if down && !mouse_was_down && (!swallow || box_open) && app.mode == Mode::Play && !app.letter_ask && app.menu.is_none() && app.picker.is_none() && !app.end_ask && app.opts_dlg.is_none() && app.sound_dlg.is_none() && app.vision_dlg.is_none() && !app.settings_dlg && app.help.is_none() && app.newgame.is_none() && !app.gmap {
            {
                if let Some((sx, sy)) = pointer(&window, &settings, &mut app) {
                    let (sx, sy) = (sx as i32, sy as i32);
                    let inside = |r: &(i32, i32, i32, i32)| sx >= r.0 && sx < r.0 + r.2 && sy >= r.1 && sy < r.1 + r.3;
                    if app.popup.is_some() || app.confirm.is_some() {
                        let nb = if app.popup.is_some() { 1 } else { 2 };
                        let nl = app.popup.as_ref().map(|p| p.1.len()).unwrap_or(2);
                        let rects = online::box_geometry(nl, nb).4;
                        if let Some(k) = rects.iter().position(inside) {
                            if app.popup.is_some() { app.popup = None; app.sfx(sound::Sfx::Click); }
                            else if k == 0 { app.do_capture(); } else { app.confirm = None; app.learn_capture_declined(); }
                        }
                        mouse_was_down = down; continue;
                    }
                    if app.placing.is_some() {
                        if sx < 480 { if let Some((r, c)) = app.tile_under() { app.placing_click(r, c); } } else { app.placing_panel(sx, sy); }
                        mouse_was_down = down; continue;
                    }
                    let (sx, sy) = (sx as f32, sy as f32);
                    // stacked (0x10F48): on the panel only the four stance buttons work; every other click there, and the bar, says message 311
                    // (measured in the original: its stance-button test uses the wrong rows, 153..=183 instead of the drawn 226..257)
                    if app.stack_locked() && app.popup.is_none() && sx >= 480.0 {
                        if (153.0..=183.0).contains(&sy) && (493.0..=627.0).contains(&sx) { let k = ((sx as i32 - 493) / 35) as usize; if k < 4 && (sx as i32 - 493) % 35 < 31 { app.set_stance([2u8, 1, 0, 3][k]); } } else { app.stacked_notice(); }
                        mouse_was_down = down; continue;
                    }
                    app.click_panel(sx as i32, sy as i32);
                    let land = app.tile_under();
                    let modern = app.opts.modern && !app.stack_locked();
                    if let Some((r, c)) = land.filter(|_| modern) {
                        let own = app.mine().find(|&i| app.g.persons[i].status == Status::Free && (app.g.persons[i].row, app.g.persons[i].col) == (r, c));
                        // the second click of a double click: the person is selected and the view goes there (the first may have moved the view)
                        let twice = app.last_pick.take().filter(|(t, p, _)| t.elapsed().as_millis() < DOUBLE_MS && (p.0 - app.fp.0).abs().max((p.1 - app.fp.1).abs()) < 6).map(|l| l.2);
                        if let Some(i) = twice { app.select(i); let p = &app.g.persons[i]; app.scroll = (app.mid_row(p.row), app.mid_col(p.col)); }
                        else if app.fp.1 >= 24 { match modern_click(own, app.sel, app.picked) {
                            Click::Select(i) => { app.select(i); app.learn_select(); app.last_pick = Some((std::time::Instant::now(), app.fp, i)); }
                            Click::Deselect => { app.last_pick = Some((std::time::Instant::now(), app.fp, app.sel)); app.picked = false; app.sfx(sound::Sfx::Click); }
                            Click::Camera => app.scroll = (app.mid_row(r), app.mid_col(c)),
                            Click::Walk => {
                                let p = &app.g.persons[app.sel];
                                if p.status != Status::Free {} else if app.tile_screen((p.row, p.col)).is_none() { app.not_on_screen(); } else { app.hold = Some((r, c)); app.walk_since = std::time::Instant::now(); }
                            }
                        } }
                    } else if let Some((r, c)) = land {
                        if let Some(i) = app.mine().find(|&i| app.g.persons[i].status == Status::Free && app.g.persons[i].row == r && app.g.persons[i].col == c) { if i == app.sel && app.mode == Mode::Play && app.placing.is_none() { app.move_dlg = true; } else { app.select(i); app.learn_select(); } }
                        else if app.mode == Mode::Play && sx < 480.0 && app.g.persons[app.sel].status == Status::Free {
                            // message 321 (0x10243 / 0x10292): the walker must be inside the visible 20 x 19 squares
                            let p = &app.g.persons[app.sel];
                            if p.col < app.scroll.1 || p.col >= app.scroll.1 + app.view.1 || p.row < app.scroll.0 || p.row >= app.scroll.0 + app.view.0 - 1 { app.not_on_screen(); }
                            else { app.hold = Some((r, c)); }
                        }
                    }
                }
            }
        }
        mouse_was_down = down;
        if !down && app.hold.is_some() && !app.auto {
            // modern controls: a short click sends the walker all the way, a longer press walks for as long as it lasts
            if app.opts.modern && app.play_free() && app.walk_since.elapsed().as_millis() < CLICK_MS { app.auto = true; app.auto_seen = app.visible_enemies(); } else { app.hold = None; }
        }
        if app.hold.is_none() { app.auto = false; }
        if swallow { app.hold = None; }
        // as in the original (0x220EB): while the button is held the goal follows the pointer, and the walk stops when the pointer is back on the person's own square
        if down && app.hold.is_some() && app.mpos.0 < 480 && app.mpos.1 >= 24 {
            if let Some((r, c)) = app.tile_under() {
                let me = (app.g.persons[app.sel].row, app.g.persons[app.sel].col);
                app.hold = if (r, c) == me { None } else { Some((r, c)) };
            }
        }
        if app.hold.is_some() && app.popup.is_none() && app.menu.is_none() && app.confirm.is_none() { app.hold_step(); }
        app.keep_tick();
        let crt = fit(&window, &settings, &mut app, &mut cv);
        let wanted = app.route_wanted();
        let p = &app.g.persons[app.sel]; let key = (app.sel, app.actions.len(), app.turn as i64, app.g.side, p.mp, p.stance, app.vision_on, (p.row, p.col));
        if let Some(w) = app.walk_route() { app.route_now = Some(w); app.route_key = Default::default(); }
        else if wanted.is_none() || app.route_key != key || app.route_now.as_ref().map(|r| r.0) != wanted { app.route_now = wanted.map(|q| (q, app.route(app.sel, q))); app.route_key = key; }
        if app.hold.is_none() { app.way = None; }
        draw(&app, &mut cv, settings.filter, settings.integer_scale);
        serve_shot(&app, &cv);
        screen.show_game(&mut window, &crt, &cv, &app.board_art.borrow(), |w, h| sysmenu::part(w, h, app.opts.fullscreen, settings.res));
        // work that waited for its callout box to be on screen
        if app.callout_box.is_some() && app.callout_since.elapsed() >= callout_min(app.callout_box.unwrap_or(0)) {
            if app.defer_end_turn { app.defer_end_turn = false; app.defer_run = true; app.end_turn(); app.callout_box = None; }
            else if let Some(n) = app.defer_start.take() { app.start_go = true; app.newgame = Some(n); app.start_pick(); app.start_go = false; app.callout_box = None; }
            else { app.callout_box = None; }
        }
    }
}

/// Parity checks: while CTF_SHOTDIR is set, the existence of <dir>/req makes the raw 640x480 frame appear as <dir>/shot.ppm.
fn serve_shot(app: &App, cv: &Canvas) {
    if let Some(d) = std::env::var_os("CTF_SHOTDIR") {
        let req = std::path::Path::new(&d).join("req");
        if req.exists() {
            let mut f = format!("P6\n{} {}\n255\n", cv.w, cv.h).into_bytes();
            for &c in &cv.buf { f.extend_from_slice(&[(c >> 16) as u8, (c >> 8) as u8, c as u8]); }
            let _ = std::fs::write(std::path::Path::new(&d).join("shot.ppm"), f); let _ = std::fs::remove_file(req);
            // the terrain ids (row-major, ROWS x COLS) and the scroll position, so a capture can be matched to the map
            let mut m = vec![app.scroll.0 as u8, app.scroll.1 as u8]; for r in 0..ROWS { for c in 0..COLS { m.push(app.g.tile(r, c)); } }
            let _ = std::fs::write(std::path::Path::new(&d).join("map.bin"), m);
        }
    }
}

fn b64(s: &str) -> Vec<u8> {
    let t = |c: u8| match c { b'A'..=b'Z' => c - 65, b'a'..=b'z' => c - 71, b'0'..=b'9' => c + 4, b'+' => 62, b'/' => 63, _ => 255 };
    let (mut out, mut acc, mut n) = (vec![], 0u32, 0);
    for c in s.bytes() { let v = t(c); if v == 255 { continue; } acc = acc << 6 | v as u32; n += 6; if n >= 8 { n -= 8; out.push((acc >> n) as u8); acc &= (1 << n) - 1; } }
    out
}

#[cfg(test)]
mod walk_tests {
    use super::*;
    // (client scroll row, col) before, square entered (row, col), step (dr, dc), expected number of scroll frames and the final view.
    // Measured on the original (hold-walk, DS:0xF087 SCROLLR / 0xF089 SCROLLC polled; SCROLLR = client row + 1).
    #[test]
    fn scroll_plan_east_west_north_south() {
        // east at dc = 17: 11 frames, one column each (26 -> 37), row untouched
        let p = scroll_plan((5, 26), (15, 43), (0, 1), (VIEW, VIEW));
        assert_eq!(p.len(), 11); assert_eq!(p[0], (5, 27)); assert_eq!(*p.last().unwrap(), (5, 37));
        // the same square reached by a vertical step does not scroll columns at exactly dc = 17
        assert!(scroll_plan((5, 26), (15, 43), (1, 0), (VIEW, VIEW)).is_empty());
        // nothing near an edge: nothing
        assert!(scroll_plan((5, 26), (15, 36), (0, 1), (VIEW, VIEW)).is_empty());
        // west at dc = 2: 11 frames to the left
        let p = scroll_plan((5, 26), (15, 28), (0, -1), (VIEW, VIEW)); assert_eq!(p.len(), 11); assert_eq!(*p.last().unwrap(), (5, 15));
        // south at row offset 16 (SCROLLR 6 -> r 22): 10 frames down
        let p = scroll_plan((5, 26), (22, 36), (1, 0), (VIEW, VIEW)); assert_eq!(p.len(), 10); assert_eq!(*p.last().unwrap(), (15, 26));
        // north at row offset 2 (r = SCROLLR + 2 = 8): up until SCROLLR 0
        let p = scroll_plan((5, 26), (8, 36), (-1, 0), (VIEW, VIEW)); assert_eq!(p.len(), 6); assert_eq!(*p.last().unwrap(), (-1, 26)); // SCROLLR 6 reaches 0 = client row -1 (map row 0 right under the menu bar) after 6 of the 10 frames
    }
    #[test]
    fn step_frame_ticks_follow_terrain_class_not_cost() {
        // measured in guest ticks: run light 40, run heavy 108, walk light 64, crawl light 88
        let t = |stance: u8, class: i32| { let a = StepAnim::new(false, 0, (0, 0), (0, 1), stance, true, false, 0, class, false); a.frame_us() * a.draws as u64 / StepAnim::TICK_US };
        assert_eq!(t(3, 1), 40); assert_eq!(t(3, 3), 108); assert_eq!(t(2, 1), 64); assert_eq!(t(1, 1), 88);
        assert_eq!(t(2, 2), 128); assert_eq!(t(1, 3), 264);
    }
}

/// The original's search for the next person (0x2510E) of `side`'s `n` people after `sel`: first somebody with 3 or more points on the half of the field where
/// the selected person stands, then on the other half; when there is nobody, the same with any points at all. `at`: column and points of a person who is free.
fn next_of(side: usize, n: usize, sel: usize, at: &dyn Fn(usize) -> Option<(i32, i32)>) -> Option<usize> {
    let (first, last) = (side * PER_SIDE, side * PER_SIDE + n - 1);
    // the middle zone counts to the other side's half: columns 1..=102 for Blue, 97..=198 for Red
    let away = |c: i32| if side == 1 { c <= 0x66 } else { c >= 0x61 };
    let mut zone = at(sel).map_or(false, |p| away(p.0));
    let mut cur = sel;
    for k in 1..6 * n {
        if cur >= last { zone = !zone; cur = first; } else { cur += 1; }
        if let Some((c, mp)) = at(cur) { if cur != sel && away(c) == zone && (k >= 2 * n || mp >= 3) { return Some(cur); } }
    }
    None
}

#[cfg(test)]
mod rule_tests {
    use super::*;
    /// The name table: the computer's half is shuffled, the other stays; a broken table in a file is not taken.
    #[test]
    fn names_are_shuffled_for_the_computer_only() {
        let mut t: [u8; 48] = std::array::from_fn(|i| i as u8);
        online::shuffle_names_in(&mut t, 0, 5);
        assert_ne!(t[..24], std::array::from_fn::<u8, 24, _>(|i| i as u8)); assert_eq!(t[24..], std::array::from_fn::<u8, 24, _>(|i| i as u8 + 24));
        assert_eq!(online::names_in(&t), t);
        t[3] = t[4]; assert_eq!(online::names_in(&t)[3], 3);
    }
    /// Played in the original (Blue, key N): 25, 27 and 28 had 2, 2 and 1 points left and were passed over.
    #[test]
    fn next_person_like_the_original() {
        let cols = [185, 169, 179, 153, 118, 139, 127, 100, 101, 100, 101, 100, 101]; let mp = [30, 2, 30, 2, 1, 10, 20, 30, 20, 30, 20, 20, 30];
        let next = |mp: &[i32], sel: usize| next_of(1, 13, sel, &|i| Some((cols[i - 24], mp[i - 24])));
        let mut v = vec![28]; for _ in 0..16 { v.push(next(&mp, *v.last().unwrap()).unwrap()); }
        assert_eq!(v, [28, 29, 30, 31, 32, 33, 34, 35, 36, 24, 26, 29, 30, 31, 32, 33, 34]);
        // from the code: the own half first (24 is passed over for 26 only when it stands on the other one)
        let two = |a: i32, b: i32| next_of(1, 3, 24, &|i| [Some((150, 0)), Some((a, 9)), Some((b, 9))][i - 24]);
        assert_eq!((two(50, 150), two(150, 50), two(50, 50)), (Some(26), Some(25), Some(25)));
        // nobody with 3 points: anyone else; alone: nobody
        assert_eq!(next(&[1; 13], 24), Some(25));
        assert_eq!(next_of(0, 3, 1, &|i| (i == 1).then_some((20, 9))), None);
    }
}

#[cfg(test)]
mod place_tests {
    use super::*;
    /// Shareware v1.4 (CTF_SW_DIR = a folder with CAPTURE.EXE / CAPTURE.BIN): its built-in map loads, and a new game puts everyone on passable ground,
    /// which is what the online server checks when a game is created.
    #[test]
    fn shareware_builtin_map_makes_a_legal_online_start() {
        let Ok(dir) = std::env::var("CTF_SW_DIR") else { return };
        assert!(gamefiles::is_shareware(&dir));
        let t = load_terrain(&dir, gamefiles::BUILTIN_MAP).unwrap();
        assert_eq!(t.len(), 20000);
        assert!(t.iter().all(|&v| (20..=99).contains(&v)));
        let g = new_game(t, 1234, Options::default(), [7, 7], None);
        let mut seen = std::collections::HashSet::new();
        for (i, p) in g.persons.iter().enumerate() {
            if p.status == Status::Absent { continue; }
            let c = move_class(g.tile(p.row, p.col));
            assert!(c >= 1 && c <= 3, "person {i} on impassable ground");
            assert!(g.on_side(g.side_of(i), p.col), "person {i} on the other half");
            assert!(seen.insert((p.row, p.col)));
        }
        for s in 0..2u8 { let f = g.flags[s as usize]; assert!(g.on_side(s, f.1)); let c = move_class(g.tile(f.0, f.1)); assert!(c >= 1 && c <= 3); }
    }
    /// A shareware game in this client is laid out by the shareware's own profile, half the team at home, with the fixed people.
    #[test]
    fn shareware_game_uses_the_shareware_setup() {
        for easy in [false, true] {
            let mut sc = ctf_rules::scenario::shareware(); if easy { sc.counts[0] = 6; }
            let t = vec![46u8; 20000];
            let g = new_game(t.clone(), 77, Options::shareware(), [7, 7], Some(&sc));
            assert_eq!(g.placed_defenders, [Some(if easy { 3 } else { 4 }), Some(4)]);
            let l = ctf_rules::place::setup(&|r, c| t[(c * ROWS + r) as usize], sc.counts, [ctf_rules::place::Profile::shareware(); 2], [false; 2], &mut Lcg(77));
            assert_eq!(g.flags, l.flags);
            for s in 0..2 { for k in 0..sc.counts[s] {
                let p = &g.persons[s * PER_SIDE + k]; assert_eq!((p.row, p.col), (l.people[s][k].row, l.people[s][k].col));
                assert_eq!((p.attrs.agility, p.attrs.movement, p.attrs.stealth, p.attrs.vision), ctf_rules::game::SW_PEOPLE[k]);
            } }
        }
    }
    /// Terrain and people are cut from the shareware's sheet as from the full game's (CTF_GAME_DIR, CTF_SW_DIR), and the terrain is what
    /// v1.4 itself shows (CTF_SW_SHOT: a 640x480 PPM of the map with its top left square at row 10, column 173).
    #[test]
    fn shareware_sheet_is_cut_right() {
        let (Ok(sw), Ok(full)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_GAME_DIR")) else { return };
        let (a, b) = (Atlas::load(&sw).unwrap(), Atlas::load(&full).unwrap());
        let raw = pcx::decode(bin::extract(&std::fs::read(gamefiles::bin_path(&full)).unwrap(), "CAPTURE.PCX").unwrap()).unwrap();
        assert!(raw.pixels == b.px, "the full game's sheet must not change");
        let diff = |row: usize, col: usize| (0..576).filter(|i| { let at = (24 * row + i / 24) * a.w + 24 * col + i % 24; a.pal[a.px[at] as usize] != b.pal[b.px[at] as usize] }).count();
        // the two games' art differs for tile 41 (the map edge's colour) and in parts of some river, bridge and road squares
        for row in 0..7 { for col in 0..if row == 6 { 14 } else { 20 } { let d = diff(row, col); assert!(d < 100 || (row, col) == (2, 1), "row {row} col {col}: {d} px differ"); } }
        let Ok(shot) = std::env::var("CTF_SW_SHOT") else { return };
        let shot = std::fs::read(shot).unwrap(); let shot = &shot[shot.len() - 640 * 480 * 3..];
        let t = load_terrain(&sw, gamefiles::BUILTIN_MAP).unwrap();
        let mut bad = vec![];
        for r in 0..19usize { for c in 0..20usize {
            let id = t[(173 + c) * 100 + 10 + r] as usize;
            let same = (0..576).all(|i| { let (x, y) = (i % 24, i / 24); let o = 3 * ((24 + 24 * r + y) * 640 + 24 * c + x);
                a.pal[a.px[(24 * (id / 20) + y) * a.w + 24 * (id % 20) + x] as usize] & 0xFF_FFFF == (shot[o] as u32) << 16 | (shot[o + 1] as u32) << 8 | shot[o + 2] as u32 });
            if !same { bad.push((r, c, id)); }
        } }
        eprintln!("squares of 380 that are not plain terrain in the shot: {bad:?}");
        assert!(bad.len() <= 6);
    }
    /// The full game's map files read the same in a shareware folder (whose program has other pairs), and each is known as one of them.
    #[test]
    fn shareware_reads_the_full_maps() {
        let (Ok(sw), Ok(full)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_GAME_DIR")) else { return };
        let mut sums = vec![];
        for m in newgame::maps_in(&full) { let t = load_terrain(&full, &m).unwrap(); assert!(t == load_terrain_from(&sw, &full, &m).unwrap(), "{m}"); sums.push(gamefiles::ground_sum(&t)); }
        sums.sort(); sums.dedup(); eprintln!("{} maps: {:#x?}", sums.len(), sums);
        assert!(sums.iter().all(|s| gamefiles::FULL_MAPS.contains(s)));
    }
    /// The shareware's one map is a map of the full game (CTF_GAME_DIR, CTF_SW_DIR).
    #[test]
    fn shareware_map_is_a_full_game_map() {
        let (Ok(sw), Ok(full)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_GAME_DIR")) else { return };
        let t = load_terrain(&sw, gamefiles::BUILTIN_MAP).unwrap();
        let mut d: Vec<(usize, String)> = newgame::list_maps(&full).into_iter().filter_map(|m| load_terrain(&full, &m).ok().map(|v| (v.iter().zip(&t).filter(|(a, b)| a != b).count(), m))).collect();
        d.sort(); eprintln!("shareware map against the full game's: {:?}", &d[..d.len().min(3)]);
    }
    /// Shareware v1.4 recordings (CTF_SW_REC = a JSON file of single actions taken in the original in DOSBox, with the
    /// memory of all 16 people before and after): every recorded stance change and step must give the same square, points and stance.
    #[test]
    fn shareware_recorded_steps_match_original() {
        let (Ok(dir), Ok(rec)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_SW_REC")) else { return };
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&rec).unwrap()).unwrap();
        let terrain = load_terrain(&dir, gamefiles::BUILTIN_MAP).unwrap();
        let attrs: Vec<[u8; 4]> = v["attrs"].as_array().unwrap().iter().map(|a| { let a = a.as_array().unwrap(); [a[0].as_u64().unwrap() as u8, a[1].as_u64().unwrap() as u8, a[2].as_u64().unwrap() as u8, a[3].as_u64().unwrap() as u8] }).collect();
        let num = |x: &serde_json::Value| x.as_i64().unwrap() as i32;
        let (mut checked, mut bad) = (0, vec![]);
        for (n, e) in v["events"].as_array().unwrap().iter().enumerate() {
            let (b, a) = (e["before"].as_array().unwrap(), e["after"].as_array().unwrap());
            let ch: Vec<usize> = (0..16).filter(|&i| b[i] != a[i]).collect();
            if ch.len() != 1 || ch[0] < 8 { continue; }
            let p = ch[0];
            let persons: Vec<Person> = (0..16).map(|i| {
                let r = b[i].as_array().unwrap();
                let at = attrs[i];   // record order: movement, stealth, vision, agility
                Person { row: num(&r[0]), col: num(&r[1]), mp: num(&r[2]), stance: (r[3].as_u64().unwrap() % 5) as u8,   // the original adds 5 on every other step (the animation foot)
                    attrs: Attrs { movement: at[0], stealth: at[1], vision: at[2], agility: at[3] }, failed_attempts: 0,
                    status: if num(&r[0]) == 0 && num(&r[1]) == 0 { Status::Absent } else { Status::Free }, home: (0, 0) }
            }).collect();
            let mut g = Game::new(terrain.clone(), persons, 8, [(-5, -5), (-5, -5)], Options::shareware());
            g.side = 1;
            let key = e["key"].as_str().unwrap();
            let mut want = a[p].as_array().unwrap().iter().map(|x| num(x)).collect::<Vec<_>>(); want[3] %= 5;
            let mut pre = b[p].as_array().unwrap().iter().map(|x| num(x)).collect::<Vec<_>>(); pre[3] %= 5;
            let res = if "1234".contains(key) || (want[0], want[1]) == (pre[0], pre[1]) { format!("stance {}", g.set_stance(p, want[3] as u8)) } else {
                let d = (want[0] - pre[0], want[1] - pre[1]);
                let dir = [Dir::N, Dir::NE, Dir::E, Dir::SE, Dir::S, Dir::SW, Dir::W, Dir::NW].into_iter().find(|x| x.delta() == d);
                match dir { Some(dir) => format!("{:?}", g.step(p, dir)), None => "no dir".into() } };
            let pr = &g.persons[p];
            let got = vec![pr.row, pr.col, pr.mp, pr.stance as i32];
            checked += 1;
            if got != want { bad.push(format!("event {n} key {key} person {p}: before {pre:?} original {want:?} ours {got:?} ({res}) tile class {}", move_class(g.tile(want[0], want[1])))); }
        }
        eprintln!("shareware replay: {checked} recorded actions, {} differ", bad.len());
        for l in &bad { eprintln!("{l}"); }
        assert!(bad.is_empty());
    }
    /// Shareware v1.4 capture probabilities read from the original's "Probability" dialog (CTF_SW_CAP = JSON list of
    /// {mp, ag, df, pct}: attacker points and agility, defender agility, the percent shown).
    #[test]
    fn shareware_capture_percent_matches_original() {
        let Ok(f) = std::env::var("CTF_SW_CAP") else { return };
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&f).unwrap()).unwrap();
        let mut bad = vec![];
        for e in v.as_array().unwrap() {
            let (mp, ag, df, pct) = (e["mp"].as_u64().unwrap() as u32, e["ag"].as_u64().unwrap() as u32, e["df"].as_u64().unwrap() as u32, e["pct"].as_u64().unwrap() as u32);
            let ours = capture_percent_rs(true, mp, 100, ag, df, e["fa"].as_u64().unwrap_or(0) as u32);
            if ours != pct { bad.push(format!("mp {mp} agility {ag} vs {df}: original {pct} ours {ours}")); }
        }
        eprintln!("shareware capture: {} samples, {} differ", v.as_array().unwrap().len(), bad.len());
        for l in &bad { eprintln!("{l}"); }
        assert!(bad.is_empty());
    }
    /// Shareware v1.4 time out after a capture: the turns the original announces ("It will take N turn(s) for him to travel back to his side",
    /// CTF_SW_TO = a folder of to_*.json files with {turns, defcol, mov}).
    #[test]
    fn shareware_capture_return_turns_match_original() {
        let Ok(dir) = std::env::var("CTF_SW_TO") else { return };
        let (mut n, mut bad) = (0, vec![]);
        for f in std::fs::read_dir(&dir).unwrap().filter_map(|e| e.ok()) {
            if !f.file_name().to_string_lossy().starts_with("to_") { continue; }
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(f.path()).unwrap()).unwrap();
            for e in v.as_array().unwrap() {
                let (t, c, m) = (e["turns"].as_i64().unwrap() as i32, e["defcol"].as_i64().unwrap() as i32, e["mov"].as_u64().unwrap() as u8);
                n += 1;
                let ours = return_turns_rs(true, line_distance(c), m);
                if ours != t { bad.push(format!("defender column {c} movement {m}: original {t} ours {ours}")); }
            }
        }
        eprintln!("shareware return turns: {n} samples, {} differ", bad.len());
        for l in &bad { eprintln!("{l}"); }
        assert!(n > 0 && bad.is_empty());
    }
    /// A save finds its map in another folder, and the right one of two maps with the same name.
    #[test]
    fn save_finds_its_map() {
        let Ok(dir) = std::env::var("CTF_GAME_DIR") else { return };
        let Ok(data) = std::fs::read(format!("{dir}/S1.SV2")) else { return };
        let name = ctf_formats::save::parse_core(&data).unwrap().info.map_name.clone();
        let right = newgame::maps_in(&dir).into_iter().find(|f| f.eq_ignore_ascii_case(&name)).expect("map of the save");
        let wrong = newgame::maps_in(&dir).into_iter().find(|f| f != &right).unwrap();
        let want = load_terrain(&dir, &right).unwrap();
        let t = std::env::temp_dir().join(format!("ctf-savemap-{}", std::process::id()));
        let (g, m) = (t.join("game"), t.join("maps")); std::fs::create_dir_all(&g).unwrap(); std::fs::create_dir_all(&m).unwrap();
        std::fs::copy(gamefiles::exe_path(&dir), g.join("CAPFLAG2.EXE")).unwrap();
        let (gs, ms) = (g.to_string_lossy().into_owned(), m.to_string_lossy().into_owned());
        assert!(find_save_map(&gs, &[ms.clone()], &data).is_none());
        std::fs::copy(format!("{dir}/{right}"), m.join(name.to_ascii_lowercase())).unwrap();
        assert!(find_save_map(&gs, &[ms.clone()], &data) == Some(want.clone()));
        std::fs::copy(format!("{dir}/{wrong}"), g.join(name.to_ascii_uppercase())).unwrap(); // another map of that name in the game folder
        assert!(find_save_map(&gs, &[ms.clone()], &data) == Some(want));
        assert!(find_save_map(&gs, &[], &data) == load_terrain(&dir, &wrong).ok());
        let _ = std::fs::remove_dir_all(&t);
    }
    /// Shareware v1.4 sight: the original's Vision mode draws every square where the team would see an opponent of a given
    /// stealth and stance. CTF_SW_VM = a folder with state_S_T.json (the people at the time) and mask_S_T.json (100 strings of 200 chars '0'/'1').
    /// Not exact yet: about 1 per cent of the squares (mostly a thin fringe at the edge of the seen area, original only) differ for a reason that is
    /// not found; the test allows 2 per cent of the map. (Before the shareware range lost its view cap one case differed by 7 per cent.)
    #[test]
    fn shareware_vision_mode_matches_original() {
        let (Ok(dir), Ok(vm)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_SW_VM")) else { return };
        let terrain = load_terrain(&dir, gamefiles::BUILTIN_MAP).unwrap();
        let tile = |r: i32, c: i32| -> u8 { if (0..100).contains(&r) && (0..200).contains(&c) { terrain[(c * 100 + r) as usize] } else { 100 } };
        let mut orig_all = 0usize; let (mut files, mut worst) = (0, 0usize);
        for st in 0..3u8 { for sn in 0..4u8 {
            let (Ok(a), Ok(b)) = (std::fs::read_to_string(format!("{vm}/state_{st}_{sn}.json")), std::fs::read_to_string(format!("{vm}/mask_{st}_{sn}.json"))) else { continue };
            let state: serde_json::Value = serde_json::from_str(&a).unwrap();
            let mask: Vec<String> = serde_json::from_str(&b).unwrap();
            let obs: Vec<((i32, i32), u8, u8)> = state["people"].as_array().unwrap().iter()
                .filter(|p| p["row"].as_i64().unwrap() != 0 || p["col"].as_i64().unwrap() != 0)
                .map(|p| ((p["row"].as_i64().unwrap() as i32, p["col"].as_i64().unwrap() as i32), (p["stance"].as_u64().unwrap() % 5) as u8, p["attrs"][2].as_u64().unwrap() as u8)).collect();
            let (mut ours_only, mut orig_only) = (0usize, 0usize);
            let lit = ctf_rules::vision_mode_cells(true, 1, &obs, sn, st, 100, &tile);
            for r in 1..99i32 { for c in 1..199i32 {   // the frame of the global map covers the outer ring of squares
                let ours = lit[(c * 100 + r) as usize];
                let orig = mask[r as usize].as_bytes()[c as usize] == b'1';
                if ours && !orig { ours_only += 1; } if orig && !ours { orig_only += 1; }
            } }
            files += 1; worst = worst.max(ours_only + orig_only); orig_all += orig_only;
            eprintln!("vision stealth {st} stance {sn}: {} squares differ (we see only: {ours_only}, original only: {orig_only})", ours_only + orig_only);
        } }
        assert!(files > 0);
        // what is left are the markers drawn over the map (people, flags, the view frame)
        assert!(orig_all == 0 && worst <= 16, "sight differs from the original in {worst} squares");
    }
    /// Start layout of shareware v1.4 games begun with a poked random seed (folder CTF_SW_AI of SEED_LEVEL.json with the raw
    /// data segment): flags, everybody's square, and the generator's state afterwards against `place::setup`.
    #[test]
    fn shareware_start_layout_matches_original() {
        let (Ok(dir), Ok(rec)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_SW_AI")) else { return };
        let t = load_terrain(&dir, gamefiles::BUILTIN_MAP).unwrap();
        let tile = |r: i32, c: i32| t[(c * ROWS + r) as usize];
        let (mut n, mut bad) = (0, vec![]);
        for e in std::fs::read_dir(rec).unwrap().filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            if !name.ends_with(".json") { continue }
            let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(e.path()).unwrap()).unwrap();
            let ds = b64(v["log"][0]["ds"].as_str().unwrap());
            let w = |o: usize| u16::from_le_bytes([ds[o], ds[o + 1]]) as i32;
            let at = |i: usize| (w(0xdda7 + 67 * i), w(0xdda7 + 67 * i + 2));
            let counts = [if v["easy"].as_u64() == Some(1) { 6 } else { 8 }, 8];
            let mut rng = Lcg(v["seed"].as_u64().unwrap() as u32);
            let s = ctf_rules::place::setup(&tile, counts, [ctf_rules::place::Profile::shareware(); 2], [false; 2], &mut rng);
            for side in 0..2 {
                if s.flags[side] != at(48 + side) { bad.push(format!("{name} flag {side}: original {:?} ours {:?}", at(48 + side), s.flags[side])); }
                for k in 0..counts[side] { let q = &s.people[side][k]; if (q.row, q.col) != at(24 * side + k) { bad.push(format!("{name} side {side} person {k}: original {:?} ours {:?}", at(24 * side + k), (q.row, q.col))); } }
            }
            let end = ds[0x8136] as u32 | (ds[0x8137] as u32) << 8 | (ds[0x8138] as u32) << 16 | (ds[0x8139] as u32) << 24;
            let mut extra = 0; while rng.0 != end && extra < 1000 { rng.next(); extra += 1; }
            eprintln!("{name}: the original drew {extra} more numbers after the layout (1000 = not on our stream)");
            n += 1;
        }
        eprintln!("shareware layouts: {n} games, {} squares differ", bad.len());
        for b in &bad { eprintln!("  {b}"); }
        assert!(n > 0 && bad.is_empty());
    }

    /// The AI's defender count is read off the placed board (rules 3): defenders + attackers = the team, whatever persona drew Lee's share.
    #[test]
    fn placed_split_matches_board() {
        let Ok(dir) = std::env::var("CTF_GAME_DIR") else { return };
        let Ok(t) = load_terrain(&dir, "ORCHARD1.MAP") else { return };
        let mut o = Options::default(); o.rules = 3;
        for seed in 1..6u32 {
            let g = new_game_hand(t.clone(), seed, o.clone(), [7, 7], None, [false; 2], [Some(7), Some(2)]);
            let d = g.placed_defenders[0].expect("placed");
            assert!((1..13).contains(&d), "seed {seed}: {d}");
            assert_eq!(g.placed_defenders[1], Some(13 - (13 * 50 / 100).max(1)), "Tortoise 50 per cent");
        }
    }

    /// New-game layouts (rules 3) against the original's memory after a New Game started with the random seed 1234
    /// (flags, prisons, 13 + 13 people on every map). Reads the player's maps (CTF_GAME_DIR) and the recordings
    /// (CTF_PLACE_REC_DIR/<map>.bin: 40000 bytes of terrain, then the 64K data segment); skipped when either is absent.
    #[test]
    fn original_layout_with_seed_1234() {
        let (Some(dir), Some(rec)) = (std::env::var("CTF_GAME_DIR").ok(), std::env::var("CTF_PLACE_REC_DIR").ok()) else { return };
        let mut n = 0;
        let Ok(rd) = std::fs::read_dir(&rec) else { return };
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(stem) = name.strip_suffix(".bin") else { continue };
            let Ok(data) = std::fs::read(e.path()) else { continue };
            if data.len() < 40000 + 65536 { continue }
            let Ok(t) = load_terrain(&dir, &format!("{}.MAP", stem.to_uppercase())) else { continue };
            let ds = &data[40000..40000 + 65536];
            let w = |o: usize| i16::from_le_bytes([ds[o], ds[o + 1]]) as i32;
            let tile = |r: i32, c: i32| t[(c * ROWS + r) as usize];
            let s = ctf_rules::place::setup(&tile, [13, 13], [ctf_rules::place::Profile::default(); 2], [false; 2], &mut Lcg(1234));
            for side in 0..2 {
                assert_eq!(s.flags[side], (w(0xf59d + 2 * side), w(0xf5a1 + 2 * side)), "{stem} flag {side}");
                assert_eq!(s.jails[side], (w(0xf595 + 2 * side), w(0xf599 + 2 * side)), "{stem} jail {side}");
                for k in 0..13 {
                    let o = 0xe305 + 67 * (24 * side + k);
                    assert_eq!((s.people[side][k].row, s.people[side][k].col), (w(o), w(o + 2)), "{stem} side {side} person {k}");
                }
            }
            n += 1;
        }
        eprintln!("compared {n} maps");
    }
    /// Computer teams: the original's start squares for each opponent persona (red = side 0 is the computer), recorded as
    /// `rec_<map>_<persona 0..7>_<seed>.bin` (the 64K data segment right after New Game with DS:0x8DD2 = seed). Skipped when absent.
    #[test]
    fn original_layout_per_persona() {
        let (Some(dir), Some(rec)) = (std::env::var("CTF_GAME_DIR").ok(), std::env::var("CTF_PLACE_REC_DIR").ok()) else { return };
        let Ok(rd) = std::fs::read_dir(&rec) else { return };
        let mut n = 0;
        for e in rd.filter_map(|e| e.ok()) {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(body) = name.strip_prefix("rec_").and_then(|b| b.strip_suffix(".bin")) else { continue };
            let p: Vec<&str> = body.split('_').collect();
            if p.len() != 3 { continue }
            let (map, persona, seed) = (p[0], p[1].parse::<usize>().unwrap(), p[2].parse::<u32>().unwrap());
            let Ok(ds) = std::fs::read(e.path()) else { continue };
            let Ok(t) = load_terrain(&dir, &format!("{}.MAP", map.to_uppercase())) else { continue };
            let w = |o: usize| i16::from_le_bytes([ds[o], ds[o + 1]]) as i32;
            let tile = |r: i32, c: i32| t[(c * ROWS + r) as usize];
            let profiles = [ctf_rules::place::Profile::for_persona(persona), ctf_rules::place::Profile::default()];
            let s = ctf_rules::place::setup(&tile, [13, 13], profiles, [false; 2], &mut Lcg(seed));
            for side in 0..2 {
                assert_eq!(s.flags[side], (w(0xf59d + 2 * side), w(0xf5a1 + 2 * side)), "{name} flag {side}");
                for k in 0..13 {
                    let o = 0xe305 + 67 * (24 * side + k);
                    assert_eq!((s.people[side][k].row, s.people[side][k].col), (w(o), w(o + 2)), "{name} side {side} person {k}");
                }
            }
            n += 1;
        }
        eprintln!("compared {n} persona recordings");
    }
    #[test]
    fn rules3_layout_is_legal_and_old_layout_unchanged() {
        let terrain = vec![40u8; (ROWS * COLS) as usize];
        let mut o = Options::default(); o.rules = 2;
        let a = new_game(terrain.clone(), 77, o.clone(), [7, 7], None);
        let b = new_game(terrain.clone(), 77, o.clone(), [7, 7], None);
        assert_eq!(a.flags, b.flags);
        o.rules = 3;
        let g = new_game_hand(terrain, 77, o, [7, 7], None, [true, false], [None; 2]);
        assert_eq!(g.flags[0], (38, 50));
        assert_eq!((g.persons[0].row, g.persons[0].col, g.persons[12].row), (40, 50, 54));
        let mut seen = std::collections::HashSet::new();
        for p in g.persons.iter().filter(|p| p.status == Status::Free) { assert!(seen.insert((p.row, p.col))); }
        assert_eq!(seen.len(), 26);
    }
}

#[cfg(test)]
mod setup_tests {
    use super::*;
    fn open_map() -> Vec<u8> { vec![46u8; (ROWS * COLS) as usize] }
    /// The original's people all start standing; games stamped with rules < 3 keep starting them running.
    #[test]
    fn start_stance_is_gated_on_rules_3() {
        for (rules, want) in [(2u8, 3u8), (3, 0)] {
            let mut o = Options::default(); o.rules = rules;
            let g = new_game(open_map(), 7, o, [7, 7], None);
            assert!(g.persons.iter().filter(|p| p.status == Status::Free).all(|p| p.stance == want), "rules {rules}");
        }
    }
    /// Side 0 (red, left half) moves first and holds the movement points; red settings are index 0.
    #[test]
    fn red_is_side_0_and_moves_first() {
        let mut o = Options::default(); o.rules = 3; o.move_pct = [50, 100];
        let g = new_game(open_map(), 7, o, [7, 7], None);
        assert_eq!(g.side, 0);
        assert!(g.persons[..PER_SIDE].iter().filter(|p| p.status == Status::Free).all(|p| p.mp == base_mp(p.attrs.movement) * 50 / 100 && p.col < 100));
        assert!(g.persons[PER_SIDE..].iter().filter(|p| p.status == Status::Free).all(|p| p.mp == 0 && p.col >= 100));
    }
}

#[cfg(test)]
mod wide_tests {
    use super::*;
    #[test]
    fn wide_sizes() {
        assert_eq!(wide_size(1920, 1080), Some((960, 540, 2)));
        assert_eq!(wide_size(2560, 1440), Some((853, 480, 3)));
        assert_eq!(wide_size(3840, 2160), Some((960, 540, 4)));
        assert_eq!(wide_size(3440, 1440), Some((1146, 480, 3)));
        assert_eq!(wide_size(1280, 720), Some((853, 480, 0)));
        assert_eq!(wide_size(1366, 768), Some((854, 480, 0)));
        // 4:3 and narrower, and a minimized window, keep the original picture
        for (w, h) in [(1280, 960), (640, 480), (1024, 768), (900, 1600), (0, 0), (1281, 960)] { assert_eq!(wide_size(w, h), None, "{w}x{h}"); }
        // every wide picture holds at least the original's 20 x 20 squares and fits in its window
        for h in (240..2400).step_by(7) { for w in (320..5200).step_by(13) { if let Some((a, b, k)) = wide_size(w, h) {
            assert!(a > W && b >= H && (a as i32 - 160) / TILE >= VIEW && b as i32 / TILE >= VIEW);
            if k > 0 { assert!(a * k as usize <= w && b * k as usize <= h); }
        } } }
    }
    #[test]
    fn edges_of_the_window() {
        assert_eq!(edge_of(2559.0, 700.0, 2560, 1440), (0, 1));
        assert_eq!(edge_of(0.0, 0.0, 1920, 1080), (-1, -1));
        assert_eq!(edge_of(900.0, 1079.0, 1920, 1080), (1, 0));
        assert_eq!(edge_of(300.0, 300.0, 640, 480), (0, 0));
        assert_eq!((edge_of(2534.0, 700.0, 2560, 1440), edge_of(2533.0, 700.0, 2560, 1440), edge_of(4000.0, 700.0, 2560, 1440)), ((0, 1), (0, 0), (0, 1))); // 26 pixels, and past the edge
        assert_eq!((edge_of(900.0, 13.0, 2560, 1440), edge_of(900.0, 14.0, 2560, 1440)), ((-1, 0), (0, 0)));
    }
    #[test]
    fn clicks_of_the_modern_controls() {
        assert_eq!(modern_click(Some(3), 3, true), Click::Deselect);
        assert_eq!(modern_click(Some(3), 3, false), Click::Select(3));
        assert_eq!(modern_click(Some(4), 3, true), Click::Select(4));
        assert_eq!(modern_click(None, 3, true), Click::Walk);
        assert_eq!(modern_click(None, 3, false), Click::Camera);
    }
    #[test]
    fn a_wide_view_scrolls_later() {
        // 22 rows x 33 columns: the walker comes as near to the edge as in the original's view, and the view stays on the map
        assert!(scroll_plan((5, 26), (15, 43), (0, 1), (22, 33)).is_empty());
        let p = scroll_plan((5, 26), (15, 56), (0, 1), (22, 33)); assert_eq!((p.len(), *p.last().unwrap()), (11, (5, 37)));
        let p = scroll_plan((5, COLS - 34), (15, COLS - 3), (0, 1), (22, 33)); assert_eq!(p.last(), Some(&(5, COLS - 33)));
    }
}

#[cfg(test)]
mod lost_key_tests {
    use super::*;
    #[test]
    fn a_key_let_go_in_another_window_is_not_held() {
        let press = |active: bool, down: &[Key]| { let mut k = down.to_vec(); lost_keys(active, down, &mut k); k };
        assert_eq!(press(true, &[Key::LeftAlt]), [Key::LeftAlt]);
        assert!(press(false, &[Key::LeftAlt]).is_empty(), "the window goes away with Alt down");
        assert_eq!(press(true, &[Key::LeftAlt, Key::C]), [Key::C], "back: Alt still looks held, other keys count");
        assert!(press(true, &[]).is_empty());
        assert_eq!(press(true, &[Key::LeftAlt]), [Key::LeftAlt], "let go once, it counts again");
    }
}
