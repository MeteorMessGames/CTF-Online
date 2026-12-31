//! Deterministic game engine. Everything here is pure; the only
//! randomness comes in through the `Rng` trait so a server can replay a turn from a move list.
use crate::*;

pub const ROWS: i32 = 100;
pub const COLS: i32 = 200;

/// The game's rand(): Borland C `rand()` = LCG, 15 bits. Seed handling in the original is not decoded; the
/// server picks the seed so that both sides replay identically.
pub trait Rng { fn next(&mut self) -> i32; }
pub struct Lcg(pub u32);
impl Rng for Lcg {
    fn next(&mut self) -> i32 { self.0 = self.0.wrapping_mul(22695477).wrapping_add(1); ((self.0 >> 16) & 0x7fff) as i32 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Free,
    Prisoner,
    Returning { turns: u8 },
    /// A slot with nobody in it (a team smaller than 24 people, e.g. in scenarios).
    Absent,
    /// Prison mode: captured, parked at (500, 500) and on the way to the captor's jail (person field +23 counter).
    Travelling { turns: u8 },
    /// Prison mode: sitting in the captor's jail (person field +21 = 1) until a teammate walks into him.
    Jailed,
}

#[derive(Clone, Debug)]
pub struct Person {
    pub row: i32, pub col: i32,
    pub mp: i32,
    pub stance: u8,          // 0 stand, 1 crawl, 2 walk, 3 run
    pub attrs: Attrs,
    pub failed_attempts: u32, // times opponents failed to capture this person this turn
    pub status: Status,
    pub home: (i32, i32),    // where a captured person is returned to
}

/// Why a step onto the flag or a capture is refused (message 103).
pub const MUST_RUN: &str = "must be running to capture";

/// Rules version of the engine. An online game is stamped with this number when it is created and is played to the end under
/// exactly those rules, whatever newer client or server later opens it: a rule change that could alter the outcome of a move
/// already made must be gated on `opts.rules >= N` and ship together with a bump of this constant.
/// Version 1 = every game created before versions existed (no `rules=` key in the stored options).
/// Version 4: only a runner takes the flag, a capture needs the points its square costs (not always 3), nobody stays on his own flag, and a captor on a
/// shared square steps aside (all measured in the original).
/// Version 5: same rules; the client keeps every move of an online turn on the server (older programs, which do not, cannot open such a game).
/// Version 6: sight is cut at the dividing line before the rays are cast; this can change who is seen from a dark square, so both sides must agree on it.
pub const RULES_VERSION: u8 = 6;

#[derive(Clone, Debug)]
pub struct Options {
    /// Rules version this game is played under (see `RULES_VERSION`).
    pub rules: u8,
    pub capture_pct: [u32; 2],
    pub move_pct: [i32; 2],
    pub flag_captures_needed: [u32; 2],
    /// "Prison" game option (DS:0xF76B): captives walk to the captor's jail instead of back to the dividing line.
    pub prison: bool,
    /// "Dusk/Night" options, per side (index = side): the side's vision tables are scaled by this percent (100, 80, 60, 40, 20).
    pub vision_pct: [i32; 2],
    /// "Make opponent's flag visible" for each side: that side knows where the enemy flag is from the start.
    pub flag_visible: [bool; 2],
    /// "Make opponent's people visible" for each side: that side always sees the enemy people.
    pub people_visible: [bool; 2],
    /// "Darkness" for each side (the original sets DS:0xF755; its effect on sight is not decoded yet).
    pub darkness: [bool; 2],
    /// The shareware (v1.4) rule set: other movement costs, movement points, capture chance, sight and time out.
    pub shareware: bool,
}
/// The shareware (v1.4) team: 8 people a side with these attributes (agility, movement, stealth, vision; 0 poor, 1 average, 2 excellent), the same
/// for both sides, in person order.
pub const SW_PEOPLE: [(u8, u8, u8, u8); 8] = [(2, 2, 2, 2), (2, 0, 2, 1), (1, 1, 1, 1), (0, 0, 0, 0), (2, 1, 0, 1), (0, 1, 2, 1), (2, 2, 1, 1), (1, 2, 1, 0)];

impl Options {
    /// The options of a shareware game: the shareware has none of the customizing options, so everything but the rule set is the default.
    pub fn shareware() -> Options { Options { shareware: true, ..Options::default() } }
    /// Compact text form stored by the online server next to a game (`key=a,b;...`, per-side values in side order).
    pub fn encode(&self) -> String {
        let b = |v: [bool; 2]| format!("{},{}", v[0] as u8, v[1] as u8);
        format!("rules={};cap={},{};mov={},{};caps={},{};prison={};vis={},{};flag={};ppl={};dark={}", self.rules, self.capture_pct[0], self.capture_pct[1], self.move_pct[0], self.move_pct[1],
            self.flag_captures_needed[0], self.flag_captures_needed[1], self.prison as u8, self.vision_pct[0], self.vision_pct[1], b(self.flag_visible), b(self.people_visible), b(self.darkness)) + if self.shareware { ";sw=1" } else { "" }
    }
    /// Inverse of `encode`; missing or unreadable keys keep their defaults, so an empty string gives the default options.
    pub fn decode(text: &str) -> Options {
        // a stored string without `rules=` belongs to a game made before versions existed
        let mut o = Options { rules: 1, ..Options::default() };
        for part in text.split(';') {
            let Some((k, v)) = part.split_once('=') else { continue };
            let n: Vec<i64> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            let two = |n: &[i64]| if n.len() == 2 { Some([n[0], n[1]]) } else { None };
            match k {
                "rules" => if let Some(&a) = n.first() { o.rules = a.clamp(1, 255) as u8; },
                "cap" => if let Some(a) = two(&n) { o.capture_pct = [a[0].clamp(1, 1000) as u32, a[1].clamp(1, 1000) as u32]; },
                "mov" => if let Some(a) = two(&n) { o.move_pct = [a[0].clamp(1, 1000) as i32, a[1].clamp(1, 1000) as i32]; },
                "caps" => if let Some(a) = two(&n) { o.flag_captures_needed = [a[0].clamp(1, 99) as u32, a[1].clamp(1, 99) as u32]; },
                "prison" => if let Some(&a) = n.first() { o.prison = a != 0; },
                "sw" => if let Some(&a) = n.first() { o.shareware = a != 0; },
                "vis" => if let Some(a) = two(&n) { o.vision_pct = [a[0].clamp(1, 100) as i32, a[1].clamp(1, 100) as i32]; },
                "flag" => if let Some(a) = two(&n) { o.flag_visible = [a[0] != 0, a[1] != 0]; },
                "ppl" => if let Some(a) = two(&n) { o.people_visible = [a[0] != 0, a[1] != 0]; },
                "dark" => if let Some(a) = two(&n) { o.darkness = [a[0] != 0, a[1] != 0]; },
                _ => {}
            }
        }
        o
    }
}
impl Default for Options { fn default() -> Self { Options { rules: RULES_VERSION, capture_pct: [100, 100], move_pct: [100, 100], flag_captures_needed: [1, 1], prison: false, vision_pct: [100, 100], flag_visible: [false, false], people_visible: [false, false], darkness: [false, false], shareware: false } } }

#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Dir { N, NE, E, SE, S, SW, W, NW }
impl Dir {
    pub fn delta(self) -> (i32, i32) {
        match self { Dir::N => (-1, 0), Dir::NE => (-1, 1), Dir::E => (0, 1), Dir::SE => (1, 1), Dir::S => (1, 0), Dir::SW => (1, -1), Dir::W => (0, -1), Dir::NW => (-1, -1) }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Moved { person: usize, row: i32, col: i32, cost: i32 },
    Blocked { person: usize },
    NoPoints { person: usize },
    Captured { attacker: usize, defender: usize, percent: u32, return_turns: i32 },
    /// Prison mode: `rescuer` walked into jailed teammate `target`; every listed person (all jailed teammates and the
    /// rescuer himself) is now on the way back, with the number of turns it will take.
    Rescued { rescuer: usize, target: usize, returning: Vec<(usize, i32)> },
    CaptureFailed { attacker: usize, defender: usize, percent: u32 },
    FlagCaptured { side: u8, result: FlagResult },
    Won { side: u8 },
    TurnChanged { side: u8 },
    Illegal(&'static str),
}

#[derive(Clone)]
pub struct Game {
    pub terrain: Vec<u8>,          // true map, index col*ROWS + row
    pub persons: Vec<Person>,      // 0..n side 0, n..2n side 1
    pub per_side: usize,
    pub flags: [(i32, i32); 2],    // flag of side s (the one side 1-s must reach)
    pub flag_remaining: [u32; 2],  // captures still needed against side s's flag
    /// Captures of side s's flag whose "Your flag was captured" notice side s has not seen yet (DS:0xF763/0xF765, rules >= 2).
    pub flag_hits: [u8; 2],
    pub side: u8,
    pub opts: Options,
    pub winner: Option<u8>,
    /// The computer player's walker may step onto a square another person stands on (the original does not check).
    pub allow_stack: bool,
    /// Top-left corner (row, col) of the jail that holds side s's captives (DS:0xF595[s] row, 0xF599[s] col). The jail is
    /// `JAIL_COLS` x `JAIL_ROWS` squares. Only used when `opts.prison` is set.
    pub jails: [(i32, i32); 2],
    /// Rules >= 3: how many people of each side the placement made defenders (everybody who is not an attacker on the line); None for boards not built by the placement.
    pub placed_defenders: [Option<usize>; 2],
    /// People who arrived in a jail at the start of the current turn (the original shows "New arrival in your jail!").
    pub jail_arrivals: Vec<usize>,
    /// People who came back from capture at the start of the current turn (message 306, "Good news!"); display only.
    pub returned: Vec<usize>,
    /// jails_freed[s]: someone emptied the jail of side s since its owner last started a turn (message 149 for the owner).
    pub jails_freed: [bool; 2],
}

pub const JAIL_COLS: i32 = 6;
pub const JAIL_ROWS: i32 = 12;

/// Chebyshev distance, the game's routine at file 0x238A5.
pub fn cheb(r1: i32, c1: i32, r2: i32, c2: i32) -> i32 { (r1 - r2).abs().max((c1 - c2).abs()) }

/// Where a side's jail goes at game start (routine at file 0x20EC0): column 33 + rand()%33 (side 0) or 133 + rand()%33
/// (side 1), row 2 + rand()%85, tried again while closer than 15 squares (Chebyshev) to the side's own flag.
pub fn pick_jail(side: u8, own_flag: (i32, i32), rng: &mut dyn Rng) -> (i32, i32) {
    let base = if side == 0 { 33 } else { 133 };
    loop {
        let col = base + rng.next() % 33;
        let row = rng.next() % 85 + 2;
        if cheb(row, col, own_flag.0, own_flag.1) >= 15 { return (row, col); }
    }
}

/// Turn-start movement points exactly as the original computes them (file 0x1B307, byte arithmetic): L2 = base * move% / 100 (16-bit),
/// points = low byte of L2; then for each failed-attempt count (a SIGNED byte: 128+ means none) rand()%15+10 percent of L2 is
/// subtracted (byte wrap) and the result raised to 2 when it is below 2 (signed compare).
pub fn exact_turn_mp(movement_attr: u8, move_pct: i32, failed_attempts: u32, rolls: &mut dyn FnMut() -> i32) -> i32 { exact_turn_mp_rs(false, movement_attr, move_pct, failed_attempts, rolls) }
pub fn exact_turn_mp_rs(sw: bool, movement_attr: u8, move_pct: i32, failed_attempts: u32, rolls: &mut dyn FnMut() -> i32) -> i32 {
    let l2 = (base_speed_rs(sw, movement_attr) * move_pct / 100) as i16;
    let mut mp = l2 as u8;
    let mut fa = failed_attempts as u8 as i8;
    while fa > 0 {
        let r = (rolls() % 15 + 10) as i16;
        let sub = ((l2 as i32 * r as i32) / 100) as u8;
        mp = mp.wrapping_sub(sub);
        if (mp as i8) < 2 { mp = 2; }
        fa -= 1;
    }
    mp as i32
}

/// Distance a captured person must travel back: columns to the dividing line (the game passes 99 = 0x63).
pub fn line_distance(col: i32) -> i32 { (col - 99).abs() }

impl Game {
    /// Observed in the original: the stored counter is the announced turns + 1; the person is moved off the map (500, 500).
    fn send_to_prison(&mut self, p: usize, announced_turns: i32) {
        let pr = &mut self.persons[p];
        pr.status = Status::Returning { turns: (announced_turns + 1) as u8 };
        pr.row = 500; pr.col = 500;
    }
    pub fn new(terrain: Vec<u8>, persons: Vec<Person>, per_side: usize, flags: [(i32, i32); 2], opts: Options) -> Game {
        let flag_remaining = opts.flag_captures_needed;
        Game { terrain, persons, per_side, flags, flag_remaining, flag_hits: [0; 2], side: 0, opts, winner: None, allow_stack: false, jails: [(0, 0); 2], placed_defenders: [None; 2], jail_arrivals: vec![], returned: vec![], jails_freed: [false; 2] }
    }
    pub fn tile(&self, r: i32, c: i32) -> u8 { if (0..ROWS).contains(&r) && (0..COLS).contains(&c) { self.terrain[(c * ROWS + r) as usize] } else { 100 } }
    pub fn side_of(&self, p: usize) -> u8 { (p / self.per_side).min(1) as u8 }
    pub fn person_at(&self, r: i32, c: i32) -> Option<usize> {
        self.persons.iter().position(|p| matches!(p.status, Status::Free | Status::Jailed) && p.row == r && p.col == c)
    }
    /// Which half of the field a column belongs to (the white line is at the middle column).
    pub fn on_side(&self, side: u8, col: i32) -> bool { if side == 0 { col < COLS / 2 } else { col >= COLS / 2 } }

    /// Change a person's stance (original routine 0x11227): costs one movement point when the stance really changes, and does
    /// nothing at all without points. Returns whether it changed.
    pub fn set_stance(&mut self, p: usize, st: u8) -> bool {
        let v2 = self.opts.rules >= 2;
        let pr = &mut self.persons[p];
        // 0x11227 returns at once for a person parked off the map (column > 0xC6)
        if v2 && pr.col > 0xc6 { return false; }
        if pr.stance == st || pr.mp <= 0 || st > 3 { return false; }
        pr.mp -= 1; pr.stance = st;
        true
    }

    /// The computer player's end-of-walk stand-up (rules >= 2; file 0x1FB7B): it adds one point and then calls 0x11227, so
    /// a stance change is free (even at 0 points) and standing up needs no points of its own. Returns whether it changed.
    pub fn computer_stand(&mut self, p: usize) -> bool {
        if self.opts.rules < 2 || self.persons[p].stance == 0 || self.persons[p].col > 0xc6 { return false; }
        self.persons[p].mp += 1;
        self.set_stance(p, 0)
    }

    /// Move one square. Cost = step_cost(stance, class of destination).
    pub fn step(&mut self, p: usize, d: Dir) -> Event {
        if self.winner.is_some() { return Event::Illegal("game over"); }
        if self.side_of(p) != self.side || self.persons[p].status != Status::Free { return Event::Illegal("not your free person"); }
        let (dr, dc) = d.delta();
        let (nr, nc) = (self.persons[p].row + dr, self.persons[p].col + dc);
        let t = self.tile(nr, nc);
        let class = move_class(t);
        if self.opts.prison {
            if let Some(t) = self.person_at(nr, nc) {
                if self.persons[t].status == Status::Jailed && self.side_of(t) == self.side && !self.on_side(self.side, nc) {
                    if self.opts.rules >= 2 {
                        // Original (file 0xF93B): the rescue needs the same movement points as the step itself; a standing
                        // person must first break into a run (needs more than 1 point, costs 1). Refused: nothing is spent.
                        let standing = self.persons[p].stance == 0;
                        let cost = step_cost_rs(self.opts.shareware, if standing { 3 } else { self.persons[p].stance }, class.clamp(1, 3)) as i32;
                        if self.persons[p].mp < cost + standing as i32 || (standing && self.persons[p].mp <= 1) { return Event::NoPoints { person: p }; }
                        // observed live: a standing rescuer leaves the board as a runner with 0 points
                        if standing { self.persons[p].stance = 3; }
                    }
                    return self.rescue(p, t);
                }
            }
        }
        // Squares already holding a person: before rules version 2 they were always blocked.
        let mut stacked = false;
        if !self.allow_stack {
            let occupants: Vec<usize> = (0..self.persons.len()).filter(|&i| i != p && matches!(self.persons[i].status, Status::Free | Status::Jailed) && self.persons[i].row == nr && self.persons[i].col == nc).collect();
            if !occupants.is_empty() {
                // Original (file 0x1DD27): a free foe on the mover's own half opens the capture dialog; anything else (a
                // teammate, a jailed foe in the own jail, a foe on its own half) can be walked onto.
                let capturable = occupants.iter().any(|&o| self.side_of(o) != self.side && self.persons[o].status == Status::Free && self.on_side(self.side, nc));
                if self.opts.rules < 2 || capturable { return Event::Blocked { person: p }; }
                stacked = true;
            }
        }
        if class == 0 || class > 3 { return Event::Blocked { person: p }; }
        // a standing person breaks into a run first (measured on the original: stance 0 -> 3, one extra point)
        let standing = self.persons[p].stance == 0;
        let cost = step_cost_rs(self.opts.shareware, if standing { 3 } else { self.persons[p].stance }, class) as i32;
        if self.persons[p].mp < cost + standing as i32 { return Event::NoPoints { person: p }; }
        // rules >= 4: the flag is only taken running, otherwise the step is refused and nothing is spent; the own flag is passed like an occupied square
        if self.opts.rules >= 4 {
            if (nr, nc) == self.flags[1 - self.side as usize] && !standing && self.persons[p].stance != 3 { return Event::Illegal(MUST_RUN); }
            stacked |= (nr, nc) == self.flags[self.side as usize];
        }
        if stacked && !self.can_leave_again(p, nr, nc, if standing { 3 } else { self.persons[p].stance }, self.persons[p].mp - standing as i32 - cost) {
            return Event::Illegal("Not enough movement points to move off of the person you want to move on top of.");
        }
        if standing { self.set_stance(p, 3); }
        let pr = &mut self.persons[p];
        pr.mp -= cost; pr.row = nr; pr.col = nc;
        let ev = Event::Moved { person: p, row: nr, col: nc, cost };
        let enemy = 1 - self.side;
        if (nr, nc) == self.flags[enemy as usize] { return self.grab_flag(p); }
        ev
    }

    /// Original gate (file 0x238EA) for stepping onto an occupied square: after the step the mover must still afford to leave
    /// again, either onto the cheapest free neighbour of the new square or back onto the square he came from.
    fn can_leave_again(&self, p: usize, nr: i32, nc: i32, stance: u8, left: i32) -> bool {
        let cost_of = |r: i32, c: i32| -> i32 { let k = move_class(self.tile(r, c)); if k == 0 || k > 3 { 99 } else { step_cost_rs(self.opts.shareware, stance, k) as i32 } };
        let mut best = 99;
        for (dr, dc) in [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)] {
            let (r, c) = (nr + dr, nc + dc);
            if (r, c) == (self.persons[p].row, self.persons[p].col) { continue; }
            if self.person_at(r, c).is_some() || self.flags.contains(&(r, c)) { continue; }
            best = best.min(cost_of(r, c));
        }
        // (rules >= 4: from a shared square there is no way back)
        best <= left || !(self.opts.rules >= 4 && self.stacked(p)) && cost_of(self.persons[p].row, self.persons[p].col) <= left
    }

    /// Whether another person stands on `p`'s square (the original's stacked state, DS:0x100D: the person must move off before anything else works).
    /// Rules >= 4: the own flag's square counts as well.
    pub fn stacked(&self, p: usize) -> bool {
        let me = &self.persons[p];
        if self.opts.rules >= 4 && (me.row, me.col) == self.flags[self.side_of(p) as usize] { return true; }
        (0..self.persons.len()).any(|o| o != p && matches!(self.persons[o].status, Status::Free | Status::Jailed) && self.persons[o].row == me.row && self.persons[o].col == me.col)
    }

    /// File 0x238EA on a stacked person: after paying `cost` for a change to `stance` (movement stance the step is made in), can he still afford the cheapest step to a
    /// neighbouring square that holds no person (and no flag)? Without that the stance change is refused (message 414).
    pub fn can_step_off(&self, p: usize, stance: u8, left: i32) -> bool {
        let me = &self.persons[p];
        let mut best = 99;
        for (dr, dc) in [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)] {
            let (r, c) = (me.row + dr, me.col + dc);
            if self.person_at(r, c).is_some() || self.flags.contains(&(r, c)) { continue; }
            let k = move_class(self.tile(r, c));
            if k == 0 || k > 3 { continue; }
            best = best.min(step_cost_rs(self.opts.shareware, stance, k) as i32);
        }
        best <= left
    }

