//! The original's message texts, read at run time from the player's own CAPFLAG2.EXE (nothing of the text is stored in this program).
//! `TABLE` only says where each message starts in the program's data segment and how many lines it has.
use ctf_formats::lzexe;

/// File offset of the data segment inside the unpacked module (segment 0x4A6B).
const DS: usize = 0x4a6b0;

/// (message number, data-segment offset of its first line, number of lines). Strings run one after the other, each ending in a zero byte.
const TABLE: &[(u16, u16, u8)] = &[
    (124, 10850, 1), (317, 13201, 3), (319, 13299, 3), (320, 13368, 3), (321, 13449, 3), (417, 14822, 4), (418, 14944, 4),
    (501, 15436, 5), (503, 15593, 5), (504, 15758, 5), (505, 15912, 5), (506, 16029, 5), (507, 16158, 5), (508, 16294, 5), (509, 16415, 5),
    (510, 16561, 5), (512, 16712, 5), (601, 16883, 6), (602, 17085, 6), (603, 17284, 6), (604, 17445, 6), (605, 17644, 6), (606, 17841, 6),
    (607, 18009, 6), (608, 18219, 6), (609, 18410, 6), (640, 18599, 6), (401, 13716, 4), (704, 18761, 7), (705, 18986, 7), (706, 19209, 7), (707, 19438, 7),
    // single strings of dialogs and the playback panel (message numbers above 10000 are ours)
    (10001, 3076, 1), (10002, 3129, 1), (10003, 3160, 1), (10004, 3416, 1), (10005, 3427, 3),
    (10010, 21134, 4), (10011, 21158, 2), (10012, 21172, 3), (10013, 21232, 2), (10014, 21269, 1), (10015, 21290, 1),
    (10020, 5208, 3), (10021, 5361, 1), (10022, 5376, 4),
    // in-game boxes: 102 enemy already a prisoner, 119/120 options file, 148/149 playback of a rescue, 208 scores file, 311 stacked person, 414 stance change refused, 440 flag captured
    (102, 10362, 1), (119, 10756, 1), (120, 10779, 1), (148, 11312, 1), (149, 11344, 1), (208, 11724, 2), (311, 12801, 3), (414, 14579, 4), (440, 15190, 4),
    // the stance box (0xDBEE): button pairs for its three kinds, the "Select %s's movement position" title, "Last chance to change stance", "Not enough movement points to move"
    (10030, 3814, 2), (10031, 3828, 2), (10032, 3840, 2), (10033, 3850, 1), (10034, 3880, 1), (10035, 3909, 1),
    // the callout boxes "Computer Moving" and "Please wait" (0x1BAF9)
    (10040, 9294, 1), (10041, 9333, 1), (10042, 9422, 1),
];

/// Where the shareware v1.4 keeps the same texts: (first offset, last offset of a text's start, how much lower v1.4 has them), all in data
/// segments. Texts of features the shareware lacks (prison, several flag captures, the Learnmode question) are not in it.
const V14: &[(u16, u16, u16)] = &[
    (3076, 3160, 2220), (3814, 3909, 2443), (5208, 5376, 1518), (6094, 6452, 1924), (6489, 6536, 1923), (9294, 9422, 1902), (10362, 10362, 2020),
    (10756, 10850, 2005), (11724, 11724, 2414), (12801, 12801, 2500), (13201, 13449, 2559), (13716, 13716, 2715), (14579, 14944, 2668),
    (15436, 16561, 3035), (16712, 18410, 2891), (18761, 19438, 3053), (21134, 21290, 3228),
];

/// A message only the shareware v1.4 has (its own data-segment offset): the Learnmode tip of turn 5 about the options and how to turn Learnmode off.
const ONLY_V14: (u16, usize, u8) = (511, 13677, 5);

/// Our own words for the texts v1.4 does not have, needed when a game by the full rules is played from a shareware folder.
fn stand_in(id: u16) -> Option<&'static [&'static str]> {
    Some(match id {
        148 => &["%s comes back in %d turns"],
        149 => &["All the prisoners you held are free!"],
        440 => &["Flag captured!", "Flag captures still needed to win: %d", "%s is away and", "comes back in %d turns"],
        640 => &["The other team", "%d held in your prison", "%d on the way to your prison", "%d on the way back from it", "%d free", "%d percent of their side explored"],
        _ => return None,
    })
}

#[derive(Clone, Default)]
/// `v14`: the program is the shareware version 1.4
pub struct Texts { m: Vec<u8>, pub v14: bool }

