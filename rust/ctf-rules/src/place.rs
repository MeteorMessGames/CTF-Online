//! Where a new game puts the flags (decoded from the original's setup code at file 0x20D77, 0x21000, 0x20F5C, 0x21101).
//! The vision class table ("cover", 1 light, 2 medium, 3 heavy) decides: flags like to hide in heavy cover.
use crate::game::{cheb, Rng, COLS, ROWS};
use crate::vision_class;

/// Playable columns of a side: 1..=99 for side 0, 100..=198 for side 1.
pub fn side_cols(side: u8) -> (i32, i32) { if side == 0 { (1, 99) } else { (100, 198) } }

/// Cover class of a square for the placement code; squares outside the playing field count as medium (2).
fn cover(tile: &dyn Fn(i32, i32) -> u8, row: i32, col: i32) -> i32 {
    if !(1..=198).contains(&col) || !(1..=98).contains(&row) { return 2; }
    let c = vision_class(tile(row, col)) as i32;
    if (1..=3).contains(&c) { c } else { 2 }
}

/// File 0x20F5C: how much cover surrounds (row, col) within `radius` squares: sum of class * (radius + 1 - distance),
/// the centre square counting ten times when it is not light.
pub fn cover_score(tile: &dyn Fn(i32, i32) -> u8, radius: i32, row: i32, col: i32) -> i32 {
    let mut total = 0;
    for c in col - radius..=col + radius {
        for r in row - radius..=row + radius {
            let d = cheb(row, col, r, c);
            let mut cl = cover(tile, r, c);
            if cl > 1 && d == 0 { cl *= 10; }
            total += cl * (radius + 1 - d);
        }
    }
    total
}

/// File 0x21000: look at the squares within `reach` (4) of the flag and take the one with the best cover score
/// (radius 5); the middle of the spread adds a push of 5 per column away from the dividing line.
pub fn best_spot(tile: &dyn Fn(i32, i32) -> u8, side: u8, row: i32, col: i32) -> (i32, i32) {
    let reach = 4;
    let (lo, hi) = side_cols(side);
    let (mut best, mut at) = (0, (row, col));
    for (dx, c) in (col - reach..=col + reach).enumerate() {
        for r in row - reach..=row + reach {
            if c < lo || c > hi || !(1..=98).contains(&r) { continue; }
            let push = if side == 0 { (2 * reach + 1 - dx as i32) * 5 } else { dx as i32 * 5 };
            let score = cover_score(tile, 5, r, c) + push;
            if score > best { best = score; at = (r, c); }
        }
    }
    at
}

/// File 0x21101: nearest square (growing rings) inside the side's half with cover class >= `min_class` that `free` accepts.
fn nearest(tile: &dyn Fn(i32, i32) -> u8, free: &dyn Fn(i32, i32) -> bool, side: u8, row: i32, col: i32, min_class: i32) -> Option<(i32, i32)> {
    let (lo, hi) = side_cols(side);
    let ok = |r: i32, c: i32| (1..=98).contains(&r) && c >= lo && c <= hi && vision_class(tile(r, c)) as i32 >= min_class && free(r, c);
    for ring in 0..=COLS {
        for c in col - ring..=col + ring {
            for r in row - ring..=row + ring {
                if cheb(row, col, r, c) == ring && ok(r, c) { return Some((r, c)); }
            }
        }
        if ring > ROWS && col - ring < lo && col + ring > hi { break; }
    }
    None
}

