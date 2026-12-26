//! PCX decoder for the game's sheets: version 3, four bit planes, RLE, 16-colour palette in the header.

#[derive(Debug, PartialEq)]
pub enum Error { Truncated, Unsupported }

pub struct Image {
    pub width: usize,
    pub height: usize,
    /// Palette index (0..16) per pixel, row-major.
    pub pixels: Vec<u8>,
    /// Header palette as 0xFFRRGGBB with the VGA 6-bit values scaled to 8 bits the way DOSBox Staging shows them (v6 * 255 / 63, rounded: 195 -> 194, 252 -> 255).
    pub palette: [u32; 16],
}

pub fn decode(d: &[u8]) -> Result<Image, Error> {
    if d.len() < 128 { return Err(Error::Truncated); }
    let u16at = |o: usize| u16::from_le_bytes([d[o], d[o + 1]]) as usize;
    let (xmin, ymin, xmax, ymax) = (u16at(4), u16at(6), u16at(8), u16at(10));
    let (w, h) = (xmax - xmin + 1, ymax - ymin + 1);
    let planes = d[65] as usize;
    let bpl = u16at(66);
    if d[3] != 1 || planes != 4 { return Err(Error::Unsupported); }
    let mut palette = [0u32; 16];
    for (i, p) in palette.iter_mut().enumerate() {
        let c = |k: usize| { let v = d[16 + 3 * i + k] as u32; ((v >> 2) * 255 + 31) / 63 };
        *p = 0xFF00_0000 | (c(0) << 16) | (c(1) << 8) | c(2);
    }
    let mut pos = 128;
    let mut pixels = vec![0u8; w * h];
    let mut line = vec![0u8; bpl * planes];
    for y in 0..h {
        let mut n = 0;
        while n < line.len() {
            let b = *d.get(pos).ok_or(Error::Truncated)?; pos += 1;
            if b >= 0xC0 {
                let run = (b & 0x3F) as usize; let v = *d.get(pos).ok_or(Error::Truncated)?; pos += 1;
                for _ in 0..run { if n < line.len() { line[n] = v; n += 1; } }
            } else { line[n] = b; n += 1; }
        }
        for x in 0..w {
            let mut v = 0u8;
            for p in 0..planes { v |= ((line[p * bpl + (x >> 3)] >> (7 - (x & 7))) & 1) << p; }
            pixels[y * w + x] = v;
        }
    }
    Ok(Image { width: w, height: h, pixels, palette })
}
