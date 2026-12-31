//! Demo/Tutorial (File menu): two computer players play a whole game while captions say what each person is doing, as in the original.
//! The original draws the computer's turn while it is played, from the side of the team that moves (its people, its uncovered ground, its panel).
//! Here the computer player works out the whole turn at once; every change on the board is noted (`Frame`), and the turn is then shown
//! change by change from the board as it stood before. Any key or click asks "Stop Demo?".
use super::*;
use std::time::{Duration, Instant};

const RED_NAMES: [&str; 24] = ["Abe", "Bob", "Cindy", "Doug", "Edith", "Fred", "Greg", "Heidi", "Irving", "Joy", "Katie", "Larry", "Mary", "Nate", "Oliver", "Pete", "Quincy", "Rebecca", "Samantha", "Tara", "Udall", "Victor", "Wayne", "Xavier"];
const BLUE_NAMES: [&str; 24] = ["Aaron", "Becky", "Christina", "Dave", "Ed", "Francis", "Gary", "Heather", "Ian", "Jenni", "Kathy", "Lloyd", "Monica", "Nancy", "Olivia", "Pat", "Quinn", "Richard", "Sherman", "Tom", "Ulysses", "Veronica", "William", "Xerxes"];
pub fn person_name(slot: usize) -> &'static str { if slot < 24 { RED_NAMES[slot] } else { BLUE_NAMES[slot % 24] } }

#[derive(PartialEq)]
enum Phase { AskSlow, Intro, TurnMap, Callout, Move, Play, Won }

/// What changed on the board (the state after it is in the `Frame`).
#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    /// a caption about a person who is about to act
    Say(usize, String),
    Stance(usize),
    Step { who: usize, from: (i32, i32), delta: (i32, i32) },
    Capture { a: usize, d: usize, from: (i32, i32), at: (i32, i32), won: bool },
    /// a team mate freed from the prison: who, and where he stood
    Freed(usize, (i32, i32)),
    /// the flag of the other team comes into view for the first time
    Found,
    /// anything else (moved off a shared square ...)
    Quiet(usize),
}
/// One change of a demo turn: the people, and what the moving team knows after it.
pub struct Frame { pub kind: Kind, pub persons: Vec<Person>, facing: Vec<bool>, fresh: Vec<usize>, marks: Vec<Option<(i32, i32)>>, flag_seen: [bool; 2] }
/// The board of the moving team at one moment.
struct Scene { persons: Vec<Person>, facing: Vec<bool>, ground: Vec<bool>, marks: Vec<Option<(i32, i32)>>, flag_seen: [bool; 2] }
/// Waiting times: n / 7 ticks of a 145.65 Hz timer.
fn wait(n: u64) -> Duration { Duration::from_micros(n / 7 * 6866) }

/// One of the original's tutorial callouts (box 280 wide at x,y on the 640x480 screen).
pub struct Callout { x: i32, y: i32, h: i32, lines: &'static [&'static str] }
/// Arrow (a line with a head of the given length) or highlight ellipse (x, y, rx, ry).
pub enum Arrow { Line(i32, i32, i32, i32, i32), Ring(i32, i32, i32, i32) }

const CO_LOCAL: Callout = Callout { x: 155, y: 30, h: 90, lines: &["The local map always show the part of", "global map around the selected player.", "Look at it during demo for perspective."] };
const CO_SELECTED: Callout = Callout { x: 155, y: 140, h: 90, lines: &["This is the selected player (one who", "is moving), showing the movement", "points he has remaining this turn."] };
const CO_TEAM: Callout = Callout { x: 155, y: 285, h: 60, lines: &["Team status location"] };
const CO_QUIT: Callout = Callout { x: 100, y: 300, h: 60, lines: &["To quit demo, press any key"] };

