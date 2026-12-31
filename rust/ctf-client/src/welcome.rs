//! "Welcome to CTF Online": five seconds of the game's own people before the title. Blue takes Red's flag, two of Red run after him, Blue cheers
//! at home. Drawn at half size with the pictures of the player's own game files, then doubled. Everything follows from the time alone.
//! Once per start of the program; any key or click ends it.
use super::*;
use sound::Sfx;

/// How long it stays, in milliseconds.
const LONG: u64 = 5000;
const SW: usize = W / 2;
const SH: usize = H / 2;
const LANE: i32 = 146;
const HOME: i32 = 34;
const FLAG: i32 = 270;
/// Blue reaches the flag, starts back with it, is home.
const GRAB: u64 = 1600;
const BACK: u64 = 1750;
const SAFE: u64 = 3450;
const RED: u32 = 0xFF_FF_00_00;
const BLUE: u32 = 0xFF_00_00_FF;
const WHITE: u32 = 0xFF_FF_FF_FF;
const BLACK: u32 = 0xFF_00_00_00;

/// Where somebody is who runs from `a` to `b` between the times `t0` and `t1`.
fn between(t: u64, t0: u64, t1: u64, a: i32, b: i32) -> i32 { a + ((b - a) as i64 * t.clamp(t0, t1).saturating_sub(t0) as i64 / (t1 - t0) as i64) as i32 }

/// The running cells in the order of the game's own run step.
fn runner(a: &Atlas, cv: &mut Canvas, t: u64, x: i32, right: bool, red: bool) {
    let c = if right { 125 } else { 114 } - (t / 75 % 5) as usize;
    a.blit_team(cv, c % 20 * 24, c / 20 * 24, x, LANE, red);
}
fn cell(a: &Atlas, cv: &mut Canvas, c: usize, x: i32, y: i32) { a.blit(cv, c % 20 * 24, c / 20 * 24, x, y, true); }

/// One letter of the game's font, `k` times as large, with a black edge.
fn letter(a: &Atlas, cv: &mut Canvas, ch: char, x: i32, y: i32, k: i32, col: u32) {
    let Some((g0, g1)) = a.glyph_span(ch) else { return };
    let on = |row: i32, gx: i32| (0..15).contains(&row) && (g0 as i32..g1 as i32).contains(&gx) && a.gft[572 + row as usize * 197 + gx as usize / 8] >> (7 - gx % 8) & 1 == 1;
    for (edge, c) in [(true, BLACK), (false, col)] {
        for row in 0..15 { for gx in g0 as i32..g1 as i32 { if on(row, gx) {
            let (px, py) = (x + (gx - g0 as i32) * k, y + row * k);
            if edge { cv.rect(px - 2, py - 2, k + 4, k + 4, c); cv.rect(px, py, k + 4, k + 4, c); } else { cv.rect(px, py, k, k, c); }
        } } }
    }
}

fn draw(a: &Atlas, out: &mut Canvas, t: u64) {
    let mut cv = Canvas { buf: vec![BLACK; SW * SH], w: SW, h: SH };
    // meadow, with trees and rocks along the edges
    const TOP: [u8; 14] = [22, 20, 24, 21, 34, 23, 20, 22, 21, 24, 20, 34, 22, 20];
    const LOW: [u8; 14] = [20, 34, 22, 21, 24, 20, 73, 21, 22, 20, 23, 24, 21, 22];
    for r in 0..10 { for c in 0..14usize {
        let id = match r { 0 => TOP[c], 9 => LOW[c], 8 if c % 5 == 2 => 21, 8 if c % 6 == 5 => 54, _ => 46 };
        a.tile(&mut cv, id, c as i32 * 24, r * 24);
    } }
    // the words: "Welcome to" stands from the start, the letters below fall in where Blue runs past
    let (w1, w2) = ("Welcome to", "CTF Online");
    let mut x = (SW as i32 - a.text_width(w1) * 2) / 2;
    for ch in w1.chars() { letter(a, &mut cv, ch, x, 28, 2, WHITE); x += a.text_width(&ch.to_string()) * 2; }
    let mut x = (SW as i32 - a.text_width(w2) * 3) / 2;
    for (i, ch) in w2.chars().enumerate() {
        let w = a.text_width(&ch.to_string()) * 3;
        let since = t as i64 - (x + 24) as i64 * GRAB as i64 / (FLAG + 24) as i64;
        if since >= 0 {
            // falls for 200 ms, hops once
            let y = if since < 200 { -50 + 116 * (since * since / 200) as i32 / 200 } else if since < 380 { let h = since as i32 - 200; 66 - h * (180 - h) / 1000 } else { 66 };
            letter(a, &mut cv, ch, x, y, 3, if i < 3 { RED } else { BLUE });
        }
        x += w;
    }
    // Blue's flag at home; Red's until it is taken
    cell(a, &mut cv, 5, HOME - 26, LANE);
    if t < GRAB { cell(a, &mut cv, 15, FLAG + 12, LANE); }
    // Red wakes up and runs after him, too late
    for (k, (from, to)) in [(SW as i32 + 4, 112), (SW as i32 + 44, 146)].into_iter().enumerate() {
        let (t0, t1) = (BACK + 50, SAFE + 100 * k as u64);
        if t < t0 { continue; }
        if t < t1 { runner(a, &mut cv, t + 110 * k as u64, between(t, t0, t1, from, to), false, true); }
        else if k == 0 { cell(a, &mut cv, 133, to, LANE); } else { cell(a, &mut cv, 10, to, LANE); }
    }
    if t < GRAB { runner(a, &mut cv, t, between(t, 0, GRAB, -24, FLAG), true, false); }
    else if t < SAFE { let x = between(t, BACK, SAFE, FLAG, HOME); cell(a, &mut cv, 15, x + 9, LANE - 11); runner(a, &mut cv, t, x, false, false); }
    else { cell(a, &mut cv, 15, HOME + 26, LANE); let h = ((t - SAFE) % 400) as i32; cell(a, &mut cv, 108, HOME, LANE - h * (400 - h) / 5000); }
    for y in 0..H.min(out.h) { for x in 0..W.min(out.w) { out.buf[y * out.w + x] = cv.buf[y / 2 * SW + x / 2]; } }
}

