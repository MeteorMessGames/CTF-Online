//! `CTF_REPLAYTEST=1 ctf-client <dir> BADLAND1.MAP 7`: plays several online-style turns with the real client code (steps,
//! stance changes, captures), saves each as a turn file and has the server's verifier replay it from the previous file.
use crate::*;
const ALL_DIRS: [Dir; 8] = [Dir::N, Dir::NE, Dir::E, Dir::SE, Dir::S, Dir::SW, Dir::W, Dir::NW];

fn core(b: &[u8]) -> ctf_formats::save::Core { ctf_formats::save::parse_core(b).expect("core") }

/// The opponent knows the whole field, so both views show the mover's people: each side still gets its own view back. (Up to 0.9.45 the mover got the opponent's.)
fn views_stay_apart(app: &mut App, dir: &str) {
    let (terrain, opts) = (app.g.terrain.clone(), app.g.opts.clone()); let mut b = app.build_save(false);
    for _ in 0..2 {
        let get = |app: &mut App, b: &[u8]| { let l = load_save_with(dir, b, true, Some(terrain.clone()), Some(opts.clone())).expect("load"); app.apply_loaded(l, true); app.online = None; app.mode = Mode::Play; };
        get(app, &b); let me = app.side(); let far = move |i: usize| (i / 100 < 100) != (me == 0);
        app.explored[me] = vec![true; 20000]; app.explored[1 - me] = (0..20000).map(far).collect(); app.actions.clear(); app.end_turn(); b = app.build_save(false);
        get(app, &b); let me = app.side(); let n = |s: usize| (0..20000).filter(|&i| (i / 100 < 100) != (s == 0) && app.explored[s][i]).count();
        assert!(n(me) < 5000 && n(1 - me) > 9000, "the views are mixed up: side {me} to move knows {} squares of the other half, its opponent {}", n(me), n(1 - me));
    }
    println!("views stay apart: ok");
}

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
    views_stay_apart(app, dir);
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

/// `CTF_MAPTEST=1 ctf-client <dir>`: every map of the folder starts an online game with every scenario (and with the Placement layout) that the server's
/// checks take: the file reads back, the teams are whole, the layout is legal, the map is one the server stores.
pub fn maps(app: &mut App) {
    let scens = newgame::load_scenarios(&app.dir); let (mut games, mut bad) = (0, 0);
    let list = newgame::list_maps(&app.dir);
    let (sw, eight) = (gamefiles::is_shareware(&app.dir), ctf_rules::scenario::shareware());
    if sw { bad += sw_menus(app); }
    for (m, file) in list.iter().enumerate() {
        let terrain = match load_terrain(&app.dir, file) { Ok(t) => t, Err(e) => { eprintln!("MAPTEST {file}: {e}"); bad += 1; continue } };
        if terrain.len() != ctf_verify::TERRAIN_LEN || terrain.iter().any(|b| !(20..=99).contains(b)) { eprintln!("MAPTEST {file}: the server refuses this map"); bad += 1; }
        for k in 0..=scens.len() { for hand in [false, true] {
            let sc = k.checked_sub(1).map(|i| &scens[i]).or(sw.then_some(&eight)); let opts = Options { prison: k % 2 == 1, shareware: sw, ..Options::default() };
            app.begin_board(terrain.clone(), file, opts.clone(), (m * 1000 + k * 2 + hand as usize + 1) as u32, [7, 7], sc, [false, hand], [None; 2]);
            app.scenario_idx = k.saturating_sub(1) as u16;
            let want = sc.map_or([13, 13], |s| s.counts);
            let why = match ctf_formats::save::parse_core_strict(&app.build_save(false)) {
                Err(e) => Some(format!("{e:?}")),
                Ok(c) if c.counts() != want => Some(format!("teams {:?} instead of {want:?}", c.counts())),
                Ok(c) if !c.info.map_name.eq_ignore_ascii_case(file) => Some(format!("map name {:?}", c.info.map_name)),
                Ok(c) => ctf_verify::check_layout(&c, &terrain, &opts, 0, None).err(),
            };
            games += 1;
            if let Some(w) = why { bad += 1; if bad < 30 { eprintln!("MAPTEST {file} scenario {k} placement {hand}: {w}"); } }
        } }
    }
    app.scenario_idx = 0;
    eprintln!("MAPTEST {}: {} maps, {games} games, {bad} bad", if bad == 0 { "ok" } else { "FAILED" }, list.len());
    if bad > 0 { std::process::exit(1); }
}