pub struct Demo {
    ais: [Option<ai::Ai>; 2],
    phase: Phase,
    until: Instant,
    pub banner: Vec<String>,
    /// "You just found the flag!"
    found: Option<(String, Vec<String>)>,
    pub caption: Vec<String>,
    pub callouts: Vec<Callout>,
    pub arrows: Vec<Arrow>,
    /// the turn being worked out: its changes so far, and the ground uncovered up to the last one
    noting: Option<(Vec<Frame>, Vec<bool>)>,
    /// the turn being shown: its changes, the next one, and the board at its end
    pub frames: Vec<Frame>, next: usize, end: Option<Scene>,
    /// the turn's opening map has been shown (it comes with the first caption)
    mapped: bool,
    said: Option<usize>,
    /// the other team's flag was known before the turn
    seen0: bool,
    won: bool,
    /// the "Stop Demo?" box (OK / NO) is up: the demo waits
    ask_stop: bool,
}
impl Demo {
    fn new() -> Demo {
        Demo { ais: [None, None], phase: Phase::AskSlow, until: Instant::now(), banner: vec![], found: None, caption: vec![], callouts: vec![], arrows: vec![], noting: None, frames: vec![], next: 0, end: None, mapped: false, said: None, seen0: false, won: false, ask_stop: false }
    }
    /// The callouts beside the side panel (they go with it in a wide picture).
    pub fn beside_panel(&self) -> bool { self.callouts.len() > 1 }
}

const GLOBAL_MAP: [&str; 7] = ["GLOBAL MAP of the whole playing field.", "Red team on left, Blue team on right.", "Part of each team searches for", "opponents flag, remainder defends", "own flag by attempting to capture", "any opponents found on their half of", "the field.  Black areas are unexplored."];

pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(d) = &app.demo else { return };
    if d.ask_stop { draw_inner(app, cv); let title = app.etext.msg(10002).and_then(|v| v.into_iter().next()).unwrap_or_default(); online::message_box(app, cv, &title, &[], &[("OK", 1), ("NO", 2)]); return; }
    draw_inner(app, cv);
}

fn draw_inner(app: &App, cv: &mut Canvas) {
    let Some(d) = &app.demo else { return };
    if d.phase == Phase::AskSlow {
        online::message_box(app, cv, "Use slow animation for demo?", &["It's easier to follow and learn from.".to_string()], &[("OK", 1), ("NO", 2)]);
    } else if d.phase == Phase::Intro {
        // the original's start-up box: a framed strip with the text and a small gauge that fills while the game is set up
        strip(cv, 130, 130, 60);
        app.atlas.gtext(cv, 196, 153, "Start Of New Demo Game", online::MAROON);
        // the original's gauge starts after about a second and moves in steps of 4 rows up to 16 of its 20
        let elapsed = 5000 - (d.until.saturating_duration_since(Instant::now()).as_millis() as i32).clamp(0, 5000);
        let fill = 4 * ((elapsed - 600) / 700).clamp(0, 4);
        cv.rect(350, 149, 8, 22, 0xFF_00_00_00); cv.rect(351, 150, 6, 20, online::PINK);
        cv.rect(351, 170 - fill, 6, fill, 0xFF_FF_00_00);
    } else if d.phase == Phase::TurnMap || d.phase == Phase::Callout {
        // the team's box over the map
        let (side, t) = (app.side(), turn_text(app.side()));
        frame_box(cv, 143, 27, 186, 49, 10);
        app.atlas.gtext(cv, 236 - app.atlas.text_width(&t) / 2, 45, &t, if side == 0 { 0xFF_FF_00_00 } else { 0xFF_00_00_FF });
        if !d.caption.is_empty() { strip(cv, 100, 325, 150); for (i, l) in d.caption.iter().enumerate() { app.atlas.gtext(cv, 130, 348 + i as i32 * 15, l, online::MAROON); } for a in &d.arrows { draw_arrow(cv, a); } }
        if !d.beside_panel() || cv.w == W && !app.wide() { draw_callouts(app, cv); }
    } else if let Some((t, l)) = &d.found {
        online::message_box(app, cv, t, l, &[("OK", 1)]);
    } else if !d.banner.is_empty() && app.anim.is_none() && app.filled() == 1.0 {
        strip(cv, 130, 130, 45 + 15 * d.banner.len() as i32);
        let w = d.banner.iter().map(|l| app.atlas.text_width(l)).max().unwrap_or(0);
        for (i, l) in d.banner.iter().enumerate() { app.atlas.gtext(cv, 270 - w / 2, 153 + i as i32 * 15, l, online::MAROON); }
    }
}

