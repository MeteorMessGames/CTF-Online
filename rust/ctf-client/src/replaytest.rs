//! `CTF_REPLAYTEST=1 ctf-client <dir> BADLAND1.MAP 7`: plays several online-style turns with the real client code (steps,
//! stance changes, captures), saves each as a turn file and has the server's verifier replay it from the previous file.
use crate::*;
const ALL_DIRS: [Dir; 8] = [Dir::N, Dir::NE, Dir::E, Dir::SE, Dir::S, Dir::SW, Dir::W, Dir::NW];

fn core(b: &[u8]) -> ctf_formats::save::Core { ctf_formats::save::parse_core(b).expect("core") }

pub fn run(app: &mut App, dir: &str) {
    if let Some(v) = std::env::var_os("CTF_REPLAYTEST_OPTS") { app.g.opts = Options::decode(&v.to_string_lossy()); app.g.flag_remaining = app.g.opts.flag_captures_needed; let m = app.g.opts.move_pct[0]; for p in app.g.persons.iter_mut().take(PER_SIDE).filter(|p| p.status == Status::Free) { p.mp = base_mp(p.attrs.movement) * m / 100; } }
    let terrain = app.g.terrain.clone();
    let opts = app.g.opts.clone();
    let mut r = Lcg(0x77);
    // two opponents side by side on open ground at the dividing line, so the first turn contains a capture attempt
    let spot = (1..99).find(|&row| (98..=99).all(|c| (1..=3).contains(&move_class(app.g.tile(row, c))) && (1..=3).contains(&move_class(app.g.tile(row, c + 1))))).expect("open ground");
    app.g.persons[0].row = spot; app.g.persons[0].col = 99;
    app.g.persons[PER_SIDE].row = spot; app.g.persons[PER_SIDE].col = 100;
    let start = app.build_save(false);
    let mut prev = start.clone();
    let mut seed = ctf_verify::seed_from_bytes(&start);
    let (mut total, mut caps) = (0usize, 0usize);
    for turn in 0..8 {
        if turn > 0 {
            let l = load_save_with(dir, &prev, true, Some(terrain.clone()), Some(opts.clone())).expect("load");
            app.apply_loaded(l, true);
            seed = r.next() as u32 * 7919;
        }
        app.rng = ctf_verify::turn_rng(seed);
        app.actions.clear();
        let side = app.side();
        for i in side * PER_SIDE..(side + 1) * PER_SIDE {
            if app.g.persons[i].status != Status::Free { continue; }
            app.sel = i;
            if r.next() % 3 == 0 { app.set_stance((r.next() % 4) as u8); }
            for _ in 0..(r.next() % 14) { app.do_step(ALL_DIRS[(r.next() % 8) as usize]); }
            if app.g.persons[i].stance != 3 { app.set_stance(3); }
            for d in 0..app.g.persons.len() {
                if app.g.side_of(d) as usize != side && app.g.persons[d].status == Status::Free {
                    let (a, b) = (app.g.persons[i].clone(), &app.g.persons[d]);
                    if cheb(a.row, a.col, b.row, b.col) == 1 { let before = app.actions.len(); app.do_capture(); app.do_capture(); caps += app.actions.len() - before; }
                }
            }
        }
        app.end_turn();
        let fin = app.build_save(false);
        let acts = app.actions.clone();
        total += acts.len();
        let enc = ctf_verify::decode_actions(&ctf_verify::encode_actions(&acts)).expect("codec");
        match ctf_verify::verify_turn(&core(&prev), &core(&fin), &terrain, &opts, &enc, seed) {
            Ok(_) => {}
            Err(e) => { eprintln!("REPLAYTEST FAILED turn {turn}: {e}"); std::process::exit(1); }
        }
        // a doctored file must be refused: move someone one square further than the actions allow
        if turn == 1 {
            let mut bad = fin.clone();
            let mover = side;
            let off = 1 + 26 + 2 + 2 + (mover * 24) * ctf_formats::save::PERSON_LEN;
            bad[off + 2] = bad[off + 2].wrapping_add(3);
            assert!(ctf_verify::verify_turn(&core(&prev), &core(&bad), &terrain, &opts, &enc, seed).is_err(), "teleport accepted");
            let mut fewer = enc.clone(); fewer.pop();
            assert!(ctf_verify::verify_turn(&core(&prev), &core(&fin), &terrain, &opts, &fewer, seed).is_err() || enc.is_empty(), "missing action accepted");
        }
        prev = fin;
    }
    eprintln!("REPLAYTEST ok: 8 turns, {total} actions, {caps} capture actions");
}