/// The shareware folder with the full game's menus: a game picked there against each opponent, a few turns of it, saved and loaded again. Gives the number of faults.
fn sw_menus(app: &mut App) -> usize {
    let own = mapcodec::Table::from_unpacked_module(&lzexe::unpack(&std::fs::read(gamefiles::exe_path(&app.dir)).unwrap()).unwrap()).unwrap();
    let (callouts, maps, mut bad, mut games) = (app.show_callouts, newgame::list_maps(&app.dir), 0, 0); app.show_callouts = false;
    // (before 0.9.42 the shareware folder saved with its program's own pairs, and only games on its own map)
    for k in 0..16usize {
        let prison = k % 4 == 1; let scen = if k % 3 == 0 { 0 } else { (k * 37) % 200 + 1 };
        app.popup = None; app.open_new_game(true);
        let Some(n) = app.newgame.as_mut() else { eprintln!("MAPTEST no New Game screen"); return bad + 1 };
        if n.page != 1 { eprintln!("MAPTEST the first screen is {}", n.page); bad += 1; }
        let scen = if n.scenarios.is_empty() { 0 } else { scen };
        n.page = 0; n.maps = maps.clone(); n.mapname = maps[k * 5 % maps.len()].to_ascii_lowercase().replace(".map", "").replace(".fld", ""); n.map_dir = app.dir.clone();
        n.scen = scen; n.persona = k % 8 + 1; n.placement = false; n.prison = prison; n.dark = [k % 4 == 2; 2]; n.mov_pct = [100, 100 + 10 * (k % 3) as i32]; if k < 8 { n.red = k + 1; n.blue = 0; } else { n.red = 0; n.blue = k - 7; }
        let want = if scen > 0 { n.scenarios[scen - 1].counts } else { [8, 8] };
        app.start_pick();
        let o = app.g.opts.clone(); let have = [0, 1].map(|s| app.g.persons[s * PER_SIDE..(s + 1) * PER_SIDE].iter().filter(|p| p.status != Status::Absent).count());
        let mut why = vec![]; if app.newgame.is_some() || !o.shareware || o.prison != prison || app.ai.as_ref().map(|a| a.persona) != Some(k % 8) { why.push(format!("started wrong: {o:?}, {:?}", app.popup)); } if have != want { why.push(format!("teams {have:?}, not {want:?}")); }
        for _ in 0..4 { if app.mode == Mode::Won { break; } app.popup = None; app.mode = Mode::Play; app.end_turn(); app.anim = None; app.step_anim = None; app.viewer_log.clear(); }
        if app.mode != Mode::Won {
            let file = app.build_save(true); let sv = ctf_formats::save::parse(&file, &load_pair_table(&app.dir).unwrap()).unwrap();
            for (old, bytes) in [(false, file), (true, sv.write_with(&own))] { if old && !app.map_name.eq_ignore_ascii_case(gamefiles::BUILTIN_MAP) { continue; } match load_save_with(&app.dir, &bytes, false, None, None) {
                Ok(l) => {
                    if (l.game.opts.shareware, l.game.opts.prison, l.game.opts.move_pct, l.game.opts.darkness) != (true, prison, o.move_pct, o.darkness) { why.push(format!("loaded with other rules (old {old})")); }
                    if l.game.persons.iter().zip(&app.g.persons).any(|(a, b)| (a.attrs, a.mp) != (b.attrs, b.mp) || a.status == Status::Free && (a.row, a.col) != (b.row, b.col)) { why.push(format!("loaded with other people (old {old})")); }
                    if l.base.layer_a != sv.layer_a || l.base.layer_b != sv.layer_b { why.push(format!("loaded with other ground (old {old})")); }
                }
                Err(e) => why.push(format!("does not load (old {old}): {e}")),
            } }
        }
        games += 1; for w in &why { eprintln!("MAPTEST shareware game {k}: {w}"); } bad += why.len();
    }
    app.show_callouts = callouts; app.ai = None; app.popup = None; app.newgame = None;
    eprintln!("MAPTEST {games} games from the menus, {bad} bad"); bad
}

