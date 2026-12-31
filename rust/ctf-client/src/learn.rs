//! Learnmode: the original's explanatory popups ("help popups appear while playing"). The texts are read from the player's own CAPFLAG2.EXE (`exetext`).
//! The original's engine (0x10292): action counters (steps, stance changes, selections, menu uses, closings of the GLOBAL MAP, finished people) pass fixed thresholds and each message
//! then appears once per game; the very first time the Help window opens at "Quick Start".
use super::*;

/// Counters and "already shown" flags of one game (the original's words at DS:0x10AF..0x10CA).
#[derive(Default, Clone)]
pub struct Ln {
    /** actions, steps made, times the GLOBAL MAP was closed */ pub cnt: u32, pub steps: u32, pub maps: u32,
    help: bool, move_how: u8, key: bool, sel: bool, team: bool, key2: bool, panels: bool, terrain: bool, shortcut: bool, shortcut2: bool, tactic: bool, vision: bool, options: bool,
    q: bool, win: bool, decline: bool, stance: [bool; 4], who: bool, end_pending: bool, next_to: Option<usize>, capture: u8, flag: bool, sound: bool, next: u8, far: u8, prisoner: u8,
}

/// A learn popup waiting for its turn: the title, the body lines and the message number that picks its callout (arrow and ring), if any.
pub type Item = (String, Vec<String>, Option<u16>);

impl App {
    /// A message's lines; the ones about the mouse say how it is done with the modern controls while those are on.
    pub fn tip(&self, id: u16) -> Option<Vec<String>> {
        if self.opts.modern { if let Some(l) = modernhelp::tip(id) { return Some(l.iter().map(|s| s.to_string()).collect()); } }
        self.etext.msg(id)
    }
    fn learn_push(&mut self, id: u16, arg: Option<i32>) {
        let Some(mut l) = self.tip(id) else { return };
        let title = l.remove(0);
        if let Some(a) = arg { for s in l.iter_mut() { *s = s.replacen("%d", &a.to_string(), 1); } }
        let co = matches!(id, 704 | 705 | 706 | 707 | 418 | 608 | 319 | 505 | 506 | 507).then_some(id); // (the stance messages carry the team's standing person at the left of the title instead of an arrow)
        self.learn_queue.push((title, l, co));
    }

    /// Whether the play screen is free of boxes, so a learn message may begin.
    pub(crate) fn learn_idle(&self) -> bool {
        self.mode == Mode::Play && self.title.is_none() && self.demo.is_none() && self.popup.is_none() && self.help.is_none() && self.learn_queue.is_empty() && self.confirm.is_none() && !self.end_ask
            && self.menu.is_none() && self.opts_dlg.is_none() && self.sound_dlg.is_none() && self.vision_dlg.is_none() && !self.settings_dlg && !self.gmap && self.placing.is_none()
            && !self.letter_ask && !self.move_dlg && self.anim.is_none() && self.newgame.is_none() && self.picker.is_none() && self.scores_ui.is_none()
    }