/// What is heard between two moments: Blue's steps, a whistle for each of Red's two, and the tune of a success at home.
fn sounds(from: u64, to: u64) -> Vec<Sfx> {
    const STEP: u64 = 187; // two footfalls in one round of the five running cells
    let within = |t: u64| from <= t && t < to;
    let mut v = vec![];
    if (0..SAFE / STEP).map(|k| 90 + k * STEP).any(|t| within(t) && !(GRAB..BACK).contains(&t) && t < SAFE) { v.push(Sfx::Foot); }
    if within(BACK + 50) || within(BACK + 366) { v.push(Sfx::Whistle); }
    if within(SAFE) { v.push(Sfx::Success); }
    v
}

pub fn play(app: &mut App, win: &mut Window, screen: &mut present::Screen, set: &DisplaySettings, cv: &mut Canvas) {
    if std::env::var_os("CTF_NOWELCOME").is_some() || app.boot_box { return; }
    app.init_sound();
    let (t0, mut heard) = (std::time::Instant::now(), 0);
    let (mut fresh, mut skipped) = (false, None::<std::time::Instant>);
    while win.is_open() {
        let t = t0.elapsed().as_millis() as u64;
        let held = win.get_mouse_down(MouseButton::Left) || win.get_mouse_down(MouseButton::Right) || !win.get_keys().is_empty();
        // a key still down from starting the program does not count; the one that ends it is let go first, so that it does nothing on the next screen
        if !held { fresh = true; }
        if skipped.is_none() && ((held && fresh) || t >= LONG) { skipped = Some(std::time::Instant::now()); }
        if let Some(s) = skipped { if !held || s.elapsed().as_millis() > 700 { break; } }
        else { for s in sounds(heard, t) { app.sfx(s); } heard = t; }
        let crt = fit(win, set, app, cv);
        if cv.w != W || cv.h != H { break; }
        draw(&app.atlas, cv, t.min(LONG));
        screen.show(win, &crt, cv, |w, h| sysmenu::part(w, h, app.opts.fullscreen, set.res));
    }
    let _ = win.get_keys_pressed(KeyRepeat::No);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_sound_comes_once_whatever_the_frame_rate() {
        for step in [7, 16, 50] {
            let mut n = [0; 3];
            let mut t = 0; while t < LONG { for s in sounds(t, t + step) { n[match s { Sfx::Foot => 0, Sfx::Whistle => 1, _ => 2 }] += 1; } t += step; }
            assert_eq!(n[1..], [2, 1]); assert!((15..=18).contains(&n[0]), "{} steps", n[0]);
        }
    }
    #[test]
    fn draws_at_every_moment() {
        let Ok(d) = std::env::var("CTF_GAME_DIR") else { return };
        let a = Atlas::load(&d).unwrap(); let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H };
        let mut last = vec![]; let mut moved = 0;
        for t in (0..=LONG).step_by(50) { draw(&a, &mut cv, t); if cv.buf != last { moved += 1; last = cv.buf.clone(); } }
        assert!(moved > 80);
    }
}
