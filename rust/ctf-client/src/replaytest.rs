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

/// `CTF_MAPTEST=1 ctf-client <dir>`: every map of the folder starts an online game with every scenario (and with the Placement layout) that the server's
/// checks take: the file reads back, the teams are whole, the layout is legal, the map is one the server stores.
pub fn maps(app: &mut App) {
    let scens = newgame::load_scenarios(&app.dir); let (mut games, mut bad) = (0, 0);
    let list = newgame::list_maps(&app.dir);
    for (m, file) in list.iter().enumerate() {
        let terrain = match load_terrain(&app.dir, file) { Ok(t) => t, Err(e) => { eprintln!("MAPTEST {file}: {e}"); bad += 1; continue } };
        if terrain.len() != ctf_verify::TERRAIN_LEN || terrain.iter().any(|b| !(20..=99).contains(b)) { eprintln!("MAPTEST {file}: the server refuses this map"); bad += 1; }
        for k in 0..=scens.len() { for hand in [false, true] {
            let sc = k.checked_sub(1).map(|i| &scens[i]); let opts = Options { prison: k % 2 == 1, ..Options::default() };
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

/// Every character of a player's name must land in the name boxes of the online screens; none may act as a shortcut (part of CTF_WAYTEST).
fn names(app: &mut App) {
    use online::Screen;
    let (mode, screen) = (app.mode, app.ui.screen);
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
    for s in [Screen::Lobby, Screen::Browse, Screen::NewGame, Screen::Combos, Screen::Friends] { for &k in keys.iter().chain(&fkeys) {
        let look = |app: &App| format!("{:?} {} {} {} {} {} {} {}", app.ui.opts.encode(), app.ui.map, app.ui.open, app.ui.placement, app.ui.status, app.ui.busy.is_some(), app.ui.prev.is_some() || app.ui.scen_ask.is_some() || app.ui.notice.is_some(), app.social.adding.is_some() || app.social.removing.is_some() || app.social.hidden);
        app.ui.screen = s; let before = look(app); app.online_typed(&[k], false);
        if app.ui.screen != s || look(app) != before { eprintln!("WAYTEST FAILED: {k:?} acts as a shortcut on an online screen"); std::process::exit(1); }
    } }
    app.ui.opp.clear(); app.ui.name.clear(); app.mode = mode; app.ui.screen = screen;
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
                steps += 1; if way.get(n).map(|w| (w.0, w.1)) != Some(((q.row, q.col), had - q.mp)) { fail(format!("step {n}: stands at {:?} after {} points, shown {:?}", (q.row, q.col), had - q.mp, way.get(n))); } n += 1; }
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
