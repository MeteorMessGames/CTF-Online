//! Demo/Tutorial (File menu): two computer players play a whole game while banners say what each person is doing, as in the original.
//! The original's own demo script is not copied; this drives the client's computer player for both sides and replays each turn
//! (the same playback routine, with the step animation) so the viewer follows every move. Any key or click stops it.
use super::*;
use std::time::{Duration, Instant};

const RED_NAMES: [&str; 24] = ["Abe", "Bob", "Cindy", "Doug", "Edith", "Fred", "Greg", "Heidi", "Irving", "Joy", "Katie", "Larry", "Mary", "Nate", "Oliver", "Pete", "Quincy", "Rebecca", "Samantha", "Tara", "Udall", "Victor", "Wayne", "Xavier"];
const BLUE_NAMES: [&str; 24] = ["Aaron", "Becky", "Christina", "Dave", "Ed", "Francis", "Gary", "Heather", "Ian", "Jenni", "Kathy", "Lloyd", "Monica", "Nancy", "Olivia", "Pat", "Quinn", "Richard", "Sherman", "Tom", "Ulysses", "Veronica", "William", "Xerxes"];
pub fn person_name(slot: usize) -> &'static str { if slot < 24 { RED_NAMES[slot] } else { BLUE_NAMES[slot % 24] } }

#[derive(PartialEq)]
enum Phase { AskSlow, Intro, Caption(u8), Callout, Move, Play, Over }

/// One of the original's tutorial callouts (box 280 wide at x,y on the 640x480 screen; message ids 0x12c, 0x12d, 0x8c, 0x82 of 0x1BAF9).
pub struct Callout { x: i32, y: i32, h: i32, lines: &'static [&'static str] }
/// Arrow (0x22A27: a line with a small head at the end) or highlight ellipse (0x22A83: x, y, rx, ry).
pub enum Arrow { Line(i32, i32, i32, i32), Ring(i32, i32, i32, i32) }

const CO_LOCAL: Callout = Callout { x: 155, y: 30, h: 90, lines: &["The local map always show the part of", "global map around the selected player.", "Look at it during demo for perspective."] };
const CO_SELECTED: Callout = Callout { x: 155, y: 140, h: 90, lines: &["This is the selected player (one who", "is moving), showing the movement", "points he has remaining this turn."] };
const CO_TEAM: Callout = Callout { x: 155, y: 285, h: 60, lines: &["Team status location"] };
const CO_QUIT: Callout = Callout { x: 100, y: 300, h: 60, lines: &["To quit demo, press any key"] };

pub struct Demo {
    ais: [Option<ai::Ai>; 2],
    phase: Phase,
    until: Instant,
    pub banner: Vec<String>,
    pub caption: Vec<String>,
    last_actor: usize,
    turns: [u32; 2],
    shown: [u32; 2],
    pub callouts: Vec<Callout>,
    pub arrows: Vec<Arrow>,
    saved: Option<(usize, Vec<bool>)>,
    /// the "Stop Demo?" box (OK / NO) is up: the demo waits
    ask_stop: bool,
}

pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(d) = &app.demo else { return };
    if d.ask_stop { draw_inner(app, cv); let title = app.etext.msg(10002).and_then(|v| v.into_iter().next()).unwrap_or_default(); online::message_box(app, cv, &title, &[], &[("OK", 1), ("NO", 2)]); return; }
    draw_inner(app, cv);
}

