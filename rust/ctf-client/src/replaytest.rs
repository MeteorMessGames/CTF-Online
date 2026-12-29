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
    let (mut total, mut caps, mut placed) = (0usize, 0usize, 0usize); let mut turns = 0; let mut kept = 0;
    let mut pairs: Vec<(usize, usize)> = vec![];
    for turn in 0..8 {
        if turn > 0 {
            let l = load_save_with(dir, &prev, true, Some(terrain.clone()), Some(opts.clone())).expect("load");
            app.apply_loaded(l, true);
            seed = r.next() as u32 * 7919;
        }
        app.rng = ctf_verify::turn_rng(seed);
        app.actions.clear();
        let side = app.side();
        if turn > 0 {
            // captures watched in the playback of an online turn leave the turn's random stream alone
            app.online = Some(online::Online::Game { id: 0 });
            app.mode = Mode::Playback; for _ in 0..turn { app.start_anim(50, 50); } app.anim = None; app.mode = Mode::Play;
            // on one turn the side first arranges its team: the turn is replayed from that board
            if turn == 2 {
                app.begin_placement(vec![side], placement::After::Play); app.popup = None;
                let free = |app: &App, r: i32, c: i32| (1..99).contains(&r) && (1..199).contains(&c) && app.g.on_side(side as u8, c) && (1..=3).contains(&move_class(app.g.tile(r, c))) && app.g.person_at(r, c).is_none() && !app.g.flags.contains(&(r, c));
                for i in side * PER_SIDE..(side + 1) * PER_SIDE {
                    let p = app.g.persons[i].clone();
                    if p.status != Status::Free || app.g.person_at(p.row, p.col) != Some(i) { continue; }
                    if let Some((dr, dc)) = [(2, 1), (-2, 1), (1, -2), (-1, -2)].into_iter().find(|d| free(app, p.row + d.0, p.col + d.1)) { app.placing_click(p.row, p.col); app.placing_click(p.row + dr, p.col + dc); placed += 1; }
                }
                // opponents who came over stand next to some of them, for captures right after the playback
                for i in side * PER_SIDE..(side + 1) * PER_SIDE {
                    let p = app.g.persons[i].clone();
                    if p.status != Status::Free { continue; }
                    let Some(d) = ((1 - side) * PER_SIDE..(2 - side) * PER_SIDE).find(|&d| app.g.persons[d].status == Status::Free && !pairs.iter().any(|q: &(usize, usize)| q.1 == d)) else { break };
                    if let Some(k) = ALL_DIRS.iter().map(|k| k.delta()).find(|k| free(app, p.row + k.0, p.col + k.1)) { app.g.persons[d].row = p.row + k.0; app.g.persons[d].col = p.col + k.1; pairs.push((i, d)); }
                }
                assert!(app.popup.is_none() && placed > 0, "placement: {:?}", app.popup);
                app.placing_finish();
                prev = app.start_snapshot.take().expect("the arranged board");
            }
            app.online = None;
            for (i, d) in pairs.drain(..) { if app.g.persons[i].stance != 3 { app.sel = i; app.set_stance(3); } let n = app.actions.len(); app.confirm = Some((i, d)); app.do_capture(); caps += app.actions.len() - n; }
        }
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
        let hits = app.g.flag_hits;
        app.end_turn();
        app.g.flag_hits = hits; // (an online turn keeps these notices for the opponent)
        let (fin, scroll) = (app.build_save(false), app.scroll);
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
            let fewer = vec![];
            assert!(ctf_verify::verify_turn(&core(&prev), &core(&fin), &terrain, &opts, &fewer, seed).is_err() || enc.is_empty(), "missing actions accepted");
        }
        // the game closed in the middle of the turn and opened again (twice) gives the very same turn file
        let won = app.g.winner.is_some();
        if turn > 0 {
            for cut in [acts.len() / 3, acts.len()] {
                app.mode = Mode::Pass;
                let l = load_save_with(dir, &prev, true, Some(terrain.clone()), Some(opts.clone())).expect("load");
                app.apply_loaded(l, true); app.rng = ctf_verify::turn_rng(seed); app.actions.clear(); app.apply_darkness(); app.update_explored();
                app.online = Some(online::Online::Game { id: 0 });
                app.keep_redo(&acts[..cut]); if app.mode != Mode::Won { app.keep_redo(&acts[cut..]); }
                if won { assert!(app.g.winner.is_some() && acts.starts_with(&app.actions), "turn {turn}: the win is lost"); app.mode = Mode::Pass; app.won_fill = None; kept += 1; continue; } // (this test plays on after a win, the game does not)
                assert!(app.actions == acts, "turn {turn}: the moves changed when they were made again");
                app.popup = None; app.online = None;
                let hits = app.g.flag_hits; app.end_turn(); app.g.flag_hits = hits; app.scroll = scroll; // (the file also holds where the view stands)
                let again = app.build_save(false);
                let bad: Vec<usize> = (0..fin.len().max(again.len())).filter(|&i| fin.get(i) != again.get(i))
                    // on turn 2 this test itself puts opponents elsewhere: of the caught ones the file keeps the ground they stood on before
                    .filter(|&i| { let (q, n) = (i.wrapping_sub(31), ctf_formats::save::PERSON_LEN); !(turn == 2 && q % n == 13 && app.g.persons.get(q / n).map_or(false, |p| p.status != Status::Free)) })
                    // in the dark, the ground lit from where people stood before they were arranged is not lit again: only the view layers at the end of the file show it
                    .filter(|&i| !(turn == 2 && opts.darkness != [false; 2] && i >= 10850)).collect();
                if !bad.is_empty() { for &i in bad.iter().take(12) { let q = i as i32 - 31; eprintln!("  byte {i}: person {} offset {}: {:?} {:?}", q / ctf_formats::save::PERSON_LEN as i32, q % ctf_formats::save::PERSON_LEN as i32, fin.get(i), again.get(i)); } eprintln!("REPLAYTEST FAILED turn {turn}: going on after move {cut} of {} gives another file ({} of {} bytes, from {}; lengths {} {})", acts.len(), bad.len(), fin.len(), bad[0], fin.len(), again.len()); std::process::exit(1); }
                kept += 1;
            }
        }
        prev = fin; turns += 1;
        if won { break; }
    }
    eprintln!("REPLAYTEST ok: {turns} turns, {total} actions, {caps} capture actions, {placed} people placed, {kept} turns gone on with");
}