    fn grab_flag(&mut self, p: usize) -> Event {
        let enemy = (1 - self.side) as usize;
        let res = flag_captured(self.flag_remaining[enemy]);
        if self.opts.rules >= 2 { self.flag_hits[enemy] = self.flag_hits[enemy].saturating_add(1); } // file 0x22C73: times-captured++ before the counter drops
        self.flag_remaining[enemy] = self.flag_remaining[enemy].saturating_sub(1);
        match res {
            FlagResult::Win => { self.winner = Some(self.side); }
            FlagResult::MoreNeeded { .. } => {
                self.persons[p].mp = 0;
                let turns = return_turns_rs(self.opts.shareware, line_distance(self.persons[p].col), self.persons[p].attrs.movement);
                self.send_to_prison(p, turns);
            }
        }
        Event::FlagCaptured { side: self.side, result: res }
    }

    /// Start of the current side's turn (file 0x1B621): one "You flag was captured!" notice per pending capture. Each
    /// notice takes one off the pending count and shows `still needed + pending left`. Returns those numbers in order.
    /// Rules >= 2 only; the caller shows them (the computer's side never sees them and keeps its count).
    pub fn take_flag_notices(&mut self) -> Vec<u32> {
        let s = self.side as usize;
        let mut out = vec![];
        if self.opts.rules < 2 { return out; }
        while self.flag_hits[s] > 0 { self.flag_hits[s] -= 1; out.push(self.flag_remaining[s] + self.flag_hits[s] as u32); }
        out
    }

