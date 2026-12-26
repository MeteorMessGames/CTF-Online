//! Game rules of Capture the Flag, written from the game's own help text (HELP.TXT) and
//! cross-checked against constants in the EXE (vision table 18/9/21/35 at DS:0x53be).
//! Items marked UNVERIFIED must be confirmed by replaying against DOSBox-X.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stance { Standing, Crawling, Walking, Running }

/// Poor = 1, Average = 2, Excellent = 3 ("average is twice as good as poor, excellent three times").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level { Poor = 1, Average = 2, Excellent = 3 }

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Terrain { Light, Medium, Heavy }

/// Movement points to enter a square. Rows: crawl/walk/run; columns: light/medium/heavy.
pub mod game;
pub mod place;
pub mod scenario;
pub mod scores;
pub fn move_cost(stance: Stance, t: Terrain) -> Option<u32> {
    let row = match stance {
        Stance::Crawling => [3, 6, 9],
        Stance::Walking => [2, 4, 6],
        Stance::Running => [1, 2, 3],
        Stance::Standing => return None, // standing people must pick a moving stance
    };
    Some(row[t as usize])
}

/// Movement cost of entering a square: crawling = class*3 (1->3, 2->6, 3->9),
/// walking = class*2, running (and standing) = class. Class > 3 is impassable (99).
pub fn step_cost(stance: u8, class: u8) -> u32 {
    if class > 3 { return 99; }
    match stance { 1 => 3 * class as u32, 2 => 2 * class as u32, _ => class as u32 }
}

/// Movement class of a tile id (1 light, 2 medium, 3 heavy, 9 impassable, 0 = overlay marker / not terrain).
pub fn move_class(id: u8) -> u8 { MOVE_CLASS.as_bytes().get(id as usize).map_or(0, |c| c - b'0') }

/// Percent chance from the attacker's remaining movement points (code: DS cmp chain at 0x1DED5..).
pub fn move_prob(points: u32) -> u32 {
    match points { 25.. => 90, 22.. => 80, 19.. => 70, 16.. => 60, 13.. => 50, 10.. => 40, 7.. => 30, 4.. => 20, _ => 10 }
}

/// Agility term. `a`/`d` are the agility bytes (0 poor, 1 average, 2 excellent) of attacker and defender.
/// Code: cx = 2 - d + a, then +25/+33/+50/+66/+75 for cx = 0..4 (note: poor attacker vs excellent defender = 25).
fn agility_term(a: u32, d: u32) -> u32 {
    match (2 + a).saturating_sub(d) { 0 => 25, 1 => 33, 2 => 50, 3 => 66, _ => 75 }
}

/// The capture probability shown in the game's dialog and used for the roll. Order of operations:
/// 1. move_prob(attacker MP) * side's capture customizer % / 100 (min 1; 100 by default)
/// 2. (that + agility term) / 2, clamped to 1..=99
/// 3. for each earlier attempt on this defender this turn: p = p * 140 / 100 (compounding), cap 99
/// The roll succeeds when `rand % 100 < p`. A failed attempt sets the attacker's MP to 0 and adds 1 to the
/// defender's attempt counter.
pub fn capture_percent(points: u32, customizer_pct: u32, attacker_agility: u32, defender_agility: u32, prior_attempts: u32) -> u32 {
    let mut p = (move_prob(points) * customizer_pct / 100).max(1);
    p = ((p + agility_term(attacker_agility, defender_agility)) / 2).clamp(1, 99);
    for _ in 0..prior_attempts { p = (p * 140 / 100).min(99); }
    p
}


/// Vision terrain class per tile id 0..=100 (1 light, 2 medium, 3 heavy), read from the running game (DS:0xF18B).
/// Differs from movement for streams, canals and some rough tiles, as the help text says.
pub const VISION_CLASS: &str = "11111111111111111111323222322221222111111321111123322321111122212112233222221111221112111221132312111";
/// Movement class per tile id (1/2/3, 9 = impassable, 0 = not terrain), measured (see tools/probe_tiles.py).
pub const MOVE_CLASS: &str = "00000000000000000001323222322221222111331921111123322321133323212122233222221333222232111221132313139";

pub fn vision_class(id: u8) -> u8 { VISION_CLASS.as_bytes().get(id as usize).map_or(1, |c| c - b'0') }