/// `CTF_FOGTEST=1 ctf-client <dir> BADLAND1.MAP 7`: plays turns and checks that the wide picture gives nothing away. Its squares must look exactly as in
/// the 20 x 20 view, unexplored ground must be black, and moving everything the player cannot know about must not change one pixel.
pub fn fog(app: &mut App) {
    let shot = |app: &mut App, size: Option<(usize, usize)>, at: (i32, i32)| -> Canvas {
        let (w, h) = size.unwrap_or((W, H));
        app.view = size.map_or((VIEW, VIEW), |(w, h)| (h as i32 / TILE, (w as i32 - 160) / TILE));
        app.pic = (w as i32, h as i32); app.scroll = (at.0.clamp(-1, ROWS - app.view.0), at.1.clamp(0, COLS - app.view.1));
        let mut cv = Canvas { buf: vec![0; w * h], w, h }; draw(app, &mut cv, Filter::Sharp, false); cv
    };
    let clear = |app: &mut App| { app.popup = None; app.confirm = None; app.menu = None; app.gmap = false; app.step_anim = None; app.anim = None; app.cap_show = None; app.end_ask = false; app.move_dlg = false; app.callout_box = None; app.learn_queue.clear(); app.after_more.clear(); app.title = None; app.ai_playback = false; app.pb_ask = 0; app.pb_resume = false; };
    let mut r = Lcg(0x51); let (mut squares, mut dark, mut moved, mut plays, mut routes) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let sizes = [(960usize, 540usize), (853, 480), (1146, 480), (1706, 480)];
    for turn in 0..10 {
        clear(app); app.mode = Mode::Play;
        let side = app.side();
        for i in side * PER_SIDE..(side + 1) * PER_SIDE { if app.g.persons[i].status == Status::Free { app.sel = i;
            for _ in 0..(r.next() % 12) { app.popup = None; app.do_step(if r.next() % 3 == 0 { ALL_DIRS[(r.next() % 8) as usize] } else if side == 0 { Dir::E } else { Dir::W }); clear(app); } } }
        for play in [false, true] {
            if play { if app.viewer_log.is_empty() { continue; } app.mode = Mode::Playback; app.playback_rewind(); for _ in 0..1 + r.next() % 6 { app.playback_next(); clear(app); } app.pb_boxes.clear(); plays += 1; }
            // the 20 x 20 view all over the map, square by square
            let mut small = std::collections::HashMap::new();
            for row in (-1..=ROWS - VIEW).step_by(18).chain([ROWS - VIEW]) { for col in (0..=COLS - VIEW).step_by(20) {
                let cv = shot(app, None, (row, col));
                for y in 1..VIEW { for x in 0..VIEW { small.insert((row + y, col + x), square(&cv, x, y)); } }
            } }
            for size in sizes { for _ in 0..4 {
                let at = ((r.next() % 90) as i32, (r.next() % 180) as i32); let cv = shot(app, Some(size), at); let (s, view) = (app.scroll, app.view);
                for y in 1..view.0 { for x in 0..view.1 {
                    let k = (s.0 + y, s.1 + x); let q = square(&cv, x, y); squares += 1;
                    if small.get(&k).map_or(false, |t| *t != q) { eprintln!("FOGTEST FAILED turn {turn} play {play} {size:?}: square {k:?} differs from the 20 x 20 view (question {}, burst {})", app.pb_ask, app.anim.is_some()); std::process::exit(1); }
                    if k.0 >= 0 && !app.ground(side)[(k.1 * ROWS + k.0) as usize] && q.iter().all(|c| *c == 0xFF_00_00_00) { dark += 1; }
                } }
                // everything hidden goes elsewhere; the route shown with the modern controls must stay the same, also over other unexplored ground
                let own: Vec<usize> = app.mine().filter(|&i| app.g.persons[i].status == Status::Free).collect();
                let asks: Vec<(usize, (i32, i32))> = if play || own.is_empty() { vec![] } else { (0..60).map(|_| { let i = own[r.next() as usize % own.len()]; let p = &app.g.persons[i];
                    (i, ((p.row + (r.next() % 21) as i32 - 10).clamp(1, ROWS - 2), (p.col + (r.next() % 31) as i32 - 15).clamp(1, COLS - 2))) }).collect() };
                let ways: Vec<_> = asks.iter().map(|&(i, q)| app.route(i, q)).collect();
                let keep = (app.g.persons.clone(), app.g.flags); let seen = app.drawn_enemies();
                let far: Vec<(i32, i32)> = (1..ROWS - 1).flat_map(|r| (1..COLS - 1).map(move |c| (r, c))).filter(|k| !app.explored[side][(k.1 * ROWS + k.0) as usize] && !app.ground(side)[(k.1 * ROWS + k.0) as usize]).collect();
                if far.is_empty() { continue; }
                for i in 0..app.g.persons.len() { if app.g.side_of(i) as usize != side && app.g.persons[i].status == Status::Free && !seen.contains(&i) {
                    let k = far[r.next() as usize % far.len()]; app.g.persons[i].row = k.0; app.g.persons[i].col = k.1; moved += 1; } }
                if !app.enemy_flag_known(side) { app.g.flags[1 - side] = far[r.next() as usize % far.len()]; }
                if app.drawn_enemies() == seen && shot(app, Some(size), at).buf != cv.buf { eprintln!("FOGTEST FAILED turn {turn} play {play} {size:?} at {at:?}: the picture shows something hidden"); std::process::exit(1); }
                let land = app.g.terrain.clone();
                for pass in 0..2 {
                    if pass == 1 { for k in 0..land.len() { if !app.ground(side)[k] { app.g.terrain[k] = [22, 38, 41, 46][(r.next() % 4) as usize]; } } }
                    if app.drawn_enemies() == seen { for (&(i, q), w) in asks.iter().zip(&ways) { routes += 1; if app.route(i, q) != *w { eprintln!("FOGTEST FAILED turn {turn}: the route of {i} to {q:?} shows something hidden (pass {pass})"); std::process::exit(1); } } }
                }
                app.g.terrain = land;
                (app.g.persons, app.g.flags) = keep;
            } }
        }
        clear(app); app.mode = Mode::Play; app.view = (VIEW, VIEW); app.pic = (W as i32, H as i32);
        app.end_turn();
        if app.mode == Mode::Won { break; }
    }
    eprintln!("FOGTEST ok: {squares} squares compared, {dark} of them unexplored and black, hidden people moved {moved} times, {plays} playbacks, {routes} routes");
}
fn square(cv: &Canvas, x: i32, y: i32) -> Vec<u32> { (0..TILE).flat_map(|k| { let o = (y * TILE + k) as usize * cv.w + (x * TILE) as usize; cv.buf[o..o + TILE as usize].to_vec() }).collect() }