/// The boxes of turns 2 and 3 with their arrows.
pub fn draw_callouts(app: &App, cv: &mut Canvas) {
    let Some(d) = app.demo.as_ref().filter(|d| !d.ask_stop) else { return };
    for c in &d.callouts { strip(cv, c.x, c.y, c.h); for (i, l) in c.lines.iter().enumerate() { app.atlas.gtext(cv, if c.lines.len() > 1 { c.x + 30 } else { c.x + 140 - app.atlas.text_width(l) / 2 }, c.y + 23 + i as i32 * 15, l, online::MAROON); } }
    if d.caption.is_empty() { for a in &d.arrows { draw_arrow(cv, a); } }
}

/// The original's caption box: 280 wide, a hatched frame round an inset field.
fn strip(cv: &mut Canvas, x: i32, y: i32, h: i32) { frame_box(cv, x, y, 281, h + 1, 15); }
fn frame_box(cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, m: i32) {
    cv.rect(x, y, w, h, 0xFF_00_00_00);
    for yy in y + 1..y + h - 1 { for xx in x + 1..x + w - 1 { cv.buf[yy as usize * W + xx as usize] = if (xx + yy) & 1 == 0 { 0xFF_AA_8A_00 } else { online::PINK }; } }
    cv.rect(x + m, y + m, w - 2 * m, h - 2 * m, online::PINK); online::bevel(cv, x + m, y + m, w - 2 * m, h - 2 * m, false);
}

fn draw_arrow(cv: &mut Canvas, a: &Arrow) {
    const BLUE: u32 = 0xFF_00_8E_FF;
    match *a {
        // a shaft 7 dots thick and a head of two strokes going back at 45 degrees
        Arrow::Line(x1, y1, x2, y2, head) => {
            if x1 == x2 {
                cv.rect(x1 - 3, y2, 7, y1 - y2, BLUE);
                for k in 0..=head { for s in [-1, 1] { cv.rect(x2 + s * k - 3, y2 + k, 7, 1, BLUE); } }
            } else {
                cv.rect(x1, y1 - 3, x2 - x1, 7, BLUE);
                for k in 0..=head { for s in [-1, 1] { cv.rect(x2 - k, y2 + s * k - 3, 1, 7, BLUE); } }
            }
        }
        // four ellipses one inside the other
        Arrow::Ring(cx, cy, rx, ry) => for i in 0..4 {
            let (rx, ry) = ((rx - i) as f32, (ry - i) as f32);
            for k in 0..720 { let t = k as f32 * std::f32::consts::TAU / 720.0; cv.rect(cx + (rx * t.cos()).round() as i32, cy + (ry * t.sin()).round() as i32, 1, 1, BLUE); }
        },
    }
}

impl App {
    pub fn start_demo(&mut self) {
        self.menu = None; self.tmenu = None;
        let mut d = Demo::new();
        if std::env::var_os("CTF_DEMO_AUTO").is_some() { d.phase = Phase::Intro; d.banner = vec!["Start Of New Demo Game".into()]; }
        self.demo = Some(d);
    }

    pub fn stop_demo(&mut self) {
        self.demo = None; self.gmap = false; self.anim = None; self.cap_show = None; self.step_anim = None; self.pending_slide = None; self.won_fill = None; self.mute = false;
        self.ai = None; self.ai_mem = Default::default(); self.ai_mem2 = Default::default(); self.mode = Mode::Play; self.viewer_log.clear(); self.ghosts = vec![None; 50];
        if let Some(p) = &self.sound { p.stop_noise(); }
        self.title = load_title(&self.dir); self.tmenu = Some(titlemenu::TitleMenu::new());
    }

