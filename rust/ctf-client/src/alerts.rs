//! Turn alerts: a banner in the game and a desktop notification when an online turn waits for this player.
//! The game asks the server for its game list now and then in the background; the server needs nothing new for it.
use super::*;
use crate::net::{self, GameSummary};
use std::collections::BTreeSet;
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

/// Values of the Game Menu's row (`Opts::alerts`).
pub const NAMES: [&str; 3] = ["Off", "Banner", "Banner + Desktop"];
const EVERY: Duration = Duration::from_secs(60);
const SLOWEST: Duration = Duration::from_secs(15 * 60);
/// A FlagBot answers within seconds: the list is looked at this often while one is to move, for so long (then its program is probably not there).
const BOT: Duration = Duration::from_secs(3);
const BOT_FOR: Duration = Duration::from_secs(120);
/// A click this soon after the banner came up was meant for what it covered.
const SETTLE: Duration = Duration::from_millis(400);
/// Just after the start (or a login) the player is there, even if the window is not in use yet: the banner alone will do.
const STARTING: Duration = Duration::from_secs(10);

type Turn = (i64, i64); // game id, turn number
#[derive(Clone, PartialEq, Debug)]
pub struct Wait { pub id: i64, pub turn: i64, pub foe: String, /** an invitation, not answered yet */ pub invite: bool }

/// The turns in a game list that wait for the player called `me`.
pub fn waiting(games: &[GameSummary], me: &str) -> Vec<Wait> {
    games.iter().filter(|g| g.your_turn && g.status == "active")
        .map(|g| Wait { id: g.id, turn: g.turn_no, invite: g.invite, foe: if g.blue.eq_ignore_ascii_case(me) { g.red.clone() } else { g.blue.clone() } }).collect()
}

/// The turns of FlagBots that the player called `me` waits for.
fn bot_turns(games: &[GameSummary], me: &str) -> Vec<Turn> {
    games.iter().filter(|g| !g.your_turn && g.status == "active" && crate::bots::find(if g.blue.eq_ignore_ascii_case(me) { &g.red } else { &g.blue }).is_some()).map(|g| (g.id, g.turn_no)).collect()
}
/// The FlagBots' turns that are waited for, and since when.
#[derive(Default)]
struct Bots(Vec<Turn>, Option<Instant>);
impl Bots {
    fn list(&mut self, t: Vec<Turn>) { if t != self.0 { self.1 = if t.is_empty() { None } else { Some(Instant::now()) }; self.0 = t; } }
    fn soon(&self) -> bool { self.1.is_some_and(|t| t.elapsed() < BOT_FOR) }
}

/// Which turns were announced and which the banner names.
#[derive(Default)]
pub struct News {
    /// announced before, in this run or an earlier one (kept on disk): no second sound or notification
    told: BTreeSet<Turn>,
    /// put off with Later, opened, or seen in the online list: no banner for them in this run
    seen: BTreeSet<Turn>,
    pub shown: Vec<Wait>,
    /// a game list was there in this run
    begun: bool,
}
impl News {
    /// Does this list hold an invitation to sound for? One never announced, and once after a start any that still waits.
    fn rings(&self, w: &[Wait]) -> bool { w.iter().any(|x| x.invite && (!self.begun || !self.told.contains(&(x.id, x.turn)))) }
    /// A fresh game list; `open` is the game on the board. True when it holds a turn that was never announced, or an invitation to sound for.
    pub fn list(&mut self, w: &[Wait], open: Option<i64>) -> bool {
        let all: BTreeSet<Turn> = w.iter().map(|w| (w.id, w.turn)).collect();
        for x in w.iter().filter(|x| Some(x.id) == open) { self.told.insert((x.id, x.turn)); self.seen.insert((x.id, x.turn)); }
        let new = all.iter().any(|t| !self.told.contains(t)) || !self.begun && w.iter().any(|x| x.invite && Some(x.id) != open);
        self.begun = true;
        self.shown = w.iter().filter(|x| !self.seen.contains(&(x.id, x.turn))).cloned().collect();
        self.told = all;
        new
    }
    /// The player has seen these turns (or put them off).
    pub fn saw(&mut self, w: &[Wait]) { for x in w { self.told.insert((x.id, x.turn)); self.seen.insert((x.id, x.turn)); } self.shown.retain(|x| !w.contains(x)); }
    pub fn later(&mut self) { for x in std::mem::take(&mut self.shown) { self.seen.insert((x.id, x.turn)); } }
    fn to_text(&self, name: &str) -> String { let mut t = format!("name={name}\n"); for (a, b) in &self.told { t += &format!("{a}:{b}\n"); } t }
    fn from_text(t: &str, name: &str) -> News {
        let mut n = News::default(); let mut l = t.lines();
        if l.next().and_then(|l| l.strip_prefix("name=")) == Some(name) { n.told = l.filter_map(|l| l.split_once(':')).filter_map(|(a, b)| Some((a.trim().parse().ok()?, b.trim().parse().ok()?))).collect(); }
        n
    }
}

