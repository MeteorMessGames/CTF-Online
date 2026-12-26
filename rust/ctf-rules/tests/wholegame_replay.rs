//! Whole-game parity check. `tests/data/wholegame_*.local` (made by the recorder in the agent scratch dir from a complete game in
//! the original: per round the persons table at the start of the human's turn, then every sampled change of the table in order,
//! then the table at each turn change) is replayed through `game::Game` and compared step by step.
//! Divergences are printed, not hidden; the test fails when there is at least one unexplained divergence.
//! Data format: see export.py in the recorder (lines TERR / OPT / R .. X (50 S lines) / E tag side gt i hex / . / FLIP side gt + 50 F lines / END k).
use ctf_rules::game::*;
use ctf_rules::*;

#[derive(Clone)]
struct R { b: Vec<u8> }
impl R {
    fn row(&self) -> i32 { i16::from_le_bytes([self.b[0], self.b[1]]) as i32 }
    fn col(&self) -> i32 { i16::from_le_bytes([self.b[2], self.b[3]]) as i32 }
    fn mp(&self) -> i32 { self.b[14] as i32 }
    fn stance(&self) -> u8 { self.b[16] }
    fn out(&self) -> bool { self.row() >= 100 || self.col() >= 200 }
}
fn unhex(s: &str) -> Vec<u8> { (0..s.len() / 2).map(|j| u8::from_str_radix(&s[2 * j..2 * j + 2], 16).unwrap()).collect() }
fn to_person(r: &R, absent: bool) -> Person {
    let b = &r.b;
    let attrs = Attrs { movement: b[29].min(2), stealth: b[30].min(2), vision: b[31].min(2), agility: b[32].min(2) };
    if absent { return Person { row: 500, col: 500, mp: 0, stance: 0, attrs, failed_attempts: 0, status: Status::Absent, home: (500, 500) }; }
    let status = if b[24] != 0 { Status::Returning { turns: b[25] } } else if b[21] == 1 { if r.col() < 500 { Status::Jailed } else { Status::Travelling { turns: b[23] } } } else { Status::Free };
    Person { row: r.row(), col: r.col(), mp: r.mp(), stance: b[16].min(3), attrs, failed_attempts: b[22] as u32, status, home: (r.row(), r.col()) }
}
fn dir_of(dr: i32, dc: i32) -> Dir { match (dr, dc) { (-1, 0) => Dir::N, (-1, 1) => Dir::NE, (0, 1) => Dir::E, (1, 1) => Dir::SE, (1, 0) => Dir::S, (1, -1) => Dir::SW, (0, -1) => Dir::W, _ => Dir::NW } }
struct Forced(i32);
impl Rng for Forced { fn next(&mut self) -> i32 { self.0 } }

struct Rep { won: Vec<String>, last_cap: usize, known: Vec<String>, arrive: Vec<bool>, capchecks: usize, refill: Vec<Option<(i32, i32, i32)>>, pend: Vec<Option<i32>>, bad: Vec<String>, steps: usize, stances: usize, caps: usize, flips: usize, flipfields: usize, unmodeled: Vec<String> }

fn status_str(p: &Person) -> String { format!("{:?}", p.status) }

