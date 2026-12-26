//! CRT presentation filter, a Rust port of `crt_filter.c` from the jones engine
//! (MIT, (c) 2026 MeteorMessGames). Same constants and math, so the output is
//! checked pixel-for-pixel against the C version (see tests/golden).
//!
//! Per output pixel inside the screen rectangle each source line is a light beam with a
//! gaussian vertical profile whose width grows with brightness, horizontal sampling is
//! pixel-art friendly ("sharp"), an RGB stripe mask is applied per output column, and a
//! faint glow from a 3x3-blurred copy is added. Pixels are `0xAARRGGBB` `u32`s.

use std::sync::OnceLock;

pub const GAMMA: f32 = 2.2;
pub const SHARP: f32 = 2.5;
pub const MASK_DIM: f32 = 0.70;
/// Pixel aspect of a NES-style TV picture (not used by this game, kept for parity).
pub const PAR_TV: f32 = 8.0 / 7.0;

const ENC_N: usize = 4096;
const WT_N: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub beam_min: f32,
    pub beam_max: f32,
    pub gain: f32,
    pub glow: f32,
}
impl Look {
    /// Defined scanlines.
    pub const NORMAL: Look = Look { beam_min: 0.20, beam_max: 0.30, gain: 1.75, glow: 0.10 };
    /// Thin beams, dark gaps.
    pub const STRONG: Look = Look { beam_min: 0.17, beam_max: 0.26, gain: 2.00, glow: 0.15 };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    /// Plain nearest-neighbour pixels (no filter).
    Plain,
    Crt,
    /// Plain pixels resampled "sharp bilinear".
    Sharp,
}

#[derive(Clone, Debug)]
pub struct Crt {
    pub look: Look,
    pub style: Style,
    /// Width / height of one source pixel (1 = square). Values outside (0.5, 2.0) are treated as 1.
    pub par: f32,
    /// When filling, snap to the largest whole vertical scale.
    pub integer: bool,
    /// 0 = fill, k > 0 = exactly k x the source when it fits.
    pub scale: u32,
    /// Worker threads (1 = single-threaded).
    pub threads: usize,
}

impl Default for Crt {
    fn default() -> Self {
        Crt { look: Look::NORMAL, style: Style::Crt, par: 1.0, integer: false, scale: 0, threads: 1 }
    }
}

/// Screen rectangle in destination pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x0: i32,
    pub y0: i32,
    pub w: i32,
    pub h: i32,
}

struct Tables {
    lin: [f32; 256],
    enc: Vec<u8>,
}
fn tables() -> &'static Tables {
    static T: OnceLock<Tables> = OnceLock::new();
    T.get_or_init(|| {
        let mut lin = [0f32; 256];
        for (i, l) in lin.iter_mut().enumerate() {
            *l = (i as f32 / 255.0).powf(GAMMA);
        }
        let enc = (0..=ENC_N).map(|i| ((i as f32 / ENC_N as f32).powf(1.0 / GAMMA) * 255.0 + 0.5) as u8).collect();
        Tables { lin, enc }
    })
}

fn encode(t: &Tables, v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v >= 1.0 {
        255
    } else {
        t.enc[(v * ENC_N as f32 + 0.5) as usize]
    }
}

fn clampi(v: i32, lo: i32, hi: i32) -> i32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

impl Crt {
    fn par_eff(&self) -> f32 {
        if self.par > 0.5 && self.par < 2.0 { self.par } else { 1.0 }
    }

    /// Where the filter draws a `sw` x `sh` source inside a `dw` x `dh` destination.
    pub fn fit_rect(&self, dw: i32, dh: i32, sw: i32, sh: i32) -> Rect {
        let par = self.par_eff();
        let swp = sw as f32 * par;
        let mut sc = (dw as f64 / swp as f64).min(dh as f64 / sh as f64);
        if self.scale > 0 && (self.scale as f64) <= sc {
            sc = self.scale as f64;
        } else if self.integer && sc >= 1.0 {
            sc = sc.floor();
        }
        let mut w = (swp as f64 * sc + 0.5) as i32;
        let mut h = (sh as f64 * sc + 0.5) as i32;
        if w > dw {
            w = dw;
        }
        if h > dh {
            h = dh;
        }
        Rect { x0: (dw - w) / 2, y0: (dh - h) / 2, w, h }
    }

    /// Map a destination point (e.g. the mouse) to source coordinates; None if off the picture.
    pub fn map_point(&self, dw: i32, dh: i32, sw: i32, sh: i32, ox: f32, oy: f32) -> Option<(f32, f32)> {
        let r = self.fit_rect(dw, dh, sw, sh);
        if r.w <= 0 || r.h <= 0 {
            return None;
        }
        let a = (ox as f64 - r.x0 as f64) / r.w as f64;
        let b = (oy as f64 - r.y0 as f64) / r.h as f64;
        if (0.0..1.0).contains(&a) && (0.0..1.0).contains(&b) {
            Some(((a * sw as f64) as f32, (b * sh as f64) as f32))
        } else {
            None
        }
    }

