//! Turn verification. A turn is sent as the resulting turn file plus the list of actions the player took. The server
//! loads the previous turn file into the engine, replays the actions with a server-chosen seed and requires the result
//! to equal the submitted file, so a modified client cannot teleport, move extra squares, change stances for free,
//! win captures it did not roll, or touch the other side's people.
use ctf_formats::save::Core;
use ctf_rules::game::*;
use ctf_rules::*;

pub const PER_SIDE: usize = 24;
/// Settings-block byte holding the Prison option.
pub const PRISON_FLAG: usize = 0x36;
pub const TERRAIN_LEN: usize = (ROWS * COLS) as usize;
pub const MAX_ACTIONS: usize = 4000;

/// An engine game rebuilt from a turn file.
pub struct Loaded {
    pub game: Game,
    pub turn: u16,
    /// The people as the file has them, before the new mover's start-of-turn processing (only for turn files).
    pub pre_turn: Option<Vec<Person>>,
    /// Numbers for the mover's "You flag was captured!" notices at the start of this turn (turn files, rules >= 2).
    pub flag_notices: Vec<u32>,
    /// The file's cheat byte (settings +6); only read for local file loads (`opts` None), false otherwise.
    pub cheat: bool,
}

/// Build the engine state from a file's fields. `is_turn_file`: opening the file starts the other side's turn (prison
/// countdown, arrivals, movement points), exactly as the original does on load. `opts` replaces the options the file
/// itself carries - online games take them from the server. GATING: only when `opts` is None (a local file load) the
/// whole settings block is read (capture %, prison, flag captures, movement %, darkness, dusk/night, flag/people
/// visibility, cheat). With `Some(opts)` nothing but the flag-capture counters is taken from the file, exactly as
/// before, so a game already in progress replays identically.
pub fn load(core: &Core, terrain: Vec<u8>, is_turn_file: bool, opts: Option<Options>) -> Loaded { load_as(core, terrain, is_turn_file, opts, false) }
/// A local file (its options are its own); it has no word for the rule set, so the caller says whether the shareware's numbers apply.
pub fn load_local(core: &Core, terrain: Vec<u8>, is_turn_file: bool, shareware: bool) -> Loaded { load_as(core, terrain, is_turn_file, None, shareware) }
fn load_as(core: &Core, terrain: Vec<u8>, is_turn_file: bool, opts: Option<Options>, shareware: bool) -> Loaded {
    let u16at = |o: usize| u16::from_le_bytes([core.settings[o], core.settings[o + 1]]) as u32;
    let rd = |p: &[u8], o: usize| u16::from_le_bytes([p[o], p[o + 1]]) as i32;
    let mut persons = vec![];
    let counts = core.counts();
    for (side, &base) in [0usize, 24].iter().enumerate() {
        for k in 0..PER_SIDE {
            if k >= counts[side] {
                persons.push(Person { row: 500, col: 500, mp: 0, stance: 0, attrs: Attrs { agility: 0, movement: 0, stealth: 0, vision: 0 }, failed_attempts: 0, status: Status::Absent, home: (500, 500) });
                continue;
            }
            let r = &core.persons[base + k];
            let (row, col) = (rd(r, 0), rd(r, 2));
            let attrs = Attrs { movement: r[29].min(2), stealth: r[30].min(2), vision: r[31].min(2), agility: r[32].min(2) };
            let status = if r[24] != 0 { Status::Returning { turns: r[25] } }
                else if r[21] == 1 { if col < 500 { Status::Jailed } else { Status::Travelling { turns: r[23] } } }
                else { Status::Free };
            persons.push(Person { row, col, mp: r[14] as i32, stance: r[16].min(3), attrs, failed_attempts: r[22] as u32, status, home: (row, col) });
        }
    }
    let fl = |i: usize| (rd(&core.persons[i], 0), rd(&core.persons[i], 2));
    let (a, b) = (fl(48), fl(49));
    let flags = if a.1 <= b.1 { [a, b] } else { [b, a] };
    let opts_none = opts.is_none();
    let file_counts = opts.as_ref().map_or(true, |o| o.rules >= 2); // older online games keep resetting the counts from the options
    let st = &core.settings;
    let opts = opts.unwrap_or_else(|| {
        let vis = |o: usize| { let v = u16at(o) as i32; if v == 0 { 100 } else { v.clamp(1, 100) } };
        let caps = |o: usize| { let v = u16at(o); if (1..=99).contains(&v) { v } else { 1 } };
        let mv = |o: usize| { let v = u16at(o) as i32; if v == 0 { 100 } else { v.clamp(1, 1000) } };
        Options {
            capture_pct: [u16at(7).max(1), u16at(9).max(1)],
            prison: st[PRISON_FLAG] == 1,
            move_pct: [mv(38), mv(40)],
            flag_captures_needed: [caps(34), caps(36)],
            darkness: [st[32] != 0, st[33] != 0],
            vision_pct: [vis(50), vis(52)],
            // +55/+56 flag, +57/+58 people: blue first, then red
            flag_visible: [st[56] == 1, st[55] == 1],
            people_visible: [st[58] == 1, st[57] == 1],
            shareware,
            ..Options::default()
        }
    });
    let mut game = Game::new(terrain, persons, PER_SIDE, flags, opts);
    if file_counts {
        // settings block: captures still needed against side 0's / side 1's flag (+42/+44), captures not yet announced (+46/+48)
        for s in 0..2 { game.flag_remaining[s] = u16at(42 + 2 * s).clamp(1, 99); game.flag_hits[s] = u16at(46 + 2 * s).min(99) as u8; }
        if opts_none { for s in 0..2 { game.opts.flag_captures_needed[s] = game.opts.flag_captures_needed[s].max(game.flag_remaining[s]); } }
    }
    game.jails = [(core.mid[4] as i32, core.mid[2] as i32), (core.mid[5] as i32, core.mid[3] as i32)];
    // A turn file records the side that just played; the board belongs to the other side
    game.side = (core.info.side & 1) as u8;
    let mut pre_turn = None;
    let mut flag_notices = vec![];
    let mut turn = core.f0bf;
    if is_turn_file {
        pre_turn = Some(game.persons.clone());
        let mut r = Lcg(0x5eed);
        game.end_turn(&mut r);
        if game.side == 1 { turn += 1; }
        flag_notices = game.take_flag_notices();
    }
    Loaded { game, turn, pre_turn, flag_notices, cheat: opts_none && core.settings[6] != 0 }
}

