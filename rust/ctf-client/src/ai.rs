//! Computer opponent. NOT the original's code: an own player that obeys the same
//! rules and sees only what its side has uncovered. The eight names and their rough characters come from the game's list.
use super::*;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashSet};

pub struct Persona { pub name: &'static str, pub defenders: usize, stance: u8, capture_min: u32, jitter: i32 }
/// `defenders` (of 13) and Tortoise's crawling come from watching the original open a game against each opponent; the
/// capture minimums and Lee's jitter are guesses.
pub const PERSONAS: [Persona; 8] = [
    Persona { name: "Wildman", defenders: 0, stance: 3, capture_min: 1, jitter: 12 },
    Persona { name: "Stonewall", defenders: 12, stance: 3, capture_min: 40, jitter: 0 },
    Persona { name: "Tortoise", defenders: 7, stance: 1, capture_min: 50, jitter: 0 },
    Persona { name: "Patton", defenders: 3, stance: 3, capture_min: 25, jitter: 0 },
    Persona { name: "Tripwire", defenders: 8, stance: 3, capture_min: 35, jitter: 0 },
    Persona { name: "McClellan", defenders: 7, stance: 3, capture_min: 60, jitter: 0 },
    Persona { name: "Grant", defenders: 7, stance: 3, capture_min: 30, jitter: 0 },
    Persona { name: "Lee", defenders: 5, stance: 3, capture_min: 20, jitter: 25 },
];

/// The shareware's one opponent runs as this entry (what the recorded v1.4 turns were compared with); with rules >= 3 the entry only names it.
pub const SHAREWARE_PERSONA: usize = 1;

pub struct Ai { pub side: usize, pub persona: usize, pub defenders: usize, pub(crate) defender: Vec<bool>, pub(crate) sector: Vec<Option<usize>>, pub(crate) goal: Vec<Option<(i32, i32)>>, pub(crate) exploring: Vec<bool>, pub(crate) announced: bool, last: Vec<(i32, i32)>, /** extras mode 0x62: heading for a jailed team mate (prison games) */ pub(crate) rescue: Vec<bool>, /** TEAM.35 / TEAM.36: attackers / defenders as the original counts them (None until the first prison turn) */ pub(crate) teams: Option<(i32, i32)>, /** this turn: rand() divisor of the rescue picks (DS bp-0x12) and jailed team mates (bp-0x10) */ pub(crate) rate: i32, pub(crate) jailed: i32, pub(crate) dmode: Vec<u8>, pub(crate) dgoal: Vec<Option<(i32, i32)>> }
impl Ai { pub fn is_defender(&self, i: usize) -> bool { self.defender.get(i).copied().unwrap_or(false) } pub fn new(side: usize, persona: usize, defenders: usize) -> Ai { Ai { side, persona, defenders, defender: vec![], sector: vec![None; 2 * PER_SIDE], goal: vec![None; 2 * PER_SIDE], exploring: vec![false; 2 * PER_SIDE], announced: false, last: vec![(-1, -1); 2 * PER_SIDE], rescue: vec![false; 2 * PER_SIDE], teams: None, rate: 1, jailed: 0, dmode: vec![0x63; 2 * PER_SIDE], dgoal: vec![None; 2 * PER_SIDE] } } }

/// Percentage of the computer team that attacks, per opponent (original: Wildman 100, Stonewall 15, Tortoise 50, Patton 80, Tripwire 40,
/// McClellan 30, Grant 50; Lee draws 15 + rand % 70 at set-up). Rules version 3 and later.
pub const ATTACK_PCT: [i32; 7] = [100, 15, 50, 80, 40, 30, 50];

/// How many of a side's `size` people defend. Rules < 3: the fixed table measured on 13-person teams (Lee's share drawn at random).
/// Rules >= 3: attackers = max(1, size * pct / 100), defenders = the rest, for any team size.
pub fn defenders_for(persona: usize, rng: &mut Lcg, size: usize, rules: u8) -> usize {
    if persona == 7 { let pct = (rng.next() % 70 + 15) as usize; return size - (size * pct / 100).max(1); }
    if rules >= 3 { return size - (size as i32 * ATTACK_PCT[persona] / 100).max(1) as usize; }
    PERSONAS[persona].defenders.min(size)
}


/// The original's walker (file 0x21D12 with 0x2381D / 0x22183): the three compass directions to try, best first, for a goal that is
/// `dx` columns and `dy` rows away. Straight along an axis when one distance is more than three times the other, else diagonal.
pub fn walk_keys(dx: i32, dy: i32) -> [Dir; 3] {
    use Dir::*;
    let (sx, sy, ax, ay) = (if dx < 0 { -1 } else { 1 }, if dy < 0 { -1 } else { 1 }, dx.abs(), dy.abs());
    let diag = |sx: i32, sy: i32| match (sx, sy) { (1, 1) => [SE, E, S], (1, -1) => [NE, N, E], (-1, 1) => [SW, W, S], _ => [NW, W, N] };
    if ax == 0 { return if sy == 1 { [S, SW, SE] } else { [N, NW, NE] }; }
    if ay == 0 { return if sx == 1 { [E, NE, SE] } else { [W, NW, SW] }; }
    if ax == ay { return diag(sx, sy); }
    if ax > ay {
        if ax / ay > 3 { return match (sx, sy) { (1, 1) => [E, SE, NE], (1, _) => [E, NE, SE], (_, 1) => [W, SW, NW], _ => [W, NW, SW] }; }
        return diag(sx, sy);
    }
    if ay / ax > 3 { return match (sy, sx) { (1, 1) => [S, SE, SW], (1, _) => [S, SW, SE], (_, 1) => [N, NE, NW], _ => [N, NW, NE] }; }
    diag(sx, sy)
}

/// Goal square inside enemy-half sector `sc` (16 sectors of 25x25; routine 0x20263): +5, +12 or +19 from the sector corner,
/// depending on where the person stands relative to it.
pub fn sector_goal(sc: usize, side: usize, pos: (i32, i32)) -> (i32, i32) {
    let (rb, cb) = ((sc as i32 / 4) * 25, (if side == 1 { 0 } else { 100 }) + (sc as i32 % 4) * 25);
    let pick = |v: i32, base: i32| if v < base + 3 { base + 5 } else if v < base + 21 { base + 12 } else { base + 19 };
    (pick(pos.0, rb), pick(pos.1, cb))
}

/// What the computer player remembers of the opponent's people, as the original keeps it in each person's record:
/// `seen` = P.4/P.6 (where an own person last saw it), `q` = P.8/P.10 (the "question mark" square), `vis` = P.12 (in view now).
#[derive(Default, Clone)]
pub struct AiMem { /** key code of each person's last recorded move (P.26) */ pub head: Vec<u16>, pub fresh: bool, pub side: Option<usize>, pub seen: Vec<Option<(i32, i32)>>, pub q: Vec<Option<(i32, i32)>>, pub vis: Vec<bool> }

const INF: u32 = u32::MAX;
fn idx(r: i32, c: i32) -> usize { (c * ROWS + r) as usize }
fn dir_of(dr: i32, dc: i32) -> Dir { match (dr, dc) { (-1, 0) => Dir::N, (-1, 1) => Dir::NE, (0, 1) => Dir::E, (1, 1) => Dir::SE, (1, 0) => Dir::S, (1, -1) => Dir::SW, (0, -1) => Dir::W, _ => Dir::NW } }

struct Search { dist: Vec<u32>, prev: Vec<u32> }

impl App {
    /// Cost of entering a cell as the AI's side believes it: true terrain where uncovered, else a medium guess.
    fn ai_class(&self, r: i32, c: i32) -> u8 {
        if !(0..ROWS).contains(&r) || !(0..COLS).contains(&c) { return 0; }
        if self.ai_known(self.side(), r, c) { let k = move_class(self.g.tile(r, c)); if (1..=3).contains(&k) { k } else { 0 } } else { 2 }
    }

    fn ai_search(&self, from: (i32, i32), blocked: &HashSet<usize>) -> Search {
        let mut dist = vec![INF; (ROWS * COLS) as usize];
        let mut prev = vec![u32::MAX; (ROWS * COLS) as usize];
        let mut heap = BinaryHeap::new();
        dist[idx(from.0, from.1)] = 0; heap.push(Reverse((0u32, idx(from.0, from.1))));
        while let Some(Reverse((d, i))) = heap.pop() {
            if d > dist[i] { continue; }
            let (c, r) = ((i as i32) / ROWS, (i as i32) % ROWS);
            for dr in -1..=1 { for dc in -1..=1 {
                if dr == 0 && dc == 0 { continue; }
                let (nr, nc) = (r + dr, c + dc);
                let cl = self.ai_class(nr, nc);
                if cl == 0 { continue; }
                let ni = idx(nr, nc);
                if blocked.contains(&ni) { continue; }
                let nd = d + ctf_rules::step_cost_rs(self.g.opts.shareware, 3, cl);
                if nd < dist[ni] { dist[ni] = nd; prev[ni] = i as u32; heap.push(Reverse((nd, ni))); }
            } }
        }
        Search { dist, prev }
    }

