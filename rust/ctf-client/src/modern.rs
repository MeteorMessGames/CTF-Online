//! Optional, local board art. Game cells, sight checks and movement timing stay in the normal renderer.
use super::{Atlas, Canvas, StepAnim};
use std::io::Read;
use std::sync::OnceLock;

const TERRAIN: usize = 80;
const TEAM: usize = 59;
const COUNT: usize = TERRAIN + 2 * TEAM;
const SMALL: usize = 24;
const LARGE: usize = 48;
const CRAWL: usize = 1;
const WALK: usize = 9;
const RUN: usize = 25;
const PRISONER: usize = 57;
const FLAG: usize = 58;

fn pixels() -> &'static [u32] {
    static DATA: OnceLock<Vec<u32>> = OnceLock::new();
    DATA.get_or_init(|| {
        let mut bytes = Vec::new();
        let data = include_bytes!("../assets/modern.rgba.z");
        flate2::read::ZlibDecoder::new(&data[..])
            .read_to_end(&mut bytes)
            .expect("modern artwork");
        assert_eq!(bytes.len(), COUNT * (SMALL * SMALL + LARGE * LARGE) * 4);
        bytes
            .chunks_exact(4)
            .map(|c| {
                if c[3] == 0 {
                    0
                } else {
                    u32::from_be_bytes([255, c[0], c[1], c[2]])
                }
            })
            .collect()
    })
}

#[derive(Clone, Copy)]
struct Stamp {
    cell: usize,
    flip: bool,
    x: i32,
    y: i32,
}

impl Stamp {
    fn player(red: bool, pose: usize, flip: bool, x: i32, y: i32) -> Self {
        Self {
            cell: TERRAIN + usize::from(red) * TEAM + pose,
            flip,
            x,
            y,
        }
    }
    fn still(n: usize, x: i32, y: i32) -> Option<Self> {
        if n >= 20 {
            return None;
        }
        let red = n >= 10;
        let pose = match n % 10 {
            0 => 0,
            1 | 6 => CRAWL,
            2 | 7 => WALK,
            3 | 8 => RUN + 13,
            4 => PRISONER,
            5 => FLAG,
            _ => return None,
        };
        Some(Self::player(red, pose, matches!(n,6..=8|11..=13), x, y))
    }
    fn moving(a: &StepAnim, us: u64, x: i32, y: i32) -> Self {
        let duration = a.frame_us() * a.draws as u64;
        let t = us.min(duration - 1);
        // Two squares per full stride. Alternate the leading leg across successive squares.
        let axis = if a.delta.1 != 0 { a.from.1 } else { a.from.0 };
        let half = (axis & 1) as usize;
        let pose = match a.stance {
            1 => CRAWL + (t * 8 / duration) as usize,
            2 => WALK + half * 8 + (t * 8 / duration) as usize,
            _ => RUN + half * 16 + (t * 16 / duration) as usize,
        };
        let offset = ((t * 24 + duration / 2) / duration) as i32;
        Self::player(
            a.red,
            pose,
            a.right,
            x + a.delta.1 * offset,
            y + a.delta.0 * offset,
        )
    }
    fn crop(self, w: usize, h: usize) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let axis =
            |p: i32, end: usize| (-p).clamp(0, 24) as usize..(end as i32 - p).clamp(0, 24) as usize;
        (axis(self.x, w), axis(self.y, h))
    }
}