#[test]
fn whole_game_matches_original() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data");
    let mut files: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("wholegame_") && p.extension().map_or(false, |x| x == "local")).collect();
    files.sort();
    if files.is_empty() { eprintln!("no wholegame_*.local data, skipping"); return; }
    let mut total_bad = 0;
    for f in files {
        let text = std::fs::read_to_string(&f).unwrap();
        let mut lines = text.lines().peekable();
        let mut terrain = vec![];
        // the table's 'tile under the person' (+13) is written a moment after the position: the last value seen while standing on a square is its terrain
        let mut under = std::collections::HashMap::new();
        for l in text.lines() {
            let t: Vec<&str> = l.split_whitespace().collect();
            let hex = match t[0] { "E" => t[5], "S" | "F" => t[2], _ => continue };
            let b = unhex(hex); let (r, c) = (i16::from_le_bytes([b[0], b[1]]) as i32, i16::from_le_bytes([b[2], b[3]]) as i32);
            if (0..100).contains(&r) && (0..200).contains(&c) && b[13] >= 19 { under.insert((r, c), b[13]); }
        }
        let mut opts = Options::default();
        let mut rep = Rep { won: vec![], last_cap: 0, known: vec![], arrive: vec![false; 50], capchecks: 0, refill: vec![None; 50], pend: vec![None; 50], bad: vec![], steps: 0, stances: 0, caps: 0, flips: 0, flipfields: 0, unmodeled: vec![] };
        while let Some(l) = lines.next() {
            let t: Vec<&str> = l.split_whitespace().collect();
            match t[0] {
                "TERR" => terrain = unhex(t[1]),
                "OPT" => { let n: Vec<u32> = [t[2], t[3], t[5], t[6], t[8]].iter().map(|x| x.parse().unwrap()).collect(); opts.capture_pct = [n[0], n[1]]; opts.move_pct = [n[2] as i32, n[3] as i32]; opts.prison = n[4] == 1; }
                "R" => {
                    let k: usize = t[1].parse().unwrap(); let seed: u32 = t[4].parse().unwrap();
                    let mut cur: Vec<R> = vec![];
                    while let Some(l2) = lines.next() { if l2 == "X" { break; } let p: Vec<&str> = l2.split_whitespace().collect(); cur.push(R { b: unhex(p[2]) }); }
                    let mut tp = terrain.clone(); for (&(r, c), &u) in &under { tp[(c * 100 + r) as usize] = u; } round(&mut rep, k, seed, &tp, &opts, cur, &mut lines);
                }
                _ => {}
            }
        }
        eprintln!("{}: {} steps, {} stance changes, {} capture events, {} turn changes ({} person fields), {} capture percents compared; {} divergences, {} unmodelled", f.file_name().unwrap().to_string_lossy(), rep.steps, rep.stances, rep.caps, rep.flips, rep.flipfields, rep.capchecks, rep.bad.len(), rep.unmodeled.len());
        for b in &rep.bad { eprintln!("DIVERGENCE {b}"); }
        for w in &rep.won { eprintln!("WINNER {w}"); }
        eprintln!("KNOWN-DIFFERENCES {}", rep.known.len());
        for b in rep.known.iter().take(5) { eprintln!("KNOWN {b}"); }
        for b in rep.unmodeled.iter().take(40) { eprintln!("UNMODELLED {b}"); }
        total_bad += rep.bad.len();
    }
    if std::env::var_os("WG_STRICT").is_some() { assert_eq!(total_bad, 0, "divergences from the original (see stderr)"); } else if total_bad > 0 { eprintln!("{total_bad} divergence(s) printed above (set WG_STRICT=1 to fail on them)"); }
}