/// Every character of a player's name must land in the name boxes of the online screens; none may act as a shortcut (part of CTF_WAYTEST).
fn names(app: &mut App) {
    use online::Screen;
    let (mode, screen) = (app.mode, app.ui.screen);
    // a new game that was begun goes on from any place on the map and in a window of any size
    if let Ok(terrain) = load_terrain(&app.dir.clone(), "BADLAND1.MAP") {
        let (name, view, at) = (std::mem::replace(&mut app.ui.name, "zzbegun".into()), app.view, app.scroll);
        app.play_draft(keep::Draft { opp: "ann".into(), map: "BADLAND1.MAP".into(), seed: 5, options: Options::default().encode(), terrain, ..Default::default() });
        for (v, s) in [((VIEW, VIEW), (70, 150)), ((VIEW, VIEW), (0, 0)), ((40, 70), (30, 60)), ((22, 33), (-1, 100))] {
            let d = keep::Draft::read("zzbegun").expect("the begun game"); let start = d.start.clone(); app.view = v; app.scroll = s; app.play_draft(d);
            if app.ui.notice.is_some() || app.mode != Mode::Play || app.start_snapshot.as_ref() != Some(&start) { eprintln!("WAYTEST FAILED: a begun game does not go on with the view {v:?} at {s:?}: {:?}", app.ui.notice); std::process::exit(1); }
        }
        app.drop_draft(); app.online = None; app.start_snapshot = None; app.actions.clear(); app.popup = None; app.ui.name = name; app.view = view; app.scroll = at;
    }
    app.mode = Mode::Online; app.ui.open = false; app.ui.field = 0; app.ui.status.clear(); app.ui.notice = None;
    let keys = [Key::A, Key::B, Key::C, Key::D, Key::E, Key::F, Key::G, Key::H, Key::I, Key::J, Key::K, Key::L, Key::M, Key::N, Key::O, Key::P, Key::Q, Key::R, Key::S, Key::T, Key::U, Key::V, Key::W, Key::X, Key::Y, Key::Z,
        Key::Key0, Key::Key1, Key::Key2, Key::Key3, Key::Key4, Key::Key5, Key::Key6, Key::Key7, Key::Key8, Key::Key9, Key::Minus];
    for s in [Screen::NewGame, Screen::Login] { for k in keys { for shift in [false, true] {
        let Some(c) = online::typed(k, shift).filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) else { continue };
        app.ui.screen = s; app.ui.opp.clear(); app.ui.name.clear();
        app.online_typed(&[k], shift);
        let got = if s == Screen::NewGame { &app.ui.opp } else { &app.ui.name };
        if app.ui.screen != s || *got != c.to_string() { eprintln!("WAYTEST FAILED: '{c}' cannot be typed into the {} box", if s == Screen::NewGame { "invite" } else { "login" }); std::process::exit(1); }
    } } }
    // and with no box to type in, no letter, digit or function key does anything
    let fkeys = [Key::F1, Key::F2, Key::F3, Key::F4, Key::F5, Key::F6, Key::F7, Key::F8, Key::F9, Key::Tab, Key::Delete, Key::Space, Key::Backspace];
    app.ui.open = true; app.ui.name = "x".into();
    for s in [Screen::Lobby, Screen::Browse, Screen::NewGame, Screen::Combos, Screen::Friends, Screen::Bots, Screen::Global] { for &k in keys.iter().chain(&fkeys) {
        let look = |app: &App| format!("{:?} {} {} {} {} {} {} {}", app.ui.opts.encode(), app.ui.map, app.ui.open, app.ui.placement, app.ui.status, app.ui.busy.is_some(), app.ui.prev.is_some() || app.ui.scen_ask.is_some() || app.ui.notice.is_some(), app.social.adding.is_some() || app.social.removing.is_some() || app.social.hidden);
        app.ui.screen = s; let before = look(app); app.online_typed(&[k], false);
        if app.ui.screen != s || look(app) != before { eprintln!("WAYTEST FAILED: {k:?} acts as a shortcut on an online screen"); std::process::exit(1); }
    } }
    app.ui.opp.clear(); app.ui.name.clear(); app.mode = mode; app.ui.screen = screen;
    // an online game, running or over, is not saved; any other is
    for (on, over) in [(true, false), (false, true), (false, false)] {
        let was = (app.online.take(), app.ended.take(), app.popup.take(), app.picker.take()); let f = crate::filedlg::file_in(app.saves_dir(), "ZZNOSAVE.SV2"); let _ = std::fs::remove_file(&f);
        app.online = on.then_some(online::Online::Game { id: 0 }); app.ended = over.then_some(online::Ended { id: 0, lost: true });
        app.open_save(); let dlg = app.picker.take().is_some(); let boxed = app.popup.take().is_some(); app.finish_save("ZZNOSAVE".into()); let file = std::fs::remove_file(&f).is_ok();
        if (dlg, boxed, file) != if on || over { (false, true, false) } else { (true, false, true) } { eprintln!("WAYTEST FAILED: saving, online {on}, over {over}: {dlg} {boxed} {file}"); std::process::exit(1); }
        (app.online, app.ended, app.popup, app.picker) = was;
    }
    eprintln!("names ok");
}