fn draw_inner(app: &App, cv: &mut Canvas) {
    let Some(d) = &app.demo else { return };
    if d.phase == Phase::AskSlow {
        online::message_box(app, cv, "Use slow animation for demo?", &["It's easier to follow and learn from.".to_string()], &[("OK", 1), ("NO", 2)]);
    } else if !d.callouts.is_empty() {
        for c in &d.callouts { callout_box(app, cv, c); }
        for a in &d.arrows { draw_arrow(cv, a); }
    } else if !d.caption.is_empty() {
        banner_box(app, cv, &d.caption, 300);
    } else if d.phase == Phase::Intro && d.banner.first().map_or(false, |b| b == "Start Of New Demo Game") {
        // the original's start-up box: a framed strip with the text and a small gauge that fills while the game is set up
        cv.rect(130, 130, 281, 61, 0xFF_00_00_00);
        for yy in 131..190 { for xx in 131..410 { cv.buf[yy as usize * W + xx as usize] = if (xx + yy) & 1 == 0 { 0xFF_AA_8A_00 } else { online::PINK }; } }
        cv.rect(145, 145, 251, 31, online::PINK); online::bevel(cv, 145, 145, 251, 31, false);
        app.atlas.gtext(cv, 196, 153, "Start Of New Demo Game", online::MAROON);
        // the original's gauge starts after about a second and moves in steps of 4 rows up to 16 of its 20
        let elapsed = 5000 - (d.until.saturating_duration_since(Instant::now()).as_millis() as i32).clamp(0, 5000);
        let fill = 4 * ((elapsed - 600) / 700).clamp(0, 4);
        cv.rect(350, 149, 8, 22, 0xFF_00_00_00); cv.rect(351, 150, 6, 20, online::PINK);
        cv.rect(351, 170 - fill, 6, fill, 0xFF_FF_00_00);
    } else if !d.banner.is_empty() {
        banner_box(app, cv, &d.banner, if app.title.is_some() { 150 } else { 170 });
    }
}

fn callout_box(app: &App, cv: &mut Canvas, c: &Callout) {
    let (x, y, w, h) = (c.x, c.y, 280, c.h);
    cv.rect(x, y, w, h, 0xFF_00_00_00);
    cv.rect(x + 3, y + 3, w - 6, h - 6, online::PINK);
    online::bevel(cv, x + 15, y + 15, w - 30, h - 30, false);
    for (i, l) in c.lines.iter().enumerate() { app.atlas.gtext(cv, x + 30, y + 23 + i as i32 * 15, l, online::MAROON); }
}

fn draw_arrow(cv: &mut Canvas, a: &Arrow) {
    let mut px = |cv: &mut Canvas, x: i32, y: i32| cv.rect(x, y, 2, 2, 0xFF_00_00_00);
    match *a {
        Arrow::Line(x1, y1, x2, y2) => {
            let n = (x2 - x1).abs().max((y2 - y1).abs()).max(1);
            for i in 0..=n { px(cv, x1 + (x2 - x1) * i / n, y1 + (y2 - y1) * i / n); }
            let (dx, dy) = ((x2 - x1).signum(), (y2 - y1).signum());
            for k in 1..8 { px(cv, x2 - dx * k - dy * k, y2 - dy * k + dx * k); px(cv, x2 - dx * k + dy * k, y2 - dy * k - dx * k); }
        }
        Arrow::Ring(cx, cy, rx, ry) => {
            for i in 0..120 { let t = i as f32 * std::f32::consts::TAU / 120.0; px(cv, cx + (rx as f32 * t.cos()) as i32, cy + (ry as f32 * t.sin()) as i32); }
        }
    }
}

/// The original's demo banner: a small hatched box holding one inset line of text, centred over the field.
fn banner_box(app: &App, cv: &mut Canvas, lines: &[String], y: i32) {
    let tw = lines.iter().map(|l| app.atlas.text_width(l)).max().unwrap_or(0);
    let (w, h) = (tw + 56, lines.len() as i32 * 18 + 36);
    let (x, y) = (240 - w / 2, if y + h > 396 { 396 - h } else { y });
    cv.rect(x, y, w, h, 0xFF_00_00_00);
    for yy in y + 2..y + h - 2 { for xx in x + 2..x + w - 2 {
        cv.buf[yy as usize * W + xx as usize] = if (xx + yy) & 1 == 0 { 0xFF_AA_8A_00 } else { 0xFF_D7_C3_C3 };
    } }
    let (ix, iy, iw, ih) = (x + 14, y + 12, w - 28, lines.len() as i32 * 18 + 12);
    cv.rect(ix, iy, iw, ih, online::PINK);
    online::bevel(cv, ix, iy, iw, ih, false);
    for (i, l) in lines.iter().enumerate() { app.atlas.gtext(cv, x + (w - app.atlas.text_width(l)) / 2, iy + 6 + i as i32 * 18, l, online::MAROON); }
}

