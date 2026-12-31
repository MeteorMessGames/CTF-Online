//! Which program and picture archive the player's game folder holds. The full game ships `CAPFLAG2.EXE` + `CAPFLAG.BIN`; the
//! shareware versions ship `CAPTURE.EXE` + `CAPTURE.BIN`. Names are matched without regard to case.

use ctf_formats::mapcodec::Table;

fn find(dir: &str, names: &[&str]) -> Option<String> {
    let all: Vec<String> = std::fs::read_dir(dir).ok()?.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).collect();
    names.iter().find_map(|n| all.iter().find(|f| f.eq_ignore_ascii_case(n)).cloned())
}

/// Path of the game's program file: the full game's if present, else the shareware's, else the full game's name (so errors name it).
pub fn exe_path(dir: impl AsRef<str>) -> String {
    let dir = dir.as_ref();
    format!("{dir}/{}", find(dir, &["CAPFLAG2.EXE", "CAPTURE.EXE"]).unwrap_or("CAPFLAG2.EXE".into()))
}
/// Path of the game's picture archive, chosen the same way.
pub fn bin_path(dir: impl AsRef<str>) -> String {
    let dir = dir.as_ref();
    format!("{dir}/{}", find(dir, &["CAPFLAG.BIN", "CAPTURE.BIN"]).unwrap_or("CAPFLAG.BIN".into()))
}
/// Is this the shareware program (its file name says so)?
pub fn is_shareware(dir: impl AsRef<str>) -> bool {
    let dir = dir.as_ref();
    find(dir, &["CAPFLAG2.EXE"]).is_none() && find(dir, &["CAPTURE.EXE"]).is_some()
}
/// Name under which the shareware game's one built-in map (CAPTURE.FLD inside the picture archive) is offered.
pub const BUILTIN_MAP: &str = "CAPTURE.FLD";

/// The pairs that the full game's map files and saves are packed with. The shareware program has only 16 pairs, three of them others, which fit
/// nothing but its own map: a shareware folder reads and writes maps and turns with these, as everybody it plays with does.
const PAIRS: [(u8, u8); 20] = [(74, 69), (50, 70), (74, 94), (75, 95), (32, 52), (33, 53), (22, 46), (27, 46), (28, 46), (56, 37), (36, 87), (49, 94), (50, 95), (49, 69), (75, 70), (51, 71), (48, 68), (57, 59), (79, 77), (80, 46)];
/// The table for map files and saves: the full game's own, or the pairs above in a shareware folder.
pub fn map_table(dir: &str, own: Table) -> Table {
    if !is_shareware(dir) { return own; }
    let mut t = [0u8; 40]; for (k, p) in PAIRS.iter().enumerate() { t[2 * k] = p.0; t[2 * k + 1] = p.1; }
    Table(t)
}

/// A checksum of a map's ground (FNV-1a).
pub fn ground_sum(t: &[u8]) -> u64 { t.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) }
/// The checksums of the full game's 40 maps: a shareware folder can play them online, but does not keep them.
pub const FULL_MAPS: [u64; 40] = [
    0x99c7e09121d093f, 0xa997da06b8376dd, 0x22f3dc0baa9a7d76, 0x25ce85bb564a72be, 0x2959b1def6baa8bd, 0x39b40f47d410634c,
    0x3f03139d9604db4b, 0x40307c448885acba, 0x4b76b5243e5d1dde, 0x529aad4994ffd600, 0x54d63b326d70a638, 0x5ca3e0fe3a3ba6a8,
    0x5efcf8b9a5ef49ab, 0x601d40169cfcbc2c, 0x649109894f2d6187, 0x729f34858f4bf23d, 0x84eac403630de141, 0x95adeb866ce65098,
    0x9c7de1165fa89ef8, 0x9f07c7af6f53dfc2, 0xa30a57d247af9653, 0xa6fc1cea5b4690ef, 0xab1c36c710dbd408, 0xb0c77791ef034241,
    0xb14b775e6c2f0cae, 0xb41fcc375c027461, 0xbe0ee4fa240f23e6, 0xc33adabee87eea68, 0xcd4b616b2728857a, 0xd1e75f0bac40bf33,
    0xd99b047a59022d95, 0xdc77e3aa877f5370, 0xdc87acadcd5186f4, 0xe048ec43830c2859, 0xe2c5f60d3c85cd1e, 0xe34b784aec5da0fd,
    0xf1e9d82eb8e5d737, 0xf432e7ff8712688c, 0xf9dd6894bd7541db, 0xffd7e84f0ef41341,
];

/// Data segment of the unpacked shareware program, version 1.4.
pub const SW_DS: usize = 0x3f700;

/// The four shareware versions. They play by the same rules and have the same map, people and pictures (notes/15); their texts, sounds and
/// Help pages stand at other places in the program, and the older ones have fewer Help pages and menu rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sw { V101, V12, V13, V14 }

/// Which shareware version is `m` (an unpacked program)? Told by its size and the "Easy" / "Normal" labels in their place.
pub fn sw_version(m: &[u8]) -> Option<Sw> {
    [(293_246, Sw::V14), (292_940, Sw::V13), (305_436, Sw::V12), (301_218, Sw::V101)].iter().find(|v| v.0 == m.len()).map(|v| v.1)
        .filter(|v| v.place(SW_DS + 0x346).and_then(|o| m.get(o..)).map_or(false, |s| s.starts_with(b"Easy\0Normal\0")))
}