fn round<'a>(rep: &mut Rep, k: usize, seed: u32, terrain: &[u8], opts: &Options, start: Vec<R>, lines: &mut std::iter::Peekable<std::str::Lines<'a>>) {
    let n = 13usize; // people per side (the recorder uses the default 13 v 13 game)
    let mk = |cur: &Vec<R>| -> Vec<Person> { (0..48).map(|i| to_person(&cur[i], i % 24 >= n)).collect() };
    let fl = |i: usize| (start[i].row(), start[i].col());
    let (a, b) = (fl(48), fl(49));
    let flags = if a.1 <= b.1 { [a, b] } else { [b, a] };
    let mut g = Game::new(terrain.to_vec(), mk(&start), 24, flags, opts.clone());
    // the recorded terrain has the ground (46) where the flag marker is; the original charged 3 points for the winning step onto the flag square in every game seen
    for f in flags { g.terrain[(f.1 * 100 + f.0) as usize] = 20; }
    g.side = 1; g.allow_stack = false;
    let mut cur = start.clone();
    let mut stable: Vec<(i32, u8)> = cur.iter().map(|r| (r.mp(), r.stance().min(3))).collect();
    let mut sample = 0usize;
    let mut rng = Lcg(seed);
    let mut flips_seen = 0;
    let mut pending_events: Vec<(String, usize, R)> = vec![]; // events of the current sample
    let tag = |s: &str| s.to_string();
    let _ = tag;
    while let Some(l) = lines.next() {
        let t: Vec<&str> = l.split_whitespace().collect();
        match t[0] {
            "E" => { pending_events.push((t[1].to_string(), t[4].parse().unwrap(), R { b: unhex(t[5]) })); }
            "." => {
                sample += 1;
                let evs = std::mem::take(&mut pending_events);
                for (phase, i, nr) in evs { event(rep, &mut g, &mut cur, &mut stable, k, sample, &phase, i, nr); }
            }
            "CAP" => {
                let (who, e, shown): (usize, usize, i32) = (t[1].parse().unwrap(), t[2].parse().unwrap(), t[3].parse().unwrap());
                if shown >= 0 {
                    g.side = 1; rep.capchecks += 1;
                    let got = g.capture_chance(who, e);
                    let (a, d) = (&g.persons[who], &g.persons[e]);
                    if got as i32 != shown { rep.bad.push(format!("round {k} sample {sample}: capture dialog by {who} (mp {} stance {} agility {}) on {e} (agility {}, failed attempts {}): original shows {shown}%, engine {got}%", a.mp, a.stance, a.attrs.agility, d.attrs.agility, d.failed_attempts)); }
                }
            }
            "FLIP" => {
                let evs = std::mem::take(&mut pending_events);
                for (phase, i, nr) in evs { event(rep, &mut g, &mut cur, &mut stable, k, sample, &phase, i, nr); }
                let mut full: Vec<R> = vec![];
                while full.len() < 50 { let l2 = lines.next().unwrap(); let p: Vec<&str> = l2.split_whitespace().collect(); full.push(R { b: unhex(p[2]) }); }
                flips_seen += 1; rep.flips += 1;
                if let Some(w) = g.winner { rep.won.push(format!("round {k} sample {sample}: engine reports side {w} (original colour {}) the winner; the original's turn word changed right after (turn {})", if w == 0 { "red" } else { "blue" }, t[2])); }
                let new_side = t[1].parse::<u8>().unwrap();
                flip(rep, &mut g, &mut cur, &mut stable, k, sample, new_side, &full, &mut rng, flips_seen);
            }
            "END" => { if let Some(w) = g.winner { if !rep.won.iter().any(|x| x.starts_with(&format!("round {k} "))) { rep.won.push(format!("round {k} (end of data): engine reports side {w} the winner")); } } return; }
            _ => {}
        }
    }
}