    fn demo_begin(&mut self) {
        let maps = newgame::list_maps(&self.dir);
        if maps.is_empty() { self.demo = None; self.title = load_title(&self.dir); self.tmenu = Some(titlemenu::TitleMenu::new()); self.pop("Demo", &["No maps in the game folder."]); return; }
        let seed = std::env::var("CTF_SEED").ok().and_then(|s| s.parse().ok()).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(7));
        // the original's demo is played with what New Game has: the map (ORCHARD1 at first), the opponents and the scenario
        self.open_new_game(true);
        let Some(n) = self.newgame.take() else { self.stop_demo(); return };
        let named = |m: &String| m.to_ascii_lowercase().trim_end_matches(".map") == n.mapname.to_ascii_lowercase();
        let own = if n.map_dir == self.dir { maps } else { newgame::maps_in(&n.map_dir) };
        let Some(file) = own.iter().find(|m| named(m)).or(own.first()).cloned() else { self.stop_demo(); return };
        let Ok(terrain) = load_terrain_from(&self.dir, &n.map_dir, &file) else { self.stop_demo(); self.pop("Unable to load map", &[]); return };
        let who = [n.red, n.blue].map(|v| if v > 0 { v - 1 } else { 6 });
        let sc = if n.scen > 0 { n.scenarios.get(n.scen - 1).cloned() } else { None };
        self.demo_board(terrain, &file, n.options(), seed, who, sc);
        self.title = None; self.tmenu = None; self.popup = None; self.won_fill = None;
    }

    /// A fresh demo game: two opponents (`who`), Blue moves first (as in the original's demo; Red has no points yet).
    pub fn demo_board(&mut self, terrain: Vec<u8>, file: &str, opts: Options, seed: u32, who: [usize; 2], sc: Option<ctf_rules::scenario::Scenario>) {
        let sw = crate::gamefiles::is_shareware(&self.dir);
        let opts = if sw { Options::shareware() } else { opts };
        let [p0, p1] = if sw { [ai::SHAREWARE_PERSONA; 2] } else { who };
        let sc = if sw { Some(ctf_rules::scenario::shareware()) } else { sc };
        let n = sc.as_ref().map_or([13; 2], |s| s.counts);
        let mut drng = Lcg(seed ^ 0xa11);
        let def = [ai::defenders_for(p0, &mut drng, n[0], ctf_rules::game::RULES_VERSION), ai::defenders_for(p1, &mut drng, n[1], ctf_rules::game::RULES_VERSION)];
        self.ai_mem = Default::default(); self.ai_mem2 = Default::default();
        self.begin_board(terrain, file, opts, seed, def, sc.as_ref(), [false; 2], [Some(p0), Some(p1)]);
        self.online = None; self.flip_col = false; self.ai = None;
        self.mode = Mode::Play; self.msgs.clear();
        self.g.side = 1; self.turn = 1; self.sel = PER_SIDE; self.picked = true;
        let sw = self.g.opts.shareware; let pct = self.g.opts.move_pct[1];
        for (i, p) in self.g.persons.iter_mut().enumerate().filter(|(_, p)| p.status == Status::Free) { p.mp = if i < PER_SIDE { 0 } else { ctf_rules::base_speed_rs(sw, p.attrs.movement) * pct as i32 / 100 }; }
        // both teams are computers: each remembers what it saw of the other
        self.ai_mem = ai::AiMem { side: Some(1), ..Default::default() }; self.ai_mem2 = ai::AiMem { side: Some(0), ..Default::default() };
        self.update_explored(); self.center_on(PER_SIDE);
        let def = if self.g.opts.rules >= 3 { [0, 1].map(|s| self.g.placed_defenders[s].unwrap_or(def[s])) } else { def };
        if let Some(d) = self.demo.as_mut() { d.ais = [Some(ai::Ai::new(0, p0, def[0])), Some(ai::Ai::new(1, p1, def[1]))]; d.phase = Phase::Move; }
    }

    /// The demo has a question on the screen; its panel behind only looks like buttons.
    pub fn demo_asks(&self) -> bool { self.demo.as_ref().map_or(false, |d| d.phase == Phase::AskSlow || d.ask_stop) }
    /// Keys / clicks while the demo is up. Returns true when it consumed them.
    pub fn demo_input(&mut self, keys: &[Key], click: Option<(i32, i32)>) -> bool {
        let Some(d) = self.demo.as_mut() else { return false };
        let asked = d.phase == Phase::AskSlow;
        if asked || d.ask_stop {
            let rects = online::box_geometry(asked as usize, 2).4;
            let mut ans = None;
            for k in keys { match k { Key::Enter | Key::O => ans = Some(true), Key::N | Key::Escape => ans = Some(false), _ => {} } }
            if let Some(p) = click { if let Some(k) = rects.iter().position(|r| online::in_rect(*r, p)) { ans = Some(k == 0); } }
            let Some(a) = ans else { return true };
            if asked {
                d.phase = Phase::Intro; d.until = Instant::now() + Duration::from_millis(5000);
                d.banner = vec!["Start Of New Demo Game".into()];
                self.opts.slow = a;
            } else if a { self.stop_demo(); } else { d.ask_stop = false; }
            return true;
        }
        if d.phase != Phase::Intro && (!keys.is_empty() || click.is_some()) { d.ask_stop = true; }
        true
    }

    // ---- noting a turn while the computer works it out ----

    fn demo_scene(&self) -> Scene {
        let s = self.side();
        Scene { persons: self.g.persons.clone(), facing: self.facing.clone(), ground: self.explored[s].clone(), marks: self.demo_marks(), flag_seen: self.flag_seen }
    }
    /// The question marks the moving team has on its board.
    fn demo_marks(&self) -> Vec<Option<(i32, i32)>> { let mut m = self.ai_mem.q.clone(); m.resize(self.last_seen[0].len(), None); m }

    /// Something changed on the board of a demo turn.
    pub fn demo_note(&mut self, kind: Kind) {
        if self.demo.as_ref().map_or(true, |d| d.noting.is_none()) { return; }
        let s = self.side();
        let (persons, facing, marks, flag_seen) = (self.g.persons.clone(), self.facing.clone(), self.demo_marks(), self.flag_seen);
        let now = &self.explored[s]; let d_seen = self.demo.as_ref().map_or(true, |d| d.seen0);
        let Some((frames, known)) = self.demo.as_mut().and_then(|d| d.noting.as_mut()) else { return };
        let fresh: Vec<usize> = (0..now.len()).filter(|&i| now[i] && !known[i]).collect();
        for &i in &fresh { known[i] = true; }
        // (not when it is known from the start by the game's settings)
        let found = flag_seen[1 - s] && !frames.last().map_or(d_seen, |f| f.flag_seen[1 - s]);
        frames.push(Frame { kind, persons: persons.clone(), facing: facing.clone(), fresh, marks: marks.clone(), flag_seen });
        if found { frames.push(Frame { kind: Kind::Found, persons, facing, fresh: vec![], marks, flag_seen }); }
    }

    /// The original's caption for a person about to act: 0 goes after an intruder (0x9B), 1 a defender on the move (0x9C), 2 an attacker (0x9D).
    pub fn demo_say(&mut self, who: usize, what: u8) {
        let Some(d) = self.demo.as_mut() else { return };
        // the one chasing is named once, until somebody else has the word
        if what == 0 && d.said == Some(who) { return; }
        d.said = if what == 1 { None } else { Some(who) };
        let side = self.g.side_of(who) as usize;
        let (n, foe) = (self.name(who), ["blue", "red"][side]);
        let t = match what { 0 => format!("{n} trying to capture intruder"), 1 => format!("{n} moving to new hiding place"),
            _ if self.enemy_flag_known(side) => format!("{n} trying to get {foe} flag"), _ => format!("{n} trying to find {foe} flag") };
        self.demo_note(Kind::Say(who, t));
    }

    /// The computer works out its turn; afterwards the board stands as before it, ready to be shown.
    pub fn demo_turn(&mut self) {
        let side = self.side();
        let start = self.demo_scene();
        let Some(d) = self.demo.as_mut() else { return };
        d.noting = Some((vec![], start.ground.clone())); d.said = None; d.seen0 = start.flag_seen[1 - side];
        self.ai = d.ais[side].take();
        let was = std::mem::replace(&mut self.mute, true); // its sounds come when the turn is shown
        self.ai_turn();
        self.mute = was;
        self.demo_note(Kind::Quiet(self.sel));
        let end = self.demo_scene();
        let won = self.mode == Mode::Won; self.mode = Mode::Play;
        let Some(d) = self.demo.as_mut() else { return };
        d.ais[side] = self.ai.take();
        d.frames = d.noting.take().map(|n| n.0).unwrap_or_default();
        d.next = 0; d.end = Some(end); d.won = won; d.mapped = false;
        self.demo_set(start);
    }
    fn demo_set(&mut self, s: Scene) {
        let side = self.side();
        self.g.persons = s.persons; self.facing = s.facing; self.explored[side] = s.ground; self.last_seen[side] = s.marks; self.flag_seen = s.flag_seen;
    }

    // ---- showing it ----

    /// Is person `i` inside the view? The original brings somebody else into the middle before his caption.
    fn demo_in_view(&self, i: usize) -> bool {
        let p = &self.g.persons[i];
        (self.scroll.0 + 1..self.scroll.0 + self.view.0).contains(&p.row) && (self.scroll.1..self.scroll.1 + self.view.1).contains(&p.col)
    }

    pub fn demo_tick(&mut self) {
        let Some(d) = self.demo.as_ref() else { return };
        let now = Instant::now();
        if d.ask_stop || d.phase == Phase::AskSlow || now < d.until || self.step_anim.is_some() || self.anim.is_some() { return; }
        let fast = std::env::var_os("CTF_DEMO_FAST").is_some();
        match d.phase {
            Phase::AskSlow => {}
            Phase::Intro => { self.demo.as_mut().unwrap().banner.clear(); self.demo_begin(); }
            Phase::Move => {
                self.demo_turn();
                if let Some(d) = self.demo.as_mut() { if fast { d.next = d.frames.len(); } d.phase = Phase::Play; }
            }
            Phase::TurnMap => {
                // turn 2: the callouts come over the map after a while; otherwise the map goes away
                let turn = self.turn;
                let d = self.demo.as_mut().unwrap();
                if turn == 2 && d.callouts.is_empty() {
                    d.callouts = vec![CO_LOCAL, CO_SELECTED, CO_TEAM];
                    d.arrows = vec![Arrow::Line(420, 74, 510, 74, 25), Arrow::Line(405, 186, 467, 186, 20), Arrow::Ring(501, 186, 30, 30), Arrow::Line(420, 315, 470, 315, 28), Arrow::Ring(560, 315, 90, 80)];
                    d.phase = Phase::Callout; d.until = now + wait(16000);
                } else { self.demo_map_off(); }
            }
            Phase::Callout => self.demo_map_off(),
            Phase::Won => {
                // the original goes on with a new game
                let d = self.demo.as_mut().unwrap();
                if d.banner.is_empty() {
                    // the view fills with the captured flag, the caption says who won
                    let side = self.g.side as usize;
                    d.banner = vec![format!("{} won!  Press any key to stop demo.", ["Red", "Blue"][side])]; d.until = now + wait(4500);
                    self.ghosts = vec![None; 50]; self.won_fill = Some(side); self.fill_t = now.checked_sub(Duration::from_millis(FILL_WAIT)); self.sfx(sound::Sfx::Tune);
                    return;
                }
                d.banner = vec!["Start Of New Demo Game".into()]; d.phase = Phase::Intro; d.until = now + Duration::from_millis(5000);
            }
            Phase::Play => self.demo_show(now),
        }
    }
    fn demo_map_off(&mut self) {
        self.gmap = false;
        if let Some(d) = self.demo.as_mut() { d.callouts.clear(); d.arrows.clear(); d.caption.clear(); d.phase = Phase::Play; }
    }

    /// Show the next change of the turn.
    fn demo_show(&mut self, now: Instant) {
        self.ghosts = vec![None; 50];
        let Some(d) = self.demo.as_mut() else { return };
        d.banner.clear(); d.found = None;
        let Some(f) = d.frames.get(d.next) else { return self.demo_done(now) };
        // the turn's first caption is preceded by the map of the whole field
        if let (false, Kind::Say(who, _)) = (d.mapped, &f.kind) {
            d.mapped = true;
            let who = *who;
            match self.turn {
                1 => { d.caption = GLOBAL_MAP.iter().map(|s| s.to_string()).collect(); d.arrows = vec![Arrow::Line(250, 338, 250, 273, 23)]; d.until = now + wait(14000); }
                2 => d.until = now + wait(4000),
                3 => { d.callouts = vec![CO_QUIT]; d.until = now + wait(5000); }
                _ => d.until = now + wait(5000),
            }
            d.phase = Phase::TurnMap;
            let p = &self.g.persons[who]; self.scroll = (self.mid_row(p.row), self.mid_col(p.col));
            self.sel = self.mine().find(|&i| self.g.persons[i].status == Status::Free).unwrap_or(who); // (the panel still has the team's first person)
            self.picked = true; self.gmap = true; self.gm_frame = None;
            return;
        }
        let side = self.g.side as usize;
        let mut hold = Duration::ZERO;
        self.g.persons = f.persons.clone();
        self.facing = f.facing.clone(); self.last_seen[side] = f.marks.clone(); self.flag_seen = f.flag_seen;
        for &i in &f.fresh { self.explored[side][i] = true; }
        let kind = f.kind.clone();
        d.next += 1;
        match kind {
            Kind::Say(who, text) => {
                self.sel = who; self.picked = true;
                if !self.demo_in_view(who) { let p = &self.g.persons[who]; self.scroll = (self.mid_row(p.row), self.mid_col(p.col)); }
                self.demo.as_mut().unwrap().banner = vec![text]; hold = wait(1500);
            }
            Kind::Stance(who) => { self.sel = who; self.picked = true; self.sfx(sound::Sfx::Stance); hold = Duration::from_millis(160); }
            Kind::Step { who, from, delta } => {
                self.sel = who; self.picked = true;
                let frames = self.follow(who, delta, self.scroll);
                self.start_slide(who, from, delta, frames);
            }
            Kind::Capture { a, d, from, at, won } => {
                self.sel = a; self.picked = true;
                // the view goes to the one being caught
                if at.0 < self.scroll.0 + 3 || at.0 >= self.scroll.0 + self.view.0 - 3 || at.1 < self.scroll.1 + 3 || at.1 >= self.scroll.1 + self.view.1 - 3 { self.scroll = (self.mid_row(at.0), self.mid_col(at.1)); }
                self.sfx(sound::Sfx::Noise);
                self.cap_show = Some(CapShow { a, d, from, at, won, sung: false }); self.start_anim(at.0, at.1);
                let (n, turns) = (self.name(a), match self.g.persons[d].status { Status::Returning { turns } | Status::Travelling { turns } => turns, _ => 0 });
                // the caption comes once the noise is over
                let text = if won { vec![format!("{n} succeed in capture attempt"), format!("Captured person gone for {turns} turns")] } else { vec![format!("{n} failed in capture attempt")] };
                self.demo.as_mut().unwrap().banner = text;
                hold = Duration::from_micros(self.anim_frames as u64 * self.anim_frame_us()) + Duration::from_millis(CAP_HOLD_MS as u64) + wait(if won { 4000 } else { 2500 });
            }
            Kind::Freed(who, at) => {
                if at.0 < self.scroll.0 + 2 || at.0 >= self.scroll.0 + self.view.0 - 2 || at.1 < self.scroll.1 + 2 || at.1 >= self.scroll.1 + self.view.1 - 2 { self.scroll = (self.mid_row(at.0), self.mid_col(at.1)); }
                self.ghosts[who % 50] = Some((at.0, at.1, if side == 1 { 100 + 5 * 20 + 8 } else { 100 + 6 * 20 + 12 }));
                self.sfx(sound::Sfx::Success); hold = wait(900);
            }
            Kind::Found => {
                // message 512, two seconds, whatever Learnmode says
                if let Some(mut l) = self.etext.msg(512) { if !l.is_empty() { let t = l.remove(0); self.demo.as_mut().unwrap().found = Some((t, l)); hold = wait(2000); } }
            }
            Kind::Quiet(_) => {}
        }
        if let Some(d) = self.demo.as_mut() { d.until = now + hold; }
    }

    /// The turn has been shown: the other team's turn begins, or the game is over.
    fn demo_done(&mut self, now: Instant) {
        let Some(end) = self.demo.as_mut().and_then(|d| d.end.take()) else { return };
        self.demo_set(end);
        let side = self.side();
        if self.demo.as_ref().map_or(false, |d| d.won) {
            // the one on the flag cheers first
            let at = self.g.flags[1 - side];
            if let Some(i) = self.mine().find(|&i| (self.g.persons[i].row, self.g.persons[i].col) == at) { self.ghosts[i % 50] = Some((at.0, at.1, if side == 1 { 100 + 5 * 20 + 8 } else { 100 + 6 * 20 + 12 })); }
            let d = self.demo.as_mut().unwrap(); d.banner.clear(); d.phase = Phase::Won; d.until = now + wait(700);
            return;
        }
        self.end_turn(); self.ai = None; self.picked = true;
        self.mode = Mode::Play; self.msgs.clear(); self.flag_queue.clear(); self.after_pass = None; self.after_more.clear();
        self.demo.as_mut().unwrap().phase = Phase::Move;
    }

    /// Self-test: show the next change at once. None at the end of the turn.
    pub fn demo_step_now(&mut self) -> Option<Kind> {
        let d = self.demo.as_mut()?; d.mapped = true; let k = d.frames.get(d.next)?.kind.clone();
        self.demo_show(Instant::now()); Some(k)
    }
    /// Self-test: the end of the turn; whether the game is over.
    pub fn demo_finish_now(&mut self) -> bool {
        let shown = self.demo_scene(); let e = self.demo.as_ref().and_then(|d| d.end.as_ref()).expect("a turn");
        let at = |v: &Vec<Person>| v.iter().map(|p| (p.row, p.col, p.mp, p.stance, p.status == Status::Free)).collect::<Vec<_>>();
        assert!(at(&shown.persons) == at(&e.persons) && shown.ground == e.ground && shown.facing == e.facing && shown.marks == e.marks, "DEMOTEST FAILED: the turn as shown ends on another board");
        self.demo_done(Instant::now()); self.demo.as_ref().map_or(false, |d| d.phase == Phase::Won)
    }

    /// Self-test: one tick with the waiting left out.
    pub fn demo_skip(&mut self) { self.step_anim = None; self.anim = None; self.cap_show = None; if let Some(d) = self.demo.as_mut() { d.until = Instant::now(); } self.demo_tick(); }
    /// Self-test: a name for what is on the screen, when it is worth a picture.
    pub fn demo_scene_name(&self) -> Option<String> {
        let d = self.demo.as_ref()?; let t = format!("t{}{}", self.turn, ["r", "b"][self.side()]);
        match d.phase { Phase::TurnMap => Some(t + "-map"), Phase::Callout => Some(t + "-callouts"), Phase::Won if d.banner.is_empty() => Some("cheer".into()), Phase::Won => Some("won".into()), Phase::Play if d.found.is_some() => Some(t + "-found"), Phase::Play if !d.banner.is_empty() => Some(format!("{t}-{:03}-{}", d.next, d.banner[0].split(' ').skip(1).take(3).collect::<Vec<_>>().join("_"))), _ => None }
    }
}