/// Per-attribute decode of a scenario person byte: bits 7-6 agility, 5-4 movement, 3-2 stealth, 1-0 vision
/// (each 0 poor, 1 average, 2 excellent; code: DS persons +32, +29, +30, +31).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attrs { pub agility: u8, pub movement: u8, pub stealth: u8, pub vision: u8 }
impl Attrs {
    pub fn from_packed(b: u8) -> Attrs { Attrs { agility: b >> 6 & 3, movement: b >> 4 & 3, stealth: b >> 2 & 3, vision: b & 3 } }
}

/// Movement points at the start of a turn: base 10/20/30 by movement attribute, times the side's movement
/// customizer % (100 default). Each failed capture attempt made on this person last turn subtracts
/// `base * r / 100` with r = rand()%15 + 10 (10..=24), floored at 2 after each. `rolls` supplies the r values.
pub fn turn_start_mp(movement_attr: u8, move_pct: i32, failed_attempts: u32, rolls: &mut dyn FnMut() -> i32) -> i32 {
    let base = [10, 20, 30, 99, 99, 99][movement_attr as usize % 6] * move_pct / 100;
    let mut mp = base;
    for _ in 0..failed_attempts { mp = (mp - base * (rolls() % 15 + 10) / 100).max(2); }
    mp
}

/// Squares per turn at 100 % for a movement attribute (10, 20, 30).
pub fn base_speed(movement_attr: u8) -> i32 { [10, 20, 30, 99, 99, 99][movement_attr as usize % 6] }

/// Turns a captured person is out: Chebyshev distance to his home point / (10, 20, 30 by movement attr) + 1.
pub fn return_turns(distance: i32, movement_attr: u8) -> i32 { distance / [10, 20, 30, 99, 99, 99][movement_attr as usize % 6] + 1 }

/// Observer stance multiplier (standing, crawling, walking, running) in percent.
const OBS_STANCE_PCT: [i32; 4] = [100, 30, 70, 40];
/// Longest a person can see from a given stance (before vision %), same stance order.
const OBS_STANCE_MAX: [i32; 4] = [35, 10, 24, 15];
/// Attribute -> percent: poor 50, average 100, excellent 150 (used for vision; stealth uses the reverse).
const ATTR_PCT: [i32; 3] = [50, 100, 150];

/// Maximum sight range in squares.
/// `stance` values: 0 standing, 1 crawling, 2 walking, 3 running. `vision_pct` is the observer's vision % (global DS:0xF8DE, default per attribute).
/// Largest square an observer can uncover regardless of the target (the cap used inside `sight_range`).
pub fn view_cap(obs_stance: u8, obs_vision: u8) -> i32 { view_cap_pct(obs_stance, obs_vision, 100) }
/// `pct`: the side's Dusk/Night percent. The original scales its two stance tables (max range and the sight percent) in place, each entry rounded down.
pub fn view_cap_pct(obs_stance: u8, obs_vision: u8, pct: i32) -> i32 { (OBS_STANCE_MAX[obs_stance as usize % 4] * pct / 100 * ATTR_PCT[obs_vision as usize % 3] / 100).clamp(1, 35) }

pub fn sight_range(obs_stance: u8, obs_vision: u8, tgt_stance: u8, tgt_stealth: u8) -> i32 { sight_range_pct(obs_stance, obs_vision, tgt_stance, tgt_stealth, 100) }
pub fn sight_range_pct(obs_stance: u8, obs_vision: u8, tgt_stance: u8, tgt_stealth: u8, pct: i32) -> i32 {
    let vis = ATTR_PCT[obs_vision as usize % 3];
    let mut r = base_sight(tgt_stance) as i32 * (OBS_STANCE_PCT[obs_stance as usize % 4] * pct / 100) / 100;
    r = (r * vis / 100).max(1);
    r = (r * ATTR_PCT[2 - tgt_stealth as usize % 3] / 100).max(1);
    let cap = (OBS_STANCE_MAX[obs_stance as usize % 4] * pct / 100 * vis / 100).clamp(1, 35);
    r.min(cap)
}

fn base_sight(i: u8) -> i32 { [18, 9, 21, 35][i as usize % 4] }
pub fn base_sight_by_index(i: u8) -> i32 { [18, 9, 21, 35][i as usize % 4] }