    /// Render `src` (`sw` x `sh`, 0xAARRGGBB) into `dst` (`dw` x `dh`), picture fitted and centered, black elsewhere.
    pub fn render(&self, dst: &mut [u32], dw: usize, dh: usize, src: &[u32], sw: usize, sh: usize) {
        assert_eq!(dst.len(), dw * dh);
        assert_eq!(src.len(), sw * sh);
        let r = self.fit_rect(dw as i32, dh as i32, sw as i32, sh as i32);
        if sw < 2 || sh < 2 || r.w < 2 || r.h < 2 {
            dst.fill(0);
            return;
        }
        let nt = self.threads.clamp(1, 16).min(dh);
        match self.style {
            Style::Plain => {
                let f = Shared { dw, sw, sh, r, lin: &[], glow: &[], colx: &[] };
                self.run(dst, dh, nt, |rows, y0| plain_rows(&f, src, rows, y0));
            }
            Style::Sharp => {
                let f = Shared { dw, sw, sh, r, lin: &[], glow: &[], colx: &[] };
                self.run(dst, dh, nt, |rows, y0| sharp_rows(&f, src, rows, y0));
            }
            Style::Crt => {
                let t = tables();
                let lin: Vec<f32> = src
                    .iter()
                    .flat_map(|&px| [t.lin[((px >> 16) & 255) as usize], t.lin[((px >> 8) & 255) as usize], t.lin[(px & 255) as usize]])
                    .collect();
                let glow = build_glow(&lin, sw, sh);
                let colx: Vec<f32> = (0..r.w).map(|rx| (rx as f32 + 0.5) * sw as f32 / r.w as f32).collect();
                let f = Shared { dw, sw, sh, r, lin: &lin, glow: &glow, colx: &colx };
                let look = self.look;
                self.run(dst, dh, nt, |rows, y0| render_rows(&f, &look, rows, y0));
            }
        }
    }

    fn run<F: Fn(&mut [u32], usize) + Sync>(&self, dst: &mut [u32], dh: usize, nt: usize, job: F) {
        if nt <= 1 {
            job(dst, 0);
            return;
        }
        let dw = dst.len() / dh;
        std::thread::scope(|s| {
            let mut rest = dst;
            let mut y = 0;
            for i in 0..nt {
                let y1 = dh * (i + 1) / nt;
                let (chunk, tail) = rest.split_at_mut((y1 - y) * dw);
                rest = tail;
                let job = &job;
                let y0 = y;
                s.spawn(move || job(chunk, y0));
                y = y1;
            }
        });
    }
}

struct Shared<'a> {
    dw: usize,
    sw: usize,
    sh: usize,
    r: Rect,
    lin: &'a [f32],
    glow: &'a [f32],
    colx: &'a [f32],
}

fn build_glow(lin: &[f32], sw: usize, sh: usize) -> Vec<f32> {
    let mut out = vec![0f32; sw * sh * 3];
    for y in 0..sh as i32 {
        for x in 0..sw as i32 {
            for c in 0..3 {
                let mut acc = 0f32;
                for dy in -1..=1 {
                    let yy = clampi(y + dy, 0, sh as i32 - 1);
                    for dx in -1..=1 {
                        let xx = clampi(x + dx, 0, sw as i32 - 1);
                        acc += lin[(yy as usize * sw + xx as usize) * 3 + c];
                    }
                }
                out[(y as usize * sw + x as usize) * 3 + c] = acc / 9.0;
            }
        }
    }
    out
}

fn line_color(f: &Shared, j: usize, px: f32) -> [f32; 3] {
    let p = px - 0.5;
    let i = p.floor() as i32;
    let mut fr = p - i as f32;
    fr = (fr - 0.5) * SHARP + 0.5;
    fr = fr.clamp(0.0, 1.0);
    let sw = f.sw as i32;
    let a = (j * f.sw + clampi(i, 0, sw - 1) as usize) * 3;
    let b = (j * f.sw + clampi(i + 1, 0, sw - 1) as usize) * 3;
    let mut o = [0f32; 3];
    for c in 0..3 {
        o[c] = f.lin[a + c] + (f.lin[b + c] - f.lin[a + c]) * fr;
    }
    o
}

