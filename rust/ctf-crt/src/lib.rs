//! CRT presentation filter, a Rust port of `crt_filter.c` from the jones engine
//! (MIT, (c) 2026 MeteorMessGames). Same constants and math, so the output is
//! checked pixel-for-pixel against the C version (see tests/golden).
//!
//! Per output pixel inside the screen rectangle each source line is a light beam with a
//! gaussian vertical profile whose width grows with brightness, horizontal sampling is
//! pixel-art friendly ("sharp"), an RGB stripe mask is applied per output column, and a
//! faint glow from a 3x3-blurred copy is added. Pixels are `0xAARRGGBB` `u32`s.

pub mod shaders;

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

#[derive(Clone, Debug, PartialEq)]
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
                let f = Shared { dw, sw, sh, r, lin: &[], glow: &[], cols: &[] };
                self.run(dst, dh, nt, |rows, y0| plain_rows(&f, src, rows, y0));
            }
            Style::Sharp => {
                let f = Shared { dw, sw, sh, r, lin: &[], glow: &[], cols: &[] };
                self.run(dst, dh, nt, |rows, y0| sharp_rows(&f, src, rows, y0));
            }
            Style::Crt => {
                let t = tables();
                let mut lin = vec![0f32; sw * sh * 3];
                bands(&mut lin, sw * 3, sh, nt, |rows, y0| {
                    for (o, &px) in rows.chunks_exact_mut(3).zip(&src[y0 * sw..]) {
                        o[0] = t.lin[((px >> 16) & 255) as usize];
                        o[1] = t.lin[((px >> 8) & 255) as usize];
                        o[2] = t.lin[(px & 255) as usize];
                    }
                });
                let mut glow = vec![0f32; sw * sh * 3];
                bands(&mut glow, sw * 3, sh, nt, |rows, y0| glow_rows(&lin, sw, sh, rows, y0));
                let cols: Vec<Col> = (0..r.w).map(|rx| Col::new((rx as f32 + 0.5) * sw as f32 / r.w as f32, sw)).collect();
                let f = Shared { dw, sw, sh, r, lin: &lin, glow: &glow, cols: &cols };
                let look = self.look;
                self.run(dst, dh, nt, |rows, y0| render_rows(&f, &look, rows, y0));
            }
        }
    }

    fn run<F: Fn(&mut [u32], usize) + Sync>(&self, dst: &mut [u32], dh: usize, nt: usize, job: F) {
        let dw = dst.len() / dh;
        bands(dst, dw, dh, nt, job);
    }
}

/// Split `h` rows of `stride` values into `nt` bands and run `job(rows, first row)` on each, one thread a band.
fn bands<T: Send, F: Fn(&mut [T], usize) + Sync>(dst: &mut [T], stride: usize, h: usize, nt: usize, job: F) {
    let nt = nt.min(h).max(1);
    if nt == 1 {
        job(dst, 0);
        return;
    }
    std::thread::scope(|s| {
        let mut rest = dst;
        let mut y = 0;
        for i in 0..nt {
            let y1 = h * (i + 1) / nt;
            let (chunk, tail) = rest.split_at_mut((y1 - y) * stride);
            rest = tail;
            let job = &job;
            let y0 = y;
            if i + 1 == nt { job(chunk, y0) } else { s.spawn(move || job(chunk, y0)); }
            y = y1;
        }
    });
}

struct Shared<'a> {
    dw: usize,
    sw: usize,
    sh: usize,
    r: Rect,
    lin: &'a [f32],
    glow: &'a [f32],
    cols: &'a [Col],
}

/// What one output column needs of the source: its two pixels (as value offsets) and how far to blend them.
struct Col {
    i0: u32,
    i1: u32,
    /// Blend of the picture (sharp) and of the glow (plain linear).
    sharp: f32,
    fx: f32,
}
impl Col {
    fn new(px: f32, sw: usize) -> Col {
        let p = px - 0.5;
        let i = p.floor() as i32;
        let fx = p - i as f32;
        let at = |i: i32| clampi(i, 0, sw as i32 - 1) as u32 * 3;
        Col { i0: at(i), i1: at(i + 1), sharp: ((fx - 0.5) * SHARP + 0.5).clamp(0.0, 1.0), fx }
    }
}