/// Squares visited on the line from `from` (row, col) to `to`, excluding `from`, including `to`
/// (the game's integer Bresenham: steps are made when the accumulator reaches half-slope - 50).
pub fn sight_line(from: (i32, i32), to: (i32, i32)) -> Vec<(i32, i32)> {
    let (dr, dc) = (to.0 - from.0, to.1 - from.1);
    let (sr, sc) = (if dr < 0 { -1 } else { 1 }, if dc < 0 { -1 } else { 1 });
    let (dy, dx) = (dr.abs(), dc.abs());
    let n = dx.max(dy);
    let mut steps: Vec<(i32, i32)> = Vec::new(); // (row step, col step)
    if n == 0 { return vec![]; }
    if dx == 0 { for _ in 0..dy { steps.push((sr, 0)); } }
    else if dy == 0 { for _ in 0..dx { steps.push((0, sc)); } }
    else if dx > dy {
        let inc = dx * 100 / dy; let mut half = inc / 2; let mut acc = 0;
        for _ in 0..dx { if half - 50 > acc { steps.push((0, sc)); } else { half += inc; steps.push((sr, sc)); } acc += 100; }
    } else {
        let inc = dy * 100 / dx; let mut half = inc / 2; let mut acc = 0;
        for _ in 0..dy { if half - 50 > acc { steps.push((sr, 0)); } else { half += inc; steps.push((sr, sc)); } acc += 100; }
    }
    let mut p = from; let mut out = vec![];
    for (a, b) in steps { p = (p.0 + a, p.1 + b); out.push(p); }
    out
}

/// Can the observer see the target? `tile_at(row, col)` gives the tile id. Mirrors the game: adjacent squares
/// (|dr|<=1, |dc|<=1) are always seen; otherwise Chebyshev distance must be <= the range, and walking the line
/// the range loses 1 per light square, 7 per medium and 12 per heavy (vision classes); seen if it never goes negative.
pub fn can_see(obs: (i32, i32), obs_stance: u8, obs_vision: u8, tgt: (i32, i32), tgt_stance: u8, tgt_stealth: u8, tile_at: &dyn Fn(i32, i32) -> u8) -> bool { can_see_pct(obs, obs_stance, obs_vision, tgt, tgt_stance, tgt_stealth, 100, tile_at) }
pub fn can_see_pct(obs: (i32, i32), obs_stance: u8, obs_vision: u8, tgt: (i32, i32), tgt_stance: u8, tgt_stealth: u8, pct: i32, tile_at: &dyn Fn(i32, i32) -> u8) -> bool {
    let (dr, dc) = ((tgt.0 - obs.0).abs(), (tgt.1 - obs.1).abs());
    if dr <= 1 && dc <= 1 { return true; }
    let mut range = sight_range_pct(obs_stance, obs_vision, tgt_stance, tgt_stealth, pct);
    if dr.max(dc) > range { return false; }
    for (r, c) in sight_line(obs, tgt) {
        range -= match vision_class(tile_at(r, c)) { 2 => 7, 3 => 12, _ => 1 };
        if range < 0 { return false; }
    }
    true
}

/// The box the original tests before the sight function (f_278f6 for "our people see the enemy", limit 35; f_258ed for "the enemy
/// sees the mover", limit 36): L = clamp(floor((T + 1) * vision% / 100), 1, limit) with T the observer's scaled max-range table entry
/// (`OBS_STANCE_MAX` times the side's Dusk/Night percent, rounded down); only targets with |drow| < L AND |dcol| < L (strict) are tested.
/// So a poor-vision observer with an even T never sees a target exactly at its range limit, nor an adjacent one when L is 1.
pub fn sight_box(obs_stance: u8, obs_vision: u8, pct: i32, limit: i32, dr: i32, dc: i32) -> bool {
    let t = OBS_STANCE_MAX[obs_stance as usize % 4] * pct / 100;
    let l = ((t + 1) * ATTR_PCT[obs_vision as usize % 3] / 100).clamp(1, limit);
    dr.abs() < l && dc.abs() < l
}