impl Sw {
    /// Where this version has what version 1.4 has at `o` (both places in the unpacked program); None if it is not known or not there.
    pub fn place(self, o: usize) -> Option<usize> {
        // (first place in v1.4, end, how much further on this version has it)
        let t: &[(usize, usize, isize)] = match self {
            Sw::V14 => return Some(o),
            Sw::V13 => &[(0x30180, 0x30308, 0), (0x3f890, 0x3fcdd, -0x130), (0x4056a, 0x406d4, -0x13b), (0x4074a, 0x40908, -0x13c), (0x413e0, 0x47502, -0x132)],
            Sw::V12 => &[(0x30180, 0x30308, 0x4090), (0x3f890, 0x3fabf, 0x3330), (0x3fc5b, 0x3fcdd, 0x328c), (0x4056a, 0x406d4, 0x31c1), (0x4074a, 0x40908, 0x31c0),
                (0x413e0, 0x437f2, 0x3608), (0x43b74, 0x43da1, 0x352a), (0x472c2, 0x47502, 0x2f9e)],
            // (0x4218a..0x421f9 is message 321, which this version does not have)
            Sw::V101 => &[(0x30180, 0x30308, 0x5c10), (0x3f890, 0x3f8a1, 0x2520), (0x3fa46, 0x3fabf, 0x24ad), (0x3fc5b, 0x3fcdd, 0x2409), (0x4056a, 0x40908, 0x21ac),
                (0x413e0, 0x419b5, 0x25c9), (0x41b5e, 0x41ba0, 0x25e5), (0x41f3d, 0x4218a, 0x262d), (0x421f9, 0x437f2, 0x25be), (0x43b74, 0x43da1, 0x24c0), (0x472c2, 0x47502, 0x1f24)],
        };
        t.iter().find(|r| (r.0..r.1).contains(&o)).map(|r| (o as isize + r.2) as usize)
    }
    /// The Help pages: the place of their table and how many it has, with the Ordering Info as the first.
    pub fn help_table(self) -> (usize, usize) { match self { Sw::V14 => (0x36cd4, 15), Sw::V13 => (0x36cc4, 15), Sw::V12 => (0x3ad54, 15), Sw::V101 => (0x3c494, 11) } }
}

/// The sound code reads its tables at the full game's places. The shareware versions have the same tables elsewhere: this gives a
/// program image with them moved to the full game's places. Any other program comes back as it is.
pub fn with_full_sound_layout(m: Vec<u8>) -> Vec<u8> {
    let Some(v) = sw_version(&m) else { return m };
    const DS: usize = 0x4a6b0;
    // (place in the full game, place in v1.4, length, how far in the known part starts): instruments, noise list, notes and effects (labels stand before them), FM pitch tables
    const MOVES: [(usize, usize, usize, usize); 4] = [(0x37520, 0x30180, 7 * 0x38, 0), (DS + 0x190, SW_DS + 0x190, 0x18, 0), (DS + 0x50be, SW_DS + 0x4422, 0x1cc, 0x52), (DS + 0x885e, SW_DS + 0x7bc2, 0x240, 0)];
    let mut out = vec![0u8; DS + 0x8a9e];
    for (to, from, n, skip) in MOVES { let Some(f) = v.place(from + skip) else { return m }; out[to..to + n].copy_from_slice(&m[f - skip..f - skip + n]); }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    /// The older shareware versions give the same texts and sounds as v1.4, and their own Help pages (CTF_SW_DIR: v1.4; CTF_SW_OLD: folders of v1.01, v1.2 and v1.3, with ':' between).
    #[test]
    fn older_shareware_versions() {
        let (Ok(new), Ok(old)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_SW_OLD")) else { return };
        let load = |d: &str| ctf_formats::lzexe::unpack(&std::fs::read(exe_path(d)).unwrap()).unwrap();
        let n = crate::exetext::Texts::load(&new); assert_eq!(n.sw, Some(Sw::V14));
        let sound = with_full_sound_layout(load(&new)); let mut seen = vec![];
        for d in old.split(':') {
            let m = load(d); let v = sw_version(&m).unwrap_or_else(|| panic!("{d}: version not known")); seen.push(v);
            let t = crate::exetext::Texts::load(d); assert_eq!(t.sw, Some(v));
            for id in 100..=10042 { let (a, b) = (t.msg(id), n.msg(id)); if id == 321 && v == Sw::V101 { assert_eq!(a.unwrap().len(), b.unwrap().len()); } else { assert_eq!(a, b, "{v:?} message {id}"); } }
            for o in 6094..=6536 { assert_eq!(t.at(o), n.at(o), "{v:?} text {o}"); }
            let s = with_full_sound_layout(m); assert_eq!(s.len(), sound.len());
            const DS: usize = 0x4a6b0;
            for (o, l) in [(0x37520isize - DS as isize, 7 * 0x38), (0x190, 0x11), (0x5110, 0x179), (0x885e, 0x240)] { let o = (DS as isize + o) as usize; assert!(s[o..o + l] == sound[o..o + l], "{v:?} sound table {o:#x}"); }
            let h = crate::help::load_topics(d).unwrap(); assert_eq!(h.len(), if v == Sw::V101 { 10 } else { 14 }); assert!(h.iter().all(|p| p.len() >= 20 && p[0].starts_with('<')));
        }
        assert_eq!(seen, [Sw::V101, Sw::V12, Sw::V13]);
    }
}
