//! Final scores read from the original (CAPFLAG2.EXE in DOSBox Staging, DS:0xF0D5 after the end-of-game review) against `ctf_rules::score`.
//! Columns: unseen squares in the enemy half (viewer's own grid, 98x98 count), unseen squares of the own half in the enemy's grid,
//! enemy flag seen by me (DS:0xF553), my flag seen by the enemy (DS:0xF551), winner is me, turn (DS:0xF0BF), easy (DS:0x10D6), score shown.
use ctf_rules::{score, ScoreInput};

const CASES: &[(u32, u32, bool, bool, bool, u32, bool, u64)] = &[
    (8139, 8494, true, false, true, 1, false, 1597100),
    (8139, 8494, true, false, true, 45, false, 1207100),
    (8139, 8494, true, false, true, 39, false, 1217100),
    (8139, 8494, true, false, true, 40, false, 1207100),
    (8139, 8494, false, true, true, 12, false, 687100),
    (8139, 8494, true, false, true, 5, true, 934260),
    (8139, 8494, true, false, false, 20, false, 1007100),
    (8139, 8494, true, true, false, 3, true, 364260),
    (4070, 4219, true, false, true, 10, false, 1502980),
    (806, 833, true, true, true, 33, true, 522324),
    (6569, 6814, true, false, false, 41, false, 1004900),
    // shareware v1.4 (DS:0xEB79 after finished games against the computer): three losses on Normal, one win on Easy
    (7675, 5530, false, true, false, 2, false, 157100),
    (7718, 6495, false, true, false, 2, false, 175540),
    (7718, 6468, false, true, false, 2, false, 175000),
    (7237, 8023, true, false, true, 43, true, 729432),
];

#[test]
fn matches_original() {
    for &(unseen_enemy, hidden, found, enemy_saw, won, turns, easy, want) in CASES {
        let got = score(&ScoreInput { uncovered_enemy_squares: 10000 - unseen_enemy, hidden_own_squares: hidden, found_enemy_flag: found,
            enemy_missed_my_flag: !enemy_saw, won, turns, easy });
        assert_eq!(got, want, "{unseen_enemy} {hidden} found={found} saw={enemy_saw} won={won} turn={turns} easy={easy}");
    }
}