/// 3x3 box blur of the linear picture. The nine values are added in the C version's order, so the sums are the same to the bit.
fn glow_rows(lin: &[f32], sw: usize, sh: usize, rows: &mut [f32], first_row: usize) {
    let n = sw * 3;
    for (k, out) in rows.chunks_exact_mut(n).enumerate() {
        let y = first_row + k;
        let line = |y: usize| &lin[y * n..(y + 1) * n];
        let (a, b, c) = (line(y.saturating_sub(1)), line(y), line((y + 1).min(sh - 1)));
        for x in [0, sw - 1] {
            let (l, r) = (x.saturating_sub(1) * 3, (x + 1).min(sw - 1) * 3);
            for ch in 0..3 {
                let m = x * 3 + ch;
                out[m] = (a[l + ch] + a[m] + a[r + ch] + b[l + ch] + b[m] + b[r + ch] + c[l + ch] + c[m] + c[r + ch]) / 9.0;
            }
        }
        let w = n - 6;
        let (a0, a1, a2) = (&a[..w], &a[3..3 + w], &a[6..6 + w]);
        let (b0, b1, b2) = (&b[..w], &b[3..3 + w], &b[6..6 + w]);
        let (c0, c1, c2) = (&c[..w], &c[3..3 + w], &c[6..6 + w]);
        for (i, o) in out[3..3 + w].iter_mut().enumerate() {
            *o = (a0[i] + a1[i] + a2[i] + b0[i] + b1[i] + b2[i] + c0[i] + c1[i] + c2[i]) / 9.0;
        }
    }
}

/// One source line stretched to the output width: its colours, their places in the beam table, and its glow.
struct Line {
    j: usize,
    v: Vec<f32>,
    k: Vec<u16>,
    glow: Vec<f32>,
}
impl Line {
    fn new(n: usize) -> Line {
        Line { j: usize::MAX, v: vec![0.0; n], k: vec![0; n], glow: vec![0.0; n] }
    }
    fn load(&mut self, f: &Shared, j: usize) {
        if self.j == j {
            return;
        }
        self.j = j;
        let n = f.sw * 3;
        let (lin, glow) = (&f.lin[j * n..(j + 1) * n], &f.glow[j * n..(j + 1) * n]);
        for (((c, v), k), g) in f.cols.iter().zip(self.v.chunks_exact_mut(3)).zip(self.k.chunks_exact_mut(3)).zip(self.glow.chunks_exact_mut(3)) {
            let (a, b) = (&lin[c.i0 as usize..][..3], &lin[c.i1 as usize..][..3]);
            let (d, e) = (&glow[c.i0 as usize..][..3], &glow[c.i1 as usize..][..3]);
            for ch in 0..3 {
                v[ch] = (a[ch] + (b[ch] - a[ch]) * c.sharp).clamp(0.0, 1.0);
                k[ch] = (v[ch] * WT_N as f32 + 0.5) as u16;
                g[ch] = d[ch] + (e[ch] - d[ch]) * c.fx;
            }
        }
    }
}

fn render_rows(f: &Shared, look: &Look, rows: &mut [u32], first_row: usize) {
    let t = tables();
    // 512 long so that an index can be masked instead of checked
    let mut wt0 = [0f32; 512];
    let mut wt1 = [0f32; 512];
    let Rect { x0, y0, w, h } = f.r;
    let n3 = w as usize * 3;
    let mask: Vec<f32> = (0..n3).map(|i| if (x0 as usize + i / 3) % 3 == i % 3 { 1.0 } else { MASK_DIM }).collect();
    let mut val = vec![0f32; n3];
    let (mut a, mut b) = (Line::new(n3), Line::new(n3));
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
        // going down a line, the lower one becomes the upper one
        if a.j != j0 && b.j == j0 {
            std::mem::swap(&mut a, &mut b);
        }
        a.load(f, j0);
        b.load(f, j1);
        let (av, ak, ag) = (&a.v[..n3], &a.k[..n3], &a.glow[..n3]);
        let (bv, bk, bg) = (&b.v[..n3], &b.k[..n3], &b.glow[..n3]);
        let (m, val) = (&mask[..n3], &mut val[..n3]);
        for i in 0..n3 {
            let beam = av[i] * wt0[(ak[i] & 511) as usize] + bv[i] * wt1[(bk[i] & 511) as usize];
            val[i] = beam * m[i] * look.gain + (ag[i] + (bg[i] - ag[i]) * tt) * look.glow;
        }
        for (o, v) in row[x0 as usize..].iter_mut().zip(val.chunks_exact(3)) {
            *o = 0xFF00_0000 | (encode(t, v[0]) as u32) << 16 | (encode(t, v[1]) as u32) << 8 | encode(t, v[2]) as u32;
        }
    }
}