/// `CTF_WAYTEST=1 ctf-client <dir> BADLAND1.MAP 7`: no way may be cheaper than the one shown (checked with a plain search that goes over the whole map until nothing gets
/// cheaper), and a walk must take the squares shown and cost the points shown, for every stance.
pub fn ways(app: &mut App) {
    names(app);
    let clear = |app: &mut App| { app.popup = None; app.confirm = None; app.menu = None; app.gmap = false; app.step_anim = None; app.anim = None; app.cap_show = None; app.end_ask = false; app.move_dlg = false; app.callout_box = None; app.learn_queue.clear(); app.after_more.clear(); app.title = None; app.ai_playback = false; app.pb_ask = 0; app.pb_resume = false; app.mode = Mode::Play; };
    app.opts.modern = true; app.opts.after = 2; app.opts.learn = false; app.view = (22, 33);
    let mut r = Lcg(app.g.persons.iter().map(|p| p.row as u32).sum::<u32>() | 1); let (mut compared, mut none, mut black, mut walks, mut whole, mut short, mut seen, mut over, mut steps, mut other) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
    let t0 = std::time::Instant::now(); let mut spent = std::time::Duration::ZERO; let mut longest = std::time::Duration::ZERO;
    'game: for turn in 0..24 {
        clear(app);
        let side = app.side();
        for i in side * PER_SIDE..(side + 1) * PER_SIDE { for _ in 0..3 {
            if app.g.persons[i].status != Status::Free || app.mode == Mode::Won { continue; }
            app.sel = i; app.picked = true; app.set_stance((r.next() % 4) as u8); clear(app);
            let p = app.g.persons[i].clone(); let east = if side == 0 { 8 } else { -8 };
            let goal = ((p.row + (r.next() % 25) as i32 - 12).clamp(1, ROWS - 2), (p.col + (r.next() % 33) as i32 - 16 + east).clamp(1, COLS - 2));
            if goal == (p.row, p.col) || app.mine().any(|k| app.g.persons[k].status == Status::Free && (app.g.persons[k].row, app.g.persons[k].col) == goal) { continue; }
            let t = std::time::Instant::now(); let (way, end) = app.route(i, goal); let t = t.elapsed(); spent += t; longest = longest.max(t); compared += 1;
            // the plain search
            let k = |r: i32, c: i32| (c * ROWS + r) as usize; let vis = app.visible_enemies(); let ground = app.ground(side).clone();
            let mut kind = vec![0u8; (ROWS * COLS) as usize];
            for (j, o) in app.g.persons.iter().enumerate() { if j == i || o.row < 0 || o.col < 0 || o.row >= ROWS || o.col >= COLS { continue; }
                let mate = j / PER_SIDE == side;
                if o.status == Status::Free && mate { kind[k(o.row, o.col)] = kind[k(o.row, o.col)].max(1); } if o.status == Status::Free && !mate && vis.contains(&j) || o.status == Status::Jailed && ground[k(o.row, o.col)] { kind[k(o.row, o.col)] = 2; } }
            for f in 0..2 { let q = app.g.flags[f]; if f == side || app.enemy_flag_known(side) { kind[k(q.0, q.1)] = 2; } }
            if app.bumped.0 == (app.turn as i64, app.g.side) { for q in &app.bumped.1 { kind[k(q.0, q.1)] = 2; } }
            if kind[k(goal.0, goal.1)] == 2 { kind[k(goal.0, goal.1)] = 0; }
            if app.g.stacked(i) { kind[k(p.row, p.col)] = 1; }
            let mut best = vec![i32::MAX / 2; kind.len()]; best[k(p.row, p.col)] = 0;
            loop { let mut better = false;
                for c in 0..COLS { for r in 0..ROWS { let a = k(r, c); let class = move_class(app.g.tile(r, c)); if !ground[a] || kind[a] == 2 || class == 0 || class > 3 || (r, c) == (p.row, p.col) { continue; }
                    let cost = step_cost_rs(app.g.opts.shareware, if p.stance == 0 { 3 } else { p.stance }, class) as i32;
                    for (dr, dc) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] { let (r0, c0) = (r + dr, c + dc); if r0 < 0 || c0 < 0 || r0 >= ROWS || c0 >= COLS { continue; }
                        let b = k(r0, c0); if kind[a] == 1 && kind[b] == 1 { continue; }
                        let v = best[b] + cost + (p.stance == 0 && (r0, c0) == (p.row, p.col)) as i32; if v < best[a] { best[a] = v; better = true; } } } }
                if !better { break; } }
            let fail = |s: String| { eprintln!("WAYTEST FAILED turn {turn}, person {i} at {:?}, stance {}, {} points, to {goal:?}: {s}", (p.row, p.col), p.stance, p.mp); std::process::exit(1) };
            let g = k(goal.0, goal.1);
            match end {
                0 => if way.last().map(|w| *w) != Some((goal, best[g])) { fail(format!("shown {:?}, plain search {}", way.last(), best[g])); },
                1 => { none += 1; if way.len() != 0 || ground[g] && best[g] < i32::MAX / 2 { fail(format!("no way shown, plain search {}", best[g])); } continue; }
                _ => { black += 1; let (q, c) = *way.last().unwrap(); if ground[g] || !ground[k(q.0, q.1)] || c != best[k(q.0, q.1)] { fail(format!("black ground: {q:?} {c}")); } }
            }
            // the walk
            let foe = vis.iter().any(|&e| (app.g.persons[e].row, app.g.persons[e].col) == goal); if foe { continue; }
            app.scroll = ((p.row - 11).clamp(-1, ROWS - 22), (p.col - 16).clamp(0, COLS - 33)); app.auto = true; app.auto_seen = vis; app.hold = Some(goal); app.way = None; walks += 1;
            let had = p.mp; let mut n = 0;
            while app.hold.is_some() { if let Some(a) = app.step_anim.take() { if let Some(l) = a.sc_frames.last() { app.scroll = *l; } } let acts = app.actions.len(); app.hold_step(); if app.mode == Mode::Won { break 'game; }
                let q = &app.g.persons[i]; if app.actions.len() == acts { break; } if q.status != Status::Free { break; }
                steps += 1; if way.get(n).map(|w| (w.0, w.1)) != Some(((q.row, q.col), had - q.mp)) { fail(format!("step {n}: stands at {:?} after {} points, shown {:?}", (q.row, q.col), had - q.mp, way.get(n))); } n += 1; 
                // the dots still shown are the rest of the way, with what it costs from here
                if app.hold.is_some() && app.sel == i { let left = app.walk_route().map_or(vec![], |w| w.1 .0); let want: Vec<_> = way[n..].iter().map(|w| (w.0, w.1 - way[n - 1].1)).collect(); if left != want { fail(format!("step {n}: dots {left:?}, the way {want:?}")); } } }
            let q = &app.g.persons[i];
            if q.status != Status::Free { other += 1; } else if n == way.len() { whole += 1; } else if way[n].1 > had { short += 1; } else if app.visible_enemies().len() > 0 && app.hold.is_none() && app.bumped.1.is_empty() { seen += 1; } else { over += 1; }
            let known = app.mine().any(|j| j != i && app.g.persons[j].status == Status::Free && (app.g.persons[j].row, app.g.persons[j].col) == (q.row, q.col)); // (somebody out of sight may stand there; the way must not tell)
            if known && q.status == Status::Free && way.get(n.wrapping_sub(1)).map_or(true, |w| w.0 != goal) && n > 0 && way.get(n).map_or(true, |w| w.1 <= had) {
                let next = way[n]; let at = (q.row, q.col); let there: Vec<_> = app.g.persons.iter().enumerate().filter(|(_, o)| (o.row, o.col) == next.0 && matches!(o.status, Status::Free | Status::Jailed)).map(|(j, _)| (j, app.visible_enemies().contains(&j))).collect();
                let ev = app.g.clone().step(i, crate::ai::walk_keys(next.0 .1 - at.1, next.0 .0 - at.0)[0]);
                fail(format!("stopped on somebody else's square {at:?} after {n} steps with {} points; next {next:?} holds {there:?} (person, seen), a step there gives {ev:?}; bumped {:?}", q.mp, app.bumped)); }
            app.hold = None; app.auto = false; clear(app);
        } }
        clear(app); app.end_turn(); if app.mode == Mode::Won { break; }
        if t0.elapsed().as_secs() > 40 { break; }
    }
    eprintln!("WAYTEST ok: {compared} ways ({none} none, {black} to black ground), {walks} walks with {steps} steps: {whole} all the way, {short} out of points, {seen} stopped by a sighting, {over} stopped otherwise, {other} captured the flag or freed people; {:.2} ms a way, longest {:.1}", spent.as_secs_f64() * 1000.0 / compared.max(1) as f64, longest.as_secs_f64() * 1000.0);
}