    /// Chance (percent) the game would show for this attacker/defender pair right now.
    pub fn capture_chance(&self, a: usize, d: usize) -> u32 {
        let (at, df) = (&self.persons[a], &self.persons[d]);
        capture_percent_rs(self.opts.shareware, at.mp.max(0) as u32, self.opts.capture_pct[self.side as usize], at.attrs.agility as u32, df.attrs.agility as u32, df.failed_attempts)
    }

    /// The points `a` needs left to try a capture of `d`: what running onto his square costs (rules >= 4); older rules always ask 3.
    pub fn capture_need(&self, a: usize, d: usize) -> i32 {
        if self.opts.rules < 4 { return 3; }
        let stance = if self.persons[a].stance == 0 { 3 } else { self.persons[a].stance };
        step_cost_rs(self.opts.shareware, stance, move_class(self.tile(self.persons[d].row, self.persons[d].col)).clamp(1, 3)) as i32
    }

    pub fn capture(&mut self, a: usize, d: usize, rng: &mut dyn Rng) -> Event {
        if self.side_of(a) != self.side || self.side_of(d) == self.side { return Event::Illegal("bad pair"); }
        let (at, df) = (&self.persons[a], &self.persons[d]);
        if at.stance != 3 { return Event::Illegal(MUST_RUN); }
        if at.mp < self.capture_need(a, d) { return Event::Illegal("no movement points left"); }
        if df.status != Status::Free { return Event::Illegal("already a prisoner"); }
        if !self.on_side(self.side, df.col) { return Event::Illegal("can't capture on enemy side"); }
        if (at.row - df.row).abs().max((at.col - df.col).abs()) != 1 { return Event::Illegal("not adjacent"); }
        let percent = self.capture_chance(a, d);
        // Both outcomes end the attacker's movement (success: file 0x1E1AF zeroes MP; failure: MP = 0 too).
        self.persons[a].mp = 0;
        let hit = rng.next() % 100 < percent as i32;
        self.step_aside_after_capture(a, (self.persons[d].row, self.persons[d].col));
        if hit {
            let turns = if self.opts.prison {
                // File 0x1E2A8..: counter = Chebyshev distance to the captor's jail / base speed + 1 (no extra +1).
                let (jr, jc) = self.jails[self.side as usize];
                let t = return_turns_rs(self.opts.shareware, cheb(self.persons[d].row, self.persons[d].col, jr, jc), self.persons[d].attrs.movement);
                let pr = &mut self.persons[d];
                pr.status = Status::Travelling { turns: t as u8 };
                pr.row = 500; pr.col = 500;
                t
            } else {
                let turns = return_turns_rs(self.opts.shareware, line_distance(self.persons[d].col), self.persons[d].attrs.movement);
                self.send_to_prison(d, turns);
                turns
            };
            Event::Captured { attacker: a, defender: d, percent, return_turns: turns }
        } else {
            self.persons[d].failed_attempts += 1;
            Event::CaptureFailed { attacker: a, defender: d, percent }
        }
    }