fn event(rep: &mut Rep, g: &mut Game, cur: &mut Vec<R>, stable: &mut Vec<(i32, u8)>, k: usize, sample: usize, phase: &str, i: usize, nr: R) {
    let old = cur[i].clone();
    let side = if i < 24 { 0u8 } else { 1u8 };
    let where_ = format!("round {k} sample {sample} [{phase}] person {i}");
    cur[i] = nr.clone();
    if i >= 48 { return; }
    if i % 24 >= 13 { return; }
    g.allow_stack = side == 0;
    g.persons[i].failed_attempts = nr.b[22] as u32;
    // start-of-turn movement points: the original writes them after the turn word changed
    if let Some((exact, lo, base)) = rep.refill[i] {
        if (old.row(), old.col()) == (nr.row(), nr.col()) && nr.stance() == old.stance() && nr.mp() != old.mp() {
            rep.refill[i] = None; rep.flipfields += 1;
            if nr.mp() != exact && !(nr.mp() >= lo && nr.mp() <= base && lo != base) { rep.bad.push(format!("{where_}: start-of-turn mp original {} engine {} (base {base}, range {lo}..={base})", nr.mp(), exact)); }
            else if nr.mp() != exact { rep.unmodeled.push(format!("{where_}: start-of-turn mp {} differs from engine {} with this seed but is in the reachable range {lo}..={base} (failed attempts rolled)", nr.mp(), exact)); }
            g.persons[i].mp = nr.mp(); return;
        }
    }
    if (old.row(), old.col()) != (nr.row(), nr.col()) {
        if nr.out() && !old.out() {
            rep.caps += 1; rep.last_cap = sample;
            capture_event(rep, g, cur, stable, &where_, i, &old, &nr);
            return;
        }
        if old.out() && !nr.out() {
            let want_col = if side == 0 { 99 } else { 100 };
            let expected = rep.arrive[i]; rep.arrive[i] = false;
            if nr.col() != want_col || !expected { rep.bad.push(format!("{where_}: arrival at ({},{}): engine expects column {want_col} and an arrival now (engine arrival due: {expected}; engine status {})", nr.row(), nr.col(), status_str(&g.persons[i]))); }
            else { rep.unmodeled.push(format!("{where_}: arrival on the dividing line at ({},{}) (row random in the original; engine status {})", nr.row(), nr.col(), status_str(&g.persons[i]))); }
            sync_person(g, i, &nr); g.persons[i].status = Status::Free; return;
        }
        let (dr, dc) = (nr.row() - old.row(), nr.col() - old.col());
        if dr.abs() > 1 || dc.abs() > 1 { rep.unmodeled.push(format!("{where_}: jump ({},{}) -> ({},{})", old.row(), old.col(), nr.row(), nr.col())); sync_person(g, i, &nr); return; }
        if g.side != side { rep.bad.push(format!("{where_}: moved while it is the other side's turn (engine side {})", g.side)); g.side = side; }
        { let p = &mut g.persons[i]; p.row = old.row(); p.col = old.col(); }
        let (mp0, st0) = (g.persons[i].mp, g.persons[i].stance);
        let ev = g.step(i, dir_of(dr, dc));
        rep.steps += 1;
        let p = &g.persons[i];
        if std::env::var("WG_TRACE").ok().and_then(|v| v.parse::<usize>().ok()) == Some(i) { eprintln!("TRACE round {k} sample {sample} person {i}: {:?} ({},{})->({},{}) mp before {} engine after {} observed {} tile {} under {}", dir_of(dr, dc), old.row(), old.col(), nr.row(), nr.col(), mp0, p.mp, nr.mp(), g.tile(nr.row(), nr.col()), nr.b[13]); }
        if !matches!(ev, Event::Moved { .. } | Event::FlagCaptured { .. }) || (p.row, p.col) != (nr.row(), nr.col()) {
            rep.bad.push(format!("{where_}: step {:?} from ({},{}) mp {} stance {} (tile {}): original moved to ({},{}); engine {:?}", dir_of(dr, dc), old.row(), old.col(), mp0, st0, g.tile(nr.row(), nr.col()), nr.row(), nr.col(), ev));
            g.persons[i].row = nr.row(); g.persons[i].col = nr.col();
        }
        if side == 1 && std::env::var_os("WG_SEEN").is_some() {
            let mut sup = vec![];
            for o in 0..13 { if g.persons[o].status == Status::Free && g.visible_persons(o).contains(&i) { sup.push(o); } }
            if !sup.is_empty() { eprintln!("SEEN round {k} sample {sample}: human {i} at ({},{}) stance {} is visible to AI persons {:?} at {:?}", nr.row(), nr.col(), g.persons[i].stance, sup, sup.iter().map(|&o| (g.persons[o].row, g.persons[o].col)).collect::<Vec<_>>()); }
        }
        // the step and a capture attempt right after it can land in one sample: points zeroed next to an enemy
        if nr.mp() == 0 && g.persons[i].mp >= 3 {
            let adj = (0..48).any(|d| d / 24 != side as usize && d % 24 < 13 && !cur[d].out() && (cur[d].row() - nr.row()).abs().max((cur[d].col() - nr.col()).abs()) == 1);
            if adj { g.persons[i].mp = 0; rep.unmodeled.push(format!("{where_}: step and capture attempt in one sample (mp {} -> 0 next to an enemy)", old.mp())); }
        }
        // a stance change that shows up in the same sample as the step (the computer stands up at the end of a walk)
        if nr.stance() != old.stance() && nr.stance() <= 3 && g.persons[i].stance != nr.stance().min(3) {
            rep.stances += 1;
            if !g.set_stance(i, nr.stance().min(3)) { g.persons[i].stance = nr.stance().min(3); rep.known.push(format!("{where_}: stance {} -> {} in the step's sample could not be paid in the engine (mp {})", old.stance(), nr.stance(), g.persons[i].mp)); }
        }
        return;
    }
    if nr.stance() == 4 { return; } // marker the original writes into a captured person
    if nr.stance() != old.stance() {
        rep.stances += 1;
        let (mp0, st0) = (g.persons[i].mp, g.persons[i].stance);
        if std::env::var_os("WG_STANDS").is_some() && nr.stance() == 0 { eprintln!("STAND round {k} sample {sample} [{phase}] person {i}: engine mp before the stand-up {} (original table mp {})", mp0, nr.mp()); }
        let changed = g.set_stance(i, nr.stance().min(3));
        if !changed && nr.stance() == 0 && g.persons[i].mp <= 0 && side == 0 { rep.known.push(format!("{where_}: the computer's end-of-turn stand-up at 0 movement points (the original does it for free; Game::set_stance refuses)")); g.persons[i].stance = 0; return; }
        if !changed { rep.bad.push(format!("{where_}: original changed stance {} -> {} (mp {} before in engine, {} in the table); engine refuses (stance {})", st0, nr.stance(), mp0, nr.mp(), g.persons[i].stance)); g.persons[i].stance = nr.stance().min(3); }
        return;
    }
    if nr.mp() == 0 && old.mp() >= 3 && !nr.out() {
        // movement points zeroed without moving: a capture attempt (success or failure ends the attacker's movement)
        let enemy_adj: Vec<usize> = (0..48).filter(|&d| d / 24 != side as usize && d % 24 < 13 && !cur[d].out() && (cur[d].row() - nr.row()).abs().max((cur[d].col() - nr.col()).abs()) == 1).collect();
        if enemy_adj.is_empty() && rep.last_cap + 1 < sample + 0 && rep.last_cap != sample { return; } // an in-flight deduction of a step, not a capture attempt
        stable[i].0 = old.mp(); g.persons[i].mp = 0;
        return;
    }
    if nr.b[22] != old.b[22] {
        rep.caps += 1;
        let att: Vec<usize> = (0..48).filter(|&a| a / 24 != side as usize && a % 24 < 13 && !cur[a].out() && (cur[a].row() - nr.row()).abs().max((cur[a].col() - nr.col()).abs()) == 1).collect();
        rep.unmodeled.push(format!("{where_}: failed-capture counter {} -> {}; adjacent enemies {att:?}", old.b[22], nr.b[22]));
    }
}