/// The time to the next look after `fails` failed ones in a row.
fn pause(every: Duration, fails: u32) -> Duration { (every * 2u32.pow(fails.min(10))).min(SLOWEST.max(every)) }

pub fn text(w: &[Wait]) -> String { match w { [x] if x.invite => format!("{} invites you to a game", x.foe), [x] => format!("{} has moved. Your turn!", x.foe), _ => format!("{} games are waiting for you", w.len()) } }

/// What the banner is about.
#[derive(Clone, PartialEq)]
enum Ban { Ask(String), Said { name: String, id: i64, text: String }, Turns(Vec<Wait>) }
#[derive(Clone, Copy, PartialEq)]
enum But { Play, Accept, Decline, Reply, Later }
impl Ban {
    /// The words, cut to `w`: of a name its end goes, never the news; of a message its end.
    fn text(&self, app: &App, w: i32) -> String {
        let fits = |s: &str| app.atlas.text_width(s) <= w;
        let (name, make): (&String, Box<dyn Fn(&str) -> String + '_>) = match self {
            Ban::Said { name, text, .. } => {
                let mut s = format!("{name}: {}", social::plain(text)); if fits(&s) { return s; }
                while !fits(&format!("{s}..")) && s.pop().is_some() {} return format!("{s}..");
            }
            Ban::Ask(n) => (n, Box::new(|n| format!("{n} wants to be your friend"))),
            Ban::Turns(l) => match &l[..] { [x] => (&x.foe, Box::new(move |n| text(&[Wait { foe: n.into(), ..x.clone() }]))), _ => return text(l) },
        };
        let mut s = make(name); let mut n = name.clone();
        while !fits(&s) && n.pop().is_some() { s = make(&format!("{n}..")); }
        s
    }
    fn buttons(&self) -> &'static [(But, &'static str, i32)] {
        match self {
            Ban::Ask(_) => &[(But::Accept, "Accept", 70), (But::Decline, "Decline", 74), (But::Later, "Later", 64)],
            Ban::Said { .. } => &[(But::Reply, "Reply", 64), (But::Later, "Later", 64)],
            Ban::Turns(l) if l.len() == 1 && l[0].invite => &[(But::Play, "Play", 64), (But::Decline, "Decline", 74), (But::Later, "Later", 64)],
            _ => &[(But::Play, "Play", 64), (But::Later, "Later", 64)],
        }
    }
}

pub struct Alerts {
    pub news: News,
    /// the login the list belongs to
    token: Option<String>,
    rx: Option<Receiver<Result<Vec<GameSummary>, String>>>,
    next: Instant,
    since: Instant,
    fails: u32,
    /// the server does not know this login any more: quiet until the next one
    refused: bool,
    /// since when the banner is up
    up: Option<Instant>,
    /// what it said then
    cur: Option<Ban>,
    /// the sound that is due when the banner comes up
    pub ring: Option<sound::Sfx>,
    every: Duration,
    bots: Bots,
}
impl Default for Alerts {
    fn default() -> Alerts {
        let every = std::env::var("CTF_ALERT_MS").ok().and_then(|v| v.parse().ok()).map_or(EVERY, |ms: u64| Duration::from_millis(ms.max(100)));
        Alerts { news: News::default(), token: None, rx: None, next: Instant::now(), since: Instant::now(), fails: 0, refused: false, up: None, cur: None, ring: None, every, bots: Bots::default() }
    }
}