/// File 0x20D77: choose a flag square for `side`. Random point in the side's outer 64 columns (1..=64 or 135..=198) and
/// rows 1..=98; snap it to the nearest heavy-cover square when it lies within 60 columns of the line (|col - 100| <= 60),
/// to medium-or-heavy cover when it lies farther away; after 60 failed tries a far point is taken as it is. Then the
/// best-cover square within 4 squares wins (`best_spot`).
pub fn place_flag(tile: &dyn Fn(i32, i32) -> u8, free: &dyn Fn(i32, i32) -> bool, side: u8, rng: &mut dyn Rng) -> (i32, i32) {
    let base = if side == 0 { 1 } else { 135 };
    let mut tries = 0;
    let (row, col) = loop {
        let col = base + rng.next() % 64;
        let row = 1 + rng.next() % 98;
        let dist = (col - 100).abs();
        tries += 1;
        if tries > 60 && dist > 60 && free(row, col) { break (row, col); }
        let class = if dist > 60 { 2 } else { 3 };
        if let Some(p) = nearest(tile, free, side, row, col, class) { break p; }
        if tries > 400 { break (row, col); }
    };
    best_spot(tile, side, row, col)
}

// ---------------------------------------------------------------------------------------------------------------------
// The original's complete new-game layout ("rules >= 3"): flags, jails and people in the order and with the random draws
// of the setup routines at file 0x20598..0x21101 (f_20d77, f_20598, f_208c6, f_20adf, f_2074f, f_21101). Verified on all
// 40 maps against the original's memory after a New Game started with the random seed 1234.
// ---------------------------------------------------------------------------------------------------------------------
use std::collections::HashSet;

/// Dividing line (DS:0xF0B3).
pub const DIVCOL: i32 = 100;

/// How a computer or human team is set up (the team record's bytes at TEAM.33 / TEAM.34 / TEAM.39). A human team has
/// persona 6, spread kind 2, 50 per cent attackers. The computer opponents' own values belong to the AI profiles; build
/// them with `Profile { .. }` or `Profile::with_attackers`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Profile {
    /// TEAM.33: row of the defender-zone table (0..=6 fixed, 7 = random zone shares and random attacker percentage)
    pub persona: u8,
    /// TEAM.34: row of the attacker-spread table (0..=8): 0..2 stand within 2 columns of the line, 3..5 within 5, 6..8 behind it
    pub kind: u8,
    /// TEAM.39: percentage of the team that starts as attackers on the dividing line
    pub percent: i32,
}
impl Default for Profile { fn default() -> Self { Profile { persona: 6, kind: 2, percent: 50 } } }
/// The opponent table the original reads at game start (DS:0x4FE4, 9 rows of percent / TEAM.33 / TEAM.34), rows 0..=7 in the
/// order of the computer opponents (Wildman, Stonewall, Tortoise, Patton, Tripwire, McClellan, Grant, Lee).
const OPPONENTS: [(i32, u8, u8); 8] = [(100, 0, 2), (15, 4, 2), (50, 3, 0), (80, 1, 2), (40, 0, 2), (30, 5, 2), (50, 6, 2), (50, 7, 2)];
impl Profile {
    /// The setup profile of computer opponent `persona` (0..=7; Lee, 7, draws his attacker share and zone shares while placing).
    pub fn for_persona(persona: usize) -> Profile {
        let (percent, p33, kind) = OPPONENTS[persona.min(7)];
        Profile { persona: p33, kind, percent }
    }

    /// The shareware computer opponent (v1.4, same for Easy and Normal): TEAM.33 = 4, TEAM.34 = 2, 50 percent attackers, set at file 0x8C23.
    /// Its table rows are the full game's (the shareware data segment holds the same 9-row opponent table and zone shares).
    pub fn shareware() -> Profile { Profile { persona: 4, kind: 2, percent: 50 } }

    /// Default persona and spread with exactly `attackers` of `total` people on the line (at least one).
    pub fn with_attackers(attackers: usize, total: usize) -> Profile {
        let (a, n) = (attackers.max(1) as i32, total.max(1) as i32);
        Profile { percent: (a * 100 + n - 1) / n, ..Profile::default() }
    }
}