fn glow_color(f: &Shared, px: f32, py: f32) -> [f32; 3] {
    let x = px - 0.5;
    let y = py - 0.5;
    let i = x.floor() as i32;
    let j = y.floor() as i32;
    let fx = x - i as f32;
    let fy = y - j as f32;
    let (sw, sh) = (f.sw as i32, f.sh as i32);
    let i0 = clampi(i, 0, sw - 1) as usize;
    let i1 = clampi(i + 1, 0, sw - 1) as usize;
    let j0 = clampi(j, 0, sh - 1) as usize;
    let j1 = clampi(j + 1, 0, sh - 1) as usize;
    let mut o = [0f32; 3];
    for c in 0..3 {
        let a = f.glow[(j0 * f.sw + i0) * 3 + c];
        let b = f.glow[(j0 * f.sw + i1) * 3 + c];
        let d = f.glow[(j1 * f.sw + i0) * 3 + c];
        let e = f.glow[(j1 * f.sw + i1) * 3 + c];
        let top = a + (b - a) * fx;
        let bot = d + (e - d) * fx;
        o[c] = top + (bot - top) * fy;
    }
    o
}

fn render_rows(f: &Shared, look: &Look, rows: &mut [u32], first_row: usize) {
    let t = tables();
    let mask = |s: usize, c: usize| if s == c { 1.0f32 } else { MASK_DIM };
    let mut wt0 = [0f32; WT_N + 1];
    let mut wt1 = [0f32; WT_N + 1];
    let Rect { x0, y0, w, h } = f.r;
    for (n, row) in rows.chunks_mut(f.dw).enumerate() {
        let y = (first_row + n) as i32;
        let ry = y - y0;
        if ry < 0 || ry >= h {
            row.fill(0);
            continue;
        }
        row[..x0 as usize].fill(0);
        row[(x0 + w) as usize..].fill(0);
        let sy = (ry as f32 + 0.5) * f.sh as f32 / h as f32;
        let p = sy - 0.5;
        let j = p.floor() as i32;
        let tt = p - j as f32;
        let j0 = clampi(j, 0, f.sh as i32 - 1) as usize;
        let j1 = clampi(j + 1, 0, f.sh as i32 - 1) as usize;
        for k in 0..=WT_N {
            let c = k as f32 / WT_N as f32;
            let s = look.beam_min + (look.beam_max - look.beam_min) * c;
            wt0[k] = (-(tt * tt) / (2.0 * s * s)).exp();
            wt1[k] = (-((1.0 - tt) * (1.0 - tt)) / (2.0 * s * s)).exp();
        }
        for rx in 0..w as usize {
            let px = f.colx[rx];
            let a = line_color(f, j0, px);
            let b = line_color(f, j1, px);
            let g = glow_color(f, px, sy);
            let ms = (x0 as usize + rx) % 3;
            let mut o = [0u8; 3];
            for c in 0..3 {
                let ca = a[c].clamp(0.0, 1.0);
                let cb = b[c].clamp(0.0, 1.0);
                let mut v = ca * wt0[(ca * WT_N as f32 + 0.5) as usize] + cb * wt1[(cb * WT_N as f32 + 0.5) as usize];
                v = v * mask(ms, c) * look.gain + g[c] * look.glow;
                o[c] = encode(t, v);
            }
            row[x0 as usize + rx] = 0xFF00_0000 | (o[0] as u32) << 16 | (o[1] as u32) << 8 | o[2] as u32;
        }
    }
}

fn sharp_rows(f: &Shared, src: &[u32], rows: &mut [u32], first_row: usize) {
    let (sw, sh) = (f.sw as i32, f.sh as i32);
    let Rect { x0, y0, w, h } = f.r;
    let kx = w as f32 / sw as f32;
    let ky = h as f32 / sh as f32;
    for (n, row) in rows.chunks_mut(f.dw).enumerate() {
        let y = (first_row + n) as i32;
        let ry = y - y0;
        if ry < 0 || ry >= h {
            row.fill(0);
            continue;
        }
        row[..x0 as usize].fill(0);
        row[(x0 + w) as usize..].fill(0);
        let q = (ry as f32 + 0.5) / ky - 0.5;
        let j = q.floor() as i32;
        let fy = ((q - j as f32 - 0.5) * ky + 0.5).clamp(0.0, 1.0);
        let ra = clampi(j, 0, sh - 1) as usize * f.sw;
        let rb = clampi(j + 1, 0, sh - 1) as usize * f.sw;
        for rx in 0..w {
            let p = (rx as f32 + 0.5) / kx - 0.5;
            let i = p.floor() as i32;
            let fx = ((p - i as f32 - 0.5) * kx + 0.5).clamp(0.0, 1.0);
            let i0 = clampi(i, 0, sw - 1) as usize;
            let i1 = clampi(i + 1, 0, sw - 1) as usize;
            let (a, b, c, d) = (src[ra + i0], src[ra + i1], src[rb + i0], src[rb + i1]);
            let mut o = 0xFF00_0000u32;
            for sft in [0u32, 8, 16] {
                let (av, bv, cv, dv) = ((a >> sft) & 255, (b >> sft) & 255, (c >> sft) & 255, (d >> sft) & 255);
                let t = av as f32 + (bv as f32 - av as f32) * fx;
                let u = cv as f32 + (dv as f32 - cv as f32) * fx;
                o |= ((t + (u - t) * fy + 0.5) as u32) << sft;
            }
            row[(x0 + rx) as usize] = o;
        }
    }
}

