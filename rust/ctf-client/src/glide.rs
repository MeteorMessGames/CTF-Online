//! Edge scrolling of the modern controls: the board glides instead of jumping from square to square. The game always counts in whole squares:
//! `scroll` is the square the view is on its way to, and `off` (in squares) is how far the picture still stands from it.
use super::*;

#[derive(Default)]
pub struct Glide { /** the scroll position `off` belongs to; after any other move of the view it means nothing */ at: (i32, i32), off: (f32, f32), last: Option<std::time::Instant>, /** Map Builder: when the next square is due */ due: Option<std::time::Instant> }

/// One axis for a moment in which the view covers `way` squares towards `dir`; without `dir` it only reaches its square.
fn axis(mut pos: i32, mut off: f32, dir: i32, mut way: f32, lo: i32, hi: i32) -> (i32, f32) {
    if dir != 0 && off * dir as f32 > 0.0 { pos += dir; off -= dir as f32; } // turning round: the picture stays where it is
    while way > 0.0 {
        if off == 0.0 { let n = (pos + dir).clamp(lo, hi); if n == pos { break; } pos = n; off = -dir as f32; }
        let m = way.min(off.abs()); off -= m * off.signum(); way -= m;
        if off.abs() < 1e-4 { off = 0.0; }
    }
    (pos, off)
}

impl App {
    /// Once per picture; `edge` is where the pointer pushes, (0, 0) for nowhere.
    pub fn glide_on(&mut self, edge: (i32, i32)) {
        let now = std::time::Instant::now(); let g = &mut self.glide;
        if g.at != self.scroll { g.off = (0.0, 0.0); }
        if edge == (0, 0) && g.off == (0.0, 0.0) { g.last = None; return; }
        let t = g.last.replace(now).map_or(1.0 / 60.0, |l| (now - l).as_secs_f32().min(0.1));
        let way = t * 60.0 / self.opts.scroll_frames() as f32;
        let (r, y) = axis(self.scroll.0, g.off.0, edge.0, way, -1, ROWS - self.view.0);
        let (c, x) = axis(self.scroll.1, g.off.1, edge.1, way, 0, COLS - self.view.1);
        self.scroll = (r, c); g.at = self.scroll; g.off = (y, x);
    }
    /// How far the picture stands from `scroll`, in pixels: (down, right).
    pub fn glide_px(&self) -> (i32, i32) { if self.glide.at != self.scroll { return (0, 0); } let p = |v: f32| (v * TILE as f32).round() as i32; (p(self.glide.off.0), p(self.glide.off.1)) }
    /// The Map Builder moves in whole squares: the first at once, then one per period.
    pub fn edge_due(&mut self) -> (i32, i32) {
        if self.edge == (0, 0) || !self.opts.modern { self.glide.due = None; return (0, 0); }
        let now = std::time::Instant::now(); let step = std::time::Duration::from_micros(self.opts.scroll_frames() as u64 * 1_000_000 / 60);
        match self.glide.due { Some(d) if now < d => (0, 0), d => { self.glide.due = Some(d.filter(|d| now - *d < step).unwrap_or(now) + step); self.edge } }
    }
}

/// The square at the edge of the picture and how many of its pixels are already out of it. (Just after a start the picture can stand a full square off, either way.)
fn split(at: i32, px: i32) -> (i32, usize) { (at + px.div_euclid(TILE), px.rem_euclid(TILE) as usize) }

/// The field, between two squares while it glides.
pub fn draw(app: &App, cv: &mut Canvas, side: usize) {
    let (gy, gx) = app.glide_px();
    if (gy, gx) == (0, 0) { draw_field(app, cv, side, app.scroll, (0, 0)); return; }
    let ((r, dy), (c, dx)) = (split(app.scroll.0, gy), split(app.scroll.1, gx)); let at = (r, c);
    let t = TILE as usize; let mut big = Canvas { buf: vec![rgb(0, 0, 0); (cv.w + t) * (cv.h + t)], w: cv.w + t, h: cv.h + t };
    draw_field(app, &mut big, side, at, (dx as i32, dy as i32));
    let n = cv.w - 160;
    for y in 0..cv.h { let f = (y + dy) * big.w + dx; let o = y * cv.w; cv.buf[o..o + n].copy_from_slice(&big.buf[f..f + n]); }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn it_starts_at_once_and_ends_on_a_square() {
        let (p, o) = axis(5, 0.0, 1, 0.125, 0, 20); assert_eq!((p, o), (6, -0.875)); // the picture stands at 5.125
        let (p, o) = axis(p, o, 1, 1.0, 0, 20); assert_eq!((p, o), (7, -0.875));
        let (mut p, mut o) = (p, o); for _ in 0..7 { (p, o) = axis(p, o, 0, 0.125, 0, 20); } assert_eq!((p, o), (7, 0.0));
        assert_eq!(axis(7, 0.0, 0, 0.125, 0, 20), (7, 0.0));
    }
    #[test]
    fn the_picture_is_cut_where_it_stands() { for px in -TILE..=TILE { let (r, d) = split(7, px); assert_eq!(r * TILE + d as i32, 7 * TILE + px); assert!((d as i32) < TILE); } }
    #[test]
    fn it_turns_without_a_jump_and_stops_at_the_end() {
        let (p, o) = axis(6, -0.75, -1, 0.25, 0, 20); assert_eq!(p as f32 + o, 5.0);
        assert_eq!(axis(20, 0.0, 1, 0.5, 0, 20), (20, 0.0)); assert_eq!(axis(19, 0.0, 1, 3.0, 0, 20), (20, 0.0)); assert_eq!(axis(-1, 0.0, -1, 0.5, -1, 20), (-1, 0.0));
        // any speed, any order of turns: the picture never moves further than the way, and never leaves the map
        let (mut p, mut o, mut s) = (3, 0.0f32, 9u32);
        for _ in 0..5000 { s = s.wrapping_mul(1103515245).wrapping_add(12345); let d = (s >> 16) as i32 % 3 - 1; let w = ((s >> 20) % 50) as f32 / 100.0; let a = p as f32 + o; (p, o) = axis(p, o, d, w, 0, 9); let b = p as f32 + o;
            assert!((b - a).abs() <= w + 1e-3 && (-1e-3..=9.001).contains(&b) && o.abs() <= 1.0 && (0..=9).contains(&p), "{a} {b} {w} {d}"); }
    }
}
