//! Rules version 2: the turn start consumes rand() in the original's order (file 0x1B307: arrivals 0x1ED71, then the movement-point
//! loop) with the original's arrival row/column rule, and the computer's free stand-up (0x1FB7B: MP+1, then 0x11227).
use ctf_rules::game::*;
use ctf_rules::*;

struct Script(Vec<i32>, usize);
impl Rng for Script { fn next(&mut self) -> i32 { let v = self.0[self.1]; self.1 += 1; v } }

fn game(rules: u8, move_pct: i32) -> Game {
    let terrain = vec![46u8; (ROWS * COLS) as usize];
    let a = Attrs { agility: 1, movement: 1, stealth: 1, vision: 1 }; // base speed 20
    let mk = |row, col| Person { row, col, mp: 0, stance: 3, attrs: a, failed_attempts: 0, status: Status::Free, home: (row, col) };
    let ps = vec![mk(5, 5), mk(6, 5), mk(5, 150), mk(6, 150)];
    let opts = Options { rules, move_pct: [move_pct, move_pct], ..Default::default() };
    Game::new(terrain, ps, 2, [(50, 3), (50, 190)], opts)
}

#[test]
fn v2_arrival_roll_comes_first_then_mp_rolls() {
    let mut g = game(2, 100);
    g.side = 1; // side 0 starts
    g.persons[0].status = Status::Returning { turns: 1 };
    g.persons[1].failed_attempts = 1;
    let mut r = Script(vec![123, 7], 0); // arrival: 10 + 123 % 80 = 53; penalty: 7 % 15 + 10 = 17 % of 20 = 3
    g.end_turn(&mut r);
    assert_eq!(r.1, 2);
    assert_eq!((g.persons[0].row, g.persons[0].col, g.persons[0].status, g.persons[0].stance), (53, 99, Status::Free, 0));
    assert_eq!(g.persons[0].mp, 20);
    assert_eq!(g.persons[1].mp, 17); // 20 - 20 * 17 / 100
}

#[test]
fn v1_keeps_the_old_order() {
    let mut g = game(1, 100);
    g.side = 1;
    g.persons[0].status = Status::Returning { turns: 1 };
    g.persons[1].failed_attempts = 1;
    let mut r = Script(vec![7, 123, 0, 0, 0, 0, 0, 0], 0);
    g.end_turn(&mut r);
    assert_eq!(g.persons[1].mp, 17, "old: the MP roll is drawn first");
}

#[test]
fn v2_arrival_column_steps_into_own_half_past_occupied_squares() {
    let mut g = game(2, 100);
    g.side = 0; // side 1 to start
    g.persons[2].status = Status::Returning { turns: 1 };
    g.persons[3].row = 10 + 5; g.persons[3].col = 100; // blocks the dividing-line square (row 15)
    let mut r = Script(vec![5], 0);
    g.end_turn(&mut r);
    assert_eq!((g.persons[2].row, g.persons[2].col), (15, 101));
    // terrain is not examined: an arrival may land on water; side 0 steps towards smaller columns
    let mut g = game(2, 100);
    g.side = 1;
    g.persons[0].status = Status::Returning { turns: 1 };
    g.persons[1].row = 20; g.persons[1].col = 99; g.terrain[(99 * ROWS + 20) as usize] = 0;
    let mut r = Script(vec![10], 0);
    g.end_turn(&mut r);
    assert_eq!((g.persons[0].row, g.persons[0].col), (20, 98));
}

#[test]
fn exact_mp_byte_quirks() {
    let mut one = || 0; // 10 % per attempt
    assert_eq!(exact_turn_mp(2, 100, 0, &mut one), 30);
    assert_eq!(exact_turn_mp(2, 100, 2, &mut one), 24); // 30 - 3 - 3
    assert_eq!(exact_turn_mp(2, 100, 128, &mut one), 30, "a counter of 128+ is a negative byte: no penalty");
    assert_eq!(exact_turn_mp(2, 100, 20, &mut one), 2, "floor 2");
    assert_eq!(exact_turn_mp(2, 900, 0, &mut one), 270u32 as u8 as i32, "points are stored as a byte");
}

#[test]
fn stance_costs_and_computer_stand() {
    let mut g = game(2, 100);
    g.persons[0].mp = 0;
    assert!(!g.set_stance(0, 0), "a human cannot change stance at 0 points");
    assert!(g.computer_stand(0), "the computer's end-of-walk stand-up is free");
    assert_eq!((g.persons[0].stance, g.persons[0].mp), (0, 0));
    g.persons[1].mp = 5;
    assert!(g.set_stance(1, 1));
    assert_eq!(g.persons[1].mp, 4);
    let mut old = game(1, 100);
    assert!(!old.computer_stand(0));
}