#[derive(Default)]
pub(super) struct Board {
    enabled: bool,
    shift: (i32, i32),
    stamps: Vec<Stamp>,
    record: bool,
}
impl Board {
    // Panels and editor palettes have their own logical coordinates in wide mode.
    pub fn icons(enabled: bool) -> Self {
        Self {
            enabled,
            ..Self::default()
        }
    }
    pub fn clear(&mut self) {
        self.stamps.clear();
    }
    pub fn begin(&mut self, enabled: bool, shift: (i32, i32)) {
        self.enabled = enabled;
        self.shift = shift;
        self.record = enabled;
    }
    fn paint(&mut self, cv: &mut Canvas, s: Stamp) {
        let data = pixels();
        let (xs, ys) = s.crop(cv.w, cv.h);
        for y in ys {
            let dest = (s.y + y as i32) as usize * cv.w;
            let src = (s.cell * 24 + y) * 24;
            for x in xs.clone() {
                let c = data[src + if s.flip { 23 - x } else { x }];
                if c != 0 {
                    cv.buf[dest + (s.x + x as i32) as usize] = c;
                }
            }
        }
        if !self.record {
            return;
        }
        self.stamps.push(Stamp {
            x: s.x - self.shift.0,
            y: s.y - self.shift.1,
            ..s
        });
    }
    pub fn tile(&mut self, a: &Atlas, cv: &mut Canvas, id: u8, x: i32, y: i32) {
        if self.enabled && (20..100).contains(&id) {
            self.paint(
                cv,
                Stamp {
                    cell: id as usize - 20,
                    flip: false,
                    x,
                    y,
                },
            );
        } else {
            a.tile(cv, id, x, y)
        }
    }
    pub fn sprite(&mut self, a: &Atlas, cv: &mut Canvas, n: usize, x: i32, y: i32) {
        if self.enabled {
            if let Some(s) = Stamp::still(n, x, y) {
                self.paint(cv, s);
                return;
            }
        }
        a.sprite(cv, n, x, y)
    }
    pub fn step(&mut self, atlas: &Atlas, cv: &mut Canvas, a: &StepAnim, x: i32, y: i32) {
        let us = a.slide_us();
        if self.enabled {
            self.paint(cv, Stamp::moving(a, us, x, y));
        } else {
            let (sx, sy, red, ox, oy) = a.pose(us);
            atlas.blit_team(cv, sx, sy, x + ox, y + oy, red);
        }
    }
    pub fn active(&self) -> bool {
        !self.stamps.is_empty()
    }
    // The 24px canvas remains authoritative for UI overlays and input. Replace only
    // unobscured art with 48px samples when the screen can display the extra detail.
    pub fn detail(&self, cv: &Canvas, out: &mut Canvas) {
        let w = cv.w * 2;
        out.w = w;
        out.h = cv.h * 2;
        out.buf.resize(w * out.h, 0);
        out.buf.fill(0xff000000);
        // Reconstruct the board at both sizes, then composite the logical UI.
        // This keeps transparent edges at 48px instead of masking them with the 24px silhouette.
        let mut expected = vec![0u32; cv.w * cv.h];
        let data = pixels();
        let large = &data[COUNT * SMALL * SMALL..];
        for &s in &self.stamps {
            let (xs, ys) = s.crop(cv.w - 160, cv.h);
            for y in ys {
                let row = (s.y + y as i32) as usize;
                for x in xs.clone() {
                    let col = (s.x + x as i32) as usize;
                    let u = if s.flip { 23 - x } else { x };
                    let c = data[(s.cell * 24 + y) * 24 + u];
                    if c != 0 {
                        expected[row * cv.w + col] = c;
                    }
                    let dest = row * w * 2 + 2 * col;
                    let src = (s.cell * 48 + 2 * y) * 48 + 2 * u;
                    for dy in 0..2 {
                        for dx in 0..2 {
                            let p = large[src + dy * 48 + if s.flip { 1 - dx } else { dx }];
                            if p != 0 {
                                out.buf[dest + dy * w + dx] = p;
                            }
                        }
                    }
                }
            }
        }
        for (i, (&c, base)) in cv.buf.iter().zip(expected).enumerate() {
            if base != 0 && base == c {
                continue;
            }
            let dst = (i / cv.w) * 2 * w + (i % cv.w) * 2;
            out.buf[dst..dst + 2].fill(c);
            out.buf[dst + w..dst + w + 2].fill(c);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn embedded_cells_and_team_directions() {
        assert!(!crate::options::Opts::default().modern_graphics);
        let mut data = pixels();
        for side in [SMALL, LARGE] {
            for n in 0..COUNT {
                let (cell, rest) = data.split_at(side * side);
                assert!(cell.iter().any(|&p| p != 0));
                assert_eq!(cell.contains(&0), n >= TERRAIN);
                data = rest;
            }
        }
        assert!(data.is_empty());
        for n in [1, 2, 3, 6, 7, 8, 11, 12, 13, 16, 17, 18] {
            let s = Stamp::still(n, 0, 0).unwrap();
            assert_eq!(s.flip, matches!(n,6..=8|11..=13));
            assert_eq!(s.cell >= TERRAIN + TEAM, n >= 10);
        }
        assert!(Stamp::still(9, 0, 0).is_none());
        assert!(Stamp::still(19, 0, 0).is_none());
    }
    #[test]
    fn run_alternates_and_keeps_game_timing() {
        for red in [true, false] {
            for d in [-1, 1] {
                let mut frames = std::collections::HashSet::new();
                for c in [10, 10 + d] {
                    let a = StepAnim::new(false, 0, (4, c), (0, d), 3, d > 0, red, 3, 1, false);
                    let end = a.frame_us() * a.draws as u64;
                    for n in 0..16 {
                        let stamp = Stamp::moving(&a, (n * 2 + 1) * end / 32, 0, 0);
                        assert_eq!(stamp.flip, d > 0);
                        frames.insert(stamp.cell);
                    }
                    assert_eq!(Stamp::moving(&a, end, 0, 0).x, 24 * d);
                }
                assert_eq!(frames.len(), 32);
            }
        }
    }
    #[test]
    fn detail_preserves_overlays_and_clips_board() {
        let mut cv = Canvas {
            w: 184,
            h: 24,
            buf: vec![0; 184 * 24],
        };
        let mut out = Canvas {
            w: 0,
            h: 0,
            buf: vec![],
        };
        let mut board = Board::default();
        board.begin(true, (0, 0));
        board.paint(
            &mut cv,
            Stamp {
                cell: 26,
                x: 0,
                y: 0,
                flip: false,
            },
        );
        board.paint(&mut cv, Stamp::player(false, RUN, true, -8, -5));
        cv.frame(0, 0, 24, 24, 0xfffffe01);
        board.detail(&cv, &mut out);
        assert_eq!((out.w, out.h), (368, 48));
        assert!(out.buf[..48].iter().all(|&c| c == 0xfffffe01));
        assert!(out.buf[48..368].iter().all(|&c| c == 0));
        board.clear();
        assert!(!board.active());
    }
}