impl App {
    pub fn start_demo(&mut self) {
        self.menu = None; self.tmenu = None;
        self.demo = Some(Demo { ais: [None, None], phase: Phase::AskSlow, until: Instant::now(), banner: vec![], caption: vec![], last_actor: usize::MAX, turns: [0; 2], shown: [0; 2], callouts: vec![], arrows: vec![], saved: None, ask_stop: false });
        if std::env::var_os("CTF_DEMO_AUTO").is_some() { if let Some(d) = self.demo.as_mut() { d.phase = Phase::Intro; d.banner = vec!["Start Of New Demo Game".into()]; } }
    }

    pub fn stop_demo(&mut self) {
        self.demo = None; self.gmap = false; self.anim = None; self.step_anim = None; self.pending_slide = None;
        self.ai = None; self.mode = Mode::Play; self.viewer_log.clear(); self.ghosts = vec![None; 50];
        self.title = load_title(&self.dir); self.tmenu = Some(titlemenu::TitleMenu::new());
    }

    fn demo_begin(&mut self) {
        let maps = newgame::list_maps(&self.dir);
        if maps.is_empty() { self.demo = None; self.title = load_title(&self.dir); self.tmenu = Some(titlemenu::TitleMenu::new()); self.pop("Demo", &["No maps in the game folder."]); return; }
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(7);
        let mut r = Lcg(seed);
        let file = maps[(r.next() as usize) % maps.len()].clone();
        let Ok(terrain) = load_terrain(&self.dir, &file) else { self.demo = None; return };
        let sw = crate::gamefiles::is_shareware(&self.dir);
        self.open_new_game(true);
        let opts = self.newgame.take().map(|n| n.options()).unwrap_or_default();
        let opts = if sw { Options::shareware() } else { opts };
        let (p0, p1) = if sw { (ai::SHAREWARE_PERSONA, ai::SHAREWARE_PERSONA) } else { ((r.next() as usize) % 8, (r.next() as usize) % 8) };
        let sc = if sw { Some(ctf_rules::scenario::shareware()) } else { None };
        let mut drng = Lcg(seed ^ 0xa11);
        let def = [ai::defenders_for(p0, &mut drng, 13, ctf_rules::game::RULES_VERSION), ai::defenders_for(p1, &mut drng, 13, ctf_rules::game::RULES_VERSION)];
        self.begin_board(terrain, &file, opts, seed, def, sc.as_ref(), [false; 2], [Some(p0), Some(p1)]);
        self.online = None; self.flip_col = false; self.ai = None; self.shuffle_names(0, seed);
        self.title = None; self.tmenu = None; self.popup = None;
        self.mode = Mode::Play; self.msgs.clear();
        let def = if self.g.opts.rules >= 3 { [0, 1].map(|s| self.g.placed_defenders[s].unwrap_or(def[s])) } else { def };
        if let Some(d) = self.demo.as_mut() { d.ais = [Some(ai::Ai::new(0, p0, def[0])), Some(ai::Ai::new(1, p1, def[1]))]; d.phase = Phase::Move; }
    }

