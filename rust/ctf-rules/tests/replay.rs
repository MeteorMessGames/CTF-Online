//! Replay-verification: a move trace recorded from the real DOSBox game (tools/ctfsim.py) is fed to the
//! engine and every step (position and movement points) must match. Terrain is read from a local, git-ignored dump.
use ctf_rules::game::*;
use ctf_rules::*;

fn dir(s: &str) -> Dir { match s { "N" => Dir::N, "NE" => Dir::NE, "E" => Dir::E, "SE" => Dir::SE, "S" => Dir::S, "SW" => Dir::SW, "W" => Dir::W, _ => Dir::NW } }

#[test]
fn walk_trace_matches_original() {
    let Ok(terrain) = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/terrain.local")) else { eprintln!("no local terrain dump, skipping"); return; };
    let trace = include_str!("data/replay_trace.txt");
    let mut lines = trace.lines();
    let h: Vec<i32> = lines.next().unwrap().split_whitespace().skip(1).map(|x| x.parse().unwrap()).collect();
    let attrs = Attrs { agility: 1, movement: 2, stealth: 1, vision: 1 };
    let bob = Person { row: h[0], col: h[1], mp: h[2], stance: h[3] as u8, attrs, failed_attempts: 0, status: Status::Free, home: (0, 0) };
    let mut g = Game::new(terrain, vec![bob.clone(), Person { row: 90, col: 190, ..bob }], 1, [(27, 30), (59, 188)], Options::default());
    let (mut bad, mut bumps, mut total) = (0, 0, 0);
    let mut pending: Option<(i32, i32, i32)> = None; // engine result of a step whose recorded 'after' looked stale
    for l in lines {
        let t: Vec<&str> = l.split_whitespace().collect();
        let n: Vec<i32> = [t[1], t[2], t[3], t[5], t[6], t[7]].iter().map(|x| x.parse().unwrap()).collect();
        if let Some(want) = pending.take() {
            // The recorder read the person between the point deduction (0xF93B) and the position commit (0xFC53): the next
            // recorded start must be exactly where the engine put the person.
            if (n[0], n[1], n[2]) != want { bad += 1; eprintln!("STALE-READ not explained, next start {:?} vs engine {:?}", (n[0], n[1], n[2]), want); }
        }
        g.persons[0].row = n[0]; g.persons[0].col = n[1]; g.persons[0].mp = n[2];
        g.step(0, dir(t[0]));
        let got = (g.persons[0].row, g.persons[0].col, g.persons[0].mp);
        total += 1;
        if got != (n[3], n[4], n[5]) {
            // Former "anomaly": the original deducts the points in the move validator (0xF93B) and writes the new position later,
            // in the step commit (0xFC53). The recorder sampled in between, so the 'after' position is stale; the next
            // recorded start proves the step happened (checked above through `pending`).
            let spent = n[2] - n[5];
            if (n[3], n[4]) == (n[0], n[1]) && spent == n[2] - got.2 { bumps += 1; pending = Some(got); } else { bad += 1; eprintln!("MISMATCH {l}: engine {:?}", got); }
        }
    }
    eprintln!("{total} steps, {bumps} charged-but-no-move anomalies");
    assert_eq!(bad, 0);
    assert!(bumps * 25 <= total, "too many anomalies");
}


#[test]
fn capture_percent_trace_matches_original() {
    let trace = include_str!("data/capture_trace.txt");
    let (mut bad, mut n, mut none) = (0, 0, 0);
    for l in trace.lines() {
        let v: Vec<i64> = l.split(|c: char| c == ' ' || c == '>').filter(|x| !x.is_empty() && *x != "-").map(|x| x.parse().unwrap()).collect();
        let shown = *v.last().unwrap();
        if shown < 0 { none += 1; continue; } // game showed no probability dialog for this case
        let (mp, att, def, prior, pct) = (v[0] as u32, v[1] as u32, v[2] as u32, v[3] as u32, v[4] as u32);
        let got = capture_percent(mp, pct, att, def, prior);
        n += 1;
        if got as i64 != shown { bad += 1; eprintln!("MISMATCH {l}: engine {got}"); }
    }
    eprintln!("{n} capture probabilities, {bad} mismatches, {none} without dialog");
    assert!(n >= 40 && bad == 0);
}

/// Turn-change movement points observed in the real game (file saved at end of turn, loaded by the other side).
/// (base MP for the movement attribute, failed attempts made against the person last turn, MP the game gave).
const TURN_START_OBS: [(i32, u32, i32); 13] = [
    (30, 0, 30), (20, 1, 18), (30, 2, 23), (20, 3, 11), (30, 4, 12), (10, 0, 10), (20, 1, 17),
    (30, 2, 19), (20, 3, 11), (30, 4, 13), (20, 1, 18), (20, 2, 16), (30, 3, 15),
];

#[test]
fn turn_start_mp_is_reachable_with_original_rolls() {
    // Each failed attempt rolls r in 10..=24 (percent of base); MP never drops below 2 after a step.
    fn reachable(attr: u8, k: u32, want: i32) -> bool {
        let mut stack = vec![(0u32, -1i32)];
        let _ = &mut stack;
        fn go(attr: u8, k: u32, want: i32, left: u32, rolls: &mut Vec<i32>) -> bool {
            if left == 0 {
                let mut it = rolls.clone().into_iter();
                return turn_start_mp(attr, 100, k, &mut || it.next().unwrap()) == want;
            }
            for r in 10..=24 { rolls.push(r - 10); if go(attr, k, want, left - 1, rolls) { rolls.pop(); return true; } rolls.pop(); }
            false
        }
        go(attr, k, want, k, &mut vec![])
    }
    for &(base, k, got) in &TURN_START_OBS {
        let attr = match base { 10 => 0, 20 => 1, _ => 2 };
        assert!(reachable(attr, k, got), "base {base}, {k} failed attempts -> {got} not reachable");
    }
}
