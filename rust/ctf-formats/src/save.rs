//! Saved game (.SV2) and play-by-email turn file (.MD2) layout.
//! Verified by parsing real files to EOF.

use crate::mapcodec::{self, Table};

pub const PERSONS: usize = 50;
pub const PERSON_LEN: usize = 67;
pub const EXTRA_LEN: usize = 17;
pub const TEAM_LEN: usize = 41;
pub const OBJ_COUNT: usize = 650;
pub const OBJ_LEN: usize = 10;

#[derive(Debug)]
pub enum Error {
    Truncated,
    Codec(mapcodec::Error),
    /// The file's version byte is not `VERSION`.
    Version(u8),
}

/// The only file version the original (and we) accept.
pub const VERSION: u8 = 33;

impl Error {
    /// The original's dialog for a refused version byte: title and three lines, or None for other errors.
    pub fn version_dialog(&self) -> Option<(String, Vec<String>)> {
        match self {
            Error::Version(n) => Some(("Incompatible version numbers".into(), vec![
                "Unable to restore game because of".into(), "out of date format.".into(),
                format!("Game is {VERSION}, saved game file is {}.", *n as i8)])),
            _ => None,
        }
    }
}
impl From<mapcodec::Error> for Error {
    fn from(e: mapcodec::Error) -> Self {
        Error::Codec(e)
    }
}

/// Per-team record: name[21], password[12] (plaintext in the original!), 8 option bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Team {
    pub raw: [u8; TEAM_LEN],
}
impl Team {
    fn cstr(b: &[u8]) -> String {
        let n = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        String::from_utf8_lossy(&b[..n]).into_owned()
    }
    pub fn name(&self) -> String {
        Self::cstr(&self.raw[0..21])
    }
    pub fn password(&self) -> String {
        Self::cstr(&self.raw[21..33])
    }
}

#[derive(Debug)]
pub struct Save {
    pub version: u8,
    /// 13 unnamed u16 globals (DS:10d4 f0b9 f0b7 f0c3 f0a5 f0a3 f0c1 f09d f09f f09b f0a1 f0b5 f08b)
    pub globals: [u16; 13],
    /// Side to move: 0/1 (DS:1019)
    pub side: u16,
    pub f0bf: u16,
    pub persons: Vec<[u8; PERSON_LEN]>,
    pub extras: Vec<[u8; EXTRA_LEN]>,
    pub teams: [Team; 2],
    pub f0af: u16,
    pub objects: Vec<u8>, // 650*10
    /// f089 f087 f599(2) f595(2) f551(2) f05d 10d6 f5a1(2) f59d(2) f077 f06f
    pub mid: [u16; 16],
    pub layer_a: Vec<u8>,
    pub layer_b: Vec<u8>,
    pub f0d9: u8,
    pub order: [u8; 48],
    pub settings: [u8; 75],
}

