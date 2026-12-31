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
/// Is `m` (an unpacked program) the shareware version 1.4? Told by its size and the "Easy" / "Normal" labels in their place.
pub fn is_v14(m: &[u8]) -> bool { m.len() == 293_246 && m.get(SW_DS + 0x346..).map_or(false, |s| s.starts_with(b"Easy\0Normal\0")) }

/// The sound code reads its tables at the full game's places. Version 1.4 of the shareware has the same tables elsewhere: this gives a
/// program image with them moved to the full game's places. Any other program comes back as it is.
pub fn with_full_sound_layout(m: Vec<u8>) -> Vec<u8> {
    if !is_v14(&m) { return m; }
    const DS: usize = 0x4a6b0;
    // (place in the full game, place in v1.4, length): instruments, noise list, notes and effects, FM pitch tables
    const MOVES: [(usize, usize, usize); 4] = [(0x37520, 0x30180, 7 * 0x38), (DS + 0x190, SW_DS + 0x190, 0x18), (DS + 0x50be, SW_DS + 0x4422, 0x1cc), (DS + 0x885e, SW_DS + 0x7bc2, 0x240)];
    let mut out = vec![0u8; DS + 0x8a9e];
    for (to, from, n) in MOVES { out[to..to + n].copy_from_slice(&m[from..from + n]); }
    out
}