fn path() -> String { format!("{}/.config/ctf-remake-alerts.txt", home_dir()) }

/// The strip on a picture `w` wide. On the title it stands at the bottom, clear of the menu.
fn strip(title: bool, w: i32) -> (i32, i32, i32, i32) { if title { (0, 445, w, 34) } else { (0, 24, w - 161, 34) } }
/// Its buttons, from the right end.
fn places(s: (i32, i32, i32, i32), b: &[(But, &'static str, i32)]) -> Vec<((i32, i32, i32, i32), But, &'static str)> {
    let mut x = s.0 + s.2 + 2;
    let mut o: Vec<_> = b.iter().rev().map(|b| { x -= b.2 + 10; ((x, s.1 + 6, b.2, 22), b.0, b.1) }).collect(); o.reverse(); o
}

pub fn draw(app: &App, cv: &mut Canvas) {
    if !app.banner_up() { return; }
    let Some(ban) = app.ban() else { return };
    let title = app.title.is_some();
    let r = strip(title, cv.w as i32); let (x, y, w, h) = r;
    cv.rect(x, y, w, h, online::PINK); online::bevel(cv, x, y, w, h, true);
    cv.rect(x, if title { y - 1 } else { y + h }, w, 1, 0xFF_00_00_00);
    cv.rect(10, y + 8, 3, 19, 0xFF_00_00_00); cv.rect(13, y + 8, 16, 11, rgb(255, 0, 0)); // a small flag
    let b = places(r, ban.buttons());
    app.atlas.gtext(cv, 40, y + 10, &ban.text(app, b[0].0.0 - 50), online::MAROON);
    for (k, (r, _, t)) in b.iter().enumerate() { online::button_at(app, cv, *r, t, 0, k == 0, None, false); }
}

impl App {
    /// The banner is on the picture: it came up, and no box, menu, replay or online screen is in its place.
    pub fn banner_up(&self) -> bool { self.alerts.up.is_some() && self.banner_room() }
    /// A friend request comes first, then a message, then the turns and invitations.
    fn ban(&self) -> Option<Ban> {
        if let Some(n) = self.social.request() { return Some(Ban::Ask(n.clone())); }
        if let Some((name, id, text)) = self.social.message() { return Some(Ban::Said { name: name.clone(), id, text: text.clone() }); }
        Some(Ban::Turns(self.alerts.news.shown.clone())).filter(|_| !self.alerts.news.shown.is_empty())
    }
    /// Turn an invitation down.
    pub fn decline_invite(&mut self, id: i64) { let c = self.ui.client.clone(); self.start("Declining", move || c.decline_game(id), |_| online::Reply::Declined); }
    fn banner_room(&self) -> bool {
        if self.ban().is_none() || self.opts.alerts == 0 || self.boot_box || self.mapedit.is_some() || self.sys.is_some() || self.dialog_up() || self.callout_box.is_some() || self.cap_show.is_some() { return false; }
        if self.title.is_some() { return self.mode != Mode::Online && self.defer_start.is_none(); }
        matches!(self.mode, Mode::Play | Mode::Won) && !self.boxed() && self.menu.is_none() && !self.gmap && !self.vision_on && !self.move_dlg
    }
    /// Nothing is under way on the board that the banner would come up in the middle of.
    fn banner_calm(&self) -> bool { !self.mdown && !self.auto && self.hold.is_none() && self.step_anim.is_none() && self.anim.is_none() && !self.ai_playback }
    /// A point of the picture on the banner's own terms, where the strip has the mouse.
    pub fn banner_at(&self) -> Option<(i32, i32)> {
        if !self.banner_up() { return None; }
        Some(self.fp).filter(|p| online::in_rect(strip(self.title.is_some(), self.pic.0), *p))
    }
    /// A press on the banner. True: the press was the banner's.
    pub fn banner_click(&mut self) -> bool {
        let Some(p) = self.banner_at() else { return false };
        if self.alerts.up.map_or(true, |t| t.elapsed() < SETTLE) { return true; }
        let (Some(ban), at) = (self.ban(), strip(self.title.is_some(), self.pic.0)) else { return true };
        let Some(b) = places(at, ban.buttons()).into_iter().find(|b| online::in_rect(b.0, p)).map(|b| b.1) else { return true };
        self.sfx(sound::Sfx::Click);
        match (b, ban) {
            (But::Later, Ban::Turns(_)) => self.alerts.news.later(),
            (But::Later, Ban::Ask(n)) => self.social.put_off(&n, 0),
            (But::Later, Ban::Said { name, id, .. }) => self.social.put_off(&name, id),
            (But::Accept | But::Decline, Ban::Ask(n)) => if self.ui.busy.is_none() { self.social.incoming.retain(|x| *x != n); self.answer(n, b == But::Accept); },
            (But::Decline, Ban::Turns(l)) => if self.ui.busy.is_none() { self.alerts.news.saw(&l); self.decline_invite(l[0].id); },
            (But::Reply, Ban::Said { name, .. }) => {
                if self.title.is_some() { self.title = None; self.tmenu = None; self.ui.to_title = true; }
                self.menu = None; self.enter_online(); self.open_chat(&name, social::Back::Board);
            }
            (_, Ban::Turns(l)) => {
                let one = match &l[..] { [w] => Some(w.id), _ => None };
                match one {
                    Some(id) if self.title.is_none() && self.mode == Mode::Play => self.picker = Some(filedlg::Dlg::LeaveFor(id)),
                    Some(id) => self.play_turn(id),
                    None => { self.menu = None; self.ui.screen = online::Screen::Lobby; self.online_from_title(); }
                }
                return true;
            }
            _ => {}
        }
        self.alerts.up = None;
        true
    }
    /// The alerts take note of a game list that the player looks at.
    pub fn alerts_saw(&mut self, games: &[GameSummary]) { if self.alerts.token.is_none() { return; } let w = waiting(games, &self.ui.name); let ring = self.alerts.news.rings(&w); self.alerts.news.begun = true; self.alerts.news.saw(&w); self.alerts_save(); if ring && self.opts.alerts > 0 { self.sfx(sound::Sfx::Intro); } }
    fn alerts_save(&self) {
        let t = self.alerts.news.to_text(&self.ui.name);
        if std::fs::read_to_string(path()).ok().as_deref() != Some(&t) { let _ = std::fs::create_dir_all(format!("{}/.config", home_dir())); let _ = std::fs::write(path(), t); }
    }
    /// For self-tests: one background look at the list, now.
    pub fn alerts_look(&mut self) {
        self.alerts_tick(true); self.alerts.next = Instant::now(); let mut asked = false;
        for _ in 0..500 { self.alerts_tick(true); if self.alerts.rx.is_some() { asked = true; } else if asked { return; } std::thread::sleep(Duration::from_millis(10)); }
        panic!("the background check did not answer");
    }
    /// Once a frame. `front`: the game's window is the one in use. Gives the text of a desktop notification to show.
    pub fn alerts_tick(&mut self, front: bool) -> Option<String> {
        let mut note = None;
        let lobby = self.mode == Mode::Online && self.ui.screen == online::Screen::Lobby && self.ui.busy.is_none();
        if lobby { let t = bot_turns(&self.ui.games, &self.ui.name); self.alerts.bots.list(t); }
        // (with the alerts off the list is still looked at while a FlagBot is to move, without a banner or a sound)
        let off = self.opts.alerts == 0;
        if off && !(lobby && self.alerts.bots.soon()) || self.ui.client.token.is_none() || self.ui.client.base.is_empty() {
            if self.alerts.token.is_some() { self.alerts = Alerts::default(); }
            return None;
        }
        if self.alerts.token != self.ui.client.token {
            self.alerts = Alerts { token: self.ui.client.token.clone(), news: News::from_text(&std::fs::read_to_string(path()).unwrap_or_default(), &self.ui.name), bots: std::mem::take(&mut self.alerts.bots), ..Alerts::default() };
        }
        let got = match self.alerts.rx.as_ref().map(|r| r.try_recv()) { Some(Ok(r)) => Some(r), Some(Err(TryRecvError::Disconnected)) => Some(Err("worker stopped".into())), _ => None };
        if let Some(r) = got {
            self.alerts.rx = None;
            match r {
                Err(e) => { self.alerts.fails += 1; self.alerts.refused = e.contains("invalid token"); }
                Ok(games) => {
                    self.alerts.fails = 0;
                    let open = match &self.online { Some(online::Online::Game { id }) => Some(*id), _ => None };
                    let w = waiting(&games, &self.ui.name); let t = bot_turns(&games, &self.ui.name); self.alerts.bots.list(t);
                    if self.alerts.news.list(&w, open) {
                        self.alerts.ring = Some(sound::Sfx::Intro);
                        if !front && self.opts.alerts == 2 && self.alerts.since.elapsed() > STARTING && !self.alerts.news.shown.is_empty() { note = Some(text(&self.alerts.news.shown)); }
                    }
                    // the online list on the screen follows
                    if self.mode == Mode::Online && self.ui.screen == online::Screen::Lobby && self.ui.busy.is_none() {
                        let at = self.ui.games.get(self.ui.sel).map(|g| g.id);
                        let mut games = games; self.drop_ended(&mut games); self.ui.games = games; self.draft_row(); self.tell_ends(); self.ui.sel = at.and_then(|id| self.ui.games.iter().position(|g| g.id == id)).unwrap_or(0); self.alerts.news.saw(&w);
                        if let Some(s) = self.alerts.ring.take().filter(|_| !off) { self.sfx(s); }
                    }
                    self.alerts_save();
                }
            }
            self.alerts.next = Instant::now() + pause(self.alerts.every, self.alerts.fails);
        }
        if self.alerts.bots.soon() && self.alerts.fails == 0 { self.alerts.next = self.alerts.next.min(Instant::now() + BOT); }
        if self.alerts.rx.is_none() && !self.alerts.refused && Instant::now() >= self.alerts.next {
            let c = self.ui.client.clone();
            self.alerts.rx = Some(net::spawn(move || c.list_games()));
        }
        if off { return None; }
        let ban = self.ban();
        if ban != self.alerts.cur { self.alerts.cur = ban.clone(); if self.alerts.up.is_some() { self.alerts.up = Some(Instant::now()); } } // (new words: a click meant for the old ones does nothing)
        if ban.is_none() { self.alerts.up = None; if note.is_none() { self.alerts.ring = None; } }
        else if self.alerts.up.is_none() && self.banner_room() && self.banner_calm() { self.alerts.up = Some(Instant::now()); }
        // the sound comes with the banner, or with the notification where the window is not in use
        if note.is_some() || self.banner_up() { if let Some(s) = self.alerts.ring.take() { self.sfx(s); } }
        note
    }
}

/// The desktop's own notification.
#[cfg(not(windows))]
pub fn notify(_win: &minifb::Window, text: &str) {
    let t = text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    std::thread::spawn(move || { let _ = std::process::Command::new("notify-send").args(["-a", "Capture the Flag", "--", "Capture the Flag", &t]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status(); });
}
#[cfg(not(windows))]
pub fn in_front(win: &mut minifb::Window) -> bool { win.is_active() }

#[cfg(windows)]
mod win {
    use std::ffi::c_void;
    pub type H = *mut c_void;
    #[repr(C)]
    pub struct Nid { pub size: u32, pub wnd: H, pub id: u32, pub flags: u32, pub msg: u32, pub icon: H, pub tip: [u16; 128], pub state: u32, pub mask: u32, pub info: [u16; 256], pub version: u32, pub title: [u16; 64], pub info_flags: u32, pub guid: [u32; 4], pub balloon: H }
    #[repr(C)]
    pub struct Flash { pub size: u32, pub wnd: H, pub flags: u32, pub count: u32, pub timeout: u32 }
    #[link(name = "shell32")] extern "system" { pub fn Shell_NotifyIconW(m: u32, d: *const Nid) -> i32; }
    #[link(name = "user32")] extern "system" { pub fn FlashWindowEx(f: *const Flash) -> i32; pub fn GetForegroundWindow() -> H; pub fn LoadIconW(i: H, n: *const u16) -> H; }
}
#[cfg(windows)]
pub fn in_front(win: &mut minifb::Window) -> bool { unsafe { win::GetForegroundWindow() == win.get_window_handle() as win::H } }
/// A notification by way of an icon beside the clock, which goes again after it; the taskbar button flashes until the window is used.
#[cfg(windows)]
pub fn notify(window: &minifb::Window, text: &str) {
    let (h, text) = (window.get_window_handle() as usize, text.to_string());
    fn put(to: &mut [u16], s: &str) { let n = to.len() - 1; for (a, b) in to[..n].iter_mut().zip(s.encode_utf16()) { *a = b; } }
    unsafe { win::FlashWindowEx(&win::Flash { size: std::mem::size_of::<win::Flash>() as u32, wnd: h as win::H, flags: 2 | 12, count: 0, timeout: 0 }); }
    std::thread::spawn(move || unsafe {
        let mut d: win::Nid = std::mem::zeroed();
        // icon + tip + info; 0x10 = without the system's sound (the game plays its own, by the Sound setting)
        d.size = std::mem::size_of::<win::Nid>() as u32; d.wnd = h as win::H; d.id = 1; d.flags = 2 | 4 | 16; d.info_flags = 0x10;
        d.icon = win::LoadIconW(std::ptr::null_mut(), 32512 as *const u16);
        put(&mut d.tip, "Capture the Flag"); put(&mut d.title, "Capture the Flag"); put(&mut d.info, &text);
        let mut ok = win::Shell_NotifyIconW(0, &d);
        if ok == 0 { ok = win::Shell_NotifyIconW(1, &d); } // the icon of a notification just before still stands
        if std::env::var_os("CTF_ALERT_LOG").is_some() { eprintln!("notification: {ok}"); }
        std::thread::sleep(Duration::from_secs(12));
        win::Shell_NotifyIconW(2, &d);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    fn game(id: i64, turn_no: i64, your_turn: bool, status: &str) -> GameSummary {
        serde_json::from_value(serde_json::json!({"id": id, "blue": "Me", "red": format!("Foe{id}"), "map": "orchard1", "turn_no": turn_no, "your_turn": your_turn, "status": status, "placement": false, "options": ""})).unwrap()
    }
    fn w(l: &[(i64, i64)]) -> Vec<Wait> { waiting(&l.iter().map(|&(i, t)| game(i, t, true, "active")).collect::<Vec<_>>(), "me") }
    #[test]
    fn only_running_games_with_my_turn_wait() {
        let g = [game(1, 3, true, "active"), game(2, 4, false, "active"), game(3, 1, false, "open"), game(4, 9, true, "blue_won")];
        assert_eq!(waiting(&g, "me"), [Wait { id: 1, turn: 3, foe: "Foe1".into(), invite: false }]);
        assert_eq!(waiting(&g, "Foe1")[0].foe, "Me");
    }
    #[test]
    fn a_turn_is_announced_once() {
        let mut n = News::default();
        assert!(n.list(&w(&[(1, 3)]), None) && n.shown.len() == 1);
        assert!(!n.list(&w(&[(1, 3)]), None) && n.shown.len() == 1, "still up, not announced again");
        n.later(); assert!(n.shown.is_empty());
        assert!(!n.list(&w(&[(1, 3)]), None) && n.shown.is_empty(), "Later holds");
        assert!(n.list(&w(&[(1, 3), (2, 1)]), None)); assert_eq!(text(&n.shown), "Foe2 has moved. Your turn!");
        assert!(n.list(&w(&[(1, 5), (2, 1)]), None)); assert_eq!(text(&n.shown), "2 games are waiting for you");
        assert!(!n.list(&w(&[]), None) && n.shown.is_empty(), "played elsewhere");
    }
    #[test]
    fn the_game_on_the_board_is_not_announced() {
        let mut n = News::default();
        assert!(!n.list(&w(&[(1, 3)]), Some(1)) && n.shown.is_empty());
        // a list asked for before the turn went out arrives after it
        assert!(!n.list(&w(&[(1, 3)]), None) && n.shown.is_empty());
        assert!(!n.list(&w(&[]), None)); assert!(n.list(&w(&[(1, 5)]), None) && n.shown.len() == 1);
        n.saw(&w(&[(1, 5)])); assert!(n.shown.is_empty() && !n.list(&w(&[(1, 5)]), None) && n.shown.is_empty(), "seen in the online list");
    }
    #[test]
    fn a_new_start_shows_old_turns_quietly() {
        let mut n = News::default(); n.list(&w(&[(1, 3), (7, 2)]), None); n.later();
        let t = n.to_text("me"); let mut m = News::from_text(&t, "me");
        assert!(!m.list(&w(&[(1, 3), (7, 2)]), None) && m.shown.len() == 2);
        assert!(News::from_text(&t, "other").list(&w(&[(1, 3)]), None), "another player's file does not count");
        assert!(News::from_text("rubbish\n1:x\n:", "me").told.is_empty());
    }
    #[test]
    fn a_waiting_invitation_sounds_once_after_a_start() {
        let inv = vec![Wait { id: 4, turn: 1, foe: "a".into(), invite: true }];
        let mut n = News::default(); assert!(n.list(&inv, None) && !n.list(&inv, None) && !n.rings(&inv));
        let mut m = News::from_text(&n.to_text("me"), "me"); assert!(m.rings(&inv) && m.list(&inv, None) && !m.list(&inv, None) && !m.rings(&inv), "once more in the next run");
        let two = vec![inv[0].clone(), Wait { id: 5, turn: 1, foe: "b".into(), invite: true }]; assert!(m.rings(&two), "a new one");
        assert!(!News::default().rings(&w(&[(1, 3)])), "turns in the online list stay quiet");
    }
    #[test]
    fn no_answer_makes_the_looks_rarer() {
        assert_eq!(pause(EVERY, 0), EVERY); assert_eq!(pause(EVERY, 1), EVERY * 2); assert!((0..40).all(|k| pause(EVERY, k) <= SLOWEST)); assert_eq!(pause(EVERY, 40), SLOWEST);
    }
    #[test]
    fn the_strip_fits_every_picture() {
        for (t, pw) in [(true, 640), (false, 640), (false, 853), (false, 960)] {
            let s = strip(t, pw);
            for b in [Ban::Ask("a".into()), Ban::Said { name: "a".into(), id: 1, text: "b".into() }, Ban::Turns(w(&[(1, 3)])), Ban::Turns(vec![Wait { id: 1, turn: 1, foe: "a".into(), invite: true }])] {
                let b = places(s, b.buttons());
                for b in &b { assert!(b.0.0 > 240 && b.0.0 + b.0.2 < s.2 && b.0.1 > s.1 && b.0.1 + b.0.3 < s.1 + s.3); }
                assert!(b.windows(2).all(|p| p[0].0.0 + p[0].0.2 < p[1].0.0) && s.1 + s.3 <= 480);
            }
        }
    }
}