    fn ai_path(s: &Search, from: (i32, i32), to: usize) -> Vec<Dir> {
        let mut cells = vec![to]; let start = idx(from.0, from.1);
        let mut cur = to;
        while cur != start { let p = s.prev[cur]; if p == u32::MAX { return vec![]; } cur = p as usize; cells.push(cur); }
        cells.reverse();
        cells.windows(2).map(|w| { let (a, b) = (w[0] as i32, w[1] as i32); dir_of(b % ROWS - a % ROWS, b / ROWS - a / ROWS) }).collect()
    }

    fn ai_blocked(&self, me: usize) -> HashSet<usize> {
        let vis = self.visible_enemies();
        self.g.persons.iter().enumerate().filter(|(i, p)| *i != me && p.status == Status::Free && (self.g.side_of(*i) as usize == self.side() || vis.contains(i))).map(|(_, p)| idx(p.row, p.col)).collect()
    }

    /// What the computer's own grid shows as seen. In the original the edge of the map (row 0 and 99, column 0 and 199) and the own half are filled in
    /// from the start of a game (DOSBox: the edge is tile 41 in every recorded grid, never 72), so nobody is sent to look at a square no one can stand near.
    fn ai_known(&self, side: usize, r: i32, c: i32) -> bool {
        r <= 0 || r >= ROWS - 1 || c <= 0 || c >= COLS - 1 || self.g.on_side(side as u8, c) || self.explored[side][idx(r, c)]
    }

    /// Unseen cells per enemy-half sector (routine 0x23296); the far column band counts as 700 when mostly unseen.
    fn ai_weights(&self) -> [i32; 16] {
        let side = self.side();
        let c0 = if side == 1 { 0 } else { COLS / 2 };
        let mut weight = [0i32; 16];
        for sc in 0..16usize {
            let (cc, rr) = (c0 + (sc as i32 % 4) * 25, (sc as i32 / 4) * 25);
            for c in cc..cc + 25 { for r in rr..(rr + 25).min(ROWS) { if !self.ai_known(side, r, c) { weight[sc] += 1; } } }
            let far = if side == 1 { sc % 4 == 0 } else { sc % 4 == 3 };
            if far && weight[sc] > 500 { weight[sc] = 700; }
        }
        weight
    }

    /// Give attacker `i` a new sector (routine 0x20263): the heaviest unclaimed one, favouring the neighbours of its old one.
    fn ai_assign(&self, ai: &mut Ai, i: usize, rng: &mut Lcg) {
        let side = self.side();
        let weight = self.ai_weights();
        let cur = ai.sector[i];
        let mut count = [0usize; 16];
        for (k, sc) in ai.sector.iter().enumerate() { if k != i && self.g.side_of(k) as usize == side { if let Some(sc) = sc { count[*sc] += 1; } } }
        let mut w = weight;
        if let Some(sc) = cur { // 0x2030f: 2-D neighbours (rows and columns of the 4x4 sector grid), not the current sector itself
            for o in 0..16usize { if o == sc || w[o] <= 0 { continue; } let d = ((o / 4) as i32 - (sc / 4) as i32).abs().max(((o % 4) as i32 - (sc % 4) as i32).abs()); if d <= 1 { w[o] += 2000 } else if d <= 2 { w[o] += 500 } } }
        if cur.is_none() {
            // first pick (routine 0x20263 at 0x203b3): far-edge sectors within one row band of the person weigh 800 instead of 700
            let band = self.g.persons[i].row / 25;
            let far = if side == 1 { 0 } else { 3 };
            for o in (far..16).step_by(4) { let b = o as i32 / 4; if w[o] == 700 && b + 1 >= band && b - 1 <= band { w[o] = 800; } }
        }
        let start = (rng.next() % 16) as usize;
        let mut limit = 1usize;
        let pick = loop {
            let mut best: Option<usize> = None;
            for k in 0..16usize { let o = (start + k) % 16; if w[o] > 0 && count[o] < limit && best.map_or(true, |b| w[o] > w[b]) { best = Some(o); } }
            if best.is_some() || limit >= 15 { break best; }
            limit += 1;
        };
        let sc = pick.unwrap_or_else(|| { let far = if side == 1 { 0 } else { 3 }; (rng.next() % 4) as usize * 4 + far });
        ai.sector[i] = Some(sc);
        ai.goal[i] = Some(sector_goal(sc, side, (self.g.persons[i].row, self.g.persons[i].col)));
        ai.exploring[i] = false; ai.rescue[i] = false;
    }

    /// Routine 0x23002: with points left after reaching a goal, aim at the unseen square of the person's sector that lies towards the person
    /// (first unseen column from the west, or the east one when the person is west of it; the top or bottom row of that column likewise).
    fn ai_unseen_goal(&self, i: usize, sc: usize) -> Option<(i32, i32)> {
        let side = self.side();
        let (cb, rb) = ((if side == 1 { 0 } else { 100 }) + (sc as i32 % 4) * 25, (sc as i32 / 4) * 25);
        let unseen = |c: i32, r: i32| (0..COLS).contains(&c) && (0..ROWS).contains(&r) && !self.ai_known(side, r, c);
        let cols: Vec<i32> = (cb..cb + 25).filter(|&c| (rb..(rb + 25).min(ROWS)).any(|r| unseen(c, r))).collect();
        let (&minc, &maxc) = (cols.first()?, cols.last()?);
        let rows_in = |c: i32| -> (i32, i32) { let v: Vec<i32> = (rb..(rb + 25).min(ROWS)).filter(|&r| unseen(c, r)).collect(); (v[0], *v.last().unwrap()) };
        let (p, c0, r0) = (&self.g.persons[i], minc, rows_in(minc).0);
        if p.col >= c0 { let (lo, hi) = rows_in(minc); Some((if p.row >= r0 { lo } else { hi }, minc)) }
        else { let (lo, hi) = rows_in(maxc); Some((if p.row < r0 { hi } else { lo }, maxc)) }
    }

    /// The trial step of one candidate (0xf93b): `cost` = what entering it costs. 100 = the person cannot pay for it; 102 = the square is
    /// occupied and (0x238ea) after paying for it the person could not afford to step off again (to the cheapest free neighbour of that
    /// square, or back onto the ground it stands on now); otherwise `cost` itself.
    fn ai_trial_cost(&self, pos: (i32, i32), stance: u8, mp: i32, to: (i32, i32), cost: i32) -> i32 {
        let side = self.side();
        if self.g.opts.rules >= 3 && cost > mp { return 100; }
        if self.g.person_at(to.0, to.1).is_none() && !(self.g.opts.rules >= 4 && to == self.g.flags[side]) { return cost; }
        let rem = mp - cost;
        let mut best = i32::MAX;
        for (er, ec) in [(-1, -1), (-1, 0), (-1, 1), (0, 1), (1, 1), (1, 0), (1, -1), (0, -1)] {
            let (r2, c2) = (to.0 + er, to.1 + ec);
            if r2 < 0 || r2 >= ROWS || c2 < 0 || c2 >= COLS || self.g.person_at(r2, c2).is_some() { continue; }
            let kn = self.ai_known(side, r2, c2);
            let cl = if kn { move_class(self.g.tile(r2, c2)) } else { 9 };
            if cl == 0 || cl > 3 { continue; }
            best = best.min(ctf_rules::step_cost_rs(self.g.opts.shareware, stance, cl) as i32);
        }
        let back = ctf_rules::step_cost_rs(self.g.opts.shareware, stance, move_class(self.g.tile(pos.0, pos.1)).clamp(1, 3)) as i32;
        if !(best <= rem || back <= rem) { 102 } else { cost }
    }

    /// The walker's choice (0x21d12 / 0x22183 / 0x22340) for a person standing on `pos` with `stance` and `mp` points, without moving anybody:
    /// the index of the chosen key and its cost, or None when every candidate is blocked.
    pub(crate) fn ai_pick(&self, who: usize, pos: (i32, i32), stance: u8, mp: i32, goal: (i32, i32)) -> Option<(usize, [Dir; 3], i32)> { self.ai_pick_in(who, pos, stance, mp, goal, false) }