fn sharp_rows(f: &Shared, src: &[u32], rows: &mut [u32], first_row: usize) {
    let (sw, sh) = (f.sw as i32, f.sh as i32);
    let Rect { x0, y0, w, h } = f.r;
    let kx = w as f32 / sw as f32;
    let ky = h as f32 / sh as f32;
    let cols: Vec<(usize, usize, f32)> = (0..w)
        .map(|rx| {
            let p = (rx as f32 + 0.5) / kx - 0.5;
            let i = p.floor() as i32;
            (clampi(i, 0, sw - 1) as usize, clampi(i + 1, 0, sw - 1) as usize, ((p - i as f32 - 0.5) * kx + 0.5).clamp(0.0, 1.0))
        })
        .collect();
    // a source line stretched to the output width, kept while the rows below still use it
    let stretch = |line: &mut (usize, Vec<[f32; 3]>), j: usize| {
        if line.0 == j {
            return;
        }
        line.0 = j;
        let s = &src[j * f.sw..(j + 1) * f.sw];
        for (o, &(i0, i1, fx)) in line.1.iter_mut().zip(&cols) {
            let (a, b) = (s[i0], s[i1]);
            for (k, sft) in [16u32, 8, 0].into_iter().enumerate() {
                let (av, bv) = (((a >> sft) & 255) as f32, ((b >> sft) & 255) as f32);
                o[k] = av + (bv - av) * fx;
            }
        }
    };
    let (mut a, mut b) = ((usize::MAX, vec![[0f32; 3]; w as usize]), (usize::MAX, vec![[0f32; 3]; w as usize]));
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
        let (j0, j1) = (clampi(j, 0, sh - 1) as usize, clampi(j + 1, 0, sh - 1) as usize);
        if a.0 != j0 && b.0 == j0 {
            std::mem::swap(&mut a, &mut b);
        }
        stretch(&mut a, j0);
        stretch(&mut b, j1);
        for ((o, t), u) in row[x0 as usize..].iter_mut().zip(&a.1).zip(&b.1) {
            let c = |k: usize| (t[k] + (u[k] - t[k]) * fy + 0.5) as i32 as u32;
            *o = 0xFF00_0000 | c(0) << 16 | c(1) << 8 | c(2);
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
    pub fn prev(self) -> Filter {
        Filter::ALL[(Filter::ALL.iter().position(|f| *f == self).unwrap() + Filter::ALL.len() - 1) % Filter::ALL.len()]
    }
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

/// The resolutions to choose from, besides native.
pub const RESOLUTIONS: [(u32, u32); 18] = [(640, 480), (800, 600), (1024, 768), (1280, 720), (1280, 960), (1366, 768), (1600, 900), (1600, 1200), (1920, 1080), (1920, 1200), (2560, 1080), (2560, 1440), (2560, 1600), (3440, 1440), (3840, 1600), (3840, 2160), (5120, 1440), (5120, 2160)];

/// Display options as the player sets them.
#[derive(Clone, Debug, PartialEq)]
pub struct DisplaySettings {
    pub filter: Filter,
    /// Snap the picture to a whole-number scale (black bars) instead of filling the window.
    pub integer_scale: bool,
    /// The size of the window, or of the picture in fullscreen; None = native, as large as the screen allows.
    pub res: Option<(u32, u32)>,
    pub threads: usize,
    /// The program draws a picture of the window's own shape (more of the field) instead of 4:3.
    pub wide: bool,
}
impl Default for DisplaySettings {
    fn default() -> Self {
        DisplaySettings { filter: Filter::default(), integer_scale: false, res: None, wide: false, threads: std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(1, 8) }
    }
}
impl DisplaySettings {
    /// The picture sizes in order: fill the window, the wide picture, the largest whole scale.
    pub fn step_size(&mut self, dir: i32) {
        let k = (if self.wide { 1 } else { 2 * self.integer_scale as i32 } + dir).rem_euclid(3);
        self.wide = k == 1;
        self.integer_scale = k == 2;
    }
    pub fn size_label(&self) -> &'static str { if self.wide { "Wide" } else if self.integer_scale { "Whole Number" } else { "Fill Window" } }
    /// The chosen resolution where it fits into `max`; None = native.
    pub fn res_in(&self, max: (u32, u32)) -> Option<(u32, u32)> { self.res.filter(|r| r.0 <= max.0 && r.1 <= max.1) }
    /// Native, then every resolution that fits into `max`: those of the list, and the screen's `own` where the list lacks it.
    pub fn step_res(&mut self, dir: i32, max: (u32, u32), own: (u32, u32)) {
        let mut fit: Vec<_> = RESOLUTIONS.into_iter().chain([own]).filter(|r| r.0 <= max.0 && r.1 <= max.1).collect();
        fit.sort(); fit.dedup();
        let now = self.res_in(max).and_then(|r| fit.iter().position(|f| *f == r)).map_or(0, |i| i as i32 + 1);
        let k = (now + dir).rem_euclid(fit.len() as i32 + 1);
        self.res = if k == 0 { None } else { Some(fit[k as usize - 1]) };
    }
    pub fn res_label(&self, max: (u32, u32)) -> String { self.res_in(max).map_or("Native".into(), |r| format!("{} x {}", r.0, r.1)) }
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
        format!("filter={}\ninteger_scale={}\nresolution={}\nwide={}\n", self.filter.name(), self.integer_scale, self.res.map_or("native".into(), |r| format!("{}x{}", r.0, r.1)), self.wide)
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
                    // (up to 0.9.33: exactly 1x, 2x)
                    "scale" => d.res = d.res.or(match v.trim() { "1" => Some((640, 480)), "2" => Some((1280, 960)), _ => None }),
                    "resolution" => d.res = v.trim().split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))).filter(|r| (640..=16384).contains(&r.0) && (480..=16384).contains(&r.1)),
                    "wide" => d.wide = v.trim() == "true",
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