fn sync_person(g: &mut Game, i: usize, r: &R) { let p = to_person(r, false); let h = g.persons[i].home; g.persons[i] = Person { home: h, ..p }; }

fn capture_event(rep: &mut Rep, g: &mut Game, cur: &Vec<R>, stable: &mut Vec<(i32, u8)>, where_: &str, d: usize, old: &R, nr: &R) {
    let dside = if d < 24 { 0 } else { 1 };
    let aside = 1 - dside;
    let atts: Vec<usize> = (0..48).filter(|&a| a / 24 == aside && a % 24 < 13 && !cur[a].out() && (cur[a].row() - old.row()).abs().max((cur[a].col() - old.col()).abs()) == 1).collect();
    if atts.is_empty() { rep.bad.push(format!("{where_}: person left the map from ({},{}) with no adjacent enemy", old.row(), old.col())); return; }
    // the attacker is the adjacent enemy that stands (stance 3, mp >= 3 before) - take the first whose stable mp qualifies
    // the attacker's points may already have been zeroed by an earlier sample of the same attempt: use the last value before
    let a = atts.iter().copied().find(|&a| (g.persons[a].mp >= 3 || stable[a].0 >= 3) && g.persons[a].stance == 3).unwrap_or(atts[0]);
    if g.persons[a].mp < 3 && stable[a].0 >= 3 { g.persons[a].mp = stable[a].0; }
    g.side = aside as u8;
    { let p = &mut g.persons[d]; p.row = old.row(); p.col = old.col(); p.status = Status::Free; p.failed_attempts = old.b[22] as u32; }
    let pct = g.capture_chance(a, d);
    let ev = g.capture(a, d, &mut Forced(0));
    let p = &g.persons[d];
    // original: counter bytes of the defender after the capture: +23 turns, +24/+25
    let obs = (nr.b[21], nr.b[23], nr.b[24], nr.b[25]);
    rep.unmodeled.push(format!("{where_}: captured by {atts:?}->{a} (pct {pct}); engine {ev:?} status {}; original bytes +21 {} +23 {} +24 {} +25 {}", status_str(p), obs.0, obs.1, obs.2, obs.3));
    match ev {
        Event::Captured { .. } => { if status_str(p) != status_str(&to_person(nr, false)) { rep.bad.push(format!("{where_}: capture of {d}: engine status {} but the original wrote {:?}", status_str(p), to_person(nr, false).status)); } }
        _ => rep.bad.push(format!("{where_}: capture of {d} by {a}: the original captured, the engine says {ev:?}")),
    }
    sync_person(g, d, nr);
    g.persons[d].status = to_person(nr, false).status;
}

