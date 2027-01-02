//! The map builder with the modern controls (Controls: Modern; off by default): tools for the mouse in a row of buttons under the map, previews,
//! undo and redo. With the original controls nothing in this file runs, and all the original keys go on working beside it.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(super) enum MTool { #[default] Paint, Pick, Trail, Stream, Woods, Copy, Move }
/// The buttons under the map with their widths.
const BUTTONS: [(&str, i32); 10] = [("Paint", 46), ("Pick", 42), ("Trail", 46), ("Stream", 58), ("Woods", 54), ("Copy", 46), ("Move", 48), ("Size", 42), ("Undo", 48), ("Redo", 50)];
const TOOLS: [MTool; 7] = [MTool::Paint, MTool::Pick, MTool::Trail, MTool::Stream, MTool::Woods, MTool::Copy, MTool::Move];
const BAR_Y: i32 = 455;
/// The box above the Woods button, and its four pictures: key, left edge, squares across.
const WOODS_BOX: (i32, i32, i32, i32) = (150, 311, 304, 142);
const WOODS: [(Key, &str, i32, i32); 4] = [(Key::W, "W", 163, 2), (Key::I, "I", 221, 2), (Key::O, "O", 279, 2), (Key::Z, "Z", 337, 4)];
const UNDO_MAX: usize = 200;

/// A trail or stream being drawn: the square it has reached and the way of the last step (None: only the first square is there).
#[derive(Clone, Copy)]
struct Path { cell: (i32, i32), dir: Option<usize> }

#[derive(Default)]
pub(super) struct State {
    pub tool: MTool,
    /// the group of trees that is placed, and whether the box to choose it is open
    woods: Option<Key>, pub woods_box: bool,
    /// Paint: the square painted last; Copy and Move: the corner the area is dragged from
    last: Option<(usize, usize)>, corner: Option<(usize, usize)>,
    path: Option<Path>,
    /// Copy and Move: an area is chosen and follows the pointer
    placing: bool,
    /// the brush box shows the present size until something is typed
    pub fresh: bool,
    undo: Vec<Vec<u8>>, redo: Vec<Vec<u8>>, base: Vec<u8>,
}

fn button(k: usize) -> (i32, i32, i32, i32) { (BUTTONS[..k].iter().map(|b| b.1).sum::<i32>() + 1, BAR_Y + 1, BUTTONS[k].1 - 2, 23) }
fn woods_rect(k: usize) -> (i32, i32, i32, i32) { let (_, _, x, w) = WOODS[k]; (x - 4, WOODS_BOX.1 + 8, w * 24 + 8, 124) }

