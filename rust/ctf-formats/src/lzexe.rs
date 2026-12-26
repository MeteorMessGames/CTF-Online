//! LZEXE 0.91 unpacker (the game executables are packed with it).

#[derive(Debug)]
pub enum Error {
    NotLzexe,
    Truncated,
}

fn u16le(d: &[u8], p: usize) -> Result<u16, Error> {
    Ok(u16::from_le_bytes([*d.get(p).ok_or(Error::Truncated)?, *d.get(p + 1).ok_or(Error::Truncated)?]))
}

/// Returns the unpacked load module (no MZ header) and the DGROUP segment
/// is NOT derived here; callers get the raw module plus relocation count.
pub fn unpack(data: &[u8]) -> Result<Vec<u8>, Error> {
    if data.len() < 0x20 || &data[0..2] != b"MZ" || &data[0x1c..0x20] != b"LZ91" {
        return Err(Error::NotLzexe);
    }
    let hdr = u16le(data, 8)? as usize;
    let cs = u16le(data, 0x16)? as usize;
    let base = (cs + hdr) << 4;
    let csz = u16le(data, base + 8)? as usize;
    let mut pos = (cs - csz + hdr) << 4;
    let mut out: Vec<u8> = Vec::new();

    let mut bits = u16le(data, pos)? as u32;
    pos += 2;
    let mut cnt = 16;
    macro_rules! getbit {
        () => {{
            let b = bits & 1;
            bits >>= 1;
            cnt -= 1;
            if cnt == 0 {
                bits = u16le(data, pos)? as u32;
                pos += 2;
                cnt = 16;
            }
            b
        }};
    }
    macro_rules! getc {
        () => {{
            let b = *data.get(pos).ok_or(Error::Truncated)?;
            pos += 1;
            b
        }};
    }
    loop {
        if getbit!() == 1 {
            out.push(getc!());
            continue;
        }
        let (len, span): (usize, isize);
        if getbit!() == 1 {
            let lo = getc!() as u16;
            let hi = getc!() as u16;
            let span16 = lo | ((hi & !7) << 5) | 0xE000;
            span = span16 as i16 as isize;
            let mut l = (hi & 7) as usize + 2;
            if l == 2 {
                l = getc!() as usize;
                if l == 0 {
                    break;
                }
                if l == 1 {
                    continue;
                }
                l += 1;
            }
            len = l;
        } else {
            let l = ((getbit!() << 1) | getbit!()) as usize + 2;
            len = l;
            span = (getc!() as u16 | 0xFF00) as i16 as isize;
        }
        for _ in 0..len {
            let idx = (out.len() as isize + span) as usize;
            let b = *out.get(idx).ok_or(Error::Truncated)?;
            out.push(b);
        }
    }
    Ok(out)
}