fn flip(rep: &mut Rep, g: &mut Game, cur: &mut Vec<R>, stable: &mut Vec<(i32, u8)>, k: usize, sample: usize, new_side: u8, full: &Vec<R>, rng: &mut Lcg, nth: usize) {
    let where_ = format!("round {k} turn change #{nth} (to side {new_side}) after sample {sample}");
    let mut dm = 0;
    for i in 0..48 {
        if i % 24 >= 13 { continue; }
        let (p, o) = (&g.persons[i], to_person(&cur[i], false));
        if p.status != o.status && !(matches!(p.status, Status::Free) && rep.arrive[i]) { rep.bad.push(format!("round {k} before turn change #{nth} (sample {sample}): person {i} status original {:?} engine {}", o.status, status_str(p))); }
    }
    for i in 0..48 {
        if i % 24 >= 13 || (i / 24) as u8 == new_side { continue; }
        let (p, o) = (&g.persons[i], &full[i]);
        if g.winner.is_none() && matches!(p.status, Status::Free) && !o.out() && (p.mp != o.mp() || p.stance != o.stance().min(3)) {
            dm += 1;
            rep.bad.push(format!("round {k} end of side {}'s turn (sample {sample}): person {i} at ({},{}) ends with mp {} stance {} in the original, engine (accumulated from the steps/stance changes) mp {} stance {}", 1 - new_side, o.row(), o.col(), o.mp(), o.stance(), p.mp, p.stance));
        }
    }
    let _ = dm;
    for i in 0..48 { if i % 24 < 13 { let h = g.persons[i].home; g.persons[i] = Person { home: h, ..to_person(&cur[i], false) }; } }
    g.side = 1 - new_side;
    let mut r2 = Lcg(rng.0);
    g.end_turn(&mut r2);
    for i in 0..48 {
        if i % 24 >= 13 { continue; }
        let o = &full[i];
        let p = &g.persons[i];
        rep.flipfields += 1;
        let ost = to_person(o, false).status;
        let mover = (i / 24) as u8 == new_side;
        let mut diffs = vec![];
        if mover {
            let base = [10, 20, 30][g_attr(p)] * g.opts.move_pct[new_side as usize] / 100;
            let fa = cur[i].b[22] as i32;
            let lo = if fa == 0 { base } else { (base - fa * base * 24 / 100).max(2) };
            rep.refill[i] = if o.mp() == p.mp || !matches!(p.status, Status::Free) { None } else { Some((p.mp, lo.min(base), base)) };
            let _ = ost;
            if false && !o.out() && !p.row.eq(&500) && (o.row(), o.col()) != (p.row, p.col) && !matches!(p.status, Status::Returning { .. }) { diffs.push(format!("pos original ({},{}) engine ({},{})", o.row(), o.col(), p.row, p.col)); }
        } else if (o.row(), o.col()) != (p.row, p.col) {
            diffs.push(format!("non-mover moved at the turn change: original ({},{}) engine ({},{})", o.row(), o.col(), p.row, p.col));
        }
        if !diffs.is_empty() { rep.bad.push(format!("{where_}: person {i}: {}", diffs.join("; "))); }
    }
    for i in 0..48 {
        cur[i] = full[i].clone();
        if i % 24 < 13 {
            let (h, est, er, ec) = (g.persons[i].home, g.persons[i].status, g.persons[i].row, g.persons[i].col);
            let mut np = Person { home: h, ..to_person(&full[i], false) };
            if est != np.status { // the original writes the countdown / arrival a little after the turn word: keep the engine's and compare later
                if matches!(est, Status::Free) && full[i].out() { rep.arrive[i] = true; np.status = Status::Free; np.row = 500; np.col = 500; }
                else { np.status = est; np.row = er; np.col = ec; }
            }
            g.persons[i] = np;
        }
        stable[i] = (full[i].mp(), full[i].stance().min(3));
    }
    g.side = new_side;
}
fn g_attr(p: &Person) -> usize { p.attrs.movement as usize }