impl Editor {
    /// The pointer is on one of the buttons, which show a press before they act.
    pub fn on_button(&self, p: (i32, i32)) -> bool { self.modern && !self.glob && self.help.is_none() && (0..BUTTONS.len()).any(|k| online::in_rect(button(k), p)) }
    /// The setting as it is now; switched while the builder is open, the map and what can be undone stay.
    pub fn set_modern(&mut self, on: bool) { if self.modern != on { self.choose(MTool::Paint); self.modern = on; self.clamp(); } }
    pub(super) fn history_clear(&mut self) { self.m.undo.clear(); self.m.redo.clear(); self.m.base.clear(); }
    /// After each frame: whatever changed the map since the last step, by mouse, key or menu, is one step back, a whole stroke at a time.
    pub(super) fn history_keep(&mut self) {
        if self.m.base.is_empty() { self.m.base = self.grid.0.clone(); return; }
        if self.left_was && !self.eat || self.flow.is_some() || self.grid.0 == self.m.base { return; }
        let old = std::mem::replace(&mut self.m.base, self.grid.0.clone());
        self.m.undo.push(old); self.m.redo.clear();
        if self.m.undo.len() > UNDO_MAX { self.m.undo.remove(0); }
    }
    pub(super) fn step_back(&mut self, redo: bool) {
        if self.left_was && !self.eat { return; } // not in the middle of a stroke
        let (from, to) = if redo { (&mut self.m.redo, &mut self.m.undo) } else { (&mut self.m.undo, &mut self.m.redo) };
        let Some(g) = from.pop() else { return };
        to.push(std::mem::replace(&mut self.grid.0, g.clone()));
        self.m.base = g; self.dirty = true;
    }
    pub(super) fn tool_is_away(&self) -> bool { self.m.tool == MTool::Paint && !self.m.woods_box && self.tool == Tool::Paint }
    pub(super) fn choose(&mut self, t: MTool) {
        self.tool = Tool::Paint; self.flow = None;
        let m = &mut self.m; m.tool = t; m.woods_box = t == MTool::Woods; m.woods = None; m.placing = false; m.corner = None; m.path = None; m.last = None;
        if self.left_was { self.eat = true; }
    }
    /// The buttons and the woods box; true when they took the press or the keys.
    pub(super) fn modern_bar(&mut self, keys: &[Key], p: (i32, i32), lpress: bool, rpress: bool) -> bool {
        if lpress && p.0 >= 0 && p.0 < 480 && p.1 >= BAR_Y {
            self.eat = true;
            match (0..BUTTONS.len()).find(|&k| online::in_rect(button(k), p)) {
                Some(7) => { self.choose(MTool::Paint); self.m.fresh = true; self.modal = Modal::Brush { w: self.brush.0.to_string(), h: self.brush.1.to_string(), on_h: false }; }
                Some(k @ (8 | 9)) => { self.flow = None; self.history_keep(); self.step_back(k == 9); }
                Some(k) => self.choose(TOOLS[k]),
                None => {}
            }
            return true;
        }
        if !self.m.woods_box { return false; }
        let mut pick = None;
        if lpress { self.eat = true; pick = (0..WOODS.len()).find(|&k| online::in_rect(woods_rect(k), p)).map(|k| WOODS[k].0); if pick.is_none() && !online::in_rect(WOODS_BOX, p) { self.choose(MTool::Paint); } }
        for k in keys { if WOODS.iter().any(|w| w.0 == *k) { pick = Some(*k); } else if *k == Key::Escape { self.choose(MTool::Paint); } }
        if rpress { self.choose(MTool::Paint); }
        if pick.is_some() { self.m.woods = pick; self.m.woods_box = false; }
        true
    }
    /// The square under the pointer, or the nearest one of the view when it has left the map.
    fn nearest(&self, p: (i32, i32)) -> (usize, usize) { self.tile_at((p.0.clamp(0, VC * 24 - 1), p.1.clamp(24, 23 + self.vr() * 24))).unwrap() }
    /// The top left square of the brush around the pointer's square.
    fn brush_at(&self, c: usize, r: usize) -> (i32, i32) { (c as i32 - (self.brush.0 as i32 - 1) / 2, r as i32 - (self.brush.1 as i32 - 1) / 2) }
    fn dab(&mut self, c: usize, r: usize) {
        let (c0, r0) = self.brush_at(c, r);
        for cc in c0..c0 + self.brush.0 as i32 { for rr in r0..r0 + self.brush.1 as i32 { if (0..MC as i32).contains(&cc) && (0..MR as i32).contains(&rr) { self.set_tile(cc as usize, rr as usize, self.cur); } } }
    }
    /// The mouse on the map.
    pub(super) fn modern_map(&mut self, p: (i32, i32), lpress: bool, hold: bool) {
        let at = self.tile_at(p);
        if self.tool != Tool::Paint { return; } // the original's own Duplicate or Move, by the keys
        match self.m.tool {
            MTool::Paint => {
                let Some((c, r)) = at.filter(|_| hold) else { self.m.last = None; return };
                self.picked = true;
                // the pointer may have jumped some squares since the last frame
                let (a, n) = match self.m.last { Some(l) if !lpress => (l, (l.0.abs_diff(c)).max(l.1.abs_diff(r)) as i32), _ => ((c, r), 0) };
                if n == 0 { if lpress || self.m.last.is_none() { self.dab(c, r); } }
                for i in 1..=n {
                    let on = |a: usize, b: usize| { let d = (b as i32 - a as i32) * i; (a as i32 + (2 * d + n * d.signum()) / (2 * n)) as usize };
                    self.dab(on(a.0, c), on(a.1, r));
                }
                self.m.last = Some((c, r));
            }
            MTool::Pick => if let Some((c, r)) = at.filter(|_| lpress) { self.cur = self.grid.get(c, r); self.picked = true; self.choose(MTool::Paint); },
            MTool::Trail | MTool::Stream => {
                if !hold { self.m.path = None; return; }
                if lpress && at.is_none() { return; }
                let (c, r) = self.nearest(p);
                let to = ((c as i32).clamp(1, MC as i32 - 2), (r as i32).clamp(1, MR as i32 - 2));
                if lpress { self.m.path = Some(Path { cell: to, dir: None }); self.lay(to, 1, 1); }
                self.draw_path(to);
            }
            MTool::Woods => if let (Some((c, r)), Some(k), true) = (at, self.m.woods, lpress) { self.woods_group(k, c as i32, r as i32); },
            MTool::Copy | MTool::Move => {
                if self.m.placing {
                    if let Some((c, r)) = at.filter(|_| lpress) { self.eat = true; self.paste_at(c, r); if self.m.tool == MTool::Move { self.m.placing = false; } }
                } else if lpress { self.m.corner = at; }
                else if !hold { if let Some(a) = self.m.corner.take() {
                    let b = self.nearest(p);
                    self.clip = Some((self.grid.copy_rect(a, b), (self.m.tool == MTool::Move).then_some((a, b)))); self.m.placing = true;
                } }
            }
        }
    }
    /// The tile of a trail or stream for a step in direction `d` after one in `prev`; false for a turn straight back, which the original has no tile for.
    fn lay(&mut self, at: (i32, i32), d: usize, prev: usize) -> bool {
        let trail = self.m.tool == MTool::Trail;
        let Some(t) = self.path_tile(trail, d, prev) else { return false };
        self.set_tile(at.0 as usize, at.1 as usize, t); true
    }
    /// Go on square by square to `to`: the square that is left gets its straight piece or bend, the new one a straight piece.
    fn draw_path(&mut self, to: (i32, i32)) {
        let Some(mut q) = self.m.path else { return };
        while q.cell != to {
            let (dc, dr) = (to.0 - q.cell.0, to.1 - q.cell.1);
            let (h, v) = ((dc != 0).then_some(if dc > 0 { 1 } else { 3 }), (dr != 0).then_some(if dr > 0 { 2 } else { 0 }));
            let order = if dc.abs() >= dr.abs() { [h, v] } else { [v, h] };
            let back = |d: usize| q.dir.map_or(false, |b| (b + 2) % 4 == d);
            let Some(d) = order.into_iter().flatten().find(|&d| !back(d)) else { break };
            if q.dir != Some(d) { self.lay(q.cell, d, q.dir.unwrap_or(d)); }
            q = Path { cell: (q.cell.0 + DIRS[d].0, q.cell.1 + DIRS[d].1), dir: Some(d) };
            self.lay(q.cell, d, d);
        }
        self.m.path = Some(q);
    }
    /// Test hook for the screen dumps: "MapModern<state>".
    pub(super) fn modern_preview(&mut self, what: &str) {
        self.modern = true;
        match what { "Woods" => self.choose(MTool::Woods), "Trail" => { self.choose(MTool::Trail); self.lay((95, 45), 1, 1); self.m.path = Some(Path { cell: (95, 45), dir: None }); self.draw_path((104, 51)); }
            "Menu" => self.modal = Modal::Menu(2, 5), "Global" => self.glob = true, "Size" => { self.brush = (3, 3); }
            h if h.starts_with("Help") => { self.open_help(5); for _ in 0..h[4..].parse().unwrap_or(0) { if let Some(h) = self.help.as_mut() { h.page_down(); } } } _ => {} }
    }
}

