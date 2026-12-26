//! "Times to capture flag" (DS:0xF75F/0xF761) against the original, observed live in CAPFLAG2.EXE (DOSBox Staging, guest memory writes):
//! mover at (59,187) running, movement attr 2 (base 30), enemy flag at (59,188), counter against that flag = 3.
//! Step east: counter 3 -> 2, F765 (times captured) 0 -> 1, grabber off the map (500,500), MP 0, +24 = 1, +25 = 4 (= |188-99|/30 + 1 announced 3, stored +1),
//! popup "Need to capture your opponent's flag / 2 more time(s) to win.  Abe will return in 4 turns"; prison option (0xF76B) changes nothing.
//! Counter 1: counter -> 0, "You WON the game!", grabber stays on the flag with his MP (60 -> 57, tile 45 costs 3).
use ctf_rules::{game::*, *};

fn world(need: u32, prison: bool) -> Game {
    let t = vec![46u8; (ROWS * COLS) as usize];
    let a = Attrs { agility: 2, movement: 2, stealth: 2, vision: 2 };
    let mk = |row, col| Person { row, col, mp: 60, stance: 3, attrs: a, failed_attempts: 0, status: Status::Free, home: (row, col) };
    let ps = vec![mk(59, 187), mk(40, 150), mk(10, 190), mk(20, 195)];
    let o = Options { flag_captures_needed: [1, need], prison, ..Options::default() };
    Game::new(t, ps, 2, [(27, 30), (59, 188)], o)
}

#[test]
fn more_needed_parks_grabber_like_original() {
    for prison in [false, true] {
        let mut g = world(3, prison);
        assert_eq!(g.step(0, Dir::E), Event::FlagCaptured { side: 0, result: FlagResult::MoreNeeded { remaining: 2 } });
        assert_eq!(g.flag_remaining, [1, 2]);
        let p = &g.persons[0];
        assert_eq!((p.row, p.col, p.mp), (500, 500, 0));
        assert_eq!(p.status, Status::Returning { turns: 4 }); // live: +24 = 1, +25 = 4
        assert_eq!(g.winner, None);
    }
}

#[test]
fn counts_down_to_win() {
    let mut g = world(2, false);
    assert_eq!(g.step(0, Dir::E), Event::FlagCaptured { side: 0, result: FlagResult::MoreNeeded { remaining: 1 } });
    // second grabber walks onto the (unmoved) flag
    g.persons[1].row = 59; g.persons[1].col = 187; g.persons[1].mp = 60; g.persons[1].stance = 3;
    assert_eq!(g.step(1, Dir::E), Event::FlagCaptured { side: 0, result: FlagResult::Win });
    assert_eq!(g.winner, Some(0));
    assert_eq!(g.flag_remaining[1], 0);
    assert!(g.persons[1].mp > 0, "winner keeps his points (only the step cost is paid) and stays on the flag"); // live: 60 -> 57 on tile 45 (cost 3)
    assert_eq!((g.persons[1].row, g.persons[1].col), (59, 188));
}

fn world2(need: u32) -> Game {
    let mut g = world(need, false);
    g.opts.rules = 2;
    g
}

#[test]
fn rules2_counts_pending_notices_for_the_loser() {
    let mut g = world2(3);
    assert!(matches!(g.step(0, Dir::E), Event::FlagCaptured { result: FlagResult::MoreNeeded { remaining: 2 }, .. }));
    assert_eq!(g.flag_hits, [0, 1]); // DS:0xF765 (times captured against side 1's flag) 0 -> 1
    g.side = 1; // the loser's turn starts
    assert_eq!(g.take_flag_notices(), vec![2]); // "captured 2 more time(s)" (needed 2 + 0 pending)
    assert_eq!(g.flag_hits, [0, 0]);
    assert!(g.take_flag_notices().is_empty());
}

#[test]
fn rules2_two_pending_captures_give_two_notices() {
    let mut g = world2(5);
    g.step(0, Dir::E);
    g.persons[1].row = 59; g.persons[1].col = 187; g.persons[1].mp = 60; g.persons[1].stance = 3;
    g.step(1, Dir::E);
    assert_eq!((g.flag_remaining, g.flag_hits), ([1, 3], [0, 2]));
    g.side = 1;
    assert_eq!(g.take_flag_notices(), vec![3 + 1, 3]); // each notice takes one off the pending count first
}

#[test]
fn rules1_has_no_notices() {
    let mut g = world(3, false);
    g.opts.rules = 1;
    g.step(0, Dir::E);
    assert_eq!(g.flag_hits, [0, 0]);
    g.side = 1;
    assert!(g.take_flag_notices().is_empty());
}
