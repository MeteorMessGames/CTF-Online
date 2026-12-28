//! Scenarios (CAPFLAG2.SCE): ready-made team sizes and person attributes, decoded from the original's loader
//! (file 0x5CE1) and the record applier at 0x6298.
//!
//! File: byte 0 = record size (50), then 200 records of 50 bytes. A record is: byte 0 = number of people of side 0 (the
//! Red team, left half, moves first, DS:0xF0A1), byte 1 = number of people of side 1 (the Blue team, DS:0xF09F), then 24 bytes of
//! attributes for side 0's people, then 24 bytes for side 1's. An attribute byte packs four 2-bit values: bits 7-6 agility, 5-4 movement,
//! 3-2 stealth, 1-0 vision (0 poor, 1 average, 2 good).
use crate::Attrs;

pub const RECORD_LEN: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scenario {
    pub counts: [usize; 2],
    pub attrs: [Vec<Attrs>; 2],
}

pub fn person_attrs(b: u8) -> Attrs {
    Attrs { agility: (b >> 6) & 3, movement: (b >> 4) & 3, stealth: (b >> 2) & 3, vision: b & 3 }
}

/// The one fixed "scenario" of the shareware game: 8 people a side with `game::SW_PEOPLE` attributes.
pub fn shareware() -> Scenario {
    let side: Vec<Attrs> = crate::game::SW_PEOPLE.iter().map(|&(agility, movement, stealth, vision)| Attrs { agility, movement, stealth, vision }).collect();
    Scenario { counts: [8, 8], attrs: [side.clone(), side] }
}

/// All scenarios of a CAPFLAG2.SCE file; None if the file does not look like one.
pub fn parse(data: &[u8]) -> Option<Vec<Scenario>> {
    if data.first() != Some(&(RECORD_LEN as u8)) { return None; }
    let mut out = vec![];
    for rec in data[1..].chunks_exact(RECORD_LEN) {
        let counts = [rec[0] as usize, rec[1] as usize];
        if counts.iter().any(|&c| c == 0 || c > 24) { return None; }
        let side = |k: usize| rec[2 + 24 * k..2 + 24 * (k + 1)].iter().map(|&b| person_attrs(b)).collect::<Vec<_>>();
        out.push(Scenario { counts, attrs: [side(0), side(1)] });
    }
    if out.is_empty() { None } else { Some(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packing_matches_the_game() {
        // 0xaa = all four attributes 2 (best), 0x00 = all poor, 0x91 = agility 2, movement 1, stealth 0, vision 1
        assert_eq!(person_attrs(0xaa), Attrs { agility: 2, movement: 2, stealth: 2, vision: 2 });
        assert_eq!(person_attrs(0x00), Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 });
        assert_eq!(person_attrs(0x91), Attrs { agility: 2, movement: 1, stealth: 0, vision: 1 });
    }
    #[test]
    fn parse_small_file() {
        let mut d = vec![50u8];
        let mut r = vec![0u8; 50];
        r[0] = 12; r[1] = 6;
        for b in &mut r[26..32] { *b = 0xaa; }
        d.extend(r);
        let s = parse(&d).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].counts, [12, 6]);
        assert_eq!(s[0].attrs[1][0], Attrs { agility: 2, movement: 2, stealth: 2, vision: 2 });
        assert_eq!(s[0].attrs[0][0], Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 });
        assert!(parse(&[49, 0]).is_none());
    }
    /// The real file of the player (not in the repository): 200 scenarios, sizes 4..=24.
    #[test]
    fn real_file_if_present() {
        let Some(dir) = std::env::var_os("CTF_GAME_DIR") else { return };
        let Ok(d) = std::fs::read(std::path::Path::new(&dir).join("CAPFLAG2.SCE")) else { return };
        let s = parse(&d).expect("scenario file");
        assert_eq!(s.len(), 200);
        assert_eq!(s[4].counts, [12, 6]); // scenario #5: twelve poor against six excellent people
        assert!(s[4].attrs[1][..6].iter().all(|a| *a == Attrs { agility: 2, movement: 2, stealth: 2, vision: 2 }));
    }
}
