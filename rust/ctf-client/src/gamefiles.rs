//! Which program and picture archive the player's game folder holds. The full game ships `CAPFLAG2.EXE` + `CAPFLAG.BIN`; the
//! shareware versions ship `CAPTURE.EXE` + `CAPTURE.BIN`. Names are matched without regard to case.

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