    /// `sim`: the route simulation of 0x21aa1 (walker 0x22183): no trial step, so no occupancy and no points limit, and impassable ground (99) still counts as a step.
    pub(crate) fn ai_pick_in(&self, who: usize, pos: (i32, i32), stance: u8, mp: i32, goal: (i32, i32), sim: bool) -> Option<(usize, [Dir; 3], i32)> {
        let keys = walk_keys(goal.1 - pos.1, goal.0 - pos.0);
        let cheb = |r: i32, c: i32| (goal.0 - r).abs().max((goal.1 - c).abs());
        let mut cost = [200i32; 3];
        let mut dist = [0i32; 3];
        let (adx, ady) = ((goal.1 - pos.1).abs(), (goal.0 - pos.0).abs());
        let side = self.side();
        let new_rules = self.g.opts.rules >= 3;
        // the real walker (0x21b28) steps straight along the first key when the goal is the next square (0x21b56): no candidate evaluation
        if new_rules && !sim && adx.max(ady) == 1 { return Some((0, keys, 0)); }
        'cands: for (k, d) in keys.iter().enumerate() {
            let (dr, dc) = d.delta();
            let (nr, nc) = (pos.0 + dr, pos.1 + dc);
            // the route walker (rules >= 3) is handed the person's real square for both tests below, not the square the simulation has reached (0x21d12 pushes P.0 / P.2)
            let at = if new_rules && sim { (self.g.persons[who].row, self.g.persons[who].col) } else { pos };
            dist[k] = cheb(at.0 + dr, at.1 + dc);
            // 0x22340: map border -> 101; else the cost routine 0x1ba0e on the side's own grid: unseen squares read as tile 72 (impassable to it), a person marker or impassable terrain = 99
            let edge = (dc == -1 && at.1 == 1) || (dc == 1 && at.1 == 198) || (dr == 1 && at.0 == 98) || (dr == -1 && at.0 == 1);
            if edge { cost[k] = 101; continue; }
            let known = self.ai_known(side, nr, nc);
            let class = if known { move_class(self.g.tile(nr, nc)) } else { 9 };
            cost[k] = if class == 0 || class > 3 { 99 } else { ctf_rules::step_cost_rs(self.g.opts.shareware, stance, class) as i32 };
            if new_rules && !sim && cost[k] < 99 {
                // the original trial-steps every candidate (0x21b28 -> 0xf93b): an occupied square (0x66) or one the person cannot pay for is invalid and the
                // evaluation goes on with the next candidate
                cost[k] = self.ai_trial_cost(pos, stance, mp, (nr, nc), cost[k]);
            }
            // a first candidate that is as cheap as the stance allows (light ground) ends the evaluation (0x21c14, only for a valid step)
            if k == 0 && cost[0] == match stance { 3 => 1, 2 => 2, 1 => 4, _ => -1 } { break 'cands; }
        }
        if !new_rules && !sim {
            // 0x238ea: a step onto an occupied square is only allowed when, after paying for it, the person can still afford to step off again
            // (to the cheapest free neighbour of that square, or back onto the ground it stands on now)
            for k in 0..3 {
                if cost[k] >= 99 { continue; }
                let (dr, dc) = keys[k].delta();
                if self.g.person_at(pos.0 + dr, pos.1 + dc).is_none() { continue; }
                cost[k] = self.ai_trial_cost(pos, stance, mp, (pos.0 + dr, pos.1 + dc), cost[k]);
            }
        }
        if !sim { for k in 0..3 { if cost[k] < 99 && cost[k] > mp { cost[k] = 100; } } } // a step the person cannot pay for counts as blocked
        let mode1 = adx == ady && cost[0] < 100; // exactly diagonal: mode 1 takes the first candidate when it is passable
        if !mode1 { if dist[1] > dist[0] { cost[1] = if sim && new_rules { 50 } else { cost[1] + 50 }; } if dist[2] > dist[0] { cost[2] = if sim && new_rules { 50 } else { cost[2] + 50 }; } }
        // next to the goal, with the step onto it out of reach (it costs more than the points left): the original stops there instead of sidestepping
        let mut si = if cost[0] > cost[1] && !mode1 { 1 } else { 0 };
        if cost[si] > cost[2] && !mode1 { si = 2; }
        if cost[si] >= 100 { return None; }
        Some((si, keys, cost[si]))
    }

    /// The cheapest way to `goal` with the points spent on arrival at each square; only from what the player knows: uncovered ground, people in view, squares where a walk
    /// bumped into somebody this turn. Opponents, flags and jails are gone round unless one is the goal; own people are crossed where that is cheaper (never two in a row,
    /// so that he can always step off again). How it ends: 0 arrives, 1 no way, 2 the goal is black ground: the way goes to the nearest square that can be reached.
    pub(crate) fn route(&self, who: usize, goal: (i32, i32)) -> (Vec<((i32, i32), i32)>, u8) {
        const FREE: u8 = 0; const MATE: u8 = 1; const SHUT: u8 = 2;
        let (side, sw, p) = (self.side(), self.g.opts.shareware, &self.g.persons[who]);
        let (ground, start) = (self.ground(side), (p.row, p.col));
        let inside = |q: (i32, i32)| (0..ROWS).contains(&q.0) && (0..COLS).contains(&q.1);
        if !inside(start) { return (vec![], 1); }
        let (stance, up) = if p.stance == 0 { (3, 1) } else { (p.stance, 0) };
        let n = (ROWS * COLS) as usize; let mut kind = vec![FREE; n]; let vis = self.visible_enemies();
        for (i, o) in self.g.persons.iter().enumerate() {
            if i == who || !inside((o.row, o.col)) { continue; }
            let (k, mate) = (idx(o.row, o.col), self.g.side_of(i) as usize == side);
            match o.status { Status::Free if mate => kind[k] = kind[k].max(MATE), Status::Free if vis.contains(&i) => kind[k] = SHUT, Status::Jailed if ground[k] => kind[k] = SHUT, _ => {} }
        }
        let mut shut = |q: (i32, i32)| if inside(q) { kind[idx(q.0, q.1)] = SHUT; };
        shut(self.g.flags[side]); if self.enemy_flag_known(side) { shut(self.g.flags[1 - side]); }
        for &q in self.bumped_now() { shut(q); }
        if inside(goal) { let k = idx(goal.0, goal.1); if kind[k] == SHUT { kind[k] = FREE; } }
        if self.g.stacked(who) { kind[idx(start.0, start.1)] = MATE; }
        // (points, own people crossed, steps, squares off the straight line): the last keeps ways of equal cost straight
        const FAR: i32 = i32::MAX;
        let mut best = vec![(FAR, 0, 0, 0); n]; let mut from = vec![usize::MAX; n];
        let mut heap = std::collections::BinaryHeap::new();
        best[idx(start.0, start.1)] = (0, 0, 0, 0); heap.push(std::cmp::Reverse(((0, 0, 0, 0), start)));
        while let Some(std::cmp::Reverse((c, q))) = heap.pop() {
            let at = idx(q.0, q.1);
            if c > best[at] { continue; }
            if q == goal { break; }
            for dr in -1..=1 { for dc in -1..=1 {
                let to = (q.0 + dr, q.1 + dc);
                if to == q || !inside(to) { continue; }
                let k = idx(to.0, to.1);
                if !ground[k] || kind[k] == SHUT || kind[k] == MATE && kind[at] == MATE { continue; }
                let class = move_class(self.g.tile(to.0, to.1));
                if class == 0 || class > 3 { continue; }
                let off = ((to.1 - start.1) * (goal.0 - start.0) - (to.0 - start.0) * (goal.1 - start.1)).abs();
                let nc = (c.0 + ctf_rules::step_cost_rs(sw, stance, class) as i32 + if q == start { up } else { 0 }, c.1 + (kind[k] == MATE) as i32, c.2 + 1, c.3 + off);
                if nc < best[k] { best[k] = nc; from[k] = at; heap.push(std::cmp::Reverse((nc, to))); }
            } }
        }
        let (mut last, mut end) = (goal, 0);
        if !inside(goal) || !ground[idx(goal.0, goal.1)] {
            end = 2; let far = |q: &(i32, i32)| (q.0 - goal.0).pow(2) + (q.1 - goal.1).pow(2);
            last = (0..ROWS).flat_map(|r| (0..COLS).map(move |c| (r, c))).filter(|q| { let k = idx(q.0, q.1); best[k].0 < FAR && kind[k] == FREE }).min_by_key(|q| (far(q), best[idx(q.0, q.1)])).unwrap_or(start);
        }
        let (mut k, first) = (idx(last.0, last.1), idx(start.0, start.1));
        if best[k].0 == FAR || k == first { return (vec![], 1); }
        let mut out = vec![];
        while k != first { out.push(((k as i32 % ROWS, k as i32 / ROWS), best[k].0)); k = from[k]; }
        out.reverse();
        (out, end)
    }

    /// Squares where a walk of this turn bumped into somebody out of sight.
    fn bumped_now(&self) -> &[(i32, i32)] { if self.bumped.0 == (self.turn as i64, self.g.side) { &self.bumped.1 } else { &[] } }