    /// A Learnmode box the original shows at most `keys.len()` times: shows it now (not queued) and returns true while a use is left.
    pub fn learn_n(&mut self, keys: &[&'static str], title: &str, lines: &[&str]) -> bool {
        if !self.opts.learn { return false; }
        if self.ln.far as usize >= keys.len() { return false; }
        self.ln.far += 1;
        self.pop(title, lines);
        true
    }

    /// Message 102 (0x1DD27): stepping onto a prisoner of the enemy in the own jail; Learnmode says so twice per game.
    pub fn prisoner_due(&self) -> bool { self.opts.learn && self.ln.prisoner < 2 }
    pub fn learn_prisoner(&mut self) {
        if !self.opts.learn || self.ln.prisoner >= 2 { return; }
        self.ln.prisoner += 1;
        self.pop_id(102, &[]);
    }

    pub fn learn_panels(&mut self) { for id in [707, 705, 704] { self.learn_push(id, None); } self.ln.panels = true; }

    pub fn learn_reset(&mut self) { self.ln = Ln::default(); }

    // ---- action counters (the original's DS:0x10C8 and friends) ----
    pub fn learn_cost(&mut self) { if self.opts.learn { self.ln.cnt += 1; self.ln.steps += 1; } }
    pub fn learn_select(&mut self) { if self.opts.learn { self.ln.cnt += 1; } }
    pub fn learn_stance(&mut self, _stance: u8) { if self.opts.learn { self.ln.cnt += 1; } }
    pub fn learn_done(&mut self) { if self.opts.learn { self.ln.cnt += 1; } }
    pub fn learn_map_closed(&mut self) { if self.opts.learn { self.ln.cnt += 1; self.ln.maps += 1; } }

    /// "End Turn" chosen: the first time, in turn 1, with fewer than four of the team's people moved, "Who Can Be Moved" comes before "End Your Turn?" (0xCB9A).
    pub fn learn_end_turn(&mut self) {
        if self.opts.learn && !self.ln.who && self.turn == 1 {
            let moved = self.mine().filter(|&i| self.started[i]).count();
            if moved < 4 {
                self.ln.who = true;
                let n = self.mine().filter(|&i| self.g.persons[i].status == Status::Free).count() as i32;
                self.learn_push(509, Some(n));
                self.ln.end_pending = true;
                return;
            }
        }
        self.end_ask = true;
    }
    pub fn learn_turn_start(&mut self) { self.init_spotted(); }

    /// The first two automatic moves to the next person: the box comes first, with the finished person still selected, then the next person (and the map) follow (0x11227 / 0x114AD).
    pub fn learn_auto_next(&mut self, n: usize) -> bool {
        self.learn_done();
        if self.opts.learn && self.ln.next < 2 { self.ln.next += 1; self.learn_push(608, None); self.ln.next_to = Some(n); return true; }
        false
    }
    /// A capture was answered "yes": the first one explains the probability, the second the good news (0x1DD27).
    pub fn learn_capture_done(&mut self) {
        if !self.opts.learn { return; }
        match self.ln.capture { 0 => self.learn_push(602, None), 1 => self.learn_push(508, None), _ => {} }
        self.ln.capture = self.ln.capture.saturating_add(1);
    }
    /// The first time the probability box is answered "NO": advice to try anyway.
    pub fn learn_capture_declined(&mut self) {
        if self.opts.learn && !self.ln.decline { self.ln.decline = true; self.learn_push(503, None); }
    }
    pub fn learn_whistle(&mut self) {
        if self.opts.learn && self.opts.sound != 0 && !self.ln.sound { self.ln.sound = true; self.learn_push(604, None); }
    }
    pub fn learn_flag(&mut self) {
        if !self.opts.learn || self.ln.flag { return; }
        let side = self.side();
        let (fr, fc) = self.g.flags[1 - side];
        if self.explored[side][(fc * ROWS + fr) as usize] && !(self.g.opts.rules >= 3 && self.g.opts.flag_visible[side]) { self.ln.flag = true; self.learn_push(512, None); }
    }

    /// One pass of the original's main loop (0x10292): fires at most one message of each of its two chains.
    pub fn learn_tick(&mut self) {
        if let Some(n) = self.ln.next_to { if self.learn_idle() { self.ln.next_to = None; self.select(n); if self.opts.after == 0 { self.gmap = true; } return; } }
        if self.ln.end_pending && self.learn_idle() { self.ln.end_pending = false; self.end_ask = true; return; }
        if !self.opts.learn || !self.learn_idle() { return; }
        let (cnt, steps, maps, turn) = (self.ln.cnt, self.ln.steps, self.ln.maps, self.turn);
        let mut l = self.ln.clone();
        let mut ids: Vec<u16> = vec![];
        let mut help = None;
        // chain 1: the first pass opens Help, then reminders on how to move
        if !l.help { l.help = true; help = Some(0); }
        else if cnt > 2 && l.move_how == 0 { l.move_how = 1; ids.push(501); }
        else if cnt > 8 && steps < 2 && l.move_how < 2 { l.move_how = 2; ids.push(501); }
        else if cnt > 0x17 && steps < 6 && l.move_how < 3 { l.move_how = 3; ids.push(501); }
        // chain 2
        if cnt > 10 && !l.key { l.key = true; ids.push(607); }
        else if cnt > 0x14 && !l.sel { l.sel = true; ids.push(601); }
        else if cnt > 0x1e && !l.team { l.team = true; ids.extend([706, 418]); }
        else if cnt > 0x28 && maps < 5 && !l.key2 { l.key2 = true; ids.push(607); }
        else if cnt > 0x37 && !l.panels { l.panels = true; ids.extend([707, 705, 704]); }
        else if cnt > 0x64 && !l.terrain { l.terrain = true; if help.is_none() { help = Some(super::help::TERRAIN); } }
        else if cnt > 0x8c && !l.shortcut { l.shortcut = true; ids.push(603); }
        else if cnt > 0xb4 && !l.shortcut2 { l.shortcut2 = true; ids.push(510); }
        else if cnt > 0xdc && !l.tactic { l.tactic = true; ids.push(605); }
        else if cnt > 0x104 && !l.vision { l.vision = true; ids.push(124); }
        else if turn == 2 && !l.q { l.q = true; ids.push(417); if maps < 10 { ids.push(607); } }
        else if turn == 3 && !l.win {
            l.win = true;
            let out = self.mine().filter(|&i| { let c = self.g.persons[i].col; c > 0xd2 || c < 0x64 }).count();
            if out < 3 { ids.push(504); }
        }
        else if turn == 5 && self.etext.look().is_some() && !l.options { l.options = true; ids.push(511); } // (shareware only)
        else if turn > 2 {
            let st = self.g.persons[self.sel].stance as usize;
            if st < 4 && !l.stance[st] { l.stance[st] = true; ids.push([319, 507, 506, 505][st]); }
        }
        self.ln = l;
        for id in ids { self.learn_push(id, None); }
        if let Some(t) = help { self.open_help(t); }
    }
}
