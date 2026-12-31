//! The guide for online play: boxes over example screens, with the blue arrow and ring of the original's Learnmode popups (callout.rs).
//! It comes up once per player with no games yet, and again from Help > Playing Online and the games window's "How to play".
//! The screens behind the boxes are pictures with made-up games, drawn once when it opens: nothing in them is live and nothing is sent.
use super::*;
use crate::online::{bevel, button_ex, dialog_ex, draw_buttons, in_rect, Screen, MAROON, PINK};

type R4 = (i32, i32, i32, i32);
/// `at`: x, y and width of the box; `rings`: centre and radii; `arrows`: from, to.
struct Step { back: usize, title: &'static str, text: &'static [&'static str], at: (i32, i32, i32), rings: &'static [R4], arrows: &'static [((i32, i32), (i32, i32))] }
const SCREENS: [Screen; 4] = [Screen::Lobby, Screen::NewGame, Screen::Browse, Screen::Friends];
const STEPS: [Step; 9] = [
    Step { back: 0, title: "Welcome to Online Play!", text: &["This window lists all your games.", "You and your opponent take turns, and", "each of you can move when it suits you,", "even hours or days later.", "", "You can see this again under Help."],
        at: (150, 196, 340), rings: &[], arrows: &[((320, 196), (320, 160))] },
    Step { back: 0, title: "Play Someone You Know", text: &["Press Invite and type the name of the", "player.  They see your invitation when", "they log on."],
        at: (76, 150, 340), rings: &[(100, 434, 50, 20)], arrows: &[((100, 306), (100, 411))] },
    Step { back: 1, title: "Start the Game", text: &["Type the player's name, pick a map and", "press Start.  Then play your first turn.", "It is sent when you end the turn."],
        at: (290, 252, 336), rings: &[(335, 164, 112, 21), (183, 369, 55, 32)], arrows: &[((372, 252), (372, 190)), ((290, 369), (243, 369))] },
    Step { back: 0, title: "Play Anyone", text: &["Nobody to invite?", "Open game starts a game that anyone", "can join.", "Browse shows the games that other", "players have opened."],
        at: (150, 110, 340), rings: &[(193, 434, 60, 20), (287, 434, 47, 20)], arrows: &[((193, 298), (193, 411)), ((287, 298), (287, 411))] },
    Step { back: 2, title: "Join an Open Game", text: &["Pick a game and press Join.", "The box below the list shows its rules.", "It is your turn right away."],
        at: (250, 190, 336), rings: &[(145, 397, 55, 32)], arrows: &[((270, 354), (199, 382))] },
    Step { back: 0, title: "Your Turn", text: &["When it says YOUR TURN, pick the game", "and press Play.  You first see what", "your opponent did, then you move.", "", "Move within 14 days, or your opponent", "can claim the win."],
        at: (232, 162, 340), rings: &[(455, 111, 48, 15), (100, 403, 48, 19)], arrows: &[((455, 162), (455, 129)), ((232, 340), (143, 384))] },
    Step { back: 3, title: "Friends and Chat", text: &["Friends in the games window opens this", "list.  Press Add friend and type a name.", "Once they accept, you can chat and see", "who is online.", "Global chat is open to everybody."],
        at: (150, 154, 340), rings: &[(294, 401, 60, 20)], arrows: &[((294, 350), (294, 378))] },
    // the text of Help > Quick Start in a window of the Help's size
    Step { back: 0, title: "How to Play: Quick Start", text: &[], at: (0, 0, 0), rings: &[], arrows: &[] },
    Step { back: 0, title: "Ready to Play!", text: &["How would you like to start?", "", "How to play, below, brings this guide", "back.  Help tells you more about the", "game."],
        at: (130, 130, 380), rings: &[(531, 361, 55, 15)], arrows: &[] },
];
const QUICK: usize = 7;
const LAST: usize = STEPS.len() - 1;
/// The last step for somebody who is not logged in (opened from the Help menu).
const OUT: [&str; 5] = ["Log on to start.  New players pick a", "name and a password there.", "", "You can see this again under Help,", "Playing Online."];
/// The games window's button.
pub const AGAIN: R4 = (486, 354, 90, 15);
const WIN: R4 = (107, 33, 426, 438);
const BOX: R4 = (122, 73, 396, 336);
/// A key or press meant for the screen before it must not turn the first page.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Do { Next, Back, Close, Up, Down, Invite, Browse, LogOn }

pub struct Guide { step: usize, top: usize, quick: Vec<String>, pics: Vec<Vec<u32>>, since: std::time::Instant }
impl Guide {
    /// Without the game's texts there is no Quick Start step.
    fn next(&self) -> usize { let n = (self.step + 1).min(LAST); if n == QUICK && self.quick.is_empty() { n + 1 } else { n } }
    fn prev(&self) -> usize { let n = self.step.saturating_sub(1); if n == QUICK && self.quick.is_empty() { n - 1 } else { n } }
    fn place(&self) -> String { let less = self.quick.is_empty() as usize; format!("{} of {}", self.step + 1 - if self.step > QUICK { less } else { 0 }, STEPS.len() - less) }
    fn scroll(&mut self, d: i32) { if self.step == QUICK { self.top = (self.top as i32 + d).clamp(0, self.quick.len().saturating_sub(help::LINES) as i32) as usize; } }
}

fn seen_path() -> String { format!("{}/.config/ctf-remake-guide.txt", home_dir()) }
fn seen(name: &str) -> bool { std::fs::read_to_string(seen_path()).unwrap_or_default().lines().any(|l| l.eq_ignore_ascii_case(name)) }
fn set_seen(name: &str) {
    if name.is_empty() || seen(name) { return; }
    let _ = std::fs::create_dir_all(format!("{}/.config", home_dir()));
    let t = std::fs::read_to_string(seen_path()).unwrap_or_default(); let _ = std::fs::write(seen_path(), format!("{t}{}\n", name.to_lowercase()));
}

/// The buttons of a step; the first is the default (Enter).
fn buttons(app: &App, g: &Guide) -> Vec<(R4, &'static str, u8, Do)> {
    if g.step == QUICK {
        let (x, y, e) = (BOX.0, WIN.1 + WIN.3 - 48, BOX.0 + BOX.2);
        let mut v = vec![((x, y, 82, 42), "Next", 1, Do::Next), ((x + 94, y + 10, 60, 23), "Back", 0, Do::Back)];
        if g.quick.len() > help::LINES { v.push(((x + 166, y + 10, 71, 23), "PageUp", 0, Do::Up)); v.push(((x + 245, y + 10, 78, 23), "PageDown", 0, Do::Down)); }
        v.push(((e - 60, y + 10, 60, 23), "Skip", 0, Do::Close)); return v;
    }
    let s = &STEPS[g.step]; let (x, y, w) = s.at; let by = y + 63 + 16 * s.text.len() as i32; let mid = by + 10;
    if g.step == LAST {
        let mut v = if app.ui.client.token.is_some() { vec![((x + 16, mid, 120, 23), "Invite a player", 0, Do::Invite), ((x + 144, mid, 144, 23), "Browse open games", 0, Do::Browse)] }
            else if app.ui.client.base.is_empty() { vec![] } else { vec![((x + 16, mid, 80, 23), "Log on", 0, Do::LogOn)] };
        v.push(((x + w - 84, mid, 68, 23), "Close", 0, Do::Close)); return v;
    }
    let mut v = vec![((x + 16, by, 82, 42), "Next", 1, Do::Next)];
    if g.step > 0 { v.push(((x + 110, mid, 60, 23), "Back", 0, Do::Back)); }
    v.push(((x + w - 76, mid, 60, 23), "Skip", 0, Do::Close)); v
}

pub fn draw(app: &App, cv: &mut Canvas, g: &Guide) {
    let s = &STEPS[g.step]; cv.buf[..W * H].copy_from_slice(&g.pics[s.back]);
    let list = buttons(app, g); let b: Vec<_> = list.iter().map(|b| (b.0, b.1, b.2)).collect(); let skip = list[list.len() - 1].0;
    if g.step == QUICK {
        dialog_ex(app, cv, WIN.0, WIN.1, WIN.2, WIN.3, s.title, (0, 1));
        cv.rect(BOX.0, BOX.1, BOX.2, BOX.3, PINK); bevel(cv, BOX.0, BOX.1, BOX.2, BOX.3, false);
        for (i, l) in g.quick.iter().skip(g.top).take(help::LINES).enumerate() { help::text_line(app, cv, BOX.0 + 21, BOX.1 + 10 + 15 * i as i32, l); }
        draw_buttons(app, cv, &b); let t = g.place(); app.atlas.gtext(cv, BOX.0 + BOX.2 - 4 - app.atlas.text_width(&t), WIN.1 + 7, &t, MAROON); return;
    }
    let text: &[&str] = if g.step == LAST && app.ui.client.token.is_none() { &OUT } else { s.text };
    let (x, y, w) = s.at; let ih = 11 + 16 * s.text.len() as i32; let h = ih + 108;
    cv.rect(x - 1, y - 1, w + 2, h + 2, 0xFF_00_00_00);
    dialog_ex(app, cv, x, y, w, h, s.title, (0, 1));
    cv.rect(x + 15, y + 40, w - 30, ih, PINK); bevel(cv, x + 15, y + 40, w - 30, ih, false);
    for (i, l) in text.iter().enumerate() { app.atlas.gtext(cv, x + 26, y + 46 + 16 * i as i32, l, MAROON); }
    if b.len() == 1 { button_ex(app, cv, b[0].0, b[0].1, b[0].2, true, None); } else { draw_buttons(app, cv, &b); }
    if g.step != LAST { let t = g.place(); app.atlas.gtext(cv, skip.0 - 14 - app.atlas.text_width(&t), skip.1 + 4, &t, MAROON); }
    if g.step == LAST && app.ui.client.token.is_none() { return; }
    for r in s.rings { callout::ring(cv, r.0, r.1, r.2, r.3); }
    for (a, b) in s.arrows { callout::point(cv, *a, *b, 18); }
}

/// The example screens, drawn with made-up games and friends in place of the player's own, which are put back.
fn pictures(app: &mut App) -> Vec<Vec<u32>> {
    let g = |id, blue: &str, red: &str, map: &str, turn_no, your_turn, status: &str| net::GameSummary { id, blue: blue.into(), red: red.into(), map: map.into(), turn_no, your_turn, status: status.into(), placement: false, options: Options::default().encode() + ";team=24,24", invite: false, how: String::new(), idle: Some(7200) };
    let me = if app.ui.client.token.is_some() && !app.ui.name.is_empty() { app.ui.name.clone() } else { "You".into() };
    let f = |n: &str, st: &str, secs| net::Friend { name: n.into(), state: st.into(), secs, unread: 0, last_id: 0, last: String::new() };
    let mut ui = online::OnlineUi::load();
    ui.client = net::Client { token: Some(String::new()), ..app.ui.client.clone() }; ui.status.clear(); ui.notice = None; ui.name = me.clone();
    ui.bg = app.ui.bg.clone().or_else(|| load_title(&app.dir));
    ui.games = vec![g(3, &me, "Bob", "BADLAND1.MAP", 5, true, "active"), g(2, "Carol", &me, "HILLFORT.MAP", 6, false, "active"), g(1, &me, "Dave", "HEDGE1.MAP", 2, false, "active")];
    ui.have = ui.games.iter().map(|g| g.map.clone()).collect();
    ui.open_games = vec![g(5, "Frank", "(open)", "HILLFORT.MAP", 1, false, "open"), g(4, "Erin", "(open)", "ORCHARD1.MAP", 1, false, "open")];
    ui.open = false; ui.opp = "Bob".into(); ui.map = "BADLAND1.MAP".into();
    let mut social = social::Social::default(); social.loaded = true; social.friends = vec![f("Bob", "online", 0), f("Carol", "idle", 900), f("Dave", "offline", 90000)];
    let was = (std::mem::replace(&mut app.ui, ui), std::mem::replace(&mut app.social, social), std::mem::replace(&mut app.mpos, (-1, -1)));
    let v = SCREENS.iter().map(|&s| { app.ui.screen = s; let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H }; online::draw_online(app, &mut cv); cv.buf }).collect();
    (app.ui, app.social, app.mpos) = was; stats::no_names(); v
}

impl App {
    pub fn open_guide(&mut self) {
        let mut quick = self.quick_start(); while quick.last().map_or(false, |l| l.trim().is_empty()) { quick.pop(); }
        let pics = pictures(self); self.menu = None; self.guide_due = false;
        self.guide = Some(Guide { step: 0, top: 0, quick, pics, since: std::time::Instant::now() });
    }
    /// The guide is on the screen (an update's box and a message come before it).
    pub fn guide_up(&self) -> bool { self.guide.is_some() && self.update.is_none() && self.popup.is_none() && self.sys.is_none() }
    /// The list of games has come: a player who has none and has not seen the guide gets it; one who has games knows the way.
    pub fn guide_list(&mut self) { if self.ui.games.is_empty() { self.guide_due = !seen(&self.ui.name); } else { self.guide_due = false; set_seen(&self.ui.name); } }
    /// Every frame: the guide that is due, or the way chosen on its last page, once the games window is free.
    pub fn guide_tick(&mut self) {
        if !self.guide_due && self.guide_then.is_none() { return; }
        if self.mode != Mode::Online || self.ui.client.token.is_none() || self.ui.screen != Screen::Lobby { self.guide_due = false; self.guide_then = None; return; }
        let u = &self.ui;
        if u.busy.is_some() || u.alert().is_some() || u.over_box.is_some() || u.out_ask || u.end_ask.is_some() || u.again_ask.is_some() || u.invite_ask.is_some() || !u.stats.is_empty() || self.update.is_some() || self.popup.is_some() || self.sys.is_some() { return; }
        if let Some(k) = self.guide_then.take() { self.online_keys(&[k], false); } else { self.open_guide(); }
    }
    pub fn guide_input(&mut self, keys: &[Key], click: Option<(i32, i32)>) {
        let Some(g) = self.guide.as_ref() else { return }; if g.since.elapsed() < SETTLE { return; }
        if let Some(d) = click.and_then(|p| buttons(self, g).into_iter().find(|b| in_rect(b.0, p))).map(|b| b.3) { return self.guide_do(d); }
        for k in keys {
            let Some(g) = self.guide.as_mut() else { return };
            match k {
                Key::Escape => self.guide_do(Do::Close),
                Key::Enter | Key::NumPadEnter => { let d = buttons(self, self.guide.as_ref().unwrap())[0].3; self.guide_do(d) }
                Key::PageUp => self.guide_do(Do::Up), Key::PageDown => self.guide_do(Do::Down),
                Key::Up => g.scroll(-1), Key::Down => g.scroll(1),
                _ => {}
            }
        }
    }
    pub fn guide_wheel(&mut self, dy: i32) { if let Some(g) = self.guide.as_mut() { g.scroll(-3 * dy); } }
    fn guide_do(&mut self, d: Do) {
        let Some(g) = self.guide.as_mut() else { return };
        match d {
            Do::Next => { g.step = g.next(); g.top = 0; } Do::Back => { g.step = g.prev(); g.top = 0; }
            Do::Up => g.scroll(-(help::LINES as i32 - 1)), Do::Down => g.scroll(help::LINES as i32 - 1),
            Do::Close | Do::Invite | Do::Browse | Do::LogOn => {
                self.guide = None; if self.ui.client.token.is_some() { set_seen(&self.ui.name); }
                if d == Do::Close { return; }
                if self.mode != Mode::Online { self.online_from_title(); }
                self.guide_then = match d { Do::Invite => Some(Key::N), Do::Browse => Some(Key::J), _ => None };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn g(quick: usize) -> Guide { Guide { step: 0, top: 0, quick: vec!["x".into(); quick], pics: vec![], since: std::time::Instant::now() } }
    #[test]
    fn the_steps_run_there_and_back() {
        for (lines, n) in [(38, 9), (0, 8)] {
            let mut x = g(lines); let mut there = vec![];
            for k in 1..=n { assert_eq!(x.place(), format!("{k} of {n}")); there.push(x.step); x.step = x.next(); }
            assert_eq!(x.step, LAST); let mut back = vec![]; for _ in 0..n { back.push(x.step); x.step = x.prev(); } back.reverse(); assert_eq!(there, back); assert_eq!(x.step, 0);
        }
    }
    #[test]
    fn the_text_stops_at_its_end() {
        let mut x = g(38); x.scroll(5); assert_eq!(x.top, 0); x.step = QUICK;
        x.scroll(99); assert_eq!(x.top, 38 - help::LINES); x.scroll(-99); assert_eq!(x.top, 0);
        let mut x = g(5); x.step = QUICK; x.scroll(9); assert_eq!(x.top, 0);
    }
}