/// `CTF_DEMOTEST=<games> ctf-client <dir> <any map> <seed>`: whole demo games on different maps, prison on in every second one, as fast as they go. On every board
/// that is shown: everybody of the moving team stands where the turn has him, one person drawn once; everything the team cannot know about (people out of
/// sight, a flag not found, black ground) goes elsewhere without changing a pixel; and a turn shown to its end leaves the board the computer made.
pub fn demos(app: &mut App) {
    let games: u32 = std::env::var("CTF_DEMOTEST").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let seed: u32 = std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(1);
    let maps = newgame::list_maps(&app.dir); let scens = newgame::load_scenarios(&app.dir);
    let (mut boards, mut turns, mut caps, mut freed, mut chases, mut wins, mut moved, mut marks) = (0, 0, 0, 0, 0, 0, 0, 0);
    for g in 0..games {
        let sd = seed * 1000 + g; let file = maps[sd as usize * 7 % maps.len()].clone();
        let Ok(terrain) = load_terrain(&app.dir, &file) else { continue };
        app.start_demo(); app.demo_board(terrain, &file, Options { prison: g % 2 == 1, ..Options::default() }, sd, [sd as usize % 8, (sd / 8 + g) as usize % 8], scens.get(sd as usize % (scens.len() + 1)).cloned());
        let mut r = Lcg(sd ^ 0x77); let mut n = 0;
        let fail = |app: &App, what: &str| -> ! { eprintln!("DEMOTEST FAILED {file} seed {sd} turn {} side {}: {what}", app.turn, app.side()); std::process::exit(1) };
        for _ in 0..160 {
            app.mute = true; app.demo_turn(); turns += 1;
            loop {
                let side = app.side();
                let Some(k) = app.demo_step_now() else { break };
                match &k { demo::Kind::Capture { .. } => caps += 1, demo::Kind::Freed(..) => freed += 1, demo::Kind::Say(_, t) if t.contains("intruder") => chases += 1, _ => {} }
                if app.side() != side || app.mode != Mode::Play { fail(app, "not the moving team's board"); }
                boards += 1; n += 1;
                if app.ghosts.iter().flatten().count() > matches!(k, demo::Kind::Freed(..)) as usize { fail(app, "a second picture of somebody"); }
                if let demo::Kind::Step { who, from, delta } = k { let p = &app.g.persons[who]; if (p.row, p.col) != (from.0 + delta.0, from.1 + delta.1) { fail(app, "a step to somewhere else"); } if app.g.side_of(who) as usize != side { fail(app, "somebody of the other team moves"); } }
                for i in 0..app.g.persons.len() { let p = &app.g.persons[i]; if p.status != Status::Free || (app.g.side_of(i) as usize) == side { continue; } if app.visible_enemies().contains(&i) && !app.explored[side][(p.col * ROWS + p.row) as usize] && !app.g.on_side(side as u8, p.col) { fail(app, "an opponent on black ground"); } }
                marks += app.last_seen[side].iter().flatten().count();
                if n % 23 != 0 && !matches!(k, demo::Kind::Capture { .. }) { continue; }
                app.step_anim = None; app.anim = None; app.cap_show = None;
                let shot = |app: &mut App, (w, h): (usize, usize)| { app.pic = (w as i32, h as i32); app.view = if w == W { (VIEW, VIEW) } else { (h as i32 / TILE, (w as i32 - 160) / TILE) }; let at = app.scroll; app.scroll = (at.0.clamp(-1, ROWS - app.view.0), at.1.clamp(0, COLS - app.view.1)); let mut cv = Canvas { buf: vec![0; w * h], w, h }; draw(app, &mut cv, Filter::Off, false); app.scroll = at; cv.buf };
                for size in [(W, H), (960, 540)] {
                    let a = shot(app, size); let keep = (app.g.persons.clone(), app.g.flags, app.g.terrain.clone()); let seen = app.drawn_enemies();
                    let far: Vec<(i32, i32)> = (1..ROWS - 1).flat_map(|y| (1..COLS - 1).map(move |x| (y, x))).filter(|k| !app.explored[side][(k.1 * ROWS + k.0) as usize]).collect();
                    if far.is_empty() { continue; }
                    for i in 0..app.g.persons.len() { if app.g.side_of(i) as usize != side && app.g.persons[i].status == Status::Free && !seen.contains(&i) { let k = far[r.next() as usize % far.len()]; app.g.persons[i].row = k.0; app.g.persons[i].col = k.1; moved += 1; } }
                    if !app.enemy_flag_known(side) { app.g.flags[1 - side] = far[r.next() as usize % far.len()]; }
                    if app.drawn_enemies() == seen { let b = shot(app, size); if a != b { fail(app, "the picture shows something hidden"); } }
                    (app.g.persons, app.g.flags, app.g.terrain) = keep;
                }
                app.view = (VIEW, VIEW); app.pic = (W as i32, H as i32);
            }
            if app.demo_finish_now() { wins += 1; break; }
        }
        app.stop_demo();
    }
    eprintln!("DEMOTEST ok: {games} games, {wins} won, {turns} turns, {boards} boards, {caps} captures, {freed} freed, {chases} chases, {marks} question marks, hidden people moved {moved} times");
}

