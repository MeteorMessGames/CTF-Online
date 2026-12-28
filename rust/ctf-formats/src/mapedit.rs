//! The map builder's editing operations on the 200 x 100 terrain grid (index `col * 100 + row`, tile ids 20..99).
//! Behaviour recorded from the original MAPBUILD.EXE: a blank map is grass (46) with a border of tile 41; Exchange swaps columns
//! 1..=98 with 101..=198 (columns 0, 99, 100 and 199 stay); Flip swaps rows 1..=49 with 50..=98 (rows 0 and 99 stay).

use crate::mapcodec::{self, Table, LAYER_LEN};

pub const COLS: usize = 200;
pub const ROWS: usize = 100;
pub const GRASS: u8 = 46;
pub const BORDER: u8 = 41;

#[derive(Clone, Debug, PartialEq)]
pub struct Grid(pub Vec<u8>);

/// A copied rectangle (columns `w`, rows `h`, stored column by column like the map).
#[derive(Clone, Debug, PartialEq)]
pub struct Clip { pub w: usize, pub h: usize, pub tiles: Vec<u8> }

impl Grid {
    /// "Blank Map": grass with a border of tile 41 around the edge.
    pub fn blank() -> Grid {
        let mut g = Grid(vec![GRASS; LAYER_LEN]);
        for c in 0..COLS { for r in 0..ROWS { if c == 0 || c == COLS - 1 || r == 0 || r == ROWS - 1 { g.set(c, r, BORDER); } } }
        g
    }
    pub fn get(&self, c: usize, r: usize) -> u8 { self.0[c * ROWS + r] }
    pub fn set(&mut self, c: usize, r: usize, t: u8) { self.0[c * ROWS + r] = t; }

    /// Paint a `w` x `h` block of `tile` with its top left corner at (`c`, `r`); the part outside the map is cut off.
    pub fn brush(&mut self, c: usize, r: usize, w: usize, h: usize, tile: u8) {
        for cc in c..(c + w).min(COLS) { for rr in r..(r + h).min(ROWS) { self.set(cc, rr, tile); } }
    }
    /// "E: Exchange": the right half and the left half trade places, except the border and the middle two columns.
    pub fn exchange(&mut self) {
        for c in 1..=98 { for r in 0..ROWS { let (a, b) = (self.get(c, r), self.get(c + 100, r)); self.set(c, r, b); self.set(c + 100, r, a); } }
    }
    /// "F: Flip": the top half and the bottom half trade places, except the border rows.
    pub fn flip(&mut self) {
        for r in 1..=49 { for c in 0..COLS { let (a, b) = (self.get(c, r), self.get(c, r + 49)); self.set(c, r, b); self.set(c, r + 49, a); } }
    }
    /// "D D": copy the rectangle between two corners (either order).
    pub fn copy_rect(&self, a: (usize, usize), b: (usize, usize)) -> Clip {
        let (c0, c1, r0, r1) = (a.0.min(b.0), a.0.max(b.0).min(COLS - 1), a.1.min(b.1), a.1.max(b.1).min(ROWS - 1));
        let (w, h) = (c1 - c0 + 1, r1 - r0 + 1);
        let mut tiles = Vec::with_capacity(w * h);
        for c in c0..=c1 { for r in r0..=r1 { tiles.push(self.get(c, r)); } }
        Clip { w, h, tiles }
    }
    /// "P": paste a copied rectangle with its top left corner at (`c`, `r`); the part outside the map is cut off.
    pub fn paste(&mut self, clip: &Clip, c: usize, r: usize) {
        for i in 0..clip.w { for j in 0..clip.h { if c + i < COLS && r + j < ROWS { self.set(c + i, r + j, clip.tiles[i * clip.h + j]); } } }
    }
    /// "R: Review": the woods errors, (col, row, vertical) each; the editor marks them with the check tile.
    pub fn review(&self) -> Vec<(usize, usize, bool)> { crate::woods::review_woods(&self.0) }

    pub fn from_file(data: &[u8], table: &Table) -> Result<Grid, mapcodec::Error> { mapcodec::decode_map(data, table).map(Grid) }
    /// The bytes of a `.MAP` file: the magic byte, then the layer as the original's encoder writes it.
    pub fn to_file(&self, table: &Table) -> Vec<u8> {
        let mut out = vec![mapcodec::MAP_MAGIC];
        out.extend(mapcodec::encode_layer_exact(&self.0, table));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn blank_has_border() { let g = Grid::blank(); assert_eq!(g.0.iter().filter(|&&t| t == BORDER).count(), 596); assert_eq!(g.get(5, 5), GRASS); }
    #[test]
    fn exchange_and_flip_are_their_own_inverse() {
        let mut g = Grid::blank(); g.set(94, 43, 20); g.set(97, 45, 21); let o = g.clone();
        g.exchange(); assert_eq!((g.get(194, 43), g.get(197, 45), g.get(94, 43)), (20, 21, GRASS)); g.exchange(); assert_eq!(g, o);
        g.flip(); assert_eq!((g.get(94, 92), g.get(97, 94), g.get(94, 43)), (20, 21, GRASS)); g.flip(); assert_eq!(g, o);
    }
    #[test]
    fn copy_paste() {
        let mut g = Grid::blank(); g.brush(10, 10, 2, 2, 20); let clip = g.copy_rect((11, 11), (10, 10)); assert_eq!((clip.w, clip.h), (2, 2));
        g.paste(&clip, 50, 60); assert_eq!(g.get(51, 61), 20); assert_eq!(g.get(52, 61), GRASS);
    }
}