    /// One step along the way shown (`route`); it is worked out anew only for a new goal, so that the walk costs what was shown. As `ai_step`: None = no step was made.
    pub(crate) fn way_step(&mut self, who: usize, goal: (i32, i32)) -> Option<bool> {
        let pos = (self.g.persons[who].row, self.g.persons[who].col);
        let on = |w: &(usize, (i32, i32), (i32, i32), Vec<(i32, i32)>)| w.0 == who && w.1 == goal && w.2 == pos;
        if !self.way.as_ref().map_or(false, on) || !self.auto && self.way.as_ref().map_or(false, |w| w.3.is_empty()) {
            let w = self.route(who, goal).0.into_iter().map(|q| q.0).rev().collect(); // the next square last
            self.way = Some((who, goal, pos, w));
        }
        let to = self.way.as_mut().unwrap().3.pop()?;
        let d = walk_keys(to.1 - pos.1, to.0 - pos.0)[0];
        self.g.allow_stack = false;
        match self.g.clone().step(who, d) {
            Event::NoPoints { .. } => return None,
            Event::Illegal(s) if s == MUST_RUN => { self.illegal_box(s); return None; } // (the flag)
            // somebody out of sight stands there (or an own person, and too few points to step off him again): the next way goes round a square bumped into
            Event::Blocked { .. } | Event::Illegal(_) => {
                let t = (self.turn as i64, self.g.side); if self.bumped.0 != t { self.bumped = (t, vec![]); }
                if !self.mine().any(|i| self.g.persons[i].status == Status::Free && (self.g.persons[i].row, self.g.persons[i].col) == to) { self.bumped.1.push(to); }
                self.way = None; return None;
            }
            _ => {}
        }
        let ev = self.step_core(who, d);
        self.way.as_mut().unwrap().2 = to;
        match ev {
            Event::Moved { .. } => Some(false),
            Event::FlagCaptured { result: FlagResult::Win, .. } => { self.ai_won(); Some(true) }
            Event::Rescued { .. } | Event::FlagCaptured { .. } => { self.walk_ev = Some((d, ev)); None }
            _ => None,
        }
    }

    /// One step of the original's compass walker (0x21d12 / 0x22183 / 0x22340): evaluate three candidate directions towards `goal`, take the cheapest.
    /// `None` = no move happened (blocked or not enough points); `Some(true)` = the move won the game.
    pub(crate) fn ai_step(&mut self, who: usize, goal: (i32, i32)) -> Option<bool> {
        let done = self.ai_step_in(who, goal);
        self.ai_step_ok = done.is_some();
        done
    }

    fn ai_step_in(&mut self, who: usize, goal: (i32, i32)) -> Option<bool> {
        // a person that stands up when it is told to move first changes back to its marching stance (one point), as the original's step does
        if self.g.persons[who].stance == 0 && self.ai_pref != 0 {
            if self.g.opts.rules >= 3 {
                // 0xF9A5: a standing person needs 2 points to set off and then runs; a step that is not possible costs nothing and leaves it standing
                let p = &self.g.persons[who];
                if p.mp <= 1 || self.ai_pick(who, (p.row, p.col), 3, p.mp - 1, goal).is_none() { return None; }
                self.ai_stance(who, 3);
            } else { self.ai_stance(who, self.ai_pref); }
            if self.g.persons[who].mp <= 0 { return None; }
        }
        let (pos, stance, mp) = { let p = &self.g.persons[who]; ((p.row, p.col), p.stance, p.mp) };
        let Some((si, keys, _)) = self.ai_pick(who, pos, stance, mp, goal) else { return None };
        self.g.allow_stack = !self.hold.is_some();
        let ev = self.step_core(who, keys[si]);
        self.g.allow_stack = false;
        match ev {
            Event::Moved { .. } => Some(false),
            Event::FlagCaptured { result: FlagResult::Win, .. } => { self.ai_won(); Some(true) }
            Event::Rescued { .. } | Event::FlagCaptured { .. } if self.hold.is_some() => { self.walk_ev = Some((keys[si], ev)); None }
            _ => None,
        }
    }

    /// Routine 0x11227: change a person's stance; costs one point when it changes, and the new view is uncovered.
    fn ai_stance(&mut self, i: usize, st: u8) {
        if !self.g.set_stance(i, st) { return; }
        self.log_stance(i);
        self.update_explored();
        self.demo_note(demo::Kind::Stance(i));
    }

    /// Can `i` see `target` from where it stands (the ray test 0x28639)?
    fn ai_sees(&self, i: usize, target: (i32, i32)) -> bool {
        let p = &self.g.persons[i];
        let range = ctf_rules::view_cap_pct_rs(self.g.opts.shareware, 0, p.attrs.vision, self.g.opts.vision_pct[self.side()]);
        reveal_cells((p.row, p.col), range, target, &|a, b| self.g.tile(a, b)).contains(&target)
    }

    /// Walk `who` straight at `goal` (flag rush): the original's loop 0x20121 until the points run out. Returns true when the game ended.
    fn ai_greedy(&mut self, who: usize, goal: (i32, i32)) -> (bool, bool) {
        for _ in 0..300 {
            let p = &self.g.persons[who];
            if (p.row, p.col) == goal { return (true, false); }
            if p.mp <= 0 { return (false, false); }
            match self.ai_step(who, goal) { Some(true) => return (false, true), Some(false) => {}, None => return (false, false) }
        }
        (false, false)
    }

    /// Walk `who` along the cheapest known route to the best cell chosen by `goal` (cost -> score) until it runs out of
    /// movement points, reaches it, or the goal stops being useful. Returns true when the game ended.
    fn ai_walk(&mut self, who: usize, spend: i32, goal: &dyn Fn(&App, usize, u32) -> Option<i64>) -> bool {
        let floor = self.g.persons[who].mp - spend;
        for _ in 0..40 {
            let p = &self.g.persons[who];
            if p.mp <= 0 || p.mp <= floor.max(0) { return false; }
            let from = (p.row, p.col);
            let blocked = self.ai_blocked(who);
            let s = self.ai_search(from, &blocked);
            let mut best: Option<(i64, usize)> = None;
            for i in 0..s.dist.len() { if s.dist[i] != INF && i != idx(from.0, from.1) { if let Some(sc) = goal(self, i, s.dist[i]) { if best.map_or(true, |b| sc < b.0) { best = Some((sc, i)); } } } }
            let Some((_, to)) = best else { return false };
            let path = Self::ai_path(&s, from, to);
            if path.is_empty() { return false; }
            // go until the target gets uncovered (then the choice may change) or something stops us
            let goal_explored = self.explored[self.side()][to];
            for d in path {
                match self.step_core(who, d) {
                    Event::Moved { .. } => { if !goal_explored && self.explored[self.side()][to] { break; } }
                    Event::FlagCaptured { result: FlagResult::Win, .. } => { self.ai_won(); return true; }
                    Event::FlagCaptured { .. } => { self.sfx(sound::Sfx::Error); return false; } // "Your flag was captured!" (the long falling buzzer)
                    Event::Blocked { .. } => break,
                    _ => return false,
                }
            }
            if (self.g.persons[who].row, self.g.persons[who].col) == (to as i32 % ROWS, to as i32 / ROWS) { return false; }
        }
        false
    }

    fn ai_won(&mut self) {
        let w = self.side();
        if self.hold.is_some() { let human = self.ai.as_ref().map(|a| 1 - a.side); self.hold = None; self.game_over(w, human, "You WON the game!", &["You captured the flag!"]); return; }
        // the original's loss box (message 0x3812 under the title 0x37ff)
        self.game_over(w, Some(1 - w), "You LOST the game!", &["They captured your flag!  Now that", "you have played for a while, reading", "the HELP sections are recommended."]);
    }

    pub fn ai_active(&self) -> bool { self.ai.as_ref().map_or(false, |a| a.side == self.side()) && self.mode != Mode::Won }