/// `can_see_pct` the way the original runs it (rules version 3): the box first, then adjacent squares, then the target square must
/// be uncovered in both sides' views (`known`: the grid and the far map both non-72 at the target), then the range walk.
pub fn can_see_boxed(obs: (i32, i32), obs_stance: u8, obs_vision: u8, tgt: (i32, i32), tgt_stance: u8, tgt_stealth: u8, pct: i32, limit: i32,
                     tile_at: &dyn Fn(i32, i32) -> u8, known: &dyn Fn(i32, i32) -> bool) -> bool {
    let (dr, dc) = (tgt.0 - obs.0, tgt.1 - obs.1);
    if !sight_box(obs_stance, obs_vision, pct, limit, dr, dc) { return false; }
    if dr.abs() <= 1 && dc.abs() <= 1 { return true; }
    if !known(tgt.0, tgt.1) { return false; }
    can_see_pct(obs, obs_stance, obs_vision, tgt, tgt_stance, tgt_stealth, pct, tile_at)
}

/// Black-square discovery: along the line from the observer to a
/// target square each cell is revealed (visible grid cell 72 <- true map), THEN its vision cost (1/7/12) is
/// subtracted from the range; the walk stops once the range is below 1. So the blocking cell itself is revealed.
/// `true_tile(row, col)` is the real terrain. Returns the revealed cells in order. Squares on the map edge
/// (row 0/99, col 0/199) are never walked past in the full-redraw mode.
pub fn reveal_cells(obs: (i32, i32), range: i32, tgt: (i32, i32), true_tile: &dyn Fn(i32, i32) -> u8) -> Vec<(i32, i32)> {
    let mut range = range; let mut out = vec![];
    for (r, c) in sight_line(obs, tgt) {
        out.push((r, c));
        range -= match vision_class(true_tile(r, c)) { 2 => 7, 3 => 12, _ => 1 };
        if range < 1 { break; }
    }
    out
}

/// Tile id (0..=100) -> terrain class, measured in the real game by stepping a running person onto each
/// id: 'L' light (cost 1), 'M' medium (2), 'H' heavy (3), 'W' impassable, 'X' overlay marker or invalid id
/// (ids 1..=18 are person/flag/question-mark overlays; the game reads the terrain under them elsewhere).
/// Ids above 100 are invalid. See tools/probe_tiles.py.
pub const TILE_CLASS: &str = "XXXXXXXXXXXXXXXXXXXLHMHMMMHMMMMLMMMLLLHHLWMLLLLLMHHMMHMLLHHHMHMLMLMMMHHMMMMMLHHHMMMMHMLLLMMLLHMHLHLHW";

pub fn tile_terrain(id: u8) -> Option<Terrain> {
    match TILE_CLASS.as_bytes().get(id as usize)? { b'L' => Some(Terrain::Light), b'M' => Some(Terrain::Medium), b'H' => Some(Terrain::Heavy), _ => None }
}
pub fn tile_passable(id: u8) -> bool { !matches!(TILE_CLASS.as_bytes().get(id as usize), Some(b'W') | Some(b'X') | None) }

/// Flag marker ids on the map: side 0's flag is drawn as 15, side 1's as 5.
pub const fn flag_marker(side: u8) -> u8 { if side == 0 { 15 } else { 5 } }

/// Stepping onto the OPPONENT's flag marker triggers a flag capture.
pub fn grabs_flag(mover_side: u8, tile_under_destination: u8) -> bool { tile_under_destination == flag_marker(1 - mover_side.min(1)) }

#[derive(Debug, PartialEq, Eq)]
pub enum FlagResult {
    /// The opponent's remaining-captures counter reached 0: the mover's side wins ("You WON the game!").
    Win,
    /// More captures are needed: the grabber's MP becomes 0, he is taken off the map and returns after
    /// `distance / speed + 1` turns, and the message says how many more captures are required.
    MoreNeeded { remaining: u32 },
}

/// `remaining_before` is the opponent's remaining-flag-captures counter (the "Times to capture flag" option, default 1).
pub fn flag_captured(remaining_before: u32) -> FlagResult {
    let remaining = remaining_before.saturating_sub(1);
    if remaining == 0 { FlagResult::Win } else { FlagResult::MoreNeeded { remaining } }
}