/// Defender zone shares (percent of the defenders in zone 0, 1, 2) of personas 0..=6 (DS:0x4FFC).
const ZONE_SHARES: [[i32; 3]; 7] = [[100, 0, 0], [33, 33, 34], [60, 20, 20], [20, 60, 20], [0, 50, 50], [0, 100, 0], [20, 30, 50]];
/// Column spread of the attackers' starting squares by kind (first byte of the 3-byte rows at DS:0x5014).
const ATTACK_SPREAD: [i32; 9] = [2, 2, 2, 5, 5, 5, 10, 10, 10];

/// What a placed person is for (extras byte +10/+11 in the original; the AI profiles read it).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    /// the first defender, close to the flag
    First,
    /// a defender in zone 0 (nearest the line), 1 or 2 (farthest)
    Home(u8),
    /// an attacker on the dividing line with the profile's spread kind
    Attacker(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Placed { pub row: i32, pub col: i32, pub role: Role }

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub flags: [(i32, i32); 2],
    pub jails: [(i32, i32); 2],
    /// per side, in slot order (slot 0 = the first defender ... the attackers last)
    pub people: [Vec<Placed>; 2],
}

/// File 0x21101: spiral search for a free square. Look at (row, col), then at growing clockwise rings (ring k has sides of
/// 2k+2 squares, starting at the top-left: top side left to right, right side downwards, bottom side right to left, left
/// side upwards) for at most 8 rings. A square is good when its cover class is at least `class`, it is terrain (id >= 20),
/// unoccupied, and inside rows 1..=98 / `cols`. With `fallback` a failed search is repeated once with class 1.
fn spiral(tile: &dyn Fn(i32, i32) -> u8, taken: &HashSet<(i32, i32)>, row: i32, col: i32, mut class: i32, cols: (i32, i32), fallback: bool) -> Option<(i32, i32)> {
    let (cmin, cmax) = (cols.0.max(1), cols.1.min(198));
    let ok = |r: i32, c: i32, class: i32| -> bool {
        if !(1..=98).contains(&r) || c < cmin || c > cmax { return false; }
        let id = tile(r, c);
        id >= 20 && vision_class(id) as i32 >= class && !taken.contains(&(r, c))
    };
    loop {
        if ok(row, col, class) { return Some((row, col)); }
        let (mut r, mut c, mut len) = (row - 1, col - 1, 2);
        for _ in 0..8 {
            for _ in 0..len { if ok(r, c, class) { return Some((r, c)); } c += 1; }
            for _ in 0..len { if ok(r, c, class) { return Some((r, c)); } r += 1; }
            for _ in 0..len { if ok(r, c, class) { return Some((r, c)); } c -= 1; }
            for _ in 0..len { if ok(r, c, class) { return Some((r, c)); } r -= 1; }
            c -= 1; r -= 1; len += 2;
        }
        if !fallback || class == 1 { return None; }
        class = 1;
    }
}

/// File 0x20D77, first half: the flag of `side`. With `hand` (Placement option, human team) the flag ends on the fixed
/// square row 38, column 50 / 150 after the random search (which still draws its numbers).
fn flag_square(tile: &dyn Fn(i32, i32) -> u8, taken: &HashSet<(i32, i32)>, side: u8, hand: bool, rng: &mut dyn Rng) -> (i32, i32) {
    let base = if side == 0 { 1 } else { 135 };
    let cols = side_cols(side);
    let mut tries = 0;
    let (row, col) = loop {
        let col = base + rng.next() % 64;
        let row = 1 + rng.next() % 98;
        let dist = (col - DIVCOL).abs();
        let accept_raw = tries > 60 && dist > 60;
        tries += 1;
        if accept_raw { break (row, col); }
        if let Some(p) = spiral(tile, taken, row, col, if dist > 60 { 2 } else { 3 }, cols, false) { break p; }
    };
    let spot = best_spot(tile, side, row, col);
    if hand { (38, if side == 0 { 50 } else { 150 }) } else { spot }
}

