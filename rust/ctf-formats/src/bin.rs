//! CAPFLAG.BIN: a tiny archive. Directory at 0x7F, four entries of 0x1A bytes:
//! u16 tag, char name[13] (space padded), u32 offset, u32 size, 3 unknown bytes.

#[derive(Debug, PartialEq)]
pub enum Error { Truncated, NotFound }

pub struct Entry { pub name: String, pub offset: usize, pub size: usize }

pub fn entries(data: &[u8]) -> Result<Vec<Entry>, Error> {
    let mut v = Vec::new();
    for i in 0..4 {
        let o = 0x7f + 0x1a * i;
        let e = data.get(o..o + 0x1a).ok_or(Error::Truncated)?;
        let name = String::from_utf8_lossy(e[2..15].split(|&b| b == 0).next().unwrap_or(&[])).replace(' ', "");
        let offset = u32::from_le_bytes([e[15], e[16], e[17], e[18]]) as usize;
        let size = u32::from_le_bytes([e[19], e[20], e[21], e[22]]) as usize;
        v.push(Entry { name, offset, size });
    }
    Ok(v)
}

/// Bytes of the named member (e.g. "CAPTURE.PCX").
pub fn extract<'a>(data: &'a [u8], name: &str) -> Result<&'a [u8], Error> {
    let e = entries(data)?.into_iter().find(|e| e.name.eq_ignore_ascii_case(name)).ok_or(Error::NotFound)?;
    data.get(e.offset..e.offset + e.size).ok_or(Error::Truncated)
}