    /// A captor who stands on somebody else's square is moved off it after the try, won or lost (full game file 0x1F16F + 0x23658, shareware v1.4
    /// 0x1C5F7 + 0x1C6B1): to the first free square around the victim, looking from the captor's own direction one step clockwise, one
    /// counter-clockwise, two clockwise ...; with none free the same around the squares next to the victim towards the dividing line.
    /// Checked against the running shareware. The full game has it from rules version 4 on (measured there too).
    fn step_aside_after_capture(&mut self, a: usize, victim: (i32, i32)) {
        if !self.opts.shareware && self.opts.rules < 4 { return; }
        let at = (self.persons[a].row, self.persons[a].col);
        if !self.stacked(a) { return; }
        const AROUND: [(i32, i32); 8] = [(-1, -1), (-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1), (0, -1)]; // (row, col), clockwise from the top left
        let from = ((at.0 - victim.0).signum(), (at.1 - victim.1).signum());
        let Some(k0) = AROUND.iter().position(|&d| d == from) else { return };
        for back in 0..20 {
            let col = victim.1 + if self.side == 1 { -back } else { back };
            for k in [1usize, 7, 2, 6, 3, 5, 4] {
                let (dr, dc) = AROUND[(k0 + k) % 8];
                let (r, c) = (victim.0 + dr, col + dc);
                if !(1..=98).contains(&r) || !(1..=198).contains(&c) || self.person_at(r, c).is_some() || self.flags.contains(&(r, c)) { continue; }
                if !(1..=3).contains(&move_class(self.tile(r, c))) { continue; }
                self.persons[a].row = r; self.persons[a].col = c;
                return;
            }
        }
    }

    /// Prison rescue (file 0x1DAD0 + 0x1D8A6): the mover walks into a jailed teammate on the enemy half. Every jailed
    /// teammate and the rescuer himself leave for the dividing line: counter = |col - 99| / (speed * move% / 100) + 1.
    fn rescue(&mut self, rescuer: usize, target: usize) -> Event {
        let side = self.side as usize;
        let n = self.per_side;
        let mut list = vec![target];
        for i in side * n..(side + 1) * n { if i != target && i != rescuer && self.persons[i].status == Status::Jailed { list.push(i); } }
        list.push(rescuer);
        let mut returning = vec![];
        self.jails_freed[1 - side] = true;
        for i in list {
            let pr = &mut self.persons[i];
            let speed = (base_speed_rs(self.opts.shareware, pr.attrs.movement) * self.opts.move_pct[side] / 100).max(1);
            let turns = (pr.col - 99).abs() / speed + 1;
            pr.status = Status::Returning { turns: turns as u8 };
            // the original parks rescued people at (600, 600) (file 0x1D8A6); captures and flag grabs use (500, 500)
            let park = if self.opts.rules >= 2 { 600 } else { 500 };
            pr.row = park; pr.col = park; pr.mp = 0;
            returning.push((i, turns));
        }
        Event::Rescued { rescuer, target, returning }
    }

    /// Start-of-turn movement points for `side` (used when a turn file is opened: the original recomputes them on load).
    pub fn refill_mp(&mut self, side: u8, rng: &mut dyn Rng) {
        let n = self.per_side;
        for i in side as usize * n..(side as usize + 1) * n {
            let p = &mut self.persons[i];
            let mp = if p.status == Status::Free { turn_start_mp(p.attrs.movement, self.opts.move_pct[side as usize], p.failed_attempts, &mut || rng.next()) } else { 0 };
            p.mp = mp.max(0);
            p.failed_attempts = 0;
        }
    }

    /// Hand the board to the other side and refill its movement points.
    pub fn end_turn(&mut self, rng: &mut dyn Rng) -> Event {
        self.returned.clear();
        if self.opts.rules >= 2 { return self.end_turn_v2(rng); }
        self.side = 1 - self.side;
        let side = self.side as usize;
        let n = self.per_side;
        // Prison mode (file 0x1EC60): captives of the other side on their way to this side's jail count down and are put in
        // the first free square of the jail (scanning rows, then columns) when the counter reaches 0.
        self.prison_arrivals(side);
        let mut arrivals = vec![];
        for i in side * n..(side + 1) * n {
            let p = &mut self.persons[i];
            let mut arrived = false;
            if let Status::Returning { turns } = p.status {
                if turns <= 1 { p.status = Status::Free; arrived = true; } else { p.status = Status::Returning { turns: turns - 1 }; }
            }
            if arrived { arrivals.push(i); self.returned.push(i); }
            let mp = if p.status == Status::Free { turn_start_mp(p.attrs.movement, self.opts.move_pct[side], p.failed_attempts, &mut || rng.next()) } else { 0 };
            p.mp = mp.max(0);
            p.failed_attempts = 0;
        }
        // Arrivals appear on the dividing line (col 99 for side 0, col 100 for side 1) at a random free row.
        let col = if side == 0 { 99 } else { 100 };
        for i in arrivals {
            for _ in 0..200 {
                let row = rng.next() % ROWS;
                if move_class(self.tile(row, col)) != 0 && move_class(self.tile(row, col)) <= 3 && self.person_at(row, col).is_none() {
                    self.persons[i].row = row; self.persons[i].col = col; break;
                }
            }
        }
        Event::TurnChanged { side: self.side }
    }