pub struct ScoreInput {
    pub uncovered_enemy_squares: u32,
    pub hidden_own_squares: u32,
    pub found_enemy_flag: bool,
    pub enemy_missed_my_flag: bool,
    pub won: bool,
    pub turns: u32,
    pub easy: bool,
}
pub fn score(i: &ScoreInput) -> u64 {
    let mut s = 20 * (i.uncovered_enemy_squares + i.hidden_own_squares) as u64;
    if i.found_enemy_flag { s += 400_000 }
    if i.enemy_missed_my_flag { s += 400_000 }
    if i.won {
        s += 200_000;
        if i.turns < 40 { s += (40 - i.turns) as u64 * 10_000 }
    }
    if i.easy { s = s * 60 / 100 }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn help_text_example() {
        // 10 points, excellent attacker vs average defender: (40 + 66) / 2 = 53
        assert_eq!(capture_percent(10, 100, 2, 1, 0), 53);
    }
    #[test]
    fn move_prob_table() {
        let t = [(1, 10), (3, 10), (4, 20), (6, 20), (7, 30), (12, 40), (15, 50), (18, 60), (21, 70), (24, 80), (25, 90), (99, 90)];
        for (p, w) in t { assert_eq!(move_prob(p), w, "{p}") }
    }
    #[test]
    fn step_costs_and_classes() {
        assert_eq!([step_cost(1, 1), step_cost(1, 2), step_cost(1, 3)], [3, 6, 9]);
        assert_eq!([step_cost(2, 1), step_cost(2, 2), step_cost(2, 3)], [2, 4, 6]);
        assert_eq!([step_cost(3, 1), step_cost(3, 2), step_cost(3, 3)], [1, 2, 3]);
        assert_eq!(move_class(46), 1); assert_eq!(move_class(22), 3); assert_eq!(move_class(41), 9);
        assert_eq!(vision_class(38), 1); // streams don't block sight as much as they block walking
        assert_eq!(move_class(38), 3);
    }
    #[test]
    fn costs() {
        assert_eq!(move_cost(Stance::Running, Terrain::Heavy), Some(3));
        assert_eq!(move_cost(Stance::Crawling, Terrain::Light), Some(3));
        assert_eq!(move_cost(Stance::Walking, Terrain::Medium), Some(4));
    }
    #[test]
    fn sight_ranges_match_help_table() {
        // standing average observer vs average-stealth target: standing 18, crawling 9, walking 21, running 35
        for (tgt, want) in [(0u8, 18), (1, 9), (2, 21), (3, 35)] { assert_eq!(sight_range(0, 1, tgt, 1), want.min(35)); }
        // walking/running/crawling observers: x70%, x40%, x30%
        assert_eq!(sight_range(2, 1, 0, 1), 12); assert_eq!(sight_range(3, 1, 3, 1), 14); assert_eq!(sight_range(1, 1, 3, 1), 10);
        // excellent stealth halves, poor stealth x1.5; vision caps at 35
        assert_eq!(sight_range(0, 1, 0, 2), 9); assert_eq!(sight_range(0, 1, 0, 0), 27); assert_eq!(sight_range(0, 2, 3, 0), 35);
    }
    #[test]
    fn line_of_sight() {
        let open = |_: i32, _: i32| 46u8; // plain ground
        assert!(can_see((10, 10), 0, 1, (10, 28), 0, 1, &open)); // 18 squares, light terrain: step cost 1 each
        assert!(!can_see((10, 10), 0, 1, (10, 29), 0, 1, &open));
        let wall = |_: i32, c: i32| if c == 15 { 22u8 } else { 46u8 }; // one heavy column costs 12
        assert!(!can_see((10, 10), 0, 1, (10, 28), 0, 1, &wall));
        assert!(can_see((10, 10), 0, 1, (10, 16), 0, 1, &wall)); // 6 squares + 11 extra for the heavy one = 17 <= 18
        assert!(can_see((10, 10), 0, 1, (10, 17), 0, 1, &wall)); // 7 + 11 = 18, exactly spent
        assert!(!can_see((10, 10), 0, 1, (10, 18), 0, 1, &wall)); // 8 + 11 = 19 > 18

    }
    #[test]
    fn packed_attrs_and_turn_mp() {
        assert_eq!(Attrs::from_packed(0xaa), Attrs { agility: 2, movement: 2, stealth: 2, vision: 2 });
        assert_eq!(Attrs::from_packed(0x69), Attrs { agility: 1, movement: 2, stealth: 2, vision: 1 });
        assert_eq!(turn_start_mp(2, 100, 0, &mut || 0), 30);
        assert_eq!(turn_start_mp(2, 100, 1, &mut || 5), 30 - 30 * 15 / 100); // one failed attempt, r = 15
        assert_eq!(turn_start_mp(0, 100, 3, &mut || 14), 4); // 10 -> 8 -> 6 -> 4 (r = 24%)
        assert_eq!(turn_start_mp(0, 100, 5, &mut || 14), 2); // floor of 2
        assert_eq!(return_turns(45, 1), 3);
    }
    #[test]
    fn measured_tiles() {
        assert_eq!(tile_terrain(46), Some(Terrain::Light)); // plain ground, most common tile
        assert_eq!(tile_terrain(22), Some(Terrain::Heavy));
        assert_eq!(tile_terrain(21), Some(Terrain::Medium));
        assert!(!tile_passable(41) && !tile_passable(100) && !tile_passable(101));
    }
    #[test]
    fn capture_matches_game_dialog() {
        // measured in the real game with the defender seen as one agility level lower (66%):
        // (move_prob + 66) / 2 -> 3 pts 38, 4-6 pts 43, 10-12 pts 53, 25+ pts 78
        for (mp, want) in [(3, 38), (4, 43), (6, 43), (7, 48), (10, 53), (12, 53), (13, 58), (16, 63), (19, 68), (22, 73), (25, 78), (99, 78)] {
            assert_eq!(capture_percent(mp, 100, 2, 1, 0), want, "{mp}"); // game showed 66% = attacker one level better
        }
    }
    #[test]
    fn agility_and_repeats() {
        assert_eq!(capture_percent(10, 100, 1, 1, 0), 45); // equal agility: (40+50)/2
        assert_eq!(capture_percent(10, 100, 0, 2, 0), 32); // (40+25)/2
        assert_eq!(capture_percent(25, 100, 2, 0, 0), 82); // (90+75)/2
        assert_eq!(capture_percent(10, 100, 1, 1, 1), 63); // 45*1.4
        assert_eq!(capture_percent(10, 100, 1, 1, 3), 99); // 45 -> 63 -> 88 -> 99 cap
    }
    #[test]
    fn discovery_reveals_blocker() {
        let flat = |_: i32, _: i32| 5u8; // light (vision class 1)
        assert_eq!(reveal_cells((0, 0), 3, (0, 10), &flat), vec![(0, 1), (0, 2), (0, 3)]);
        let heavy = |r: i32, c: i32| if (r, c) == (0, 2) { 20u8 } else { 5 }; // 20 = vision class 3, cost 12
        assert_eq!(reveal_cells((0, 0), 5, (0, 10), &heavy), vec![(0, 1), (0, 2)]);
    }
    #[test]
    fn flag_grab_rules() {
        assert_eq!(flag_marker(0), 15); assert_eq!(flag_marker(1), 5);
        assert!(grabs_flag(0, 5) && !grabs_flag(0, 15)); // side 0 wants side 1's flag (5)
        assert!(grabs_flag(1, 15) && !grabs_flag(1, 5));
        assert_eq!(flag_captured(1), FlagResult::Win);
        assert_eq!(flag_captured(3), FlagResult::MoreNeeded { remaining: 2 });
    }
    #[test]
    fn night_scales_the_vision_tables() {
        // measured in the original: night (20%) turns max ranges 35,10,24,15 into 7,2,4,3 and the sight percents 100,30,70,40 into 20,6,14,8
        assert_eq!([0u8, 1, 2, 3].map(|st| view_cap_pct(st, 1, 20)), [7, 2, 4, 3]);
        assert_eq!(view_cap_pct(0, 1, 100), 35);
        assert_eq!(sight_range_pct(0, 1, 3, 1, 20), 7);
    }
    #[test]
    fn scoring() {
        let s = score(&ScoreInput { uncovered_enemy_squares: 1000, hidden_own_squares: 500, found_enemy_flag: true,
            enemy_missed_my_flag: true, won: true, turns: 30, easy: false });
        assert_eq!(s, 30_000 + 800_000 + 200_000 + 100_000);
    }
}