    /// Keys / clicks while the demo is up. Returns true when it consumed them.
    pub fn demo_input(&mut self, keys: &[Key], click: Option<(i32, i32)>) -> bool {
        let Some(d) = self.demo.as_mut() else { return false };
        if d.phase == Phase::AskSlow {
            let rects = online::box_geometry(1, 2).4;
            let mut ans = None;
            for k in keys { match k { Key::Enter | Key::O => ans = Some(true), Key::N | Key::Escape => ans = Some(false), _ => {} } }
            if let Some(p) = click { if let Some(k) = rects.iter().position(|r| online::in_rect(*r, p)) { ans = Some(k == 0); } }
            if let Some(a) = ans {
                self.opts.slow = a;
                let d = self.demo.as_mut().unwrap();
                d.phase = Phase::Intro; d.until = Instant::now() + Duration::from_millis(5000);
                d.banner = vec!["Start Of New Demo Game".into()];
            }
            return true;
        }
        if d.ask_stop {
            let rects = online::box_geometry(0, 2).4;
            let mut ans = None;
            for k in keys { match k { Key::Enter | Key::O => ans = Some(true), Key::N | Key::Escape => ans = Some(false), _ => {} } }
            if let Some(p) = click { if let Some(k) = rects.iter().position(|r| online::in_rect(*r, p)) { ans = Some(k == 0); } }
            match ans { Some(true) => self.stop_demo(), Some(false) => { if let Some(d) = self.demo.as_mut() { d.ask_stop = false; } } None => {} }
            return true;
        }
        if d.phase != Phase::Intro && (!keys.is_empty() || click.is_some()) { d.ask_stop = true; }
        true
    }

    fn banner_for(&self, slot: usize) -> Vec<String> {
        let side = if slot < 24 { 0 } else { 1 };
        let name = person_name(slot);
        let foe = ["blue", "red"][side];
        let defender = self.demo.as_ref().and_then(|d| d.ais[side].as_ref()).map_or(false, |a| a.is_defender(slot));
        let (er, ec) = self.g.flags[1 - side];
        let me = self.g.persons.get(slot).map(|p| (p.row, p.col));
        let intruder = me.map_or(false, |(r, c)| self.g.persons.iter().enumerate().any(|(e, q)| e != slot && self.g.side_of(e) as usize != side && q.status == Status::Free && self.g.on_side(side as u8, q.col) && (q.row - r).abs().max((q.col - c).abs()) <= 12));
        let text = if intruder { format!("{name} trying to capture intruder") } else if defender { format!("{name} moving to new hiding place") }
            else if self.enemy_flag_known(side) { format!("{name} trying to get {foe} flag") }
            else { format!("{name} trying to find {foe} flag") };
        vec![text]
    }