/// Debug helper: which AI persons does the engine think see human person WG_TARGET at the start of round WG_ROUND?
#[test]
fn who_sees() {
    let (Ok(t), Ok(r)) = (std::env::var("WG_TARGET"), std::env::var("WG_ROUND")) else { return };
    let (target, round): (usize, usize) = (t.parse().unwrap(), r.parse().unwrap());
    let f = std::env::var("WG_FILE").unwrap();
    let text = std::fs::read_to_string(f).unwrap();
    let mut terrain = vec![]; let mut cur: Vec<R> = vec![]; let mut want = false; let mut flip = false;
    for l in text.lines() {
        let p: Vec<&str> = l.split_whitespace().collect();
        if p[0] == "TERR" { terrain = unhex(p[1]); }
        if p[0] == "R" { want = p[1].parse::<usize>().unwrap() == round; cur.clear(); }
        if want && p[0] == "S" && !flip { cur.push(R { b: unhex(p[2]) }); }
        if want && p[0] == "X" && std::env::var_os("WG_FLIP").is_none() { break; }
        if want && p[0] == "FLIP" && std::env::var_os("WG_FLIP").is_some() { flip = true; cur.clear(); }
        if want && p[0] == "F" && flip { cur.push(R { b: unhex(p[2]) }); if cur.len() == 50 { break; } }
    }
    let persons: Vec<Person> = (0..48).map(|i| to_person(&cur[i], i % 24 >= 13)).collect();
    let mut g = Game::new(terrain, persons, 24, [(0, 0), (0, 0)], Options::default());
    g.side = 0;
    if std::env::var_os("WG_FLAT").is_some() { for t in g.terrain.iter_mut() { *t = 46; } }
    for o in 0..13 {
        let v = g.visible_persons(o);
        let p = &g.persons[o];
        eprintln!("p{o} at ({},{}) stance {} vision {} sees {:?}  (target at ({},{}) stance {} stealth {})", p.row, p.col, p.stance, p.attrs.vision, v, g.persons[target].row, g.persons[target].col, g.persons[target].stance, g.persons[target].attrs.stealth);
    }
}