    /// Prison mode (file 0x1EC60): see `end_turn`.
    fn prison_arrivals(&mut self, side: usize) {
        let n = self.per_side;
        self.jail_arrivals.clear();
        if self.opts.prison {
            let other = 1 - side;
            let (jr, jc) = self.jails[side];
            for i in other * n..(other + 1) * n {
                if let Status::Travelling { turns } = self.persons[i].status {
                    if turns > 1 { self.persons[i].status = Status::Travelling { turns: turns - 1 }; continue; }
                    'scan: for dr in 0..JAIL_ROWS { for dc in 0..JAIL_COLS {
                        let (r, c) = (jr + dr, jc + dc);
                        let taken = if self.opts.rules >= 2 { self.jail_square_marked(r, c, other) } else { self.person_at(r, c).is_some() };
                        if !taken {
                            let pr = &mut self.persons[i];
                            pr.status = Status::Jailed; pr.row = r; pr.col = c; pr.mp = 0;
                            self.jail_arrivals.push(i);
                            break 'scan;
                        }
                    } }
                }
            }
        }
    }

    /// Rules >= 2 turn start, in the original's order (file 0x1B307): (a) `return_arrivals` 0x1ED71, (b) jail arrivals 0x1EC60
    /// (no rolls), (c) the movement-point loop over the side's people in slot order.
    fn end_turn_v2(&mut self, rng: &mut dyn Rng) -> Event {
        self.side = 1 - self.side;
        let side = self.side as usize;
        let n = self.per_side;
        // (a) one rand() per arriving person: row = 10 + rand()%80 on the dividing line (column 99 for side 0, 100 for side 1), then the
        // column steps into the person's own half while the square is occupied (grid marker < 0x14; terrain is not checked).
        for i in side * n..(side + 1) * n {
            let Status::Returning { turns } = self.persons[i].status else { continue };
            if turns > 1 { self.persons[i].status = Status::Returning { turns: turns - 1 }; continue; }
            self.returned.push(i);
            let row = 10 + rng.next() % 80;
            let (mut col, step) = if side == 1 { (100, 1) } else { (99, -1) };
            while (0..COLS).contains(&col) && self.square_occupied(row, col) { col += step; }
            let pr = &mut self.persons[i];
            pr.status = Status::Free; pr.row = row; pr.col = col.clamp(0, COLS - 1); pr.stance = 0;
        }
        // (b)
        self.prison_arrivals(side);
        // (c)
        for i in side * n..(side + 1) * n {
            let p = &mut self.persons[i];
            p.mp = if p.status == Status::Free { exact_turn_mp_rs(self.opts.shareware, p.attrs.movement, self.opts.move_pct[side], p.failed_attempts, &mut || rng.next()) } else { 0 };
            p.failed_attempts = 0;
        }
        Event::TurnChanged { side: self.side }
    }

    /// Is the square taken in the original's visible grid (a person or a flag stands there)?
    fn square_occupied(&self, r: i32, c: i32) -> bool { self.person_at(r, c).is_some() || self.flags.contains(&(r, c)) }


    /// Jail arrival (file 0x1EC60) tests the visible grid, which at that moment still holds the view of the side that just
    /// ended its turn (`viewer`): its own people (and its captives) are always marked, the other side's people only when the
    /// viewer sees them. An unseen enemy standing on a jail square does not block (measured in the original: the arrival stacks on him).
    fn jail_square_marked(&self, r: i32, c: i32, viewer: usize) -> bool {
        let n = self.per_side;
        (0..self.persons.len()).any(|i| { let p = &self.persons[i]; matches!(p.status, Status::Free | Status::Jailed) && p.row == r && p.col == c && (p.status == Status::Jailed || self.side_of(i) as usize == viewer || (viewer * n..(viewer + 1) * n).any(|o| self.persons[o].status == Status::Free && self.visible_persons(o).contains(&i))) })
    }

    /// The enemy people this person sees (the original's f_278f6 + f_28179).
    /// Rules version >= 3: the box prefilter and the "target square uncovered" test are applied (`known`, if given, says whether a square
    /// is uncovered in BOTH sides' views; None = assume so), and the "people visible" option does not make anybody seen (it only changes
    /// the drawing, see `drawn_persons`). Older rules: the simplified test, where that option returned every enemy.
    pub fn visible_persons_known(&self, observer: usize, known: Option<&dyn Fn(i32, i32) -> bool>) -> Vec<usize> {
        let o = &self.persons[observer];
        let me = self.side_of(observer) as usize;
        let enemy = 1 - me as u8;
        let pct = self.opts.vision_pct[me];
        let v3 = self.opts.rules >= 3;
        let all = !v3 && self.opts.people_visible[me];
        let yes = |_: i32, _: i32| true;
        let known: &dyn Fn(i32, i32) -> bool = known.unwrap_or(&yes);
        (0..self.persons.len()).filter(|&i| self.side_of(i) == enemy && self.persons[i].status == Status::Free)
            .filter(|&i| { let t = &self.persons[i];
                if all { return true; }
                if v3 { can_see_boxed_rs(self.opts.shareware, (o.row, o.col), o.stance, o.attrs.vision, (t.row, t.col), t.stance, t.attrs.stealth, pct, 35, &|r, c| self.tile(r, c), known) }
                else { can_see_pct_rs(self.opts.shareware, (o.row, o.col), o.stance, o.attrs.vision, (t.row, t.col), t.stance, t.attrs.stealth, pct, &|r, c| self.tile(r, c)) } })
            .collect()
    }

    /// Squares of the map this person can see (for fog-of-war), using the sight rules.
    pub fn visible_persons(&self, observer: usize) -> Vec<usize> { self.visible_persons_known(observer, None) }

    /// Is the person `mover` logged as seen by the opponent (original f_258ed, rules version >= 3)? Seen when it stands within 2 squares of
    /// the opponent's flag, or when a free enemy passes the box and either sees it (f_28179, mirrored: the ENEMY's vision and stance
    /// tables) or is within 2 squares of a mover that is running. `known` as in `visible_persons_known`.
    pub fn mover_seen_by_enemy(&self, mover: usize, known: Option<&dyn Fn(i32, i32) -> bool>) -> bool {
        let m = &self.persons[mover];
        let side = self.side_of(mover) as usize;
        let enemy = 1 - side;
        let f = self.flags[enemy];
        if (m.row - f.0).abs() <= 2 && (m.col - f.1).abs() <= 2 { return true; }
        let yes = |_: i32, _: i32| true;
        let known: &dyn Fn(i32, i32) -> bool = known.unwrap_or(&yes);
        let pct = self.opts.vision_pct[enemy];
        (enemy * self.per_side..(enemy + 1) * self.per_side).any(|o| {
            let e = &self.persons[o];
            if e.status != Status::Free { return false; }
            if !sight_box_rs(self.opts.shareware, e.stance, e.attrs.vision, pct, 36, m.row - e.row, m.col - e.col) { return false; }
            can_see_boxed_rs(self.opts.shareware, (e.row, e.col), e.stance, e.attrs.vision, (m.row, m.col), m.stance, m.attrs.stealth, pct, 36, &|r, c| self.tile(r, c), known)
                || ((m.row - e.row).abs() <= 2 && (m.col - e.col).abs() <= 2 && m.stance == 3)
        })
    }

    /// The enemy people the opponent's side is SHOWN for `viewer`: the ones its people see, plus every free enemy when the "make
    /// opponent's people visible" option is on for the viewer (rules version >= 3; the original only draws them, nobody is "seen").
    pub fn drawn_persons(&self, viewer: usize, seen: &[usize]) -> Vec<usize> {
        let mut v = seen.to_vec();
        if self.opts.rules >= 3 && self.opts.people_visible[viewer] {
            for i in 0..self.persons.len() { if self.side_of(i) as usize != viewer && self.persons[i].status == Status::Free && !v.contains(&i) { v.push(i); } }
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn mk(a: Attrs) -> Person { Person { row: 5, col: 5, mp: 30, stance: 3, attrs: a, failed_attempts: 0, status: Status::Free, home: (0, 0) } }
    fn world() -> Game {
        let mut t = vec![46u8; (ROWS * COLS) as usize]; // 46 = light terrain
        t[(6 * ROWS + 5) as usize] = 41; // wall at row 5 col 6?? (index col*ROWS+row)
        let a = Attrs { agility: 1, movement: 2, stealth: 1, vision: 1 };
        let mut ps = vec![mk(a), mk(a)];
        ps[1].col = 150; ps[1].row = 5;
        Game::new(t, ps, 1, [(5, 3), (5, 150)], Options::default())
    }
    #[test]
    fn options_round_trip() {
        let o = Options { shareware: true, rules: 1, capture_pct: [120, 80], move_pct: [90, 110], flag_captures_needed: [2, 3], prison: true, vision_pct: [60, 20], flag_visible: [true, false], people_visible: [false, true], darkness: [true, true] };
        assert_eq!(Options::decode(&o.encode()).encode(), o.encode());
        // a stored string from before versions existed means rules version 1, whatever the current version is
        assert_eq!(Options::decode("cap=100,100").rules, 1);
        assert_eq!(Options::decode(&Options::default().encode()).rules, RULES_VERSION);
        assert_eq!(Options::decode("rules=2").rules, 2);
    }
    #[test]
    fn walk_and_block() {
        let mut g = world();
        assert_eq!(g.step(0, Dir::S), Event::Moved { person: 0, row: 6, col: 5, cost: 1 });
        assert_eq!(g.step(0, Dir::N), Event::Moved { person: 0, row: 5, col: 5, cost: 1 });
        assert_eq!(g.step(0, Dir::E), Event::Blocked { person: 0 }); // wall at col 6 row 5
        g.persons[0].mp = 0;
        assert_eq!(g.step(0, Dir::N), Event::NoPoints { person: 0 });
    }
    #[test]
    fn flag_win_and_turns() {
        let mut g = world();
        g.flags[1] = (5, 4); g.persons[0].col = 3;
        assert_eq!(g.step(0, Dir::E), Event::FlagCaptured { side: 0, result: FlagResult::Win });
        assert_eq!(g.winner, Some(0));
    }
    /// Recorded in the running shareware v1.4: a defender ran onto a team mate's square (73, 43), captured the person at (72, 43) and ended at (73, 42).
    #[test]
    fn captor_on_a_shared_square_steps_aside() {
        let at = Attrs { agility: 1, movement: 1, stealth: 1, vision: 1 };
        for (opts, want) in [(Options::shareware(), (73, 42)), (Options { rules: 3, ..Options::default() }, (73, 43)), (Options::default(), (73, 42))] {
            for roll in [0, 99] {   // won and lost
                let put = |r: i32, c: i32| Person { row: r, col: c, ..mk(at) };
                let persons = vec![put(73, 43), put(73, 43), put(72, 43), put(90, 150)];
                let mut g = Game::new(vec![46; (ROWS * COLS) as usize], persons, 2, [(5, 5), (5, 190)], opts.clone());
                struct Roll(i32); impl Rng for Roll { fn next(&mut self) -> i32 { self.0 } }
                let ev = g.capture(1, 2, &mut Roll(roll));
                assert!(if roll == 0 { matches!(ev, Event::Captured { .. }) } else { matches!(ev, Event::CaptureFailed { .. }) });
                assert_eq!((g.persons[1].row, g.persons[1].col), want, "shareware {} roll {roll}", opts.shareware);
                assert_eq!((g.persons[0].row, g.persons[0].col), (73, 43));
            }
        }
    }
    #[test]
    fn prison_counter_matches_original() {
        // Original: capture announces 4 turns; the stored counter is 5; the captor's side then sees 4,3,2,1 and the
        // person is back (on the line, full MP) at the start of the 5th turn.
        let mut g = world();
        g.persons[1].col = 37; g.persons[1].row = 15; g.persons[1].attrs.movement = 1;
        g.persons[0].col = 36; g.persons[0].row = 15; g.persons[0].mp = 60; g.persons[0].stance = 3;
        g.opts.capture_pct = [200, 100];
        let mut r = Lcg(5);
        let mut ev = g.capture(0, 1, &mut r);
        while matches!(ev, Event::CaptureFailed { .. }) { g.persons[0].mp = 60; ev = g.capture(0, 1, &mut r); }
        assert_eq!(ev, Event::Captured { attacker: 0, defender: 1, percent: 99, return_turns: 4 });
        assert_eq!(g.persons[1].status, Status::Returning { turns: 5 });
        let mut seen = vec![];
        for _ in 0..5 { g.end_turn(&mut r); g.end_turn(&mut r); // back to the captured person's owner... 
            seen.push(g.persons[1].status); }
        assert_eq!(seen[..4], [Status::Returning { turns: 4 }, Status::Returning { turns: 3 }, Status::Returning { turns: 2 }, Status::Returning { turns: 1 }]);
        assert_eq!(seen[4], Status::Free);
        assert_eq!(g.persons[1].col, 100);
        assert_eq!(g.persons[1].mp, 20);
    }
    #[test]
    fn capture_flow_and_prison() {
        let mut g = world();
        g.persons[1].row = 5; g.persons[1].col = 100; g.persons[0].col = 99; // adjacent, on side 0's half? col 100 is the line
        g.persons[1].col = 98; g.persons[0].col = 97; g.persons[0].mp = 30;
        let mut r = Lcg(1);
        assert_eq!(g.capture_chance(0, 1), 70); // (90 + 50) / 2
        let _ = g.capture(0, 1, &mut r);
        g.persons[0].stance = 0;
        assert_eq!(g.capture(0, 1, &mut r), Event::Illegal("must be running to capture"));
    }
    #[test]
    fn prison_mode_capture_jail_and_rescue() {
        let mut g = world();
        g.opts.prison = true;
        g.opts.capture_pct = [200, 100];
        g.jails = [(40, 60), (40, 160)];
        // side 0 captures side 1's person at col 98 (own half): jail of side 0 is at row 40, col 60.
        g.persons[1].col = 98; g.persons[1].row = 20; g.persons[1].attrs.movement = 1; // speed 20
        g.persons[0].col = 97; g.persons[0].row = 20; g.persons[0].mp = 60; g.persons[0].stance = 3;
        let mut r = Lcg(5);
        let mut ev = g.capture(0, 1, &mut r);
        while matches!(ev, Event::CaptureFailed { .. }) { g.persons[0].mp = 60; ev = g.capture(0, 1, &mut r); }
        // Chebyshev((20,98),(40,60)) = 38 -> 38/20 + 1 = 2; the counter is not increased again.
        assert_eq!(ev, Event::Captured { attacker: 0, defender: 1, percent: 99, return_turns: 2 });
        assert_eq!(g.persons[1].status, Status::Travelling { turns: 2 });
        assert_eq!((g.persons[1].row, g.persons[1].col), (500, 500));
        g.end_turn(&mut r); // side 1 to move: nothing happens to the captive
        assert_eq!(g.persons[1].status, Status::Travelling { turns: 2 });
        g.end_turn(&mut r); // side 0's turn starts: counter 2 -> 1
        assert_eq!(g.persons[1].status, Status::Travelling { turns: 1 });
        g.end_turn(&mut r); g.end_turn(&mut r); // counter reaches 0: jailed in the first free square
        assert_eq!(g.persons[1].status, Status::Jailed);
        assert_eq!((g.persons[1].row, g.persons[1].col), (40, 60));
        assert_eq!(g.jail_arrivals, vec![1]);
        // A teammate of the prisoner (side 1) walks into him: side 1 must be on the enemy half (col < 100).
        let a = Attrs { agility: 1, movement: 1, stealth: 1, vision: 1 };
        g.persons.push(Person { row: 41, col: 60, mp: 20, stance: 3, attrs: a, failed_attempts: 0, status: Status::Free, home: (0, 0) });
        g.per_side = 1; // persons: [side0, side1(jailed)]; use a 2-per-side layout instead
        let mut g2 = world();
        g2.opts.prison = true; g2.jails = [(40, 60), (40, 160)];
        g2.persons = vec![g.persons[0].clone(), g.persons[0].clone(), g.persons[1].clone(), g.persons[2].clone()];
        g2.per_side = 2;
        g2.persons[0].col = 5; g2.persons[1].col = 6;
        g2.side = 1;
        // jailed prisoner is person 2, rescuer person 3 stands next to him
        assert_eq!(g2.person_at(40, 60), Some(2));
        let ev = g2.step(3, Dir::N);
        match ev { Event::Rescued { rescuer: 3, target: 2, ref returning } => {
            // |60 - 99| / (20 * 100 / 100) + 1 = 2 for the prisoner (movement 1), rescuer likewise
            assert_eq!(returning, &vec![(2, 2), (3, 2)]);
        } other => panic!("{other:?}") }
        assert_eq!(g2.persons[2].status, Status::Returning { turns: 2 });
        assert_eq!(g2.persons[3].status, Status::Returning { turns: 2 });
    }

    #[test]
    fn jail_arrival_ignores_people_the_viewer_cannot_see() {
        // the arrival tests the visible grid, which still holds the view of the side that just moved (measured: its own people block, e.g. a marker it left;
        // modelled: a person of the captor that the other side cannot see leaves no marker and does not block)
        for (rules, expect_col) in [(2u8, 60), (1u8, 61)] {
            let mut g = world();
            g.opts.prison = true; g.opts.rules = rules; g.jails = [(40, 60), (40, 160)];
            let a = g.persons[0].attrs;
            let mk = |row, col, status| Person { row, col, mp: 0, stance: 3, attrs: a, failed_attempts: 0, status, home: (0, 0) };
            g.persons = vec![mk(5, 5, Status::Free), mk(40, 60, Status::Free), mk(500, 500, Status::Travelling { turns: 1 }), mk(150, 150, Status::Free)];
            g.per_side = 2; g.side = 1;
            let mut r = Lcg(3);
            g.end_turn(&mut r);
            assert_eq!(g.persons[2].status, Status::Jailed);
            assert_eq!((g.persons[2].row, g.persons[2].col), (40, expect_col));
        }
    }

    #[test]
    fn jail_position_rule() {
        let mut r = Lcg(9);
        for side in 0..2u8 {
            let flag = if side == 0 { (30, 40) } else { (30, 150) };
            for _ in 0..200 {
                let (row, col) = pick_jail(side, flag, &mut r);
                assert!((2..87).contains(&row));
                let base = if side == 0 { 33 } else { 133 };
                assert!((base..base + 33).contains(&col));
                assert!(cheb(row, col, flag.0, flag.1) >= 15);
            }
        }
    }

    // ---- rules version 2: findings measured on the original (DOSBox Staging, file 0xF93B / 0x1DD27 / 0x238EA) ----
    fn two_v_two(rules: u8) -> Game {
        let t = vec![46u8; (ROWS * COLS) as usize];
        let a = Attrs { agility: 1, movement: 1, stealth: 1, vision: 1 };
        let mut ps: Vec<Person> = (0..4).map(|_| mk(a)).collect();
        ps[0].row = 1; ps[0].col = 1; ps[1].row = 2; ps[1].col = 1;          // side 0, far away
        ps[2].row = 40; ps[2].col = 60; ps[2].status = Status::Jailed;       // side 1 prisoner on the enemy half
        ps[3].row = 41; ps[3].col = 60;                                      // side 1 rescuer, one square south
        let mut g = Game::new(t, ps, 2, [(5, 3), (5, 150)], Options { rules, prison: true, ..Default::default() });
        g.side = 1; g.jails = [(40, 60), (40, 160)];
        g
    }
    #[test]
    fn rescue_needs_movement_points_v2() {
        // terrain under the prisoner is light here (46): a runner needs 1 point, a standing person 2, crawler 3, walker 2
        for (mp, stance, ok) in [(0, 3, false), (1, 3, true), (0, 0, false), (1, 0, false), (2, 0, true), (2, 2, true), (1, 2, false), (3, 1, true), (2, 1, false)] {
            let mut g = two_v_two(2);
            g.persons[3].mp = mp; g.persons[3].stance = stance;
            let ev = g.step(3, Dir::N);
            if ok { assert!(matches!(ev, Event::Rescued { .. }), "mp {mp} stance {stance}: {ev:?}"); assert_eq!(g.persons[3].mp, 0); }
            else {
                assert_eq!(ev, Event::NoPoints { person: 3 }, "mp {mp} stance {stance}");
                // refused: nothing is spent, a standing person stays standing, the prisoner stays jailed
                assert_eq!((g.persons[3].mp, g.persons[3].stance), (mp, stance));
                assert_eq!(g.persons[2].status, Status::Jailed);
            }
        }
        // measured: heavy terrain under the prisoner, run needs 3 (mp 2 refused, 3 works); standing needs 4 (3 refused, 4 works)
        for (mp, stance, ok) in [(2, 3, false), (3, 3, true), (3, 0, false), (4, 0, true)] {
            let mut g = two_v_two(2);
            g.persons[3].row = 40; g.persons[3].col = 61; // west of the prisoner, but make the prisoner's square heavy
            g.terrain[(60 * ROWS + 40) as usize] = 22;
            g.persons[3].mp = mp; g.persons[3].stance = stance;
            let ev = g.step(3, Dir::W);
            assert_eq!(matches!(ev, Event::Rescued { .. }), ok, "mp {mp} stance {stance}: {ev:?}");
            if ok { assert_eq!((g.persons[3].mp, g.persons[3].stance), (0, 3)); }
        }
    }
    #[test]
    fn rescue_without_points_still_works_in_v1() {
        let mut g = two_v_two(1);
        g.persons[3].mp = 0; g.persons[3].stance = 0;
        assert!(matches!(g.step(3, Dir::N), Event::Rescued { .. }));
        assert_eq!((g.persons[3].row, g.persons[3].col), (500, 500));
    }
    #[test]
    fn rescued_people_are_parked_at_600_in_v2() {
        let mut g = two_v_two(2);
        g.persons[3].mp = 10;
        assert!(matches!(g.step(3, Dir::N), Event::Rescued { .. }));
        for i in [2, 3] { assert_eq!((g.persons[i].row, g.persons[i].col), (600, 600)); assert!(matches!(g.persons[i].status, Status::Returning { .. })); }
    }
    fn mates(rules: u8) -> Game {
        let mut g = world();
        g.opts.rules = rules;
        let a = g.persons[0].attrs;
        g.persons.push(mk(a)); g.persons.push(mk(a)); g.per_side = 2;
        // side 0: persons 0 and 1; side 1: 2 and 3 (far away)
        g.persons[0].row = 20; g.persons[0].col = 20; g.persons[1].row = 20; g.persons[1].col = 21;
        g.persons[2].row = 5; g.persons[2].col = 150; g.persons[3].row = 6; g.persons[3].col = 150;
        g
    }
    #[test]
    fn flag_only_for_a_runner_v4() {
        for (rules, stance, taken) in [(3, 2, true), (3, 1, true), (4, 2, false), (4, 1, false), (4, 3, true), (4, 0, true)] {
            let mut g = mates(rules);
            g.persons[0].col = 129; g.flags[1] = (20, 130); g.persons[0].stance = stance; g.persons[0].mp = 20;
            let ev = g.step(0, Dir::E);
            assert_eq!(matches!(ev, Event::FlagCaptured { .. }), taken, "rules {rules} stance {stance}: {ev:?}");
            if !taken { assert_eq!(ev, Event::Illegal(MUST_RUN)); assert_eq!((g.persons[0].col, g.persons[0].mp, g.persons[0].stance), (129, 20, stance)); }
        }
    }
    #[test]
    fn nobody_stays_on_his_own_flag_v4() {
        for rules in [3, 4] {
            let mut g = mates(rules);
            g.persons[1].row = 60; g.flags[0] = (20, 21); g.persons[0].mp = 1;
            // one point: enough to get there, not to leave again
            let ev = g.step(0, Dir::E);
            assert_eq!(matches!(ev, Event::Moved { .. }), rules < 4, "{ev:?}");
            if rules == 4 { assert!(matches!(ev, Event::Illegal(_))); assert_eq!((g.persons[0].col, g.persons[0].mp), (20, 1)); }
            g.persons[0].col = 20; g.persons[0].mp = 5;
            assert!(matches!(g.step(0, Dir::E), Event::Moved { .. }));
            assert_eq!(g.stacked(0), rules == 4);
            assert!(matches!(g.step(0, Dir::E), Event::Moved { .. }));
            assert!(!g.stacked(0));
        }
    }
    #[test]
    fn capture_costs_what_the_square_costs_v4() {
        for (rules, tile, mp, ok) in [(3, 46, 2, false), (3, 46, 3, true), (4, 46, 0, false), (4, 46, 1, true), (4, 22, 2, false), (4, 22, 3, true)] {
            let mut g = mates(rules);
            g.persons[1].row = 60; g.persons[2].row = 20; g.persons[2].col = 21; g.persons[0].mp = mp; g.persons[0].stance = 3;
            g.terrain[(21 * ROWS + 20) as usize] = tile;
            let ev = g.capture(0, 2, &mut Lcg(5));
            assert_eq!(matches!(ev, Event::Captured { .. } | Event::CaptureFailed { .. }), ok, "rules {rules} tile {tile} mp {mp}: {ev:?}");
            assert_eq!((g.persons[0].row, g.persons[0].col), (20, 20)); // nobody shares his square: he stays
        }
    }
    #[test]
    fn a_captor_on_a_shared_square_steps_aside_v4() {
        for rules in [3, 4] {
            let mut g = mates(rules);
            g.persons[1].col = 20; g.persons[2].row = 20; g.persons[2].col = 19; g.persons[0].mp = 9; g.persons[0].stance = 3;
            assert!(!matches!(g.capture(0, 2, &mut Lcg(5)), Event::Illegal(_)));
            assert_eq!(g.stacked(0), rules < 4);
            if rules == 4 { assert_eq!((g.persons[0].row, g.persons[0].col), (21, 20)); } // as measured in the original (40,141 -> 41,141 beside a victim at 40,140)
        }
    }
    #[test]
    fn stepping_onto_a_teammate() {
        let mut g = mates(1);
        assert_eq!(g.step(0, Dir::E), Event::Blocked { person: 0 }); // before version 2 an occupied square is always blocked
        let mut g = mates(2);
        assert_eq!(g.step(0, Dir::E), Event::Moved { person: 0, row: 20, col: 21, cost: 1 });
        assert_eq!((g.persons[0].row, g.persons[0].col), (g.persons[1].row, g.persons[1].col));
        assert_eq!(g.persons[0].mp, 29);
        // and off again
        assert_eq!(g.step(0, Dir::W), Event::Moved { person: 0, row: 20, col: 20, cost: 1 });
        // a free foe on the mover's own half is a capture, not a step
        let mut g = mates(2);
        g.persons[2].row = 20; g.persons[2].col = 21; g.persons.swap(1, 2); // person 1 is now the foe? keep sides: rebuild below
        let mut g = mates(2);
        g.persons[1].row = 5; g.persons[1].col = 150; // park teammate away
        g.persons[2].row = 20; g.persons[2].col = 21;
        assert_eq!(g.step(0, Dir::E), Event::Blocked { person: 0 });
        // a foe standing on its own half (col >= 100 for side 0) can be walked onto
        g.persons[0].col = 129; g.persons[2].col = 130; g.persons[0].row = 20; g.persons[2].row = 20;
        assert!(matches!(g.step(0, Dir::E), Event::Moved { .. }));
    }
    #[test]
    fn leaving_again_gate_v2() {
        // heavy terrain (class 3) everywhere except the one square the mover comes from: onto the teammate costs 3 as a runner
        let mut g = mates(2);
        for v in g.terrain.iter_mut() { *v = 22; }
        for (r, c) in [(20, 20)] { g.terrain[(c * ROWS + r) as usize] = 46; }
        // neighbours of the teammate's square cost 3 each, the square left behind costs 1: leaving again needs 1 point
        g.persons[0].mp = 3; // after the step 0 points left: refused
        assert_eq!(g.step(0, Dir::E), Event::Illegal("Not enough movement points to move off of the person you want to move on top of."));
        assert_eq!((g.persons[0].col, g.persons[0].mp), (20, 3));
        g.persons[0].mp = 4; // 1 left: can step back (cost 1)
        assert!(matches!(g.step(0, Dir::E), Event::Moved { .. }));
        assert_eq!(g.persons[0].mp, 1);
        // nowhere cheap to go back to: needs the full 3
        let mut g = mates(2);
        for v in g.terrain.iter_mut() { *v = 22; }
        g.persons[0].mp = 5;
        assert!(matches!(g.step(0, Dir::E), Event::Illegal(_))); // 2 left < 3
        g.persons[0].mp = 6;
        assert!(matches!(g.step(0, Dir::E), Event::Moved { .. }));
    }

    // ---- rules version 3: the sight box, the uncovered-square gate and the people-visible option (original f_278f6 / f_258ed / f_28179) ----
    /// side 0 person 0 and side 1 person 1 on open ground; `obs` is person 1 (the observer), `tgt` person 0.
    fn sight_world(rules: u8, pct1: i32, obs: (i32, i32, u8, u8), tgt: (i32, i32, u8, u8)) -> Game {
        let t = vec![46u8; (ROWS * COLS) as usize];
        let mk = |r: i32, c: i32, st: u8, vis: u8, stl: u8| Person { row: r, col: c, mp: 30, stance: st, attrs: Attrs { agility: 1, movement: 2, stealth: stl, vision: vis }, failed_attempts: 0, status: Status::Free, home: (0, 0) };
        let ps = vec![mk(tgt.0, tgt.1, tgt.2, 1, tgt.3), mk(obs.0, obs.1, obs.2, obs.3, 1)];
        let mut o = Options::default(); o.rules = rules; o.vision_pct = [100, pct1];
        Game::new(t, ps, 1, [(5, 3), (5, 190)], o)
    }
    #[test]
    fn sight_box_hides_the_adjacent_square_at_night() {
        // observer crawling, poor vision, Night 20%: T = 10*20/100 = 2, L = 3*50/100 = 1, so only the observer's own square is inside the box
        let (obs, tgt) = ((55, 161, 1, 0), (54, 162, 3, 1));
        assert_eq!(sight_world(2, 20, obs, tgt).visible_persons(1), vec![0], "rules 2 keeps the adjacent shortcut");
        assert_eq!(sight_world(3, 20, obs, tgt).visible_persons(1), Vec::<usize>::new());
        // the same pair at 100% sees the neighbour
        assert_eq!(sight_world(3, 100, obs, tgt).visible_persons(1), vec![0]);
    }
    #[test]
    fn sight_box_hides_a_target_at_exactly_the_cap_for_poor_vision() {
        // Dusk 40%, standing, poor vision: T = 14, L = 15*50/100 = 7 (strict), the sight cap is 7. A poor-stealth runner 7 columns away: old rules see it
        let (obs, tgt) = ((60, 161, 0, 0), (61, 168, 3, 0));
        assert_eq!(sight_world(2, 40, obs, tgt).visible_persons(1), vec![0]);
        assert_eq!(sight_world(3, 40, obs, tgt).visible_persons(1), Vec::<usize>::new());
        // one column closer is inside the box
        assert_eq!(sight_world(3, 40, (60, 161, 0, 0), (61, 167, 3, 0)).visible_persons(1), vec![0]);
        // average vision at 100% (T = 35, L = 36 -> 35): unchanged
        assert_eq!(sight_world(3, 100, (60, 161, 0, 1), (61, 175, 3, 0)).visible_persons(1), vec![0]);
    }
    #[test]
    fn unexplored_target_square_is_not_seen_but_adjacent_is() {
        let g = sight_world(3, 100, (60, 161, 0, 1), (60, 170, 3, 1));
        assert_eq!(g.visible_persons_known(1, Some(&|_, _| false)), Vec::<usize>::new());
        assert_eq!(g.visible_persons_known(1, Some(&|_, _| true)), vec![0]);
        let g = sight_world(3, 100, (60, 161, 0, 1), (60, 162, 3, 1));
        assert_eq!(g.visible_persons_known(1, Some(&|_, _| false)), vec![0], "adjacent squares skip the gate");
        // rules 2 ignores the gate
        let g = sight_world(2, 100, (60, 161, 0, 1), (60, 170, 3, 1));
        assert_eq!(g.visible_persons_known(1, Some(&|_, _| false)), vec![0]);
    }
    #[test]
    fn people_visible_only_draws_in_v3() {
        let (obs, tgt) = ((60, 161, 2, 1), (60, 120, 0, 1));
        let mut g = sight_world(3, 100, obs, tgt); g.opts.people_visible = [false, true];
        assert!(g.visible_persons(1).is_empty(), "far enemy is not seen");
        assert_eq!(g.drawn_persons(1, &g.visible_persons(1)), vec![0], "but drawn");
        assert!(g.drawn_persons(0, &[]).is_empty(), "the option belongs to side 1");
        let mut g = sight_world(2, 100, obs, tgt); g.opts.people_visible = [false, true];
        assert_eq!(g.visible_persons(1), vec![0], "rules 2: seen");
    }
    #[test]
    fn stacked_person_must_afford_a_step_off() {
        let mut g = two_v_two(3);
        let (r, c) = (g.persons[0].row, g.persons[0].col);
        assert!(!g.stacked(0));
        g.persons[1].row = r; g.persons[1].col = c;
        assert!(g.stacked(0) && g.stacked(1));
        let cheapest = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)].iter().filter(|&&(dr, dc)| g.person_at(r + dr, c + dc).is_none()).map(|&(dr, dc)| { let k = move_class(g.tile(r + dr, c + dc)); if k == 0 || k > 3 { 99 } else { step_cost(3, k) as i32 } }).min().unwrap();
        assert!(g.can_step_off(0, 3, cheapest) && !g.can_step_off(0, 3, cheapest - 1));
    }
    #[test]
    fn mover_seen_flag_shortcut_and_running_shortcut() {
        // mover = person 0 (side 0) near the enemy flag (side 1's flag is at (5,190))
        let mut g = sight_world(3, 100, (60, 161, 2, 1), (5, 188, 0, 1));
        assert!(g.mover_seen_by_enemy(0, None), "within 2 of the opponent's flag");
        g.persons[0].row = 20; g.persons[0].col = 120;
        assert!(!g.mover_seen_by_enemy(0, None), "far away");
        // an observer crawling, poor vision at 100%: L = 5; a heavy square between it and a runner 2 squares away blocks sight, but the runner is logged anyway
        let heavy = (0..=100u8).find(|&i| vision_class(i) == 3).unwrap();
        let mut g = sight_world(3, 100, (60, 161, 1, 0), (60, 163, 3, 1));
        g.terrain[(162 * ROWS + 60) as usize] = heavy;
        assert!(g.mover_seen_by_enemy(0, None), "running within 2");
        g.persons[0].stance = 0;
        assert!(!g.mover_seen_by_enemy(0, None), "standing: only the sight test counts, and the heavy square blocks it");
        // the box comes first: Night 20% (L = 1) hides even a runner 2 squares away
        let mut g = sight_world(3, 20, (60, 161, 1, 0), (60, 163, 3, 1)); g.opts.vision_pct = [20, 20];
        assert!(!g.mover_seen_by_enemy(0, None));
    }
}