/// `CTF_DEMOPICS=<folder> ctf-client <dir> <map> <seed>`: the captions, maps and captures of a demo as PPM pictures, 640 x 480 and wide.
pub fn demo_pics(app: &mut App) {
    let out = std::env::var("CTF_DEMOPICS").unwrap_or_default(); let file = std::env::args().nth(2).unwrap_or_default(); let seed: u32 = std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(1);
    let last: i32 = std::env::var("CTF_DEMOPICS_TURNS").ok().and_then(|s| s.parse().ok()).unwrap_or(3);
    let Ok(terrain) = load_terrain(&app.dir, &file) else { return };
    app.title = None; app.tmenu = None; app.popup = None; app.mute = true;
    app.start_demo(); app.demo_board(terrain, &file, Options::default(), seed, [6, 6], newgame::load_scenarios(&app.dir).first().cloned());
    for _ in 0..200_000 {
        app.demo_skip();
        if app.turn as i32 > last { return; }
        let Some(name) = app.demo_scene_name() else { continue };
        for (w, h) in [(W, H), (960, 540)] {
            let keep = app.scroll; app.pic = (w as i32, h as i32); app.view = if w == W { (VIEW, VIEW) } else { (h as i32 / TILE, (w as i32 - 160) / TILE) };
            if w != W { app.scroll = (keep.0.clamp(-1, ROWS - app.view.0), (keep.1 - 6).clamp(0, COLS - app.view.1)); }
            // a capture has its caption after the burst: show that
            app.fill_t = None;
            let burst = (app.anim.take(), app.cap_show.take());
            let mut cv = Canvas { buf: vec![0; w * h], w, h }; draw(app, &mut cv, Filter::Off, false);
            (app.anim, app.cap_show) = burst; app.scroll = keep; app.view = (VIEW, VIEW); app.pic = (W as i32, H as i32);
            let mut b = format!("P6 {w} {h} 255\n").into_bytes(); for p in &cv.buf { b.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]); }
            let _ = std::fs::write(format!("{out}/{name}{}.ppm", if w == W { "" } else { "-wide" }), b);
        }
        if name == "won" { return; }
    }
}