struct Rd<'a> {
    d: &'a [u8],
    p: usize,
}
impl<'a> Rd<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], Error> {
        let s = self.d.get(self.p..self.p + n).ok_or(Error::Truncated)?;
        self.p += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, Error> {
        Ok(self.take(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, Error> {
        let s = self.take(2)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }
}

/// The last block of the file. Like the original (which does not check its final read), a block one byte short is
/// accepted with a zero last byte, and bytes after it are ignored; shorter than that is truncated.
fn settings_block(rest: &[u8]) -> Result<[u8; 75], Error> {
    if rest.len() < 74 { return Err(Error::Truncated); }
    let mut s = [0u8; 75];
    let n = rest.len().min(75);
    s[..n].copy_from_slice(&rest[..n]);
    Ok(s)
}

pub fn parse(data: &[u8], table: &Table) -> Result<Save, Error> {
    let mut r = Rd { d: data, p: 0 };
    let version = r.u8()?;
    if version != VERSION { return Err(Error::Version(version)); }
    let mut globals = [0u16; 13];
    for g in globals.iter_mut() {
        *g = r.u16()?;
    }
    let side = r.u16()?;
    let f0bf = r.u16()?;
    let mut persons = Vec::new();
    for _ in 0..PERSONS {
        let mut a = [0u8; PERSON_LEN];
        a.copy_from_slice(r.take(PERSON_LEN)?);
        persons.push(a);
    }
    let mut extras = Vec::new();
    for _ in 0..PERSONS {
        let mut a = [0u8; EXTRA_LEN];
        a.copy_from_slice(r.take(EXTRA_LEN)?);
        extras.push(a);
    }
    let mut t = [Team { raw: [0; TEAM_LEN] }, Team { raw: [0; TEAM_LEN] }];
    for team in t.iter_mut() {
        team.raw.copy_from_slice(r.take(TEAM_LEN)?);
    }
    let f0af = r.u16()?;
    let objects = r.take(OBJ_COUNT * OBJ_LEN)?.to_vec();
    let mut mid = [0u16; 16];
    for m in mid.iter_mut() {
        *m = r.u16()?;
    }
    let (layer_a, p) = mapcodec::decode_layer(data, r.p, table)?;
    let (layer_b, p) = mapcodec::decode_layer(data, p, table)?;
    r.p = p;
    let f0d9 = r.u8()?;
    let mut order = [0u8; 48];
    order.copy_from_slice(r.take(48)?);
    let settings = settings_block(&data[r.p.min(data.len())..])?;
    Ok(Save { version, globals, side, f0bf, persons, extras, teams: t, f0af, objects, mid, layer_a, layer_b, f0d9, order, settings })
}

/// 75-byte settings block of a plain human-vs-human game (layout from observed files; name at +15, capture % at +7/+9,
/// movement % at +38/+40).
fn default_settings(map_name: &str, capture_pct: [u16; 2], move_pct: [u16; 2]) -> [u8; 75] {
    let mut s = [0u8; 75];
    s[0..7].copy_from_slice(&[1, 1, 1, 0, 0, 1, 0]);
    s[7..9].copy_from_slice(&capture_pct[0].to_le_bytes());
    s[9..11].copy_from_slice(&capture_pct[1].to_le_bytes());
    s[11..15].copy_from_slice(&[6, 0, 6, 0]);
    let n = map_name.len().min(15); // (+30 is the scenario)
    s[15..15 + n].copy_from_slice(&map_name.as_bytes()[..n]);
    s[34..46].copy_from_slice(&[1, 0, 1, 0, 100, 0, 100, 0, 1, 0, 1, 0]);
    s[38..40].copy_from_slice(&move_pct[0].to_le_bytes());
    s[40..42].copy_from_slice(&move_pct[1].to_le_bytes());
    for i in 0..6 { s[63 + 2 * i] = 0x63; }
    s
}

/// Game options as the settings block stores them (index 0 = red/side 0, 1 = blue/side 1).
#[derive(Debug, Clone, Default)]
pub struct BlockOptions {
    pub capture_pct: [u16; 2],
    pub move_pct: [u16; 2],
    pub flag_captures: [u16; 2],
    pub darkness: [bool; 2],
    /// dusk/night visibility percent (100 = off; the file stores 0 for 100)
    pub vision_pct: [u16; 2],
    pub flag_visible: [bool; 2],
    pub people_visible: [bool; 2],
    pub prison: bool,
    pub cheat: bool,
    /// Who plays each side: None a human, Some(persona 0..=7, the original's 0-based opponent list) the computer. Both None is a
    /// human-vs-human game (settings +0 = 1); the persona goes to +0x0B (red) / +0x0D (blue), and the computer's team record is filled in
    /// (see `set_computer`).
    pub computer: [Option<u8>; 2],
    /// Scenario number minus one (settings +0x1E), 0 for the first/none.
    pub scenario: u16,
}

impl Save {
    /// Write a new game's options into the settings block: cheat +6, capture % +7/+9, darkness +32/+33, flag captures
    /// +34/+36 (and their start-of-game copies +42/+44), movement % +38/+40, dusk/night +50/+52, prison +54,
    /// flag-visible blue/red +55/+56, people-visible blue/red +57/+58.
    pub fn set_options(&mut self, o: &BlockOptions) {
        let s = &mut self.settings;
        let w = |s: &mut [u8; 75], at: usize, v: u16| s[at..at + 2].copy_from_slice(&v.to_le_bytes());
        s[6] = o.cheat as u8;
        for i in 0..2 {
            w(s, 7 + 2 * i, o.capture_pct[i]);
            s[32 + i] = o.darkness[i] as u8;
            w(s, 34 + 2 * i, o.flag_captures[i]);
            w(s, 38 + 2 * i, o.move_pct[i]);
            w(s, 42 + 2 * i, o.flag_captures[i]);
            w(s, 50 + 2 * i, if o.vision_pct[i] >= 100 { 0 } else { o.vision_pct[i] });
        }
        s[0] = o.computer.iter().all(|c| c.is_none()) as u8;
        for i in 0..2 { if let Some(p) = o.computer[i] { w(s, 11 + 2 * i, p as u16); } }
        w(s, 30, o.scenario);
        s[54] = o.prison as u8;
        s[55] = o.flag_visible[1] as u8; s[56] = o.flag_visible[0] as u8;
        s[57] = o.people_visible[1] as u8; s[58] = o.people_visible[0] as u8;
    }

    /// Mark `side` as the computer's in its team record (as the original writes it, seen in saved games vs each opponent): byte 32 = 1, 33 =
    /// persona, 35/36 = attackers/defenders, 39 = the persona's attackers percent.
    pub fn set_computer(&mut self, side: usize, persona: u8, attackers: u8, defenders: u8, percent: u8) {
        let r = &mut self.teams[side].raw;
        r[32] = 1; r[33] = persona; r[35] = attackers; r[36] = defenders; r[39] = percent;
    }

    /// A new game with nobody placed yet: empty people, empty move log, everything black. Fill with `set_person`,
    /// `set_flag`, `set_side`.
    pub fn fresh(map_name: &str, capture_pct: [u16; 2], move_pct: [u16; 2]) -> Save {
        let mut team = [0u8; TEAM_LEN];
        team[33..41].copy_from_slice(&[6, 2, 6, 7, 0, 0, 0x32, 0x63]);
        // the original refuses an empty password, so a new game gets the placeholder 1234 (the online server never trusts this field)
        let named = |n: &str| { let mut t = team; t[..n.len()].copy_from_slice(n.as_bytes()); t[21..25].copy_from_slice(b"1234"); Team { raw: t } };
        let mut order = [0u8; 48];
        for (i, o) in order.iter_mut().enumerate() { *o = i as u8; }
        let mut sv = Save {
            version: 33, globals: [0; 13], side: 0, f0bf: 1,
            persons: vec![[0; PERSON_LEN]; PERSONS], extras: vec![[0; EXTRA_LEN]; PERSONS],
            teams: [named("Red"), named("Blue")], f0af: 0, objects: vec![0; OBJ_COUNT * OBJ_LEN],
            mid: [0, 0, 0, 0, 0, 0, 0, 0, 31, 0, 0, 0, 0, 0, 0, 0], layer_a: vec![72; mapcodec::LAYER_LEN], layer_b: vec![72; mapcodec::LAYER_LEN],
            f0d9: 0, order, settings: default_settings(map_name, capture_pct, move_pct),
        };
        sv.set_side(0);
        sv
    }

    /// Side to move, with the per-side loop bounds the game keeps in its globals (own first/last person, opponent first/last).
    /// Team sizes (side 0, side 1) as the file stores them (DS:0xF0A1, 0xF09F); 13 for a file that has none yet.
    pub fn counts(&self) -> [usize; 2] {
        let c = |v: u16| if (1..=24).contains(&v) { v as usize } else { 13 };
        [c(self.globals[10]), c(self.globals[8])]
    }

    pub fn set_side(&mut self, side: u16) {
        let [n0, n1] = self.counts();
        self.set_side_counts(side, n0, n1);
    }

    /// Side to move and the team sizes; fills the 13 unnamed globals the way the game's own turn switch does:
    /// the mover's person range, the opponent's range and both sizes.
    pub fn set_side_counts(&mut self, side: u16, n0: usize, n1: usize) {
        self.side = side;
        let (n0, n1) = (n0 as u16, n1 as u16);
        self.globals = if side == 0 {
            [0, 0, n0 - 1, n0 - 1, 24, 23 + n1, 23 + n1, n1, n1, n0, n0, 0, 24]
        } else {
            [0, 24, 23 + n1, n0 - 1, 0, n0 - 1, 23 + n1, n0, n1, n1, n0, 24, 0]
        };
    }

    /// Place person `slot` (0..13 side 0, 24..37 side 1). `under` is the terrain id beneath, `attrs` = movement, stealth, vision, agility.
    pub fn set_person(&mut self, slot: usize, row: u16, col: u16, under: u8, mp: u8, stance: u8, attrs: [u8; 4], marker: u8) {
        let r = &mut self.persons[slot];
        r[0..2].copy_from_slice(&row.to_le_bytes());
        r[2..4].copy_from_slice(&col.to_le_bytes());
        r[13] = under; r[14] = mp; r[16] = stance; r[17] = marker; r[18] = 0x63; r[19] = 0x63; r[20] = 1;
        r[29..33].copy_from_slice(&attrs);
        let x = &mut self.extras[slot];
        x[0] = 0x63; x[10] = 0x63; x[11] = 2; x[16] = 0x63;
        for o in [1usize, 12] { x[o..o + 2].copy_from_slice(&row.to_le_bytes()); x[o + 2..o + 4].copy_from_slice(&col.to_le_bytes()); }
    }

    /// Flag of `side` (persons 48/49) and the flag arrays in the middle block.
    pub fn set_flag(&mut self, side: usize, row: u16, col: u16, under: u8) {
        let r = &mut self.persons[48 + side];
        r[0..2].copy_from_slice(&row.to_le_bytes());
        r[2..4].copy_from_slice(&col.to_le_bytes());
        r[13] = under; r[16] = 5; r[17] = if side == 0 { 15 } else { 5 }; r[18] = 0x63; r[19] = 0x63; r[20] = 1;
        let x = &mut self.extras[48 + side];
        for o in [1usize, 12] { x[o..o + 2].copy_from_slice(&row.to_le_bytes()); x[o + 2..o + 4].copy_from_slice(&col.to_le_bytes()); }
        x[16] = 0x63;
        self.mid[12 + side] = row; // f59d
        self.mid[10 + side] = col; // f5a1
    }

    pub fn clone_save(&self) -> Save {
        Save { version: self.version, globals: self.globals, side: self.side, f0bf: self.f0bf, persons: self.persons.clone(),
            extras: self.extras.clone(), teams: self.teams.clone(), f0af: self.f0af, objects: self.objects.clone(), mid: self.mid,
            layer_a: self.layer_a.clone(), layer_b: self.layer_b.clone(), f0d9: self.f0d9, order: self.order, settings: self.settings }
    }
    /// Serialize in the original layout. Layers use run/literal tokens only, so the file is larger than the
    /// original encoder's output but loads identically in the game.
    pub fn write(&self) -> Vec<u8> { self.write_impl(|l| mapcodec::encode_layer(l)) }
    /// Same layout with the original encoder's exact layer bytes (needs the game's pair table).
    pub fn write_with(&self, table: &Table) -> Vec<u8> { self.write_impl(|l| mapcodec::encode_layer_exact(l, table)) }
    fn write_impl(&self, enc: impl Fn(&[u8]) -> Vec<u8>) -> Vec<u8> {
        let mut o = vec![self.version];
        for g in &self.globals { o.extend(g.to_le_bytes()); }
        o.extend(self.side.to_le_bytes());
        o.extend(self.f0bf.to_le_bytes());
        for p in &self.persons { o.extend_from_slice(p); }
        for e in &self.extras { o.extend_from_slice(e); }
        for t in &self.teams { o.extend_from_slice(&t.raw); }
        o.extend(self.f0af.to_le_bytes());
        o.extend_from_slice(&self.objects);
        for m in &self.mid { o.extend(m.to_le_bytes()); }
        o.extend(enc(&self.layer_a));
        o.extend(enc(&self.layer_b));
        o.push(self.f0d9);
        o.extend_from_slice(&self.order);
        o.extend_from_slice(&self.settings);
        o
    }
}

/// Table-free structural summary of a save/PBEM file.
#[derive(Debug, PartialEq, Clone)]
pub struct Info {
    pub version: u8,
    pub side: u16,
    pub team_names: [String; 2],
    pub map_name: String,
}

/// The parts of a save/PBEM file the rules need, readable without the game's pair table (the two view layers are skipped).
#[derive(Debug, Clone)]
pub struct Core {
    pub info: Info,
    pub globals: [u16; 13],
    pub f0bf: u16,
    pub persons: Vec<[u8; PERSON_LEN]>,
    pub mid: [u16; 16],
    pub settings: [u8; 75],
}

/// Validate a save/PBEM file's structure without the game's pair table.
pub fn inspect(data: &[u8]) -> Result<Info, Error> { parse_core_strict(data).map(|c| c.info) }

impl Core {
    /// Team sizes (side 0, side 1) as `Save::counts`.
    pub fn counts(&self) -> [usize; 2] {
        let c = |v: u16| if (1..=24).contains(&v) { v as usize } else { 13 };
        [c(self.globals[10]), c(self.globals[8])]
    }
}

/// Lenient reader for files opened locally: tolerates a short last byte and trailing bytes, as the original does.
pub fn parse_core(data: &[u8]) -> Result<Core, Error> { parse_core_impl(data, false) }

/// Strict reader for the server: the file must end exactly at the settings block.
pub fn parse_core_strict(data: &[u8]) -> Result<Core, Error> { parse_core_impl(data, true) }

fn parse_core_impl(data: &[u8], strict: bool) -> Result<Core, Error> {
    let mut r = Rd { d: data, p: 0 };
    let version = r.u8()?;
    if version != VERSION { return Err(Error::Version(version)); }
    let mut globals = [0u16; 13];
    for g in globals.iter_mut() { *g = r.u16()?; }
    let side = r.u16()?;
    let f0bf = r.u16()?;
    let mut persons = Vec::new();
    for _ in 0..PERSONS { let mut a = [0u8; PERSON_LEN]; a.copy_from_slice(r.take(PERSON_LEN)?); persons.push(a); }
    r.take(PERSONS * EXTRA_LEN)?;
    let t0 = Team { raw: r.take(TEAM_LEN)?.try_into().unwrap() };
    let t1 = Team { raw: r.take(TEAM_LEN)?.try_into().unwrap() };
    r.take(2 + OBJ_COUNT * OBJ_LEN)?;
    let mut mid = [0u16; 16];
    for m in mid.iter_mut() { *m = r.u16()?; }
    let p = mapcodec::skip_layer(data, r.p)?;
    let p = mapcodec::skip_layer(data, p)?;
    r.p = p;
    r.take(1 + 48)?;
    let rest = &data[r.p.min(data.len())..];
    if strict && rest.len() != 75 { return Err(Error::Truncated); }
    let settings = settings_block(rest)?;
    let name = &settings[15..30];
    let n = name.iter().position(|&c| c == 0).unwrap_or(name.len());
    let info = Info { version, side, team_names: [t0.name(), t1.name()], map_name: String::from_utf8_lossy(&name[..n]).into_owned() };
    Ok(Core { info, globals, f0bf, persons, mid, settings })
}

/// Byte offset of team record `i` (0/1) in a save/PBEM file.
pub const fn team_offset(i: usize) -> usize {
    1 + 26 + 2 + 2 + PERSONS * PERSON_LEN + PERSONS * EXTRA_LEN + i * TEAM_LEN
}

/// What each side (index) has uncovered, from the two view layers: every square that is not black (72). No pair of the game's pair table holds
/// a 72, so this works without it. Layer A is the view of the side the file names.
pub fn uncovered(data: &[u8]) -> Result<[Vec<bool>; 2], Error> {
    let side = parse_core_strict(data)?.info.side & 1;
    let none = Table([0; 40]);
    let (a, p) = mapcodec::decode_layer(data, team_offset(2) + 2 + OBJ_COUNT * OBJ_LEN + 32, &none)?;
    let (b, _) = mapcodec::decode_layer(data, p, &none)?;
    let f = |l: Vec<u8>| l.into_iter().map(|v| v != 72).collect::<Vec<_>>();
    let v = if side == 0 { [f(a), f(b)] } else { [f(b), f(a)] };
    // Programs up to 0.9.45 could mix the two views up. Everybody knows all of the own half: views that know all of the other half instead are the wrong way round.
    let all = |v: &[bool], c0: usize| (c0..c0 + 98).all(|c| (1..99).all(|r| v[c * 100 + r]));
    if !all(&v[0], 1) && !all(&v[1], 101) && all(&v[0], 101) && all(&v[1], 1) { let [x, y] = v; return Ok([y, x]); }
    Ok(v)
}

/// Zero the plaintext password field of both team records. Call only on data that passed `inspect`.
pub fn scrub_passwords(data: &mut [u8]) {
    for i in 0..2 {
        let o = team_offset(i) + 21;
        data[o..o + 12].fill(0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn version_and_tolerance() {
        let bytes = Save::fresh("orchard1.map", [100, 100], [100, 100]).write();
        assert!(parse_core(&bytes).is_ok());
        let mut bad = bytes.clone(); bad[0] = 32;
        let e = parse_core(&bad).unwrap_err();
        assert_eq!(e.version_dialog().unwrap().1[2], "Game is 33, saved game file is 32.");
        assert!(matches!(inspect(&bad), Err(Error::Version(32))));
        // one byte short or trailing bytes: the original does not check its last read
        assert!(parse_core(&bytes[..bytes.len() - 1]).is_ok());
        assert!(parse_core(&bytes[..bytes.len() - 2]).is_err());
        let mut long = bytes.clone(); long.extend([1, 2, 3]);
        assert!(parse_core(&long).is_ok());
        assert!(inspect(&long).is_err() && parse_core_strict(&long).is_err());
    }
    #[test]
    fn options_block() {
        let mut s = Save::fresh("x.map", [100, 100], [100, 100]);
        s.set_options(&BlockOptions { capture_pct: [50, 60], move_pct: [80, 90], flag_captures: [3, 4], darkness: [true, false], vision_pct: [100, 40],
            flag_visible: [true, false], people_visible: [false, true], prison: true, cheat: true, computer: [Some(2), None], scenario: 4 });
        let b = &s.settings;
        let got = [0, 6, 7, 9, 11, 13, 30, 32, 33, 34, 36, 38, 40, 42, 50, 52, 54, 55, 56, 57, 58].map(|i| b[i]);
        assert_eq!(got, [0, 1, 50, 60, 2, 6, 4, 1, 0, 3, 4, 80, 90, 3, 0, 40, 1, 0, 1, 1, 0]);
    }
    /// Files of programs up to 0.9.45 can hold the two views the wrong way round.
    #[test]
    fn mixed_up_views_are_put_right() {
        let view = |side: usize, extra: usize| -> Vec<u8> { (0..20000usize).map(|i| { let c = i / 100; let own = (c < 100) == (side == 0); let far = if side == 0 { c.wrapping_sub(100) } else { 99usize.wrapping_sub(c) }; if own || far < extra { 30 } else { 72 } }).collect() };
        for side in 0..2usize { for swapped in [false, true] {
            let mut s = Save::fresh("x.map", [100, 100], [100, 100]); s.set_side(side as u16);
            let (mover, other) = (view(side, 20), view(1 - side, 55));
            (s.layer_a, s.layer_b) = if swapped { (other, mover) } else { (mover, other) };
            let v = uncovered(&s.write()).unwrap(); let n = |k: usize| v[k].iter().filter(|x| **x).count();
            assert_eq!((n(side), n(1 - side)), (12000, 15500), "side {side} swapped {swapped}");
        } }
    }
}
