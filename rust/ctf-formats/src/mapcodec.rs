//! The byte codec used by .MAP files and by the two map layers inside
//! save/PBEM files. Recovered from the game's loader.
//!
//! Token stream (after a magic byte for .MAP files):
//!   b < 100        literal byte b
//!   100 <= b < 120 two bytes taken from a 20-pair table (index b-100)
//!   120 <= b < 200 byte (b-100) written twice
//!   b >= 200       (b-200) copies of the following byte
//! until 20 000 bytes are produced; then 0xFF ends the stream.

pub const LAYER_LEN: usize = 20_000;
pub const MAP_COLS: usize = 100;
pub const MAP_ROWS: usize = 200;
pub const MAP_MAGIC: u8 = 0x0b;

#[derive(Debug, PartialEq)]
pub enum Error {
    Truncated,
    BadMagic(u8),
    MissingEndMarker,
    BadTable,
}

/// Pair table: 20 pairs. Must come from the user's own game files.
#[derive(Clone)]
pub struct Table(pub [u8; 40]);

impl Table {
    /// `module` is the unpacked program (see `lzexe::unpack`). The full game's CAPFLAG2.EXE keeps 20 pairs at DS:0x1bc0 where DS = 0x4a6b0
    /// (module offset). The shareware CAPTURE.EXE builds keep 16 pairs, found by the module's length; the missing four stay (0,0), which
    /// no tile id matches.
    pub fn from_unpacked_module(module: &[u8]) -> Result<Table, Error> {
        const OFF: usize = 0x4a6b0 + 0x1bc0;
        let (off, len) = match module.len() {
            293_246 => (0x40b8c, 32), // shareware v1.4
            292_940 => (0x40a50, 32), // v1.3
            305_436 => (0x43d4c, 32), // v1.2
            301_218 => (0x42d3e, 32), // v1.01
            _ => (OFF, 40),
        };
        let s = module.get(off..off + len).ok_or(Error::BadTable)?;
        let mut t = [0u8; 40];
        t[..len].copy_from_slice(s);
        Ok(Table(t))
    }
}

/// Decode one 20 000-byte layer starting at `data[pos]`. Returns (layer, next position after the 0xFF marker).
pub fn decode_layer(data: &[u8], mut pos: usize, table: &Table) -> Result<(Vec<u8>, usize), Error> {
    let mut out = Vec::with_capacity(LAYER_LEN + 64);
    while out.len() < LAYER_LEN {
        let b = *data.get(pos).ok_or(Error::Truncated)?;
        pos += 1;
        match b {
            0..=99 => out.push(b),
            100..=119 => {
                let i = (b as usize - 100) * 2;
                out.push(table.0[i]);
                out.push(table.0[i + 1]);
            }
            120..=199 => {
                out.push(b - 100);
                out.push(b - 100);
            }
            _ => {
                let v = *data.get(pos).ok_or(Error::Truncated)?;
                pos += 1;
                out.extend(std::iter::repeat(v).take(b as usize - 200));
            }
        }
    }
    out.truncate(LAYER_LEN);
    if data.get(pos) != Some(&0xFF) {
        return Err(Error::MissingEndMarker);
    }
    Ok((out, pos + 1))
}

/// Encode a 20 000-byte layer (plus the 0xFF end marker) without the pair table: literals and run tokens only. The
/// output decodes to the same bytes but is larger than the original encoder's; use `encode_layer_exact` where the
/// table is available.
pub fn encode_layer(layer: &[u8]) -> Vec<u8> {
    assert_eq!(layer.len(), LAYER_LEN);
    let mut out = Vec::new();
    let mut i = 0;
    while i < layer.len() {
        let v = layer[i];
        let mut n = 1;
        while i + n < layer.len() && layer[i + n] == v && n < 54 { n += 1; }
        if n == 1 && v < 100 { out.push(v); } else { out.push(200 + n as u8); out.push(v); }
        i += n;
    }
    out.push(0xFF);
    out
}

/// The original's layer encoder, byte for byte. Scanning left to right: a run of `n` equal bytes (at most 53, and the
/// layer's last cell is never part of a run) with n >= 3 becomes (200+n, v); n >= 2 with 20 <= v < 100 becomes the
/// single doubled-byte token 100+v; a (v, next) pair found in the table becomes 100+k; otherwise a literal for v < 100
/// and (201, v) for the rest. Ends with 0xFF.
pub fn encode_layer_exact(layer: &[u8], table: &Table) -> Vec<u8> {
    assert_eq!(layer.len(), LAYER_LEN);
    let n_all = layer.len();
    let pair_index = |a: u8, b: u8| (0..20).rev().find(|&k| table.0[2 * k] == a && table.0[2 * k + 1] == b);
    let mut out = Vec::new();
    let mut i = 0;
    while i < n_all {
        let v = layer[i];
        let mut n = 1;
        while i + n < n_all - 1 && layer[i + n] == v && n < 53 { n += 1; }
        if n >= 3 {
            out.push(200 + n as u8); out.push(v); i += n;
        } else if n >= 2 && (20..100).contains(&v) {
            out.push(100 + v); i += 2;
        } else if let Some(k) = (i + 1 < n_all).then(|| pair_index(v, layer[i + 1])).flatten() {
            out.push(100 + k as u8); i += 2;
        } else if v < 100 {
            out.push(v); i += 1;
        } else {
            out.push(201); out.push(v); i += 1;
        }
    }
    out.push(0xFF);
    out
}

/// Decode a whole .MAP file.
pub fn decode_map(data: &[u8], table: &Table) -> Result<Vec<u8>, Error> {
    match data.first() {
        Some(&MAP_MAGIC) => decode_layer(data, 1, table).map(|(l, _)| l),
        Some(&m) => Err(Error::BadMagic(m)),
        None => Err(Error::Truncated),
    }
}

/// Skip one layer without needing the pair table (token lengths don't depend on its contents).
/// Returns the position after the 0xFF marker. Used by the server, which must not hold game data.
pub fn skip_layer(data: &[u8], mut pos: usize) -> Result<usize, Error> {
    let mut n = 0usize;
    while n < LAYER_LEN {
        let b = *data.get(pos).ok_or(Error::Truncated)?;
        pos += 1;
        match b {
            0..=99 => n += 1,
            100..=199 => n += 2,
            _ => {
                data.get(pos).ok_or(Error::Truncated)?;
                pos += 1;
                n += b as usize - 200;
            }
        }
    }
    if data.get(pos) != Some(&0xFF) {
        return Err(Error::MissingEndMarker);
    }
    Ok(pos + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn encode_roundtrip() {
        let table = Table([0; 40]);
        let mut l = vec![46u8; LAYER_LEN];
        for i in (0..LAYER_LEN).step_by(7) { l[i] = (i % 250) as u8; }
        l[3715] = 9; l[100] = 100; l[101] = 254;
        let enc = encode_layer(&l);
        let (dec, pos) = decode_layer(&enc, 0, &table).unwrap();
        assert_eq!(dec, l);
        assert_eq!(pos, enc.len());
    }
}