/// Before rules version 6 a shareware game (`Options::shareware`) had exactly the shareware options (none of the customizing ones) and 8 people
/// a side with the shareware attributes; the layout file of a new game is checked for that. From 6 on any team and any options go with its numbers.
pub fn check_shareware_start(core: &Core, opts: &Options) -> Result<(), String> {
    if opts.rules >= 6 { return Ok(()); }
    let mut want = Options::shareware(); want.rules = opts.rules;
    if opts.encode() != want.encode() { return Err("a shareware game cannot use the customizing options".into()); }
    if core.counts() != [8, 8] { return Err("a shareware game has 8 people a side".into()); }
    for base in [0usize, 24] {
        for (k, &(ag, mv, st, vi)) in ctf_rules::game::SW_PEOPLE.iter().enumerate() {
            let r = &core.persons[base + k];
            if (r[32], r[29], r[30], r[31]) != (ag, mv, st, vi) { return Err(format!("person {} does not have the shareware attributes", base + k)); }
        }
    }
    Ok(())
}

/// The board of a file holds the shareware's teams: 8 people a side with its attributes, or 6 for the computer (side 0) on Easy.
pub fn has_shareware_people(core: &Core) -> bool {
    let counts = core.counts();
    (counts == [8, 8] || counts == [6, 8]) && [0usize, 1].iter().all(|&s| ctf_rules::game::SW_PEOPLE.iter().take(counts[s]).enumerate().all(|(k, &(ag, mv, st, vi))| {
        let r = &core.persons[24 * s + k]; (r[32], r[29], r[30], r[31]) == (ag, mv, st, vi) }))
}