impl Texts {
    pub fn load(dir: &str) -> Texts {
        let m = std::fs::read(crate::gamefiles::exe_path(&dir)).ok().and_then(|e| lzexe::unpack(&e).ok()).unwrap_or_default();
        let v14 = crate::gamefiles::is_v14(&m);
        // another shareware version has the texts at places we do not know: better none than wrong ones
        if crate::gamefiles::is_shareware(dir) && !v14 { return Texts::default(); }
        Texts { m, v14 }
    }
    /// Where the text that the full game has at data-segment offset `off` starts in this program.
    fn place(&self, off: usize) -> Option<usize> {
        if !self.v14 { return Some(DS + off); }
        V14.iter().find(|r| (r.0 as usize..=r.1 as usize).contains(&off)).map(|r| crate::gamefiles::SW_DS + off - r.2 as usize)
    }
    fn str_at(&self, off: usize) -> Option<(String, usize)> {
        let s = self.m.get(off..)?;
        let n = s.iter().position(|&b| b == 0)?;
        Some((s[..n].iter().map(|&c| c as char).collect(), off + n + 1))
    }
    /// The zero-terminated string at data-segment offset `off` (empty when the program file is missing).
    pub fn at(&self, off: usize) -> String { self.place(off).and_then(|o| self.str_at(o)).map(|s| s.0).unwrap_or_default() }
    /// The lines of message `id` (title first); None when the program file is missing or too small.
    pub fn msg(&self, id: u16) -> Option<Vec<String>> {
        if self.v14 && id == ONLY_V14.0 {
            let (mut off, mut v) = (crate::gamefiles::SW_DS + ONLY_V14.1, vec![]);
            for _ in 0..ONLY_V14.2 { let (s, next) = self.str_at(off)?; v.push(s); off = next; }
            return Some(v);
        }
        let &(_, off, n) = TABLE.iter().find(|t| t.0 == id)?;
        let Some(mut off) = self.place(off as usize) else { return stand_in(id).map(|l| l.iter().map(|s| s.to_string()).collect()); };
        let mut v = vec![];
        for _ in 0..n { let (s, next) = self.str_at(off)?; v.push(s); off = next; }
        Some(v)
    }
}

/// Fill the `%d` / `%s` placeholders of `lines` in reading order from `args`.
pub fn fill(lines: &[String], args: &[String]) -> Vec<String> {
    let mut it = args.iter();
    lines.iter().map(|l| {
        let mut out = String::new();
        let mut rest = l.as_str();
        while let Some(i) = rest.find('%') {
            out.push_str(&rest[..i]);
            let tail = &rest[i + 1..];
            if tail.starts_with('d') || tail.starts_with('s') { out.push_str(it.next().map_or("", |s| s.as_str())); rest = &tail[1..]; } else { out.push('%'); rest = tail; }
        }
        out.push_str(rest); out
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_messages_from_the_game() {
        let dir = std::env::var("CTF_GAME_DIR").unwrap_or_else(|_| "../../samples/game".into());
        if !std::path::Path::new(&crate::gamefiles::exe_path(&dir)).exists() { return; }
        let t = Texts::load(&dir);
        for &(id, _, n) in TABLE { let v = t.msg(id).unwrap_or_else(|| panic!("message {id}")); assert_eq!(v.len(), n as usize); assert!(v.iter().all(|s| !s.is_empty()), "{id}: {v:?}"); }
        assert_eq!(t.msg(501).unwrap()[0].len(), 20);
        // the shareware v1.4 has the same texts elsewhere
        let Ok(sw) = std::env::var("CTF_SW_DIR") else { return };
        let s = Texts::load(&sw); assert!(s.v14);
        assert!(t.msg(511).is_none()); let tip = s.msg(511).unwrap(); assert_eq!(tip.len(), 5); assert!(tip.concat().to_ascii_lowercase().contains("learn mode"), "{tip:?}");
        for &(id, off, _) in TABLE {
            if s.place(off as usize).is_some() { assert_eq!(s.msg(id), t.msg(id), "message {id}"); }
            else if let Some(l) = s.msg(id) { let f = t.msg(id).unwrap(); let marks = |v: &[String]| v.concat().matches('%').count(); assert_eq!((l.len(), marks(&l)), (f.len(), marks(&f)), "stand-in {id}"); }
            else { assert!(matches!(id, 10004 | 10005), "message {id} is missing"); }
        }
        // the Terrain page: only the cost of crawling into heavy terrain reads differently
        for off in [6094, 6126, 6141, 6176, 6213, 6221, 6230, 6238, 6250, 6262, 6278, 6314, 6351, 6360, 6366, 6377, 6384, 6390, 6401, 6416, 6489, 6496, 6506, 6511, 6521, 6529, 6536] { assert_eq!(s.at(off), t.at(off)); assert!(!s.at(off).is_empty()); }
        assert_eq!(s.at(6452).replace("10", "9"), t.at(6452));
    }
}