    pub fn demo_tick(&mut self) {
        if self.demo.as_ref().map_or(false, |d| d.ask_stop) { return; }
        let Some(d) = self.demo.as_ref() else { return };
        let now = Instant::now();
        if now < d.until { return; }
        let phase = match d.phase { Phase::AskSlow => 0, Phase::Over => 0, Phase::Intro => 1, Phase::Caption(n) => 2 + n as i32, Phase::Callout => 20, Phase::Move => 10, Phase::Play => 11 };
        let side = self.side();
        match phase {
            0 => {}
            1 => { self.demo.as_mut().unwrap().banner.clear(); self.demo_begin(); }
            2 => {
                self.gmap = false;
                let d = self.demo.as_mut().unwrap(); d.caption.clear(); d.phase = Phase::Move;
            }
            20 => { let d = self.demo.as_mut().unwrap(); d.callouts.clear(); d.arrows.clear(); d.phase = Phase::Move; }
            10 => {
                let d = self.demo.as_mut().unwrap();
                // the original's tutorial callouts on the side's 2nd and 3rd turn (0x11719: turn counter 2 -> three boxes with arrows, 3 -> quit hint)
                if (d.turns[side] == 2 || d.turns[side] == 3) && d.shown[side] < d.turns[side] {
                    d.shown[side] = d.turns[side];
                    if d.turns[side] == 2 {
                        d.callouts = vec![CO_LOCAL, CO_SELECTED, CO_TEAM];
                        d.arrows = vec![Arrow::Line(420, 74, 510, 74), Arrow::Line(405, 186, 467, 186), Arrow::Ring(501, 186, 30, 30), Arrow::Line(420, 315, 470, 315), Arrow::Ring(560, 315, 90, 80)];
                    } else { d.callouts = vec![CO_QUIT]; d.arrows = vec![]; }
                    d.phase = Phase::Callout; d.until = now + Duration::from_millis(5000);
                    return;
                }
                if d.turns[side] == 0 && !self.gmap {
                    // the first look at each team: the whole-field map with its explanation
                    d.turns[side] = 1;
                    d.caption = ["GLOBAL MAP of the whole playing field.", "Red team on left, Blue team on right.", "Part of each team searches for", "opponents flag, remainder defends", "own flag by attempting to capture", "any opponents found on their half of", "the field.  Black areas are unexplored."].iter().map(|s| s.to_string()).collect();
                    self.gmap = true; self.update_explored();
                    let d = self.demo.as_mut().unwrap();
                    d.phase = Phase::Caption(0); d.until = now + Duration::from_millis(5000);
                    return;
                }
                d.turns[side] += 1;
                d.banner.clear();
                self.ai = d.ais[side].take();
                self.ai_turn();
                let d = self.demo.as_mut().unwrap();
                d.ais[side] = self.ai.take();
                if self.mode == Mode::Won {
                    let d = self.demo.as_mut().unwrap();
                    d.banner = vec![format!("{} won!  Press any key to stop demo.", ["Red", "Blue"][side])];
                    d.phase = Phase::Over; return;
                }
                self.end_turn();
                self.ai = None;
                self.viewer_log = if std::env::var_os("CTF_DEMO_FAST").is_some() { vec![] } else { self.pending.clone() };
                self.playback_rewind(); self.msgs.clear();
                // the viewer follows the mover: show the mover's uncovered ground for the replay (restored afterwards)
                let obs = self.side();
                let d = self.demo.as_mut().unwrap();
                let mine = self.explored[side].clone();
                d.saved = Some((obs, std::mem::replace(&mut self.explored[obs], mine)));
                self.mode = Mode::Playback;
                let d = self.demo.as_mut().unwrap();
                d.phase = Phase::Play; d.last_actor = usize::MAX; d.until = now + Duration::from_millis(300);
            }
            _ => {
                if self.step_anim.is_some() || self.anim.is_some() { return; }
                let Some(r) = self.viewer_log.get(self.play_next).copied() else {
                    self.mode = Mode::Play; self.ghosts = vec![None; 50];
                    if let Some((o, v)) = self.demo.as_mut().and_then(|d| d.saved.take()) { self.explored[o] = v; }
                    let d = self.demo.as_mut().unwrap(); d.phase = Phase::Move; d.banner.clear(); d.until = now + Duration::from_millis(400);
                    return;
                };
                let (code, actor) = (r[2], r[3] as usize);
                let mut hold = 60;
                let mut banner: Option<Vec<String>> = None;
                if code < 50 {
                    let att = person_name(actor);
                    if r[0] == 4 || r[0] == 14 {
                        let mut l = vec![format!("{att} succeed in capture attempt")];
                        if let Status::Returning { turns } = self.g.persons[code as usize].status { l.push(format!("Captured person gone for {turns} turns")); }
                        banner = Some(l);
                    } else { banner = Some(vec![format!("{att} failed in capture attempt")]); }
                    hold = 1800;
                } else if self.demo.as_ref().unwrap().last_actor != actor && code != 0x44 {
                    banner = Some(self.banner_for(actor)); hold = 900;
                }
                self.playback_next();
                let d = self.demo.as_mut().unwrap();
                if code >= 50 { d.last_actor = actor; }
                if let Some(b) = banner { d.banner = b; }
                d.until = now + Duration::from_millis(hold);
            }
        }
    }
}