/// File 0x20598: the "Placement option" layout of a human team: one column (50 / 150) from row 40 downwards, a gap row after every six.
fn hand_people(side: u8, count: usize) -> Vec<Placed> {
    (0..count as i32).map(|k| Placed { row: 40 + k + k / 6, col: if side == 0 { 50 } else { 150 }, role: Role::Home(0) }).collect()
}

/// Files 0x20598 / 0x208C6 / 0x20ADF / 0x2074F: all people of one side around its flag and on the dividing line.
fn people_squares(tile: &dyn Fn(i32, i32) -> u8, taken: &mut HashSet<(i32, i32)>, side: u8, flag: (i32, i32), count: usize, pr: Profile, rng: &mut dyn Rng) -> Vec<Placed> {
    let s = side as usize;
    let cols = side_cols(side);
    let mut out: Vec<Placed> = vec![];
    let mut percent = pr.percent;
    if pr.persona == 7 { percent = rng.next() % 70 + 15; }
    let attackers = ((count as i32 * percent / 100).max(1)) as usize;
    let defenders = count.saturating_sub(attackers) as i32;
    let put = |taken: &mut HashSet<(i32, i32)>, out: &mut Vec<Placed>, at: Option<(i32, i32)>, fallback: (i32, i32), role: Role| {
        let (r, c) = at.unwrap_or(fallback);
        taken.insert((r, c));
        out.push(Placed { row: r, col: c, role });
    };
    let mut rem = defenders;
    if rem > 0 {
        let dir = if s == 0 { 1 } else { -1 };
        let col = flag.1 + (rng.next() % 6 + 3) * dir;
        let row = flag.0 + rng.next() % 9 - 4;
        let at = spiral(tile, taken, row, col, 2, cols, true);
        put(taken, &mut out, at, (row, col), Role::First);
        rem -= 1;
    }
    if rem > 0 {
        let d = if flag.1 <= 105 { 95 - flag.1 } else { flag.1 - 105 };
        let di = (d + d * 5 / 100).min(91);
        let unit = (di / 3).max(1);
        let mut shares = ZONE_SHARES[(pr.persona as usize).min(6)];
        if pr.persona == 7 {
            let (a, b, c) = (rng.next() % 101, rng.next() % 101, rng.next() % 101);
            let t = (a + b + c).max(1);
            shares = [a * 100 / t, b * 100 / t, c * 100 / t];
        }
        let base = if s == 1 { [105, 105 + unit, 105 + 2 * unit] } else { [94 - unit, 94 - 2 * unit, 94 - di] };
        for z in (0..3usize).rev() {
            if rem <= 0 { continue; }
            let mut n = defenders * shares[z] / 100;
            if n == 0 && shares[z] > 0 { n = 1; }
            n = n.min(rem);
            if z == 0 { n = n.max(rem); }
            if n <= 0 { continue; }
            rem -= n;
            let (rmin, rmax) = if z == 2 { ((flag.0 - 20).max(1), (flag.0 + 20).min(98)) } else { (1, 98) };
            let span = ((rmax + 1 - rmin - 3) / n).max(1);
            for k in 0..n {
                let col = base[z] + rng.next() % unit;
                let row = rmin + span * k + rng.next() % span + 3;
                let at = spiral(tile, taken, row, col, 2, cols, true);
                put(taken, &mut out, at, (row, col), Role::Home(z as u8));
            }
        }
    }
    let kind = (pr.kind as usize).min(8);
    for _ in 0..attackers {
        let r = rng.next() % ATTACK_SPREAD[kind];
        let mut col = if s == 0 { DIVCOL - 1 - r } else { DIVCOL + r };
        let row = rng.next() % 98 + 1;
        let mut range = cols;
        if kind < 3 { if s == 0 { range.0 = DIVCOL - 2 } else { range.1 = DIVCOL + 1 } }
        else if kind < 6 { if s == 0 { range.0 = DIVCOL - 5 } else { range.1 = DIVCOL + 4 } }
        else if s == 0 { col -= 5; range = (DIVCOL - 15, DIVCOL - 5); } else { col += 5; range = (DIVCOL + 4, DIVCOL + 14); }
        let at = spiral(tile, taken, row, col, 2, range, true);
        put(taken, &mut out, at, (row, col), Role::Attacker(kind as u8));
    }
    out
}