/// `CTF_PLAYTEST=<games> ctf-client <dir> <map> <seed>`: whole games between two computer teams; after every turn the other team watches its playback, and
/// everybody drawn is compared with where they really were at that moment.
pub fn plays(app: &mut App) {
    let games: u32 = std::env::var("CTF_PLAYTEST").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    let seed: u32 = std::env::args().nth(3).and_then(|s| s.parse().ok()).unwrap_or(1);
    let maps = newgame::list_maps(&app.dir); let scens = newgame::load_scenarios(&app.dir);
    let mut bad: std::collections::BTreeMap<&str, (usize, String)> = Default::default(); let (mut steps, mut plays, mut caps, mut unseen, mut loads, mut dark) = (0, 0, 0, 0, 0, 0); let (mut started, mut late, mut shifted) = (0, 0, 0);
    let app_cell = |p: &Person, i: usize| -> usize { (if i < PER_SIDE { 10 } else { 0 }) + p.stance as usize % 4 };
    for g in 0..games {
        let sd = seed * 1000 + g; let file = maps[sd as usize * 7 % maps.len()].clone();
        let Ok(terrain) = load_terrain(&app.dir, &file) else { continue };
        app.start_demo(); app.title = None; app.tmenu = None; app.demo_board(terrain, &file, Options { prison: g % 2 == 1, ..Options::default() }, sd, [sd as usize % 8, (sd / 8 + g) as usize % 8], scens.get(sd as usize % (scens.len() + 1)).cloned());
        for _ in 0..160 {
            app.mute = true; let before = app.g.persons.clone();
            app.log_truth = Some(vec![]); app.demo_turn(); let truth = app.log_truth.take().unwrap(); while app.demo_step_now().is_some() { app.step_anim = None; app.anim = None; app.cap_show = None; }
            if app.demo_finish_now() { break; }
            let side = app.side(); let demo = app.demo.take(); let marks = app.last_seen[side].clone();
            app.viewer_log = app.pending.clone(); app.mark_last_seen(side); app.popup = None;
            assert_eq!(truth.len(), app.viewer_log.len());
            app.mode = Mode::Playback; app.playback_rewind(); plays += 1;
            let l = load_save_with(&app.dir.clone(), &app.build_save(false), true, Some(app.g.terrain.clone()), Some(app.g.opts.clone())).unwrap_or_else(|e| panic!("load: {e}"));
            for next in [0, app.viewer_log.len() / 2] { for i in 0..app.g.persons.len() {
                let q = playback_place(&l.game, l.pre_turn.as_deref(), &app.viewer_log, next, side, i); app.play_next = next;
                loads += 1; if app.foe_start(i).is_none() && q != app.pb_place(i).map(|q| q.map(|q| (q.0, q.1))) || l.game.persons[i].stance != app.g.persons[i].stance { eprintln!("PLAYTEST FAILED {file} seed {sd} turn {}: person {i} from the turn file {q:?} stance {}, here {:?} stance {} {:?}", app.turn, l.game.persons[i].stance, app.pb_place(i), app.g.persons[i].stance, app.g.persons[i].status); std::process::exit(1); }
            } }
            app.play_next = 0;
            for k in 0..=app.viewer_log.len() {
                if k > 0 { while app.play_next < k { app.playback_next(); app.popup = None; app.pb_resume = false; } app.pb_boxes.clear(); app.anim_pop = None; steps += 1; }
                if let Some(out) = std::env::var_os("CTF_PLAYPICS").and_then(|v| v.into_string().ok()) { play_pics(app, &out, k, &format!("{sd}-t{}{}", app.turn, ["r", "b"][side])); }
                let real = if k == 0 { &before } else { &truth[k - 1] };
                let mut note = |what: &'static str, i: usize, at: (i32, i32)| { let e = bad.entry(what).or_insert((0, format!("{file} seed {sd} turn {} side {side} entry {k}/{}: person {i} at {at:?}, really {:?} {:?}, log {:?}", app.turn, app.viewer_log.len(), (real[i].row, real[i].col), real[i].status, k.checked_sub(1).map(|x| app.viewer_log[x])))); e.0 += 1; };
                let black = |q: (i32, i32)| !app.explored[side][(q.1 * ROWS + q.0) as usize];
                let vis = app.drawn_enemies();
                for (slot, q) in app.ghosts.iter().enumerate().filter_map(|(s, g)| g.map(|g| (s, g))) {
                    if black((q.0, q.1)) { dark += 1; continue; } // (not drawn)
                    let at = (q.0, q.1);
                    if vis.contains(&slot) { note("drawn twice", slot, at); }
                    if black(at) { note(if matches!(q.2, 9 | 19) { "mark on black ground" } else { "person on black ground" }, slot, at); }
                    // the computer's people who end on one square (or their own flag) are moved apart without an entry, as in the original (`ai_unstack`)
                    let apart = k > 0 && app.viewer_log[..k].iter().rposition(|r| r[3] as usize == slot && r[2] >= 0x45).map_or(false, |j| { let t = &truth[j]; (t[slot].row, t[slot].col) == at && real[slot].mp == 0
                        && (app.g.flags[1 - side] == at || (0..t.len()).any(|o| o != slot && t[o].status == Status::Free && (t[o].row, t[o].col) == at)) });
                    if apart && at != (real[slot].row, real[slot].col) { shifted += 1; continue; }
                    if !matches!(q.2, 9 | 19) && q.2 < 20 && at != (real[slot].row, real[slot].col) && !(k > 0 && app.viewer_log[k - 1][2] == 0x44) { note("sighting out of date", slot, at); }
                }
                if let Some((r0, c0, ..)) = app.pb_cap { let rec = app.viewer_log[k - 1]; let a = rec[3] as usize; caps += 1;
                    if app.ghosts[a].is_some() || vis.contains(&a) { note("captor twice", a, (r0, c0)); }
                    if (r0, c0) != (real[a].row, real[a].col) { note("captor not where he was", a, (r0, c0)); }
                    if (0..ROWS).contains(&r0) && black((r0, c0)) { note("captor on black ground", a, (r0, c0)); } }
                for &e in &vis { let p = &app.g.persons[e]; if (p.row, p.col) != (real[e].row, real[e].col) || real[e].status != Status::Free { note("opponent already at the end", e, (p.row, p.col)); } }
                // the opponents on the board from the start are those the team had in view
                if k == 0 {
                    let mut g = app.g.clone(); g.persons = before.clone(); let known = app.known_for(side);
                    let had: std::collections::HashSet<usize> = app.mine().filter(|&o| before[o].status == Status::Free).flat_map(|o| g.visible_persons_known(o, Some(&known))).collect();
                    for e in 0..before.len() { if app.g.side_of(e) as usize != side { match (app.foe_start(e), had.contains(&e) && app.viewer_log.iter().any(|r| r[3] as usize == e && r[2] >= 0x45 || r[2] < 50 && r[3] as usize == e)) {
                        (Some(q), false) => note("opponent nobody had in view", e, (q.0, q.1)), (Some(_), true) => started += 1, (None, true) => late += 1, _ => {} } } }
                }
                // everybody else as the board draws him
                let now = |i: usize| -> Option<(i32, i32)> { let p = &app.g.persons[i]; app.pb_place(i).map_or((p.status == Status::Free || p.status == Status::Jailed).then_some((p.row, p.col)), |q| q.map(|q| (q.0, q.1))) };
                for i in 0..app.g.persons.len() {
                    let own = app.g.side_of(i) as usize == side; let held = real[i].status == Status::Jailed;
                    if !own && !held && app.g.persons[i].status != Status::Jailed && app.pb_place(i).is_none() { continue; }
                    // a record is written with its capture or rescue already done: those people are checked one entry earlier
                    let there = held || real[i].status == Status::Free;
                    if there && app.ghosts[i].is_some() { continue; }
                    // the freed people of one rescue leave together, their entries come one by one
                    if k > 0 && app.viewer_log[k - 1][2] == 0x44 && app.viewer_log[k..].iter().take_while(|r| r[2] == 0x44).any(|r| r[3] as usize == i) { continue; }
                    match (now(i), there) {
                        (Some(q), true) if q != (real[i].row, real[i].col) => note("person elsewhere", i, q),
                        (Some(q), false) => note("person who is not there", i, q),
                        (None, true) if own && app.viewer_log.iter().any(|r| r[2] as usize == i) => note("person missing", i, (0, 0)),
                        (None, true) if own => unseen += 1,
                        (None, true) => note("prisoner missing", i, (0, 0)),
                        _ => {}
                    }
                    if own && real[i].status == Status::Free && now(i).is_some() { let c = app.pb_place(i).flatten(); if let Some((.., cell)) = c { if cell % 5 != app_cell(&before[i], i) % 5 { note("captive drawn differently", i, (cell as i32, app_cell(&before[i], i) as i32)); } } }
                }
            }
            app.mode = Mode::Play; app.playback_rewind(); app.viewer_log.clear(); app.anim = None; app.step_anim = None; app.popup = None;
            app.last_seen[side] = marks; app.demo = demo;
        }
        app.stop_demo();
    }
    for (w, (n, e)) in &bad { eprintln!("  {w}: {n} times, first {e}"); }
    eprintln!("PLAYTEST {}: {games} games, {plays} playbacks, {steps} sightings, {caps} captures, {loads} places from turn files, {dark} sightings on black ground left out, {unseen} boards without somebody whose capture nobody saw, {started} opponents in view from the start, {late} only from their first sighting, {shifted} boards with somebody moved off a shared square", if bad.is_empty() { "ok" } else { "FAILED" });
    if !bad.is_empty() { std::process::exit(1); }
}