/// What a player did during a turn, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Step { person: u8, dir: u8 },
    Stance { person: u8, stance: u8 },
    Capture { attacker: u8, defender: u8 },
}
const DIRS: [Dir; 8] = [Dir::N, Dir::NE, Dir::E, Dir::SE, Dir::S, Dir::SW, Dir::W, Dir::NW];
pub fn dir_index(d: Dir) -> u8 { DIRS.iter().position(|&x| x == d).unwrap() as u8 }

pub fn dir_of(i: u8) -> Dir { DIRS[i as usize % 8] }

pub fn encode_actions(a: &[Action]) -> Vec<u8> {
    let mut v = vec![];
    for x in a {
        match *x { Action::Step { person, dir } => v.extend([0, person, dir]), Action::Stance { person, stance } => v.extend([1, person, stance]), Action::Capture { attacker, defender } => v.extend([2, attacker, defender]) }
    }
    v
}
pub fn decode_actions(b: &[u8]) -> Result<Vec<Action>, String> {
    if b.len() % 3 != 0 || b.len() / 3 > MAX_ACTIONS { return Err("bad action list".into()); }
    b.chunks(3).map(|c| match c[0] {
        0 if c[2] < 8 => Ok(Action::Step { person: c[1], dir: c[2] }),
        1 if c[2] < 4 => Ok(Action::Stance { person: c[1], stance: c[2] }),
        2 => Ok(Action::Capture { attacker: c[1], defender: c[2] }),
        _ => Err("bad action".to_string()),
    }).collect()
}

/// The random seed of a turn: the server's for later turns, a hash of the opening layout for the first one.
pub fn seed_from_bytes(b: &[u8]) -> u32 { let mut h = 0x811c9dc5u32; for &x in b { h = (h ^ x as u32).wrapping_mul(16777619); } h }
/// The engine's generator for a turn with server seed `seed`.
pub fn turn_rng(seed: u32) -> Lcg { Lcg(seed ^ 0x9e37) }

/// Apply one action the way the client does. Anything the engine refuses is simply a no-op (the client sees the same).
pub fn apply(g: &mut Game, rng: &mut dyn Rng, a: Action) -> Result<(), String> {
    let side = g.side;
    match a {
        Action::Step { person, dir } => {
            let p = person as usize;
            if p >= g.persons.len() { return Err("no such person".into()); }
            g.step(p, DIRS[dir as usize]);
        }
        Action::Stance { person, stance } => {
            let p = person as usize;
            if p >= g.persons.len() || g.side_of(p) != side || g.persons[p].status != Status::Free { return Err("cannot change that stance".into()); }
            g.set_stance(p, stance);
        }
        Action::Capture { attacker, defender } => {
            let (a, d) = (attacker as usize, defender as usize);
            if a >= g.persons.len() || d >= g.persons.len() { return Err("no such person".into()); }
            if g.side_of(a) != side || g.side_of(d) == side || g.persons[a].status != Status::Free || g.persons[d].status != Status::Free { return Err("illegal capture".into()); }
            if cheb(g.persons[a].row, g.persons[a].col, g.persons[d].row, g.persons[d].col) != 1 { return Err("capture needs an adjacent opponent".into()); }
            g.capture(a, d, rng);
        }
    }
    Ok(())
}

/// Check a new turn file against the previous one. `prev` is the file the mover opened, `new` the file they send,
/// `actions` what they did, `seed` the server's seed for this turn.
pub fn verify_turn(prev: &Core, new: &Core, terrain: &[u8], opts: &Options, actions: &[Action], seed: u32) -> Result<Game, String> {
    if terrain.len() != TERRAIN_LEN { return Err("bad terrain".into()); }
    let mut a = load(prev, terrain.to_vec(), true, Some(opts.clone()));
    let mut rng = turn_rng(seed);
    let mover = a.game.side;
    if a.game.winner.is_some() { return Err("game is over".into()); }
    for (k, x) in actions.iter().enumerate() { apply(&mut a.game, &mut rng, *x).map_err(|e| format!("action {k}: {e}"))?; }
    compare(&a.game, new, terrain, opts, mover)?;
    Ok(a.game)
}

