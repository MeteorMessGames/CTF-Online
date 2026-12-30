//! Placement mode (decoded from the original's routine at file 0x8C4E):
//! before the game a human team may move its flag and people by clicking on them and then on an empty square of its own half.
use super::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Carry { Person(usize), Flag }

/// What happens when the last side has finished arranging.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum After {
    /// local game: back to side 0 at the hand-over screen
    StartLocal,
    /// online, opponent's arrangement on turn 1: send the (move-less) turn straight away
    SendTurn,
    /// online, own arrangement at the start of the creator's first real turn: carry on playing
    Play,
}

pub struct Placing {
    pub after: After,
    /// sides still to place after the current one
    pub queue: Vec<usize>,
    pub carry: Option<Carry>,
}

/// The OK button of the placement box.
pub const OK: (i32, i32, i32, i32) = (524, 94, 69, 42);

impl App {
    /// Start placement for `sides` in order (the current side is `sides[0]`).
    pub fn begin_placement(&mut self, mut sides: Vec<usize>, after: After) {
        if sides.is_empty() { return; }
        let first = sides.remove(0);
        self.placing = Some(Placing { after, queue: sides, carry: None });
        self.enter_placement_side(first);
    }

    fn enter_placement_side(&mut self, s: usize) {
        self.g.side = s as u8;
        self.sel = s * PER_SIDE;
        self.center_on(self.sel);
        // the points shown while arranging are full, as in the original
        if s == 1 && self.placing.as_ref().map(|p| p.after) == Some(After::StartLocal) { self.placing_points(s, true); }
        self.confirm = None;
        let note = ("Placement Mode".to_string(), vec![
            "Move your flag and people by clicking".to_string(), "the left mouse button on them.".to_string()]);
        if self.placing.as_ref().map(|p| p.after) == Some(After::StartLocal) { self.mode = Mode::Pass; self.after_pass = Some(note); }
        else { self.mode = Mode::Play; self.popup = Some(note); }
    }

    /// Does the board show this square during placement even though the side has not explored it?
    pub fn placement_sees(&self, side: usize, col: i32) -> bool { self.placing.is_some() && self.g.on_side(side as u8, col) }

    pub fn carried(&self) -> Option<Carry> { self.placing.as_ref().and_then(|p| p.carry) }

    fn place_error(&mut self, lines: &[&str]) { self.pop(lines[0], &lines[1..]); } // the original's box: the message is the title

    /// Left click on board square (row, col).
    pub fn placing_click(&mut self, r: i32, c: i32) {
        let side = self.side();
        match self.carried() {
            None => {
                if let Some(i) = self.mine().find(|&i| self.g.persons[i].row == r && self.g.persons[i].col == c) {
                    self.sel = i;
                    self.placing.as_mut().unwrap().carry = Some(Carry::Person(i));
                } else if self.g.flags[side] == (r, c) {
                    self.placing.as_mut().unwrap().carry = Some(Carry::Flag);
                } else {
                    self.place_error(&["Click left button on top of person to move"]);
                }
            }
            Some(item) => {
                if !self.g.on_side(side as u8, c) || !(1..=98).contains(&r) || !(1..=198).contains(&c) {
                    self.place_error(&["Person can only be put down on your side"]); return;
                }
                let flag_here = self.g.flags.iter().enumerate().any(|(s, &f)| f == (r, c) && !(item == Carry::Flag && s == side));
                let person_here = self.g.persons.iter().enumerate().any(|(i, p)| p.row == r && p.col == c && item != Carry::Person(i) && matches!(p.status, Status::Free | Status::Jailed));
                if flag_here || person_here { self.place_error(&["Can't put person on top of another"]); return; }
                if item == Carry::Flag && (c < 21 || c > 179) && (r < 21 || r > 79) {
                    self.place_error(&["Can't put flag in top or bottom corner", "The corner size is 20 by 20 squares.", "Note, for an added challenge, the", "computer is allowed to."]); return;
                }
                match item {
                    Carry::Person(i) => { let p = &mut self.g.persons[i]; p.row = r; p.col = c; p.home = (r, c); }
                    Carry::Flag => self.g.flags[side] = (r, c),
                }
                self.placing.as_mut().unwrap().carry = None;
            }
        }
    }

    /// A stance button while arranging (0x8C4E): free, the points stay full.
    pub fn placing_stance(&mut self, st: u8) { let who = self.sel; self.g.persons[who].stance = st; }

    /// Left click on the right-hand panel.
    pub fn placing_panel(&mut self, x: i32, y: i32) {
        if self.carried().is_some() { self.place_error(&["First put person down on playing field"]); return; }
        if online::in_rect(OK, (x, y)) { self.sfx(sound::Sfx::Click); self.placing_finish(); return; }
        self.click_panel(x, y);
    }

    /// A local game: everybody's points while side `s` arranges; back to nothing for the side that does not move first.
    fn placing_points(&mut self, s: usize, full: bool) {
        for i in s * PER_SIDE..(s + 1) * PER_SIDE { let p = &mut self.g.persons[i]; if p.status == Status::Free {
            p.mp = if full { (ctf_rules::base_speed_rs(self.g.opts.shareware, p.attrs.movement) * self.g.opts.move_pct[s] / 100).max(1) } else { 0 }; } }
    }

    /// Enter / O: this side is done.
    pub fn placing_finish(&mut self) {
        if self.carried().is_some() { self.place_error(&["First put person down on playing field"]); return; }
        let Some(p) = self.placing.as_mut() else { return };
        if !p.queue.is_empty() {
            let next = p.queue.remove(0);
            self.enter_placement_side(next);
        } else if matches!(p.after, After::SendTurn | After::Play) {
            let after = p.after;
            self.placing = None;
            self.update_explored();
            if after == After::SendTurn { self.end_turn(); } else {
                // the server replays this turn from the board as arranged (a turn file holds the mover's people as in `pre_turn`: without this, where they stood before)
                if self.online.is_some() { self.pre_turn = Some(self.g.persons.clone()); let st = self.build_save(false); self.actions.clear(); self.start_snapshot = Some(st); }
                self.mode = Mode::Play; self.msg("Placement done - play your turn");
            }
        } else {
            self.placing = None;
            self.placing_points(1, false);
            self.g.side = 0;
            self.sel = 0;
            self.update_explored();
            self.center_on(0);
            self.mode = Mode::Pass;
            self.after_pass = None;
            self.msgs.clear();
            self.msg(crate::turn_text(0));
            self.kickoff();
        }
    }
}