/// The whole new-game layout in the original's order of random draws: flag 0, jail 0 (drawn even without the Prison
/// option), people 0, flag 1, jail 1, people 1. `counts` = people per side, `hand` = side uses the Placement option's
/// fixed layout (human team with the option on).
pub fn setup(tile: &dyn Fn(i32, i32) -> u8, counts: [usize; 2], profiles: [Profile; 2], hand: [bool; 2], rng: &mut dyn Rng) -> Setup {
    let mut taken: HashSet<(i32, i32)> = HashSet::new();
    let mut out = Setup { flags: [(0, 0); 2], jails: [(0, 0); 2], people: [vec![], vec![]] };
    for s in 0..2usize {
        let f = flag_square(tile, &taken, s as u8, hand[s], rng);
        taken.insert(f);
        out.flags[s] = f;
        out.jails[s] = crate::game::pick_jail(s as u8, f, rng);
        out.people[s] = if hand[s] {
            let p = hand_people(s as u8, counts[s]);
            for q in &p { taken.insert((q.row, q.col)); }
            p
        } else { people_squares(tile, &mut taken, s as u8, f, counts[s], profiles[s], rng) };
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::Lcg;
    #[test]
    fn flags_land_in_cover_inside_their_half() {
        // field of light terrain (id 46?) with a heavy-cover patch; find the vision class of ids by search
        let heavy = (20u8..100).find(|&i| vision_class(i) == 3).unwrap();
        let light = (20u8..100).find(|&i| vision_class(i) == 1).unwrap();
        let tile = move |r: i32, c: i32| if (40..50).contains(&r) && ((20..30).contains(&c) || (150..160).contains(&c)) { heavy } else { light };
        let mut rng = Lcg(3);
        for side in 0..2u8 {
            let (r, c) = place_flag(&tile, &|_, _| true, side, &mut rng);
            let (lo, hi) = side_cols(side);
            assert!(c >= lo && c <= hi && (1..=98).contains(&r), "{r},{c}");
            assert_eq!(vision_class(tile(r, c)), 3, "flag of side {side} at {r},{c}");
        }
    }
    #[test]
    fn hand_layout_is_one_column_with_gaps() {
        let p = hand_people(1, 13);
        assert_eq!((p[0].row, p[5].row, p[6].row, p[12].row, p[0].col), (40, 45, 47, 54, 150));
    }
    #[test]
    fn spiral_goes_clockwise_from_the_top_left() {
        // only the square right of the start is acceptable: found on ring 1 (top side, second square is the start itself +1 col)
        let light = (20u8..100).find(|&i| vision_class(i) == 1).unwrap();
        let tile = move |_: i32, _: i32| light;
        let mut taken = HashSet::new();
        taken.insert((50, 50));
        // all squares free except the start: first ring square checked is the top-left one (49, 49)
        assert_eq!(spiral(&tile, &taken, 50, 50, 1, (1, 99), false), Some((49, 49)));
        // with the top-left taken the next is (49, 50)
        taken.insert((49, 49));
        assert_eq!(spiral(&tile, &taken, 50, 50, 1, (1, 99), false), Some((49, 50)));
    }
    #[test]
    fn cover_score_counts_centre_ten_times() {
        let heavy = (20u8..100).find(|&i| vision_class(i) == 3).unwrap();
        let tile = move |_: i32, _: i32| heavy;
        // radius 1: centre 3*10*2 = 60, 8 neighbours at distance 1: 3 * 1 each = 24
        assert_eq!(cover_score(&tile, 1, 50, 50), 84);
    }
}