#[cfg(test)]
mod size_tests {
    use super::*;
    #[test]
    fn sizes_go_round_and_are_kept() {
        let mut d = DisplaySettings::default();
        let mut seen = vec![];
        for _ in 0..4 { seen.push(d.size_label()); assert_eq!(DisplaySettings::from_text(&d.to_text()), d); d.step_size(1); }
        assert_eq!(seen, ["Fill Window", "Wide", "Whole Number", "Fill Window"]);
        let (mut d, mut seen) = (DisplaySettings::default(), vec![]);
        for _ in 0..7 { seen.push(d.res_label((1300, 960))); assert_eq!(DisplaySettings::from_text(&d.to_text()), d); d.step_res(1, (1300, 960), (1920, 1080)); }
        assert_eq!(seen, ["Native", "640 x 480", "800 x 600", "1024 x 768", "1280 x 720", "1280 x 960", "Native"]);
        // one that does not fit here counts as native, but stays chosen until it is changed
        let mut d = DisplaySettings { res: Some((1920, 1080)), ..Default::default() };
        assert_eq!((d.res_label((1300, 960)), d.res_label((1920, 1080))), ("Native".to_string(), "1920 x 1080".to_string()));
        d.step_res(-1, (1300, 960), (1920, 1080)); assert_eq!(d.res, Some((1280, 960)));
        // an ultrawide screen: its own size is there once, one the list does not know as well
        for (own, last) in [((3440, 1440), "3440 x 1440"), ((3840, 1080), "3840 x 1080"), ((1680, 1050), "1680 x 1050"), ((5120, 1440), "5120 x 1440")] {
            let mut d = DisplaySettings::default(); d.step_res(-1, own, own); assert_eq!(d.res_label(own), last); assert_eq!(DisplaySettings::from_text(&d.to_text()), d); d.step_res(1, own, own); assert_eq!(d.res, None);
        }
        assert_eq!(DisplaySettings::from_text("scale=2").res, Some((1280, 960)));
        assert_eq!(DisplaySettings::from_text("scale=0\nresolution=7x9").res, None);
    }
}