/// A frame around squares, white inside black, so that it shows on every ground; the part outside the map's view is cut off.
fn outline(cv: &mut Canvas, e: &Editor, (c, r): (i32, i32), (w, h): (i32, i32)) {
    let (x0, y0) = ((c - e.scroll.1) * 24, 24 + (r - e.scroll.0) * 24);
    for (i, col) in [(0, rgb(0, 0, 0)), (1, rgb(255, 255, 255))] {
        let (xa, ya, xb, yb) = (x0 + i, y0 + i, x0 + w * 24 - 1 - i, y0 + h * 24 - 1 - i);
        let mut dot = |x: i32, y: i32| if (0..480).contains(&x) && (24..BAR_Y).contains(&y) { cv.rect(x, y, 1, 1, col); };
        for x in xa..=xb { dot(x, ya); dot(x, yb); }
        for y in ya..=yb { dot(xa, y); dot(xb, y); }
    }
}
fn ghost(app: &App, cv: &mut Canvas, e: &Editor, (c, r): (i32, i32), t: u8) {
    let (vc, vr) = (c - e.scroll.1, r - e.scroll.0);
    if (0..VC).contains(&vc) && (0..e.vr()).contains(&vr) { crate::modern::Board::icons(app.opts.modern_graphics).tile(&app.atlas, cv, t, vc * 24, 24 + vr * 24); }
}

