//! Puts the game's 640x480 picture in the window through the chosen filter: on the graphics card, or with the CPU filter when that
//! cannot be used. The filter runs only when the picture, the window's size or the settings have changed.
use crate::{gl::Gl, Canvas, H, W};
use ctf_crt::Crt;
use minifb::Window;
use std::time::{Duration, Instant};

pub struct Screen { detail: Option<Canvas>, gl: Option<Gl>, seen: Vec<u32>, how: Option<(usize, usize, (usize, usize, usize, usize), Crt)>, out: Vec<u32>, small: Vec<u32>, drawn: Instant }

impl Screen {
    pub fn new(win: &Window) -> Screen { Screen { detail: None, gl: Gl::new(win), seen: vec![], how: None, out: vec![], small: vec![], drawn: Instant::now() } }
    /// Let go of the window (before another one takes its place).
    pub fn close(&mut self) { self.gl = None; }
    pub fn show_game(&mut self, win: &mut Window, crt: &Crt, cv: &Canvas, board: &crate::modern::Board, part: impl Fn(usize, usize) -> (usize, usize, usize, usize)) {
        if board.active() {
            let (dw, dh) = win.get_size();
            let (_, _, w, h) = part(dw, dh);
            let rect = crt.fit_rect(w as i32, h as i32, cv.w as i32, cv.h as i32);
            if rect.h >= 2 * cv.h as i32 {
                let mut hd = crt.clone();
                hd.scale /= 2;
                let fit = hd.fit_rect(w as i32, h as i32, 2 * cv.w as i32, 2 * cv.h as i32);
                // Never shift the picture relative to the mouse on odd integer scales.
                if fit.w == rect.w && fit.h == rect.h {
                    let mut detail = self.detail.take().unwrap_or(Canvas { buf: Vec::new(), w: 0, h: 0 });
                    board.detail(cv, &mut detail);
                    self.show(win, &hd, &detail, part);
                    self.detail = Some(detail);
                    return;
                }
            }
        }
        self.show(win, crt, cv, part);
    }
    /// `part` = the part of a window of this size that the picture gets (see `sysmenu::part`).
    pub fn show(&mut self, win: &mut Window, crt: &Crt, cv: &Canvas, part: impl Fn(usize, usize) -> (usize, usize, usize, usize)) {
        let (buf, w, h) = (&cv.buf[..], cv.w, cv.h);
        let (dw, dh) = win.get_size();
        if dw == 0 || dh == 0 { win.update(); return; } // minimized
        let at = part(dw, dh);
        let same = self.how.as_ref().map_or(false, |h| h.0 == dw && h.1 == dh && h.2 == at && h.3 == *crt) && self.seen == buf;
        if !same { self.how = Some((dw, dh, at, crt.clone())); self.seen.clear(); self.seen.extend_from_slice(buf); }
        if let Some(gl) = self.gl.as_mut() {
            // now and then a still picture is put up again, in case something covered the window
            if same && !crate::sysmenu::steady() && self.drawn.elapsed() < Duration::from_millis(250) { win.update(); return; }
            if gl.draw(crt, dw, dh, at, buf, w, h) { gl.swap(); self.drawn = Instant::now(); win.update(); return; }
            self.gl = None;
        }
        if !same || self.out.len() != dw * dh {
            self.out.resize(dw * dh, 0);
            if at == (0, 0, dw, dh) { crt.render(&mut self.out, dw, dh, buf, w, h); }
            else {
                self.small.resize(at.2 * at.3, 0); crt.render(&mut self.small, at.2, at.3, buf, w, h);
                self.out.fill(0);
                for (y, line) in self.small.chunks(at.2).enumerate() { let o = (at.1 + y) * dw + at.0; self.out[o..o + at.2].copy_from_slice(line); }
            }
        }
        win.update_with_buffer(&self.out, dw, dh).ok();
    }
}

/// CTF_GLCHECK: draw a test picture with both versions of every filter, compare them and time the graphics card's; CTF_GLCHECK=<file> writes the report there.
pub fn check(win: &mut Window) {
    let mut say = String::new();
    for _ in 0..5 { win.update(); }
    let (dw, dh) = win.get_size();
    // flat areas, thin lines and noise
    let src: Vec<u32> = (0..W * H).map(|i| { let (x, y) = (i % W, i / W); 0xFF00_0000 | if y < H / 3 { [0xC0C0C0, 0x0000FF, 0xFF0000, 0xFFFFFF, 0x208020][x / 128] } else if y < 2 * H / 3 { if x % 7 == 0 || y % 5 == 0 { 0xFFFF00 } else { 0x202020 } } else { (i as u32).wrapping_mul(2654435761) >> 8 } }).collect();
    match Gl::new(win) {
        None => say += "no usable OpenGL: the CPU filter is used\n",
        Some(mut gl) => {
            say += &format!("{} at {dw}x{dh}\n", gl.name);
            for f in ctf_crt::Filter::ALL {
                let crt = ctf_crt::DisplaySettings { filter: f, ..Default::default() }.to_crt();
                let mut a = vec![0; dw * dh]; crt.render(&mut a, dw, dh, &src, W, H);
                let ok = gl.draw(&crt, dw, dh, (0, 0, dw, dh), &src, W, H); let b = gl.read(dw, dh); gl.swap(); win.update();
                let d: Vec<i32> = a.iter().zip(&b).map(|(p, q)| [16, 8, 0].iter().map(|s| (((p >> s) & 255) as i32 - ((q >> s) & 255) as i32).abs()).max().unwrap()).collect();
                let bad: Vec<(usize, usize)> = d.iter().enumerate().filter(|(_, v)| **v > 8).map(|(i, _)| (i % dw, i / dw)).collect();
                if !bad.is_empty() { let (x, y) = (bad.iter().map(|b| b.0), bad.iter().map(|b| b.1)); say += &format!("  {} far off, x {}..{} y {}..{}\n", bad.len(), x.clone().min().unwrap(), x.max().unwrap(), y.clone().min().unwrap(), y.max().unwrap()); }
                let t = Instant::now(); for _ in 0..60 { gl.draw(&crt, dw, dh, (0, 0, dw, dh), &src, W, H); gl.finish(); }
                say += &format!("{:<19} ok={ok} largest difference {} of 255, pixels off by more than 2: {}, {:.2} ms a frame\n", f.label(), d.iter().max().unwrap(), d.iter().filter(|v| **v > 2).count(), t.elapsed().as_secs_f64() * 1000.0 / 60.0);
            }
        }
    }
    print!("{say}");
    if let Some(p) = std::env::var_os("CTF_GLCHECK").filter(|p| p.len() > 1) { let _ = std::fs::write(p, say); }
}
