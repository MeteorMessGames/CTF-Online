//! Learn popups point at parts of the screen with a thick blue arrow and a ring (the original's 0x228B9): the arrow leaves the box at x = 400,
//! its head is two 45-degree strokes, the ring is four ellipses one pixel apart. Both are drawn in colour 9 after the box.
use super::*;

const BLUE: u32 = 0xFF_00_00_FF;

/// A line drawn with the original's 7-pixel pen: seven parallel strokes, offset across the line's longer direction.
fn thick_line(cv: &mut Canvas, (x1, y1): (i32, i32), (x2, y2): (i32, i32), last: bool) {
    let (dx, dy) = ((x2 - x1).abs(), (y2 - y1).abs());
    for o in -3..=3 {
        let (ox, oy) = if dx >= dy { (0, o) } else { (o, 0) };
        let n = dx.max(dy).max(1);
        for k in 0..if last { n + 1 } else { n } {
            let x = x1 + ((x2 - x1) * k + n / 2 * (x2 - x1).signum()) / n;
            let y = y1 + ((y2 - y1) * k + n / 2 * (y2 - y1).signum()) / n;
            cv.rect(x + ox, y + oy, 1, 1, BLUE);
        }
    }
}

fn arrow(cv: &mut Canvas, from: (i32, i32), to: (i32, i32), head: i32) {
    thick_line(cv, from, to, true);
    // the head's two strokes stop one step short of their far end (raw captures of the original: its strokes end a column earlier)
    thick_line(cv, to, (to.0 - head, to.1 - head), false);
    thick_line(cv, to, (to.0 - head, to.1 + head), false);
}

/// Midpoint ellipse outline.
fn ellipse(cv: &mut Canvas, cx: i32, cy: i32, rx: i32, ry: i32) {
    let (a2, b2) = ((rx * rx) as i64, (ry * ry) as i64);
    let mut plot = |x: i32, y: i32| { for (sx, sy) in [(1, 1), (-1, 1), (1, -1), (-1, -1)] { cv.rect(cx + sx * x, cy + sy * y, 1, 1, BLUE); } };
    let (mut x, mut y) = (0i32, ry);
    let mut d1 = b2 - a2 * ry as i64 + a2 / 4;
    let (mut dx, mut dy) = (0i64, 2 * a2 * y as i64);
    while dx < dy {
        plot(x, y);
        if d1 < 0 { x += 1; dx += 2 * b2; d1 += dx + b2; } else { x += 1; y -= 1; dx += 2 * b2; dy -= 2 * a2; d1 += dx - dy + b2; }
    }
    let mut d2 = b2 * (x as i64 * 2 + 1) * (x as i64 * 2 + 1) / 4 + a2 * ((y - 1) as i64 * (y - 1) as i64) - a2 * b2;
    while y >= 0 {
        plot(x, y);
        if d2 > 0 { y -= 1; dy -= 2 * a2; d2 += a2 - dy; } else { y -= 1; x += 1; dx += 2 * b2; dy -= 2 * a2; d2 += dx - dy + a2; }
    }
}

pub fn ring(cv: &mut Canvas, cx: i32, cy: i32, rx: i32, ry: i32) { for k in 0..4 { ellipse(cv, cx, cy, rx - k, ry - k); } }

/// An arrow in any direction (guide.rs): the head's strokes lie 45 degrees off the line.
pub fn point(cv: &mut Canvas, from: (i32, i32), to: (i32, i32), head: i32) {
    thick_line(cv, from, to, true);
    let (dx, dy) = ((from.0 - to.0) as f32, (from.1 - to.1) as f32); let l = dx.hypot(dy).max(1.0); let (u, v) = (dx / l * head as f32, dy / l * head as f32);
    for (a, b) in [(u - v, u + v), (u + v, v - u)] { thick_line(cv, to, (to.0 + a.round() as i32, to.1 + b.round() as i32), false); }
}

/// Draw the callout of message `id` (704 movement cost, 705 attribute bars, 706 and 418 team section, 707 selected person, 608 next person).
pub fn draw(cv: &mut Canvas, id: u16) {
    const P: i32 = 150; // the original's DS:0x105F, top of the right-hand panel area
    match id {
        704 => { arrow(cv, (400, P + 0x1f), (0x22b, P + 0x1f), 0x28); ring(cv, 0x25d, P + 0x1f, 0x28, 0x28); }
        705 => { arrow(cv, (400, P + 0x33), (0x1ef, P + 0x33), 0x23); ring(cv, 0x21c, P + 0x24, 0x25, 0x25); ring(cv, 0x230, 0x10a, 0x51, 0x15); }
        706 | 418 => { arrow(cv, (400, 0x124), (0x1d6, 0x124), 0x1c); ring(cv, 0x230, 0x13b, 0x5a, 0x50); }
        707 => { arrow(cv, (400, P + 0x24), (0x1cc, P + 0x24), 0x19); ring(cv, 0x230, P + 0x24, 0x5a, 0x32); }
        608 => { arrow(cv, (400, 0xc6), (0x1d6, 0xc6), 0x19); ring(cv, 0x1f5, 0xc6, 0x14, 0x14); }
        _ => {}
    }
}