/// What the tool would do under the pointer, and the row of buttons.
pub(super) fn draw(app: &App, cv: &mut Canvas, e: &Editor) {
    let a = &app.atlas;
    let free = app.sys.is_none() && matches!(e.modal, Modal::None) && e.help.is_none() && !e.glob && e.flow.is_none() && !e.m.woods_box && e.tool == Tool::Paint;
    let p = app.mpos;
    if free { if let Some(q) = e.m.corner { let b = e.nearest(p); outline(cv, e, (q.0.min(b.0) as i32, q.1.min(b.1) as i32), (q.0.abs_diff(b.0) as i32 + 1, q.1.abs_diff(b.1) as i32 + 1)); }
        else if let Some((c, r)) = e.tile_at(p) {
            let q = (c as i32, r as i32);
            match (e.m.tool, e.m.woods, &e.clip) {
                (MTool::Paint, ..) => outline(cv, e, e.brush_at(c, r), (e.brush.0 as i32, e.brush.1 as i32)),
                (MTool::Woods, Some(k), _) => {
                    for (dc, dr, t) in Editor::woods_cells(k) { ghost(app, cv, e, (q.0 + dc, q.1 + dr), t); }
                    if k == Key::Z { outline(cv, e, (q.0 - 1, q.1 - 1), (4, 4)); } else { outline(cv, e, q, (2, 2)); }
                }
                (MTool::Copy | MTool::Move, _, Some((clip, _))) if e.m.placing => {
                    for i in 0..clip.w { for j in 0..clip.h { ghost(app, cv, e, (q.0 + i as i32, q.1 + j as i32), clip.tiles[i * clip.h + j]); } }
                    outline(cv, e, q, (clip.w as i32, clip.h as i32));
                }
                _ => outline(cv, e, q, (1, 1)),
            }
        }
    }
    cv.rect(0, BAR_Y, 480, 480 - BAR_Y, rgb(0, 0, 0));
    for (k, (label, _)) in BUTTONS.iter().enumerate() {
        let r = button(k); let (x, y, w, h) = r;
        let on = TOOLS.get(k) == Some(&e.m.tool) && e.tool == Tool::Paint && e.flow.is_none();
        online::on_btn(r); let down = on || online::tapped(r);
        let grey = k == 8 && e.m.undo.is_empty() || k == 9 && e.m.redo.is_empty();
        cv.rect(x, y, w, h, if on { online::MAROON } else { online::PINK }); online::bevel(cv, x, y, w, h, !down);
        a.gtext(cv, x + (w - a.text_width(label)) / 2 + down as i32, y + 4 + down as i32, label, if on { rgb(255, 255, 255) } else if grey { rgb(140, 120, 120) } else { online::MAROON });
    }
    if e.m.woods_box && !e.glob {
        let (x, y, w, h) = WOODS_BOX;
        cv.rect(x, y, w, h, rgb(0, 0, 0)); cv.rect(x + 1, y + 1, w - 2, h - 2, online::PINK); online::bevel(cv, x + 1, y + 1, w - 2, h - 2, true);
        for (k, &(key, label, bx, n)) in WOODS.iter().enumerate() {
            let (by, bw) = (y + 12, n * 24);
            for vy in 0..4 { for vx in 0..n { crate::modern::Board::icons(app.opts.modern_graphics).tile(a, cv, ctf_formats::mapedit::GRASS, bx + vx * 24, by + vy * 24); } }
            let ox = if n == 4 { 24 } else { 0 };
            for (dc, dr, t) in Editor::woods_cells(key) { crate::modern::Board::icons(app.opts.modern_graphics).tile(a, cv, t, bx + ox + dc * 24, by + 24 + dr * 24); }
            cv.frame(bx - 1, by - 1, bw + 2, 98, rgb(0, 0, 0));
            if online::in_rect(woods_rect(k), p) { cv.frame(bx - 3, by - 3, bw + 6, 102, online::MAROON); cv.frame(bx - 4, by - 4, bw + 8, 104, online::MAROON); }
            a.gtext(cv, bx + (bw - a.text_width(label)) / 2, by + 104, label, online::MAROON);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const D: &str = "../../samples/game";
    fn ed() -> Option<Editor> { let mut e = Editor::open(D, None).ok()?; e.modern = true; Some(e) }
    /// the middle of a square of the view
    fn sq(c: i32, r: i32) -> (i32, i32) { (c * 24 + 12, 24 + r * 24 + 12) }
    fn m(e: &mut Editor, p: (i32, i32), l: bool, r: bool) { e.input(&[], Some(p), l, r, false, false, false, D); }
    fn click(e: &mut Editor, p: (i32, i32)) { m(e, p, true, false); m(e, p, false, false); }
    fn right(e: &mut Editor) { m(e, sq(5, 5), false, true); m(e, sq(5, 5), false, false); }
    fn drag(e: &mut Editor, ps: &[(i32, i32)]) { for p in ps { m(e, *p, true, false); } m(e, *ps.last().unwrap(), false, false); }
    fn key(e: &mut Editor, k: Key, ctrl: bool) { e.input(&[k], Some(sq(5, 5)), false, false, false, ctrl, false, D); }
    fn tool(e: &mut Editor, k: usize) { let b = button(k); click(e, (b.0 + 5, b.1 + 5)); }
    fn count(e: &Editor, t: u8) -> usize { e.grid.0.iter().filter(|&&x| x == t).count() }

    #[test]
    fn a_fast_stroke_has_no_gaps_and_is_one_step() {
        let Some(mut e) = ed() else { return }; let blank = e.grid.clone(); e.cur = 26;
        drag(&mut e, &[sq(2, 2), sq(12, 7), sq(12, 15)]);
        assert_eq!(count(&e, 26), 11 + 8); // eleven columns on the slope, then eight squares down
        let done = e.grid.clone();
        key(&mut e, Key::Z, true); assert_eq!(e.grid, blank); key(&mut e, Key::Z, true); assert_eq!(e.grid, blank);
        key(&mut e, Key::Y, true); assert_eq!(e.grid, done);
        tool(&mut e, 8); assert_eq!(e.grid, blank); tool(&mut e, 9); assert_eq!(e.grid, done);
        // a new change ends what could be brought back; menus and keys count as steps too
        tool(&mut e, 8); key(&mut e, Key::E, false); key(&mut e, Key::Enter, false); assert_eq!(e.grid, blank);
        click(&mut e, sq(1, 1)); let one = e.grid.clone(); assert!(e.m.redo.is_empty());
        key(&mut e, Key::F, false); key(&mut e, Key::Enter, false); assert_ne!(e.grid, one); key(&mut e, Key::Z, true); assert_eq!(e.grid, one);
    }
    #[test]
    fn the_brush_is_around_the_pointer_and_its_box_replaces_the_number() {
        let Some(mut e) = ed() else { return }; e.cur = 26;
        tool(&mut e, 7); assert!(matches!(e.modal, Modal::Brush { .. }));
        for k in [Key::Key3, Key::Enter, Key::Key5, Key::Enter] { key(&mut e, k, false); }
        assert_eq!(e.brush, (3, 5));
        click(&mut e, sq(6, 6)); assert_eq!(count(&e, 26), 15);
        let (c, r) = e.tile_at(sq(6, 6)).unwrap(); assert_eq!((e.grid.get(c - 1, r - 2), e.grid.get(c + 1, r + 2)), (26, 26));
        // cut off at the map's corner
        e.scroll = (0, 0); click(&mut e, sq(0, 0)); assert_eq!(count(&e, 26), 15 + 6);
    }
    /// The same way drawn with the mouse and with the original's arrow keys gives the same tiles.
    #[test]
    fn trails_and_streams_match_the_keys() {
        let way = [1usize, 1, 1, 0, 0, 1, 2, 2, 2, 3, 2, 1, 1]; let arrows = [Key::Up, Key::Right, Key::Down, Key::Left];
        for (b, k) in [(2, Key::T), (3, Key::S)] {
            let Some(mut a) = ed() else { return }; let mut e = ed().unwrap();
            let mut ps = vec![(3, 8)]; for &d in &way { let q = *ps.last().unwrap(); ps.push((q.0 + DIRS[d].0, q.1 + DIRS[d].1)); }
            tool(&mut a, b); let v: Vec<_> = ps.iter().map(|q| sq(q.0, q.1)).collect(); drag(&mut a, &v);
            e.modern = false; e.input(&[k], Some(v[0]), false, false, false, false, false, D);
            key(&mut e, arrows[way[0]], false); for &d in &way { key(&mut e, arrows[d], false); }
            let same = |x: u8| match x { 99 => 39, 78 => 58, t => t }; // the two looks of a straight stream
            for q in &ps[..ps.len() - 1] { let (c, r) = a.tile_at(sq(q.0, q.1)).unwrap(); assert_eq!(same(a.grid.get(c, r)), same(e.grid.get(c, r)), "{q:?}"); }
            assert_eq!(a.m.undo.len(), 1);
        }
        // a jump lays every square between, and the edge of the map stays as it is
        let Some(mut e) = ed() else { return }; e.scroll = (0, 0); tool(&mut e, 2); drag(&mut e, &[sq(3, 3), sq(9, 6), sq(0, 6)]);
        assert_eq!(e.grid.get(0, 6), ctf_formats::mapedit::BORDER); assert_eq!(e.grid.0.iter().filter(|&&t| t != 46 && t != 41).count(), 10 + 8);
    }
    #[test]
    fn woods_pick_copy_and_move() {
        let Some(mut e) = ed() else { return }; let blank = e.grid.clone();
        tool(&mut e, 4); assert!(e.m.woods_box); let w = woods_rect(3); click(&mut e, (w.0 + 20, w.1 + 20)); assert!(!e.m.woods_box && e.grid == blank);
        click(&mut e, sq(4, 4)); let trees = e.grid.clone(); let mut k = ed().unwrap(); let (c, r) = k.tile_at(sq(4, 4)).unwrap(); k.woods_group(Key::Z, c as i32, r as i32); assert_eq!(trees, k.grid);
        // copy the four by four squares twice
        tool(&mut e, 5); drag(&mut e, &[sq(6, 6), sq(4, 4), sq(3, 3)]); assert_eq!(e.grid, trees); assert!(e.m.placing);
        click(&mut e, sq(10, 3)); click(&mut e, sq(10, 10)); assert_eq!(count(&e, 49), 3); assert_eq!(e.grid.get(c + 7, r), 49);
        key(&mut e, Key::Z, true); assert_eq!(count(&e, 49), 2); key(&mut e, Key::Z, true); assert_eq!(e.grid, trees);
        // move: the place it came from is grass again
        tool(&mut e, 6); drag(&mut e, &[sq(3, 3), sq(6, 6)]); click(&mut e, sq(12, 9)); assert_eq!((count(&e, 49), e.grid.get(c, r), e.m.placing), (1, 46, false));
        key(&mut e, Key::Z, true); assert_eq!(e.grid, trees);
        // pick a tile: painting goes on with it
        tool(&mut e, 1); click(&mut e, sq(4, 4)); assert_eq!((e.cur, e.m.tool), (49, MTool::Paint));
    }
    #[test]
    fn the_right_button_puts_a_tool_away_and_then_shows_the_whole_map() {
        let Some(mut e) = ed() else { return };
        for k in 1..7 { tool(&mut e, k); assert!(!e.tool_is_away()); right(&mut e); assert!(e.tool_is_away() && !e.glob); tool(&mut e, k); key(&mut e, Key::Escape, false); assert!(e.tool_is_away() && !e.boxed()); }
        right(&mut e); assert!(e.glob); right(&mut e); assert!(!e.glob);
        assert_eq!(e.help_menu_rows().len(), 6); e.menu_pick(2, 5, D); assert!(e.help.as_ref().unwrap().lines[0].contains("MODERN"));
    }
    /// Esc asks for the Game Menu, with both kinds of controls, once no tool is in use; switching the controls there keeps the map and the undo steps.
    #[test]
    fn esc_opens_the_game_menu_and_the_controls_switch() {
        let Some(mut e) = ed() else { return }; e.cur = 26; let blank = e.grid.clone(); e.scroll = (82, 0);
        click(&mut e, sq(5, 5)); tool(&mut e, 2); let one = e.grid.clone();
        key(&mut e, Key::Escape, false); assert!(!e.want_sys); key(&mut e, Key::Escape, false); assert!(std::mem::take(&mut e.want_sys) && !e.boxed());
        e.set_modern(false); assert_eq!((e.scroll.0, &e.grid), (81, &one));
        click(&mut e, sq(7, 7)); assert_eq!(count(&e, 26), 2); key(&mut e, Key::Escape, false); assert!(e.want_sys);
        e.set_modern(true); assert!(e.tool_is_away());
        key(&mut e, Key::Z, true); assert_eq!(e.grid, one); key(&mut e, Key::Z, true); assert_eq!(e.grid, blank);
        e.leave(); assert!(matches!(e.modal, Modal::Ask(Ask::SaveFirst)));
    }
    /// With the original controls none of it is there.
    #[test]
    fn original_controls_have_none_of_it() {
        let Some(mut e) = ed() else { return }; e.modern = false; e.cur = 26;
        let b = button(4); click(&mut e, (b.0 + 5, b.1 + 5)); assert_eq!((count(&e, 26), e.m.tool, e.vr()), (1, MTool::Paint, 19)); // it paints there
        key(&mut e, Key::Y, true); assert_eq!(count(&e, 26), 1); assert!(e.m.undo.is_empty()); assert_eq!(e.help_menu_rows().len(), 5);
        right(&mut e); assert!(e.glob);
    }
}
