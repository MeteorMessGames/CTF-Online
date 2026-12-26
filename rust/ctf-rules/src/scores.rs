//! The top-20 table (FLAG.SCO), decoded from the original's reader/writer (file 0xB480, 0xBDD6) and display (0xB6AA).
//!
//! File: u16 0x20 (a size/format marker), then 20 records of 49 bytes (0x31):
//!  [0..4] score u32 (0 = empty slot); [4] 'Y' if the side won else 'N'; [5] 1 if the opponent was the computer;
//!  [6..8] turns u16; [8] easy-level flag; [9..0x20] name/description (NUL-terminated, 23 chars);
//!  [0x20..0x22] scenario index u16 (shown +1); [0x22..0x31] map file name (NUL-terminated, 15 bytes).
//! Bytes after a string's NUL are leftovers of the original's buffers; they are kept as they are for untouched records.
pub const SLOTS: usize = 20;
pub const REC: usize = 49;
pub const NAME_MAX: usize = 23;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub score: u32,
    pub won: bool,
    pub computer: bool,
    pub turns: u16,
    pub easy: bool,
    pub name: String,
    pub scenario: u16,
    pub map: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table { raw: Vec<[u8; REC]> }

fn cstr(b: &[u8]) -> String { String::from_utf8_lossy(&b[..b.iter().position(|&c| c == 0).unwrap_or(b.len())]).to_string() }

impl Default for Table {
    fn default() -> Table {
        // the original's blank record: score 0, 'N', 0, 99 turns, easy 1, name "E"
        let mut r = [0u8; REC];
        r[4] = b'N'; r[6] = 99; r[8] = 1; r[9] = b'E';
        Table { raw: vec![r; SLOTS] }
    }
}

impl Table {
    /// A file of the wrong size or marker gives an empty table (the original does the same after an error message).
    pub fn parse(data: &[u8]) -> Table {
        if data.len() != 2 + SLOTS * REC || u16::from_le_bytes([data[0], data[1]]) != 0x20 { return Table::default(); }
        Table { raw: data[2..].chunks_exact(REC).map(|c| { let mut r = [0u8; REC]; r.copy_from_slice(c); r }).collect() }
    }
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut v = vec![0x20, 0];
        for r in &self.raw { v.extend_from_slice(r); }
        v
    }
    fn score_at(&self, i: usize) -> u32 { u32::from_le_bytes(self.raw[i][..4].try_into().unwrap()) }
    pub fn entry(&self, i: usize) -> Option<Entry> {
        let r = self.raw.get(i)?;
        if self.score_at(i) == 0 { return None; }
        Some(Entry { score: self.score_at(i), won: r[4] == b'Y', computer: r[5] == 1, turns: u16::from_le_bytes([r[6], r[7]]), easy: r[8] != 0,
            name: cstr(&r[9..0x20]), scenario: u16::from_le_bytes([r[0x20], r[0x21]]), map: cstr(&r[0x22..]) })
    }
    pub fn entries(&self) -> Vec<Entry> { (0..SLOTS).map_while(|i| self.entry(i)).collect() }
    /// Does this score beat at least one slot (an empty slot counts as 0)?
    pub fn qualifies(&self, score: u32) -> bool { score > 0 && (0..SLOTS).any(|i| self.score_at(i) < score) }
    /// Insert below every higher or equal score; returns the 0-based rank, or None if it does not make the table.
    pub fn insert(&mut self, e: &Entry) -> Option<usize> {
        let at = (0..SLOTS).find(|&i| self.score_at(i) < e.score)?;
        if e.score == 0 { return None; }
        self.raw.pop();
        let mut r = [0u8; REC];
        r[..4].copy_from_slice(&e.score.to_le_bytes());
        r[4] = if e.won { b'Y' } else { b'N' };
        r[5] = e.computer as u8;
        r[6..8].copy_from_slice(&e.turns.to_le_bytes());
        r[8] = e.easy as u8;
        let n = e.name.as_bytes(); let n = &n[..n.len().min(NAME_MAX - 1)]; r[9..9 + n.len()].copy_from_slice(n);
        r[0x20..0x22].copy_from_slice(&e.scenario.to_le_bytes());
        let m = e.map.as_bytes(); let m = &m[..m.len().min(14)]; r[0x22..0x22 + m.len()].copy_from_slice(m);
        self.raw.insert(at, r);
        Some(at)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(score: u32, name: &str) -> Entry { Entry { score, won: true, computer: true, turns: 12, easy: false, name: name.into(), scenario: 0, map: "hedge4.map".into() } }
    #[test]
    fn insert_orders_and_drops_the_last() {
        let mut t = Table::default();
        assert!(t.entries().is_empty());
        assert_eq!(t.insert(&e(500, "a")), Some(0));
        assert_eq!(t.insert(&e(900, "b")), Some(0));
        assert_eq!(t.insert(&e(500, "c")), Some(2)); // ties go below
        assert_eq!(t.entries().iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["b", "a", "c"]);
        for k in 0..30 { t.insert(&e(1000 + k, "x")); }
        assert_eq!(t.entries().len(), SLOTS);
        assert!(!t.qualifies(1010));
        assert!(t.qualifies(1011));
        assert_eq!(Table::parse(&t.to_bytes()), t);
        assert_eq!(t.to_bytes().len(), 982);
    }
    #[test]
    fn real_file_if_present() {
        let Some(dir) = std::env::var_os("CTF_GAME_DIR") else { return };
        let Ok(d) = std::fs::read(std::path::Path::new(&dir).join("FLAG.SCO")) else { return };
        let t = Table::parse(&d);
        // structure only: the file's contents change as the user plays
        assert_eq!(d.len(), 2 + SLOTS * REC);
        assert_eq!(t.raw.len(), SLOTS);
        let scores: Vec<u32> = (0..SLOTS).map(|i| t.score_at(i)).collect();
        assert!(scores.windows(2).all(|w| w[0] >= w[1]), "scores not descending: {scores:?}");
        assert_eq!(t.to_bytes(), d);
    }
}
