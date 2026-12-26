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

#[derive(Clone, Default)]
pub struct Texts { m: Vec<u8> }

impl Texts {
    pub fn load(dir: &str) -> Texts {
        Texts { m: std::fs::read(format!("{dir}/CAPFLAG2.EXE")).ok().and_then(|e| lzexe::unpack(&e).ok()).unwrap_or_default() }
    }
    fn str_at(&self, off: usize) -> Option<(String, usize)> {
        let s = self.m.get(DS + off..)?;
        let n = s.iter().position(|&b| b == 0)?;
        Some((s[..n].iter().map(|&c| c as char).collect(), off + n + 1))
    }
    /// The zero-terminated string at data-segment offset `off` (empty when the program file is missing).
    pub fn at(&self, off: usize) -> String { self.str_at(off).map(|s| s.0).unwrap_or_default() }
    /// The lines of message `id` (title first); None when the program file is missing or too small.
    pub fn msg(&self, id: u16) -> Option<Vec<String>> {
        let &(_, off, n) = TABLE.iter().find(|t| t.0 == id)?;
        let mut off = off as usize;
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
        if !std::path::Path::new(&format!("{dir}/CAPFLAG2.EXE")).exists() { return; }
        let t = Texts::load(&dir);
        for &(id, _, n) in TABLE { let v = t.msg(id).unwrap_or_else(|| panic!("message {id}")); assert_eq!(v.len(), n as usize); assert!(v.iter().all(|s| !s.is_empty()), "{id}: {v:?}"); }
        assert_eq!(t.msg(501).unwrap()[0].len(), 20);
    }
}