/// A turn that starts from a board the mover arranged (Placement option): `start` is that board as a turn file. With
/// `arrangement_only` (the opponent's move-less first turn) there is nothing to replay and `new` must be the arrangement.
pub fn verify_start(start: &Core, new: &Core, terrain: &[u8], opts: &Options, actions: &[Action], seed: u32, arrangement_only: bool) -> Result<Game, String> {
    if arrangement_only {
        if !actions.is_empty() { return Err("an arrangement turn has no moves".into()); }
        return Ok(load(new, terrain.to_vec(), false, Some(opts.clone())).game);
    }
    verify_turn(start, new, terrain, opts, actions, seed)
}

/// The submitted file must show exactly the replayed board.
fn compare(g: &Game, new: &Core, terrain: &[u8], opts: &Options, mover: u8) -> Result<(), String> {
    let n = load(new, terrain.to_vec(), false, Some(opts.clone())).game;
    if n.side != mover { return Err("the turn file does not pass the move to the other side".into()); }
    for i in 0..g.persons.len() {
        let (x, y) = (&g.persons[i], &n.persons[i]);
        let same = x.status == y.status && x.row == y.row && x.col == y.col && x.stance == y.stance && x.attrs == y.attrs && x.failed_attempts == y.failed_attempts;
        let mp_ok = g.side_of(i) != mover || x.mp == y.mp;
        if !same || !mp_ok { return Err(format!("person {i} does not match the replayed turn")); }
    }
    if g.flags != n.flags { return Err("flag position does not match".into()); }
    if g.jails != n.jails { return Err("jail position does not match".into()); }
    // a winning grab leaves 0 captures needed, but a turn file cannot hold 0 (the loader clamps to 1): compare the clamped count
    let rem = |r: [u32; 2]| if g.winner.is_some() { [r[0].max(1), r[1].max(1)] } else { r };
    if opts.rules >= 2 && (rem(g.flag_remaining) != n.flag_remaining || g.flag_hits != n.flag_hits) { return Err("flag capture counts do not match".into()); }
    Ok(())
}

/// Layout check for an arrangement file (a new game's opening layout or a placement turn): the mover's people on their
/// own half, on passable ground, one per square, flag on the own half; `prev` (if any) fixes everything else.
pub fn check_layout(core: &Core, terrain: &[u8], opts: &Options, side: u8, prev: Option<&Core>) -> Result<(), String> {
    if terrain.len() != TERRAIN_LEN { return Err("bad terrain".into()); }
    let g = load(core, terrain.to_vec(), false, Some(opts.clone())).game;
    let mut seen = std::collections::HashSet::new();
    for i in 0..g.persons.len() {
        let p = &g.persons[i];
        if p.status == Status::Absent { continue; }
        if g.side_of(i) as usize != side as usize && prev.is_some() { continue; }
        if !(0..ROWS).contains(&p.row) || !(0..COLS).contains(&p.col) || p.status != Status::Free { return Err(format!("person {i} is not on the field")); }
        if !g.on_side(g.side_of(i), p.col) { return Err(format!("person {i} is on the other half")); }
        let c = move_class(g.tile(p.row, p.col));
        if c == 0 || c > 3 { return Err(format!("person {i} stands on impassable ground")); }
        if !seen.insert((p.row, p.col)) { return Err("two people on one square".into()); }
    }
    for s in 0..2u8 {
        if prev.is_some() && s != side { continue; }
        let f = g.flags[s as usize];
        if !g.on_side(s, f.1) || !(0..ROWS).contains(&f.0) { return Err("flag outside its half".into()); }
        let c = move_class(g.tile(f.0, f.1));
        if c == 0 || c > 3 { return Err("flag on impassable ground".into()); }
    }
    if let Some(p) = prev {
        let o = load(p, terrain.to_vec(), false, Some(opts.clone())).game;
        for i in 0..g.persons.len() {
            let (x, y) = (&g.persons[i], &o.persons[i]);
            if x.attrs != y.attrs || x.status != y.status && g.side_of(i) != side { return Err(format!("person {i} was altered")); }
            if g.side_of(i) != side && (x.row, x.col) != (y.row, y.col) { return Err("the other side's people were moved".into()); }
        }
        if g.flags[1 - side as usize] != o.flags[1 - side as usize] { return Err("the other side's flag was moved".into()); }
    }
    Ok(())
}