/// `CTF_PLAYPICS=<folder>` with CTF_PLAYTEST: pictures of the playback just before a capture, of somebody on the way home and around a rescue.
fn play_pics(app: &mut App, out: &str, k: usize, name: &str) {
    let at = |r: &[u8; 10]| (r[6] as i32 + 256 * r[7] as i32, r[4] as i32 + 256 * r[5] as i32); let side = app.side();
    let what = match app.viewer_log.get(k) {
        Some(r) if matches!(r[0], 4 | 14) && r[2] < 50 && (app.g.side_of(r[2] as usize) as usize) == side => Some(("capture", at(r))),
        Some(r) if r[2] == 0x44 && (k == 0 || app.viewer_log[k - 1][2] != 0x44) => Some(("prison", at(r))),
        n if k > 0 && app.viewer_log[k - 1][2] == 0x44 && n.map_or(true, |r| r[2] != 0x44) => Some(("freed", at(&app.viewer_log[k - 1]))),
        _ if k == 0 => app.mine().find(|&i| app.g.persons[i].status == Status::Free && app.pre_turn.as_ref().map_or(false, |p| p[i].status != Status::Free)).map(|i| ("home", (app.g.persons[i].row, app.g.persons[i].col))),
        _ => None,
    };
    let Some((what, (r, c))) = what else { return };
    for (w, h) in [(W, H), (960, 540)] {
        let keep = (app.scroll, app.anim.take(), app.step_anim.take(), app.view, app.pic);
        app.pic = (w as i32, h as i32); app.view = if w == W { (VIEW, VIEW) } else { (h as i32 / TILE, (w as i32 - 160) / TILE) };
        app.scroll = ((r - app.view.0 / 2).clamp(-1, ROWS - app.view.0), (c - app.view.1 / 2).clamp(0, COLS - app.view.1));
        let mut cv = Canvas { buf: vec![0; w * h], w, h }; draw(app, &mut cv, Filter::Off, false);
        (app.scroll, app.anim, app.step_anim, app.view, app.pic) = keep;
        let mut b = format!("P6 {w} {h} 255\n").into_bytes(); for p in &cv.buf { b.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]); }
        let _ = std::fs::write(format!("{out}/{what}-{name}-{k:03}{}.ppm", if w == W { "" } else { "-wide" }), b);
    }
}
