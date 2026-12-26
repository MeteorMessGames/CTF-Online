//! Exact turn-start movement-point check against the original (CAPFLAG2.EXE, routine 0x1B307).
//! tests/data/penalty_trace.txt: 8 loads of a patched turn file (13 people, failed-attempt counters 0..9, all three movement attributes,
//! customizer 25..300 %). The original's rand() state before the loop was recovered by inverting the Borland LCG from the state read after the
//! load; with the SAME state our engine's `turn_start_mp` (one rand() per failed attempt, people in slot order) gives every person's value.
use ctf_rules::{game::{Lcg, Rng}, turn_start_mp};

#[test]
fn turn_start_mp_exact_with_original_rand_stream() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/penalty_trace.txt")).unwrap();
    let mut n = 0;
    for line in text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()) {
        let (head, body) = line.split_once('|').unwrap();
        let h: Vec<u64> = head.split_whitespace().map(|x| x.parse().unwrap()).collect();
        let (pct, seed, pre) = (h[0] as i32, h[1] as u32, h[2]);
        let mut rng = Lcg(seed);
        for _ in 0..pre { rng.next(); } // an arrival's row roll comes first in the original
        for tok in body.split_whitespace() {
            let v: Vec<i32> = tok.split(',').map(|x| x.parse().unwrap()).collect();
            let got = turn_start_mp(v[0] as u8, pct, v[1] as u32, &mut || rng.next());
            assert_eq!(got, v[2], "pct {pct} attr {} attempts {}", v[0], v[1]);
            n += 1;
        }
    }
    assert!(n >= 100, "{n}");
}