    /// The computer plays its whole turn. The caller ends the turn afterwards.
    pub fn ai_turn(&mut self) {
        let Some(ai) = self.ai.take() else { return };
        let mut ai = ai;
        let per = &PERSONAS[ai.persona];
        let side = self.side();
        let mine: Vec<usize> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free).collect();
        if ai.defender.len() != 2 * PER_SIDE {
            ai.defender = vec![false; 2 * PER_SIDE];
            let n = ai.defenders;
            for &i in mine.iter().take(n) { ai.defender[i] = true; }
        }
        let mut rng = match self.ai_seed { Some(_) => Lcg(self.rng.0), None => Lcg(self.rng.next() as u32 ^ 0x51ed) };
        let (_own_flag, enemy_flag) = (self.g.flags[side], self.g.flags[1 - side]);
        let enemy_known = self.enemy_flag_known(side);
        ai.announced = enemy_known;
        self.ai_step_ok = true;
        self.ai_prison_head(&mut ai, &mut rng);
        let mine: Vec<usize> = self.mine().filter(|&i| self.g.persons[i].status == Status::Free).collect();
        let defenders: Vec<usize> = mine.iter().copied().filter(|&i| ai.defender[i]).collect();
        let attackers: Vec<usize> = mine.iter().copied().filter(|&i| !ai.defender[i]).collect();
        let enemy_cols = |c: i32| if side == 1 { c < COLS / 2 } else { c >= COLS / 2 };
        let own_cols = |c: i32| !enemy_cols(c);
        if let Some(v) = self.ai_mp0.take() { for (i, &m) in v.iter().enumerate() { if self.g.persons[i].status == Status::Free { self.g.persons[i].mp = m; } } }
        let mut engaged = vec![false; 2 * PER_SIDE];
        'turn: {
            // 1. the defender loop (0x1f4da) and the wander loop (0x1f8cc). Anything newly in view makes the original start the whole pass again.
            'again: loop {
                self.ai_mem.fresh = false;
                for &i in &defenders {
                    if self.mode == Mode::Won { break 'turn; }
                    // one random stream, as in the original: the capture rolls come out of the same sequence as the sector picks
                    std::mem::swap(&mut self.rng, &mut rng);
                    let (eng, restart) = self.ai_defend(i, per.capture_min);
                    std::mem::swap(&mut self.rng, &mut rng);
                    if eng { engaged[i] = true; }
                    if restart { continue 'again; }
                }
                // the original's chase loop skips attackers (role byte >= 0x1e: full game 0x1f4da, shareware 0x187bf); only our own rules < 3 opponent has them hunt
                for &i in attackers.iter().filter(|_| self.g.opts.rules < 3).collect::<Vec<_>>() {
                    if self.mode == Mode::Won { break 'turn; }
                    std::mem::swap(&mut self.rng, &mut rng);
                    self.ai_hunt(i, per.capture_min);
                    std::mem::swap(&mut self.rng, &mut rng);
                }
                for &i in &defenders {
                    if self.mode == Mode::Won { break 'turn; }
                    if !engaged[i] && self.ai_wander(&mut ai, &mut rng, i) { continue 'again; }
                }
                break;
            }
            // 2. defenders stay where they were set up (as in the original) and only react to intruders (step 1)
            // one that went after somebody stays as it stopped, mostly running (0x1f60f..0x1f8a9 has no standing up at the end; also in the recorded v1.4 turns)
            if self.g.opts.rules < 3 { for &i in &defenders { self.g.persons[i].stance = 0; } }
            // 0x22f86, run after the defenders: a sector with nothing left unseen gives up the attackers it holds (sector by sector, persons in order)
            let flag_known_now = |app: &App| app.enemy_flag_known(side);
            if flag_known_now(self) {
                for &i in &attackers { if ai.rescue[i] { continue; } ai.sector[i] = None; ai.goal[i] = Some(enemy_flag); ai.exploring[i] = false; }
            } else {
                for &i in &attackers { if ai.sector[i].is_none() && !ai.rescue[i] { self.ai_assign(&mut ai, i, &mut rng); } }
                let w = self.ai_weights();
                let mut count = [0usize; 16];
                for &i in &attackers { if let Some(sc) = ai.sector[i] { count[sc] += 1; } }
                for sc in 0..16usize {
                    if w[sc] <= 0 && count[sc] >= 1 {
                        for &i in &attackers { if ai.sector[i] == Some(sc) { self.ai_assign(&mut ai, i, &mut rng); } }
                    }
                }
            }
            // 3. attackers (the per-person loop at 0x1fbce)
            for &i in attackers.iter() {
                if self.ai_attacker(&mut ai, &mut rng, i, per.stance, &attackers) { break 'turn; }
            }
            // 4. whoever is not standing yet and has a point left stands up (0x2021a)
            if self.g.opts.rules >= 3 { for &i in &mine { let p = &self.g.persons[i]; if p.status == Status::Free && p.stance != 0 && p.mp > 0 { self.ai_stance(i, 0); } } }
            let _ = own_cols;
        }
        // everyone ends the turn standing, which is when the original uncovers the (much wider) standing view
        if self.ai_seed.is_some() { self.rng = Lcg(rng.0); } // one random stream: whoever draws next (arrivals at the turn change) continues it
        self.ai = Some(ai);
    }

    /// Prison games, start of the computer's turn (file 0x1F313..0x1F46D): count the side's captives (+21 = 1; `jailed` are the ones
    /// already in the jail), possibly turn the last defender into an attacker (TEAM.35 == captives and rand() % 2 == 0), and work out the
    /// divisor of the rescue picks from the numbers of attackers, captives and people already heading for a rescue (mode 0x62).
    fn ai_prison_head(&mut self, ai: &mut Ai, rng: &mut Lcg) {
        ai.rate = 1; ai.jailed = 0;
        if !self.g.opts.prison { return; }
        let side = self.side();
        let own: Vec<usize> = (side * PER_SIDE..(side + 1) * PER_SIDE).filter(|&i| self.g.persons[i].status != Status::Absent).collect();
        let (mut l10, mut si, mut l14) = (0, 0, 0);
        for &i in &own {
            match self.g.persons[i].status { Status::Jailed => { l10 += 1; si += 1; } Status::Travelling { .. } => si += 1, _ => {} }
            if ai.rescue[i] { l14 += 1; }
        }
        let (mut t35, mut t36) = ai.teams.unwrap_or((own.len() as i32 - ai.defenders as i32, ai.defenders as i32));
        if t35 == si && rng.next() % 2 == 0 && t36 > 0 {
            t36 -= 1; t35 += 1;
            if let Some(&d) = own.iter().rev().find(|&&i| ai.defender[i]) { ai.defender[d] = false; ai.sector[d] = None; ai.goal[d] = None; ai.exploring[d] = false; ai.rescue[d] = false; }
        }
        ai.teams = Some((t35, t36));
        ai.jailed = l10;
        if l10 <= 0 { return; }
        let cx = (si / 2).max(1);
        let dx = t35 - si;
        ai.rate = if dx < 2 { 3 }
            else if si * 2 < dx { if l14 < cx { dx * 5 } else { dx * 14 } }
            else if dx > si { if l14 < cx { dx * 3 } else { dx * 12 } }
            else if l14 < cx { dx * 2 } else { dx * 8 };
    }

    /// Prison games, per attacker (file 0x1FC62..0x1FE27): with team mates in the enemy jail an attacker that cannot reach the enemy flag this
    /// turn (movement points > distance, flag known) picks the first jailed team mate as its goal (mode 0x62) when rand() % rate == 0 or the
    /// enemy jail is within reach; one already on its way rushes the flag when it can reach it.
    fn ai_rescue_pick(&mut self, ai: &mut Ai, rng: &mut Lcg, i: usize) {
        if !self.g.opts.prison || ai.jailed <= 0 { return; }
        let side = self.side();
        let enemy_flag = self.g.flags[1 - side];
        let (pos, mp) = ((self.g.persons[i].row, self.g.persons[i].col), self.g.persons[i].mp);
        let cheb = |a: (i32, i32), b: (i32, i32)| (a.0 - b.0).abs().max((a.1 - b.1).abs());
        let flag_rush = cheb(pos, enemy_flag) < mp && self.enemy_flag_known(side);
        if ai.rescue[i] {
            if flag_rush { ai.rescue[i] = false; ai.sector[i] = None; ai.goal[i] = Some(enemy_flag); ai.exploring[i] = false; }
            return;
        }
        if flag_rush { return; }
        let jail = self.g.jails[1 - side];
        let pick = rng.next() as i32 % ai.rate == 0 || cheb(pos, (jail.0, jail.1)) < mp;
        if !pick { return; }
        if let Some(j) = (side * PER_SIDE..(side + 1) * PER_SIDE).find(|&j| self.g.persons[j].status == Status::Jailed) {
            ai.goal[i] = Some((self.g.persons[j].row, self.g.persons[j].col)); ai.sector[i] = None; ai.exploring[i] = false; ai.rescue[i] = true;
        }
    }

    /// After a rescue: everybody of the side still heading for the jail gets a new goal, in order; the rescuer and the freed have none.
    fn ai_after_rescue(&mut self, ai: &mut Ai, rescuer: usize, rng: &mut Lcg) {
        let side = self.side();
        let enemy_flag = self.g.flags[1 - side];
        ai.rescue[rescuer] = false; ai.sector[rescuer] = None;
        for j in side * PER_SIDE..(side + 1) * PER_SIDE {
            if !ai.rescue[j] { continue; }
            ai.rescue[j] = false; ai.exploring[j] = false; ai.sector[j] = None;
            if self.g.persons[j].status != Status::Free { continue; }
            if self.enemy_flag_known(side) { ai.goal[j] = Some(enemy_flag); } else { self.ai_assign(ai, j, rng); }
        }
    }

    /// 0x201a0 / f_23658: a person that ends its walk standing on another person (a stack, DS:0x100d) steps off to the first free, passable
    /// neighbour of its square (order N, W, NE, SW, E, S, SE; then of the squares further along its column, away from the middle row) and is
    /// left with no points. Only from rules version 3.
    fn ai_unstack(&mut self, i: usize) {
        if self.g.opts.rules < 3 { return; }
        let side = self.side();
        let (row, col) = (self.g.persons[i].row, self.g.persons[i].col);
        let stacked = (0..self.g.persons.len()).any(|o| o != i && self.g.persons[o].status == Status::Free && self.g.persons[o].row == row && self.g.persons[o].col == col);
        if !stacked && !(self.g.opts.rules >= 4 && (row, col) == self.g.flags[side]) { return; }
        const DC: [i32; 8] = [-1, 0, 1, 1, 1, 0, -1, -1];
        const DR: [i32; 8] = [-1, -1, -1, 0, 1, 1, 1, 0];
        let step = if row >= 50 { -1 } else { 1 };
        let mut base = row;
        while (1..=98).contains(&base) {
            for k in [1usize, 7, 2, 6, 3, 5, 4] {
                let (r2, c2) = (base + DR[k], col + DC[k]);
                if !(0..ROWS).contains(&r2) || !(0..COLS).contains(&c2) || self.g.person_at(r2, c2).is_some() { continue; }
                if !self.ai_known(side, r2, c2) { continue; }
                let cl = move_class(self.g.tile(r2, c2));
                if !(1..=3).contains(&cl) { continue; }
                self.g.persons[i].row = r2; self.g.persons[i].col = c2; self.g.persons[i].mp = 0;
                self.update_explored();
                self.demo_note(demo::Kind::Quiet(i));
                return;
            }
            base += step;
        }
    }

    /// One attacker's turn, following the original's per-person code (0x1fbce .. 0x201fb). Returns true when the game ended.
    fn ai_attacker(&mut self, ai: &mut Ai, rng: &mut Lcg, i: usize, pref: u8, attackers: &[usize]) -> bool {
        #[derive(PartialEq, Clone, Copy)]
        enum St { Loop, Arrive, ArriveC4 }
        self.ai_pref = pref;
        let side = self.side();
        let enemy_flag = self.g.flags[1 - side];
        if self.g.persons[i].status != Status::Free || self.g.persons[i].mp <= 0 { return false; }
        let known = |app: &App| app.enemy_flag_known(side);
        if known(self) && !ai.announced { ai.announced = true; for &j in attackers { ai.sector[j] = None; ai.goal[j] = Some(enemy_flag); ai.exploring[j] = false; ai.rescue[j] = false; } }
        if !known(self) && ai.sector[i].is_none() && !ai.rescue[i] { self.ai_assign(ai, i, rng); } // first pick (0x20263, mode 0)
        self.ai_rescue_pick(ai, rng, i);
        let goal_of = |ai: &Ai| ai.goal[i].unwrap_or(enemy_flag);
        let pos = |app: &App| (app.g.persons[i].row, app.g.persons[i].col);
        let mut st;
        if pos(self) == goal_of(ai) { st = St::ArriveC4; }
        else {
            self.demo_say(i, 2);
            self.ai_stance(i, pref);
            if self.g.persons[i].mp < 2 { return false; }
            self.ai_step_ok = true;
            self.g.persons[i].mp -= 1; // keeps one point back for the final stand
            st = St::Loop;
            if let Some(sc) = ai.sector[i] { if self.ai_weights()[sc] <= 0 { st = St::ArriveC4; } }
        }
        for _ in 0..2000 {
            if known(self) && !ai.announced { ai.announced = true; for &j in attackers { ai.sector[j] = None; ai.goal[j] = Some(enemy_flag); ai.exploring[j] = false; ai.rescue[j] = false; } }
            match st {
                St::ArriveC4 => {
                    if !known(self) {
                        let got = ai.sector[i].and_then(|sc| if self.ai_weights()[sc] > 0 { self.ai_unseen_goal(i, sc) } else { None });
                        match got { Some(g) => { ai.goal[i] = Some(g); ai.exploring[i] = true; } None => self.ai_assign(ai, i, rng) }
                    }
                    if self.g.persons[i].mp > 0 { self.ai_stance(i, pref); }
                    st = St::Loop;
                }
                St::Arrive => {
                    if self.g.persons[i].mp <= 0 { st = St::Loop; continue; }
                    self.ai_stance(i, 0);
                    st = St::ArriveC4;
                }
                St::Loop => {
                    let goal = goal_of(ai);
                    if self.g.persons[i].mp <= 0 || pos(self) == goal { break; }
                    // 0x20121: somebody who starts the turn on his old goal still has the result of the last person's last step; when that one failed he stays where he is
                    if self.g.opts.rules >= 3 && !self.ai_step_ok { break; }
                    if ai.exploring[i] {
                        if self.ai_known(side, goal.0, goal.1) { st = St::ArriveC4; continue; }
                        if self.ai_sees(i, goal) {
                            self.ai_stance(i, 0);
                            if self.ai_known(side, goal.0, goal.1) { st = St::ArriveC4; continue; }
                        }
                    }
                    let stepped = self.ai_step(i, goal);
                    if self.g.opts.rules >= 3 && self.g.persons[i].status != Status::Free { self.ai_after_rescue(ai, i, rng); }
                    match stepped { Some(true) => return true, Some(false) => {}, None => break }
                    if known(self) && ai.goal[i] != Some(enemy_flag) && !ai.rescue[i] {
                        // the flag came into view: every attacker's goal becomes the flag (0x233c1 / 0x2337a)
                        for &j in attackers { ai.sector[j] = None; ai.goal[j] = Some(enemy_flag); ai.exploring[j] = false; ai.rescue[j] = false; }
                    }
                    if pos(self) == goal_of(ai) { st = St::Arrive; }
                }
            }
        }
        self.g.persons[i].mp += 1;
        self.ai_unstack(i);
        if self.g.persons[i].mp > 0 { self.ai_stance(i, 0); }
        if known(self) && !ai.announced { ai.announced = true; for &j in attackers { ai.sector[j] = None; ai.goal[j] = Some(enemy_flag); ai.exploring[j] = false; ai.rescue[j] = false; } }
        false
    }

    // ---- the computer player's memory of the opponent's people (original f_28179 / f_27a32 / f_27d2a / f_1b307) ----

    fn ai_mem_side(&self) -> Option<usize> { if self.demo.is_some() { return self.ai_mem.side; } self.ai.as_ref().map(|a| a.side).or(self.ai_mem.side) }
    /// The demo's two computers: do something with the other one's memory.
    fn with_other_mem(&mut self, f: impl Fn(&mut App)) { std::mem::swap(&mut self.ai_mem, &mut self.ai_mem2); f(self); std::mem::swap(&mut self.ai_mem, &mut self.ai_mem2); }

    /// After anything moved or changed stance: which of the opponent's people does one of the computer's people see now?
    /// A sighting records the square (P.4/P.6) and wipes the question mark; losing sight leaves a question mark on the last sighting.
    pub(crate) fn ai_sight_update(&mut self) { self.ai_sight_update_in(); if self.demo.is_some() { self.with_other_mem(|a| a.ai_sight_update_in()); } }
    fn ai_sight_update_in(&mut self) {
        let Some(aside) = self.ai_mem_side() else { return };
        let n = self.g.persons.len();
        if self.ai_mem.vis.len() != n { self.ai_mem.vis = vec![false; n]; self.ai_mem.seen = vec![None; n]; self.ai_mem.q = vec![None; n]; }
        self.ai_mem.side = Some(aside);
        let mut now = vec![false; n];
        for o in aside * PER_SIDE..(aside + 1) * PER_SIDE { if self.g.persons[o].status == Status::Free { for e in self.seen_from(o) { now[e] = true; } } }
        for e in (1 - aside) * PER_SIDE..(2 - aside) * PER_SIDE {
            let p = &self.g.persons[e];
            if p.status != Status::Free { self.ai_mem.vis[e] = false; self.ai_mem.seen[e] = None; self.ai_mem.q[e] = None; continue; }
            if now[e] { self.ai_mem.seen[e] = Some((p.row, p.col)); if !self.ai_mem.vis[e] { self.ai_mem.vis[e] = true; self.ai_mem.q[e] = None; self.ai_mem.fresh = true; } }
            else if self.ai_mem.vis[e] { self.ai_mem.vis[e] = false; self.ai_mem.q[e] = self.ai_mem.seen[e]; }
        }
    }

    /// Start of a side's turn (f_1b307): the computer's turn turns every sighting that is out of view into a question mark;
    /// the human's turn start wipes what the computer knew about his people.
    pub(crate) fn ai_turn_start_memory(&mut self) {
        if self.demo.is_some() {
            if self.ai_mem.side != Some(self.side()) { std::mem::swap(&mut self.ai_mem, &mut self.ai_mem2); } // the memory of the team that moves is the one in use
            self.with_other_mem(|a| a.ai_turn_start_memory_in());
        }
        self.ai_turn_start_memory_in();
    }
    fn ai_turn_start_memory_in(&mut self) {
        let Some(aside) = self.ai_mem_side() else { return };
        let n = self.g.persons.len();
        if self.ai_mem.vis.len() != n { return; }
        let s = self.side();
        if s == aside {
            // the computer reads the opponent's recorded turn: every entry leaves its key code with the person who acted (P.26, 0x25d5e)
            self.ai_mem.head.resize(n, 0);
            for r in &self.pending { if let Some(h) = self.ai_mem.head.get_mut(r[3] as usize) { *h = u16::from_le_bytes([r[8], r[9]]); } }
        }
        for e in (1 - aside) * PER_SIDE..(2 - aside) * PER_SIDE {
            if s == aside { if !self.ai_mem.vis[e] && self.ai_mem.seen[e].is_some() { self.ai_mem.q[e] = self.ai_mem.seen[e]; } }
            else { self.ai_mem.seen[e] = None; self.ai_mem.q[e] = None; }
        }
        if s == aside { for o in aside * PER_SIDE..(aside + 1) * PER_SIDE { if self.g.persons[o].status == Status::Free { self.ai_clear_marks(o); } } }
    }

    /// 0x27b38, called for the new square of every step (0xfc97) and for everybody at the start of the turn (0x1b6b5): question marks on the 3x3 squares
    /// round the person go away, so nobody else goes after them. The square of the last sighting stays: whoever is already on the way there goes on.
    pub(crate) fn ai_clear_marks(&mut self, who: usize) {
        if self.g.opts.rules < 3 || self.ai_mem.side != Some(self.g.side_of(who) as usize) { return; }
        let at = (self.g.persons[who].row, self.g.persons[who].col);
        for q in self.ai_mem.q.iter_mut() { if q.map_or(false, |q| (q.0 - at.0).abs().max((q.1 - at.1).abs()) <= 1) { *q = None; } }
    }

    /// Route cost (0x21aa1): the greedy walker simulated towards `target` at running pace, 1 for getting up to run; 0 = does not get there.
    fn ai_sim_cost(&self, i: usize, target: (i32, i32)) -> u32 {
        let p = &self.g.persons[i];
        let (mut cur, mp) = ((p.row, p.col), p.mp);
        let mut cost = if p.stance != 3 { 1 } else { 0 };
        for _ in 0..300 {
            if cur == target { return cost; }
            let Some((si, keys, c)) = self.ai_pick_in(i, cur, 3, mp, target, self.g.opts.rules >= 3) else { return 0 };
            // the original's route walker (0x22183) always STEPS along the first key (it pushes the first key code to the direction routine at 0x22310 / 0x2228c)
            // but CHARGES the cheapest candidate (after the +50 penalty): a tree or other dear square on the straight line costs what the cheapest neighbour costs
            // (traced with a hook in the running original: walker on a tree square, charge 1)
            let new_rules = self.g.opts.rules >= 3;
            let (dr, dc) = keys[if new_rules { 0 } else { si }].delta();
            cur = (cur.0 + dr, cur.1 + dc);
            cost += c as u32;
        }
        0
    }

    /// 0x218fc: the enemy people a defender could go after, (person, in view now, route cost). Visible ones on our side of the line,
    /// and question marks on our side.
    fn ai_scan(&self, i: usize) -> Vec<(usize, bool, u32)> {
        let side = self.side();
        let p = &self.g.persons[i];
        let (pos, mp) = ((p.row, p.col), p.mp);
        let mut v = vec![];
        if mp <= 0 || self.ai_mem.vis.len() != self.g.persons.len() { return v; }
        for e in (1 - side) * PER_SIDE..(2 - side) * PER_SIDE {
            let q = &self.g.persons[e];
            if q.status != Status::Free { continue; }
            let target = if self.ai_mem.vis[e] { if self.g.on_side(side as u8, q.col) { Some((q.row, q.col)) } else { None } }
                else { self.ai_mem.q[e].filter(|&(_, c)| c > 0 && self.g.on_side(side as u8, c)) };
            let Some(t) = target else { continue };
            if (pos.0 - t.0).abs().max((pos.1 - t.1).abs()) > mp { continue; }
            let c = self.ai_sim_cost(i, t);
            if c == 0 || c as i32 > mp { continue; }
            v.push((e, self.ai_mem.vis[e], c));
        }
        v
    }

    /// The defender loop of the original (0x1f4da): go after the nearest reachable intruder, seen or only remembered, and capture it.
    fn ai_defend(&mut self, i: usize, min_pct: u32) -> (bool, bool) {
        if self.g.persons[i].status != Status::Free { return (false, false); }
        let side = self.side();
        self.ai_step_ok = true;
        let cands = self.ai_scan(i);
        if std::env::var_os("CTF_AIDEFDEBUG").is_some() { // private test aid: what this defender knows and which way it could take
            let p = &self.g.persons[i]; eprintln!("p{i} at ({},{}) mp {} st {}: cands {cands:?}", p.row, p.col, p.mp, p.stance);
            for e in (1 - side) * PER_SIDE..(2 - side) * PER_SIDE { if self.g.persons[e].status != Status::Free { continue; } if self.ai_mem.vis.get(e) == Some(&true) || self.ai_mem.q.get(e).map_or(false, |q| q.is_some()) {
                let q = &self.g.persons[e]; eprintln!("    foe p{e} at ({},{}) vis {} seen {:?} q {:?} cost {}", q.row, q.col, self.ai_mem.vis[e], self.ai_mem.seen[e], self.ai_mem.q[e], self.ai_sim_cost(i, if self.ai_mem.vis[e] { (q.row, q.col) } else { self.ai_mem.q[e].unwrap() })); } }
        }
        // every way out of this block looks at the "somebody new in view" flag and starts the pass again when it is set (0x1f8a9)
        let new_rules = self.g.opts.rules >= 3;
        if cands.is_empty() { return (false, new_rules && self.ai_mem.fresh); }
        if self.g.persons[i].mp > 0 { self.demo_say(i, 0); }
        if self.g.persons[i].mp > 0 && self.g.persons[i].stance != 3 { self.ai_stance(i, 3); }
        let mut best: Option<(usize, u32)> = None;
        for &(e, _, c) in &cands { if c > 0 && c < 200 && best.map_or(true, |b| c < b.1) { best = Some((e, c)); } }
        let Some((e, cost)) = best else { return (false, new_rules && self.ai_mem.fresh) };
        if (self.g.persons[i].mp as u32) < cost { return (false, new_rules && self.ai_mem.fresh); }
        for _ in 0..400 {
            if self.mode == Mode::Won || self.g.persons[i].status != Status::Free || self.g.persons[e].status != Status::Free { return (true, false); }
            let p = &self.g.persons[i];
            let pos = (p.row, p.col);
            let q = &self.g.persons[e];
            let target = if self.ai_mem.vis[e] { (q.row, q.col) } else { match self.ai_mem.seen[e] { Some(t) => t, None => return (true, false) } };
            let dist = (pos.0 - target.0).abs().max((pos.1 - target.1).abs());
            if dist == 1 && self.ai_mem.vis[e] && (q.row, q.col) == target {
                self.g.persons[i].stance = 3;
                // the original attempts every capture its defender walked up to, however long the odds (recorded: 38% and 45% tries)
                let _ = min_pct;
                self.ai_forced_capture = true;
                let ev = self.capture_core(i, e);
                self.ai_forced_capture = false;
                match ev { Event::Captured { .. } => self.sfx(sound::Sfx::Fail), Event::CaptureFailed { .. } => self.sfx(sound::Sfx::Success), _ => {} }
                return (true, self.g.opts.rules >= 3 && self.ai_mem.fresh); // somebody new in view starts the pass again here too (0x1f8a9)
            }
            if dist == 0 {
                // got to the remembered square and nobody is there: stand up to look around (the rays reach further), forget the sighting, look again
                if self.g.persons[i].stance != 0 { self.ai_stance(i, 0); }
                let left = self.g.persons[i].mp > 0;
                self.ai_mem.seen[e] = None; self.ai_mem.q[e] = None;
                self.ai_sight_update();
                if self.g.opts.rules >= 3 {
                    // 0x1f7e2..0x1f8a6: nobody else to go after -> search on the way the lost one was heading; then the whole pass starts again
                    if !left { return (true, self.ai_mem.fresh); }
                    self.ai_step_ok = true;
                    if self.ai_scan(i).is_empty() {
                        self.ai_search_on(i, self.ai_mem.head.get(e).copied().unwrap_or(0));
                        if !self.ai_mem.fresh && self.mode != Mode::Won && self.g.persons[i].mp > 0 { self.ai_stance(i, 3); }
                    }
                    return (true, true);
                }
                let again = self.ai_scan(i);
                if !again.is_empty() { { let (_, r) = self.ai_defend(i, min_pct); return (true, r); } }
                if self.g.persons[i].mp > 0 { self.ai_stance(i, 3); }
                return (true, false);
            }
            if p.mp <= 0 { return (true, new_rules && self.ai_mem.fresh); }
            match self.ai_step(i, target) { Some(true) => return (true, false), Some(false) => { if self.ai_mem.fresh { return (true, true); } }, None => return (true, new_rules && self.ai_mem.fresh) }
        }
        let _ = side;
        (true, false)
    }

    /// 0x216c3: from the empty square run on in the direction `key` (the scan code of the lost person's last recorded move): 3 squares, or 2 or 1 when the
    /// points don't reach, stand up to look, and once more from there. Stops as soon as somebody comes into view.
    fn ai_search_on(&mut self, i: usize, key: u16) {
        let (dr, dc) = match key { 0x147 => (-1, -1), 0x148 => (-1, 0), 0x149 => (-1, 1), 0x14b => (0, -1), 0x14d => (0, 1), 0x14f => (1, -1), 0x150 => (1, 0), 0x151 => (1, 1), _ => return };
        for _ in 0..2 {
            if self.g.persons[i].stance != 3 { if self.g.persons[i].mp < 3 { return; } self.ai_stance(i, 3); }
            let p = &self.g.persons[i];
            let (row, col, mp) = (p.row, p.col, p.mp);
            let Some(goal) = [3, 2, 1].into_iter().map(|n| ((row + dr * n).clamp(1, 98), (col + dc * n).clamp(1, 198))).find(|&t| self.ai_sim_cost(i, t) as i32 <= mp + 1) else { return };
            loop {
                let p = &self.g.persons[i];
                if (p.row, p.col) == goal { break; }
                if p.mp <= 0 || self.ai_mem.fresh || self.ai_step(i, goal) != Some(false) { return; }
            }
            if self.ai_mem.fresh { return; }
            if self.g.persons[i].mp > 0 { self.ai_stance(i, 0); if self.ai_mem.fresh { return; } }
        }
    }

    /// 0x213da + 0x21101: a new wander goal near home for a defender that has nothing to hunt. Three kinds picked by rand()%3: a square in the
    /// 11x11 box round home, a square between the person and home, a square in the half of that stretch nearer to home (the far half
    /// when the person is west of home); then snapped to the nearest cover square (class >= 2, else >= 1) within `rings` rings inside the side's half.
    fn ai_wander_goal(&self, i: usize, rng: &mut Lcg) -> (i32, i32) {
        let side = self.side();
        let p = &self.g.persons[i];
        let ((pr, pc), (hr, hc)) = ((p.row, p.col), p.home);
        let (c, r, rings);
        match rng.next() % 3 {
            0 => { rings = 5; c = hc + rng.next() % 11 - 5; r = hr + rng.next() % 11 - 5; }
            1 => { rings = 10;
                c = if pc > hc { hc + rng.next() % (pc + 1 - hc) } else { pc + rng.next() % (hc + 1 - pc) };
                r = if pr > hr { hr + rng.next() % (pr + 1 - hr) } else { pr + rng.next() % (hr + 1 - pr) }; }
            _ => { rings = 8;
                c = if pc > hc { let d = pc + 2 - hc; hc + rng.next() % (d / 2) } else { let d = hc + 2 - pc; let r0 = rng.next() % (d / 2); pc + d / 2 + r0 };
                r = if pr > hr { let d = pr + 2 - hr; hr + rng.next() % (d / 2) } else { let d = hr + 2 - pr; let r0 = rng.next() % (d / 2); pr + d / 2 + r0 }; }
        }
        let (lo, hi) = if side == 0 { (1, 99) } else { (100, 198) };
        let ok = |r: i32, c: i32, cl: u8| -> bool {
            if r < 1 || r > 98 || c < lo || c > hi { return false; }
            let t = if self.ai_known(side, r, c) { self.g.tile(r, c) } else { 72 };
            vision_class(t) >= cl && self.g.person_at(r, c).is_none()
        };
        for cl in [2u8, 1] {
            if ok(r, c, cl) { return (r, c); }
            let (mut cc, mut rr, mut len, mut left) = (c - 1, r - 1, 2, rings);
            loop {
                for _ in 0..len { if ok(rr, cc, cl) { return (rr, cc); } cc += 1; }
                for _ in 0..len { if ok(rr, cc, cl) { return (rr, cc); } rr += 1; }
                for _ in 0..len { if ok(rr, cc, cl) { return (rr, cc); } cc -= 1; }
                for _ in 0..len { if ok(rr, cc, cl) { return (rr, cc); } rr -= 1; }
                cc -= 1; rr -= 1; len += 2; left -= 1;
                if left <= 0 { break; }
            }
        }
        (r, c)
    }

    /// 0x234CE: the first free square around `goal`; without one, around the square one column nearer to the middle line, twenty times at most.
    fn ai_beside(&self, goal: (i32, i32)) -> (i32, i32) {
        let side = self.side();
        let (r, mut c) = goal;
        for _ in 0..20 {
            for (dc, dr) in [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)] {
                let q = (r + dr, c + dc);
                if !(0..ROWS).contains(&q.0) || !(0..COLS).contains(&q.1) { continue; }
                let t = self.g.tile(q.0, q.1);
                if t >= 0x14 && (t != 0x29 || !self.ai_known(side, q.0, q.1)) && self.g.person_at(q.0, q.1).is_none() { return q; }
            }
            c += if side == 1 { -1 } else { 1 };
        }
        (r, c)
    }

    /// The second defender loop (0x1f8cc): a defender that is away from its goal walks there, in a stance drawn with the goal.
    fn ai_wander(&mut self, ai: &mut Ai, rng: &mut Lcg, i: usize) -> bool {
        let p = &self.g.persons[i];
        if p.status != Status::Free || p.mp <= 0 { return false; }
        let mut goal = ai.dgoal[i].unwrap_or(p.home);
        if (p.row, p.col) == goal { return false; }
        let mode;
        if ai.dmode[i] == 0x63 {
            mode = (rng.next() % 3 + 1) as u8;
            ai.dmode[i] = mode;
            goal = self.ai_wander_goal(i, rng);
            ai.dgoal[i] = Some(goal);
        } else {
            mode = ai.dmode[i];
            // 0x23592: a team mate with the same goal keeps it, this one takes a free square beside it
            if self.mine().any(|k| k != i && (ai.dgoal[k] == Some(goal) || ai.goal[k] == Some(goal))) {
                goal = self.ai_beside(goal);
                ai.dgoal[i] = Some(goal); }
        }
        self.demo_say(i, 1);
        self.ai_stance(i, mode);
        self.ai_step_ok = true;
        if self.g.persons[i].mp <= 1 { return false; }
        let hold: i32 = 1; // kept back for standing up at the end; lost when somebody new comes into view on the way (0x1fadf goes straight to the restart)
        self.g.persons[i].mp -= hold;
        self.ai_pref = 0;
        loop {
            let p = &self.g.persons[i];
            if p.mp <= 0 || (p.row, p.col) == goal { break; }
            match self.ai_step(i, goal) { Some(true) => return false, Some(false) => { if self.ai_mem.fresh { if self.g.opts.rules < 3 { self.g.persons[i].mp += hold; } return true; } }, None => break }
        }
        let p = &self.g.persons[i];
        if (p.row, p.col) == goal { ai.dmode[i] = 0x63; }
        self.g.persons[i].mp += 1;
        if self.g.persons[i].mp > 0 { self.ai_stance(i, 0); return self.g.opts.rules >= 3 && self.ai_mem.fresh; } // 0x1fb7b: standing up can show somebody new
        false
    }

    /// If a visible opponent stands next to `i` on its own side (or can be reached), try to capture it.
    fn ai_dist(&self, i: usize, e: usize) -> i32 { let (p, q) = (&self.g.persons[i], &self.g.persons[e]); (p.row - q.row).abs().max((p.col - q.col).abs()) }

    /// If a visible opponent stands next to `i` on its own side (or can be reached), try to capture it.
    fn ai_hunt(&mut self, i: usize, min_pct: u32) { self.ai_hunt_in(i, min_pct, false) }

    /// `chase`: attackers go after any visible opponent within movement range (original mode 0x62), not only intruders.
    fn ai_hunt_in(&mut self, i: usize, min_pct: u32, chase: bool) {
        let side = self.side();
        if self.g.persons[i].status != Status::Free || self.g.persons[i].mp < 3 { return; }
        let foes: Vec<usize> = self.visible_enemies().into_iter().filter(|&e| self.g.persons[e].status == Status::Free && (chase || self.g.on_side(side as u8, self.g.persons[e].col))).collect();
        let Some(&e) = foes.iter().min_by_key(|&&e| self.ai_dist(i, e)) else { return };
        if self.ai_dist(i, e) > 1 {
            if self.ai_dist(i, e) > if chase { (self.g.persons[i].mp - 3).max(1) } else { 12 } { return; }
            self.g.persons[i].stance = 3;
            let (er, ec) = (self.g.persons[e].row, self.g.persons[e].col);
            let spend = self.g.persons[i].mp - 3;
            self.ai_walk(i, spend, &move |_, cell, d| { let (rr, cc) = (cell as i32 % ROWS, cell as i32 / ROWS); if (rr - er).abs().max((cc - ec).abs()) == 1 { Some(d as i64) } else { None } });
            if self.mode == Mode::Won { return; }
        }
        if self.g.persons[i].status != Status::Free || self.g.persons[i].mp < 3 || self.ai_dist(i, e) != 1 { return; }
        self.g.persons[i].stance = 3;
        if self.g.capture_chance(i, e) < min_pct { return; }
        // the human sees the computer's capture replayed: a capture of one of his people sounds like his own failure and vice versa (0x1EB0A / 0x1EB18)
        match self.capture_core(i, e) { Event::Captured { .. } => self.sfx(sound::Sfx::Fail), Event::CaptureFailed { .. } => self.sfx(sound::Sfx::Success), _ => {} }
    }
}