fn plain_rows(f: &Shared, src: &[u32], rows: &mut [u32], first_row: usize) {
    let Rect { x0, y0, w, h } = f.r;
    for (n, row) in rows.chunks_mut(f.dw).enumerate() {
        let ry = (first_row + n) as i32 - y0;
        if ry < 0 || ry >= h {
            row.fill(0);
            continue;
        }
        row[..x0 as usize].fill(0);
        row[(x0 + w) as usize..].fill(0);
        let sy = (ry as usize * f.sh / h as usize).min(f.sh - 1);
        for rx in 0..w as usize {
            row[x0 as usize + rx] = src[sy * f.sw + (rx * f.sw / w as usize).min(f.sw - 1)];
        }
    }
}

/// The player-facing choice. Cycle with [`Filter::next`] (e.g. on F9), save by [`Filter::name`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Filter {
    /// No filter: crisp nearest-neighbour pixels.
    Off,
    /// Smooth-edged pixels ("sharp bilinear"), good at non-whole scales.
    Sharp,
    /// CRT scanlines and mask.
    #[default]
    Crt,
    /// CRT with thinner beams and darker gaps.
    CrtStrong,
}

impl Filter {
    pub const ALL: [Filter; 4] = [Filter::Off, Filter::Sharp, Filter::Crt, Filter::CrtStrong];
    pub fn next(self) -> Filter {
        Filter::ALL[(Filter::ALL.iter().position(|f| *f == self).unwrap() + 1) % Filter::ALL.len()]
    }
    /// Stable id for config files.
    pub fn name(self) -> &'static str {
        match self {
            Filter::Off => "off",
            Filter::Sharp => "sharp",
            Filter::Crt => "crt",
            Filter::CrtStrong => "crt-strong",
        }
    }
    /// Text for the options menu.
    pub fn label(self) -> &'static str {
        match self {
            Filter::Off => "Off (plain pixels)",
            Filter::Sharp => "Sharp pixels",
            Filter::Crt => "CRT",
            Filter::CrtStrong => "CRT strong",
        }
    }
    pub fn from_name(s: &str) -> Option<Filter> {
        Filter::ALL.into_iter().find(|f| f.name() == s.trim().to_ascii_lowercase())
    }
}

/// Display options as the player sets them.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplaySettings {
    pub filter: Filter,
    /// Snap the picture to a whole-number scale (black bars) instead of filling the window.
    pub integer_scale: bool,
    pub threads: usize,
}
impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings { filter: Filter::default(), integer_scale: false, threads: 4 }
    }
}
impl DisplaySettings {
    pub fn to_crt(&self) -> Crt {
        let (style, look) = match self.filter {
            Filter::Off => (Style::Plain, Look::NORMAL),
            Filter::Sharp => (Style::Sharp, Look::NORMAL),
            Filter::Crt => (Style::Crt, Look::NORMAL),
            Filter::CrtStrong => (Style::Crt, Look::STRONG),
        };
        // plain pixels always snap to whole scales: fractional nearest-neighbour looks uneven
        let integer = self.integer_scale || self.filter == Filter::Off;
        Crt { look, style, par: 1.0, integer, scale: 0, threads: self.threads }
    }
    /// `filter=crt\ninteger_scale=false\n` (simple, hand-editable).
    pub fn to_text(&self) -> String {
        format!("filter={}\ninteger_scale={}\n", self.filter.name(), self.integer_scale)
    }
    /// Unknown keys and bad values are ignored; missing keys keep their defaults.
    pub fn from_text(text: &str) -> DisplaySettings {
        let mut d = DisplaySettings::default();
        for line in text.lines() {
            if let Some((k, v)) = line.split_once('=') {
                match k.trim() {
                    "filter" => {
                        if let Some(f) = Filter::from_name(v) {
                            d.filter = f
                        }
                    }
                    "integer_scale" => {
                        if let Ok(b) = v.trim().parse() {
                            d.integer_scale = b
                        }
                    }
                    _ => {}
                }
            }
        }
        d
    }
}
