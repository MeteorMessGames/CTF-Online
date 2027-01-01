//! Friends, their status, chat and invitations: the Friends and Chat screens and the request that keeps them up to date.
//! One request (`POST /api/social`) says that the player is here and brings back everything; how often depends on what is on the screen.
use super::*;
use crate::net::{self, Ask, ChatNews, Foe, Friend, Msg, Roster};
use crate::online::{self, Screen, MAROON, PINK, SLATE, WHITE};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::{Duration, Instant};

pub type R4 = (i32, i32, i32, i32);
pub const BLACK: u32 = 0xFF_00_00_00;
pub const GREY: u32 = 0xFF_80_78_78;
pub const BLUE: u32 = 0xFF_00_00_FF;
/// Time between two requests: in a chat, on the Friends screen, elsewhere.
const EVERY: [Duration; 3] = [Duration::from_secs(5), Duration::from_secs(15), Duration::from_secs(30)];
const SLOWEST: Duration = Duration::from_secs(15 * 60);
/// No key and no mouse for this long: idle.
const IDLE: Duration = Duration::from_secs(600);
/// A chat in full swing rings once, not at every line.
const RING_GAP: [Duration; 2] = [Duration::from_secs(3), Duration::from_secs(20)];
pub const MAX_TEXT: usize = 200;
/// More than a chat ever holds: End goes to the newest message.
const MAX_SCROLL: i32 = 100_000;

pub struct Chat {
    pub with: String,
    pub msgs: Vec<Msg>,
    /// newest message of mine that the friend has seen
    pub seen: i64,
    /// older messages than the first one here are on the server
    more: bool,
    /// newest message that came with the regular requests: they ask for those after it (one sent from here may be newer)
    got: i64,
    loaded: bool,
    pub ed: Edit,
    /// messages below the last one shown (0: at the end)
    pub up: usize,
    /// on its way to the server
    sending: Option<(String, Receiver<Result<Msg, String>>)>,
    older: Option<Receiver<Result<ChatNews, String>>>,
    back: Back,
}
/// Where Back leads from a chat: `Board` is the board or the title.
#[derive(Clone, Copy, PartialEq)]
pub enum Back { Friends, Lobby, Board, Global }

pub struct Social {
    pub friends: Vec<Friend>,
    /// opponents who are not friends, as long as the two can chat
    pub foes: Vec<Foe>,
    pub incoming: Vec<String>,
    pub outgoing: Vec<String>,
    pub hidden: bool,
    /// shown as offline / online: chosen, not yet with the server
    want_hidden: Option<bool>,
    /// what the request under way says of it
    sent_hidden: Option<bool>,
    /// a first answer has come
    pub loaded: bool,
    /// the server is older than the friends list
    pub missing: bool,
    pub chat: Option<Chat>,
    pub global: global::Global,
    pub sel: usize,
    /// first row of the list in view
    top: std::cell::Cell<usize>,
    /// the name typed in the Add a Friend box
    pub adding: Option<String>,
    /// the Remove Friend box
    pub removing: Option<String>,
    /// the Block box of a chat with an opponent
    pub blocking: bool,
    token: Option<String>,
    rx: Option<Receiver<Result<Roster, String>>>,
    /// when the last request went out
    sent: Option<Instant>,
    /// ask at once
    pub now: bool,
    /// not before this, after failures
    pub hold: Option<Instant>,
    fails: u32,
    refused: bool,
    /// last key or mouse movement
    pub active: Instant,
    mouse: (i32, i32),
    /// unread messages (friend, newest id) and requests that were put off or announced
    later: Vec<(String, i64)>,
    told: Vec<(String, i64)>,
    /// per chat: the newest message the player has had on the screen, and what the server knows of that
    read: std::collections::HashMap<String, i64>,
    acked: std::collections::HashMap<String, i64>,
    /// the chat part of the request under way
    asked: Option<(String, i64, i64)>,
    /// last sound with the window in use, last desktop notification
    rang: [Option<Instant>; 2],
}
impl Default for Social {
    fn default() -> Social {
        Social { friends: vec![], foes: vec![], incoming: vec![], outgoing: vec![], hidden: false, want_hidden: None, sent_hidden: None, loaded: false, missing: false, chat: None, global: Default::default(), sel: 0, top: Default::default(), adding: None, removing: None, blocking: false, token: None, rx: None, sent: None, now: true, hold: None, fails: 0, refused: false, active: Instant::now(), mouse: (-1, -1), later: vec![], told: vec![], read: Default::default(), acked: Default::default(), asked: None, rang: [None; 2] }
    }
}

pub fn got<T>(rx: &Receiver<Result<T, String>>) -> Option<Result<T, String>> { match rx.try_recv() { Ok(r) => Some(r), Err(TryRecvError::Empty) => None, Err(_) => Some(Err("worker stopped".into())) } }
fn ms(name: &str) -> Option<Duration> { std::env::var(name).ok().and_then(|v| v.parse().ok()).map(Duration::from_millis) }

impl Social {
    /// What asks for the player's attention: (friend, newest unread message) and (name, 0) for a friend request.
    fn news(&self) -> Vec<(String, i64)> { self.incoming.iter().map(|n| (n.clone(), 0)).chain(self.unread_all().map(|u| (u.0.clone(), u.2))).collect() }
    /// (name, how many, newest id, its text) of every friend and opponent with unread messages
    fn unread_all(&self) -> impl Iterator<Item = (&String, i64, i64, &String)> { self.friends.iter().map(|f| (&f.name, f.unread, f.last_id, &f.last)).chain(self.foes.iter().map(|f| (&f.name, f.unread, f.last_id, &f.last))).filter(|u| u.1 > 0) }
    pub fn unread(&self, name: &str) -> i64 { self.unread_all().find(|u| u.0 == name).map_or(0, |u| u.1) }
    /// A friend, or an opponent of a match that is not long over.
    pub fn can_chat(&self, name: &str) -> bool { self.is_friend(name) || self.foes.iter().any(|f| f.name == name) }
    pub fn is_friend(&self, name: &str) -> bool { self.friends.iter().any(|f| f.name == name) }
    pub fn now(&mut self) { self.now = true; }
    pub fn flip_hidden(&mut self) { self.hidden = !self.hidden; self.want_hidden = Some(self.hidden); self.now = true; }
    /// The number on the Friends button: unread messages and requests.
    pub fn count(&self) -> i64 { self.incoming.len() as i64 + self.friends.iter().map(|f| f.unread).sum::<i64>() }
    fn is_later(&self, name: &str, id: i64) -> bool { self.later.iter().any(|l| l.0 == name && l.1 == id) }
    pub fn put_off(&mut self, name: &str, id: i64) { self.later.push((name.into(), id)); }
    /// For the banner: a friend request, else the newest unread message.
    pub fn request(&self) -> Option<&String> { self.incoming.iter().find(|n| !self.is_later(n, 0)) }
    pub fn message(&self) -> Option<(&String, i64, &String)> { self.unread_all().filter(|u| !self.is_later(u.0, u.2)).max_by_key(|u| u.2).map(|u| (u.0, u.2, u.3)) }
    /// The lines of the list: friends (those who are here first), then the requests still waiting.
    fn rows(&self) -> usize { self.friends.len() + self.outgoing.len() }
    pub fn name_at(&self, k: usize) -> Option<&String> { self.friends.get(k).map(|f| &f.name).or_else(|| self.outgoing.get(k.checked_sub(self.friends.len())?)) }
    fn take(&mut self, mut r: Roster) {
        let at = self.name_at(self.sel).cloned();
        r.friends.sort_by_key(|f| match f.state.as_str() { "online" => 0, "idle" => 1, _ => 2 }); // (the server gives them by name)
        // read here is read, also while the server does not know it yet
        let read = |n: &String, id: i64| self.read.get(n).map_or(false, |&k| id <= k);
        for f in &mut r.friends { if read(&f.name, f.last_id) { f.unread = 0; } } for f in &mut r.foes { if read(&f.name, f.last_id) { f.unread = 0; } }
        self.friends = r.friends; self.foes = r.foes; self.incoming = r.incoming; self.outgoing = r.outgoing; self.loaded = true; self.missing = false;
        if self.want_hidden.is_none() { self.hidden = r.hidden; }
        let news = self.news(); self.later.retain(|l| news.contains(l));
        self.sel = at.and_then(|n| (0..self.rows()).find(|&k| self.name_at(k) == Some(&n))).unwrap_or(self.sel).min(self.rows().saturating_sub(1));
    }
}

/// The text being written: plain ASCII, `at` = where the cursor stands, `from` = the first letter the box shows.
#[derive(Default)]
pub struct Edit { pub text: String, at: usize, from: std::cell::Cell<usize> }
impl Edit {
    /// A key: the cursor moves, or a letter comes or goes where it stands.
    pub fn edit(&mut self, k: Key, shift: bool) {
        match k {
            Key::Left => self.at = self.at.saturating_sub(1), Key::Right => self.at = (self.at + 1).min(self.text.len()),
            Key::Home => self.at = 0, Key::End => self.at = self.text.len(),
            Key::Backspace => if self.at > 0 { self.at -= 1; self.text.remove(self.at); },
            Key::Delete => if self.at < self.text.len() { self.text.remove(self.at); },
            k => if let Some(t) = typed(k, shift) { if self.text.len() < MAX_TEXT { self.text.insert(self.at, t); self.at += 1; } }
        }
    }
    /// The part of the text the box shows: it slides only as far as the cursor needs.
    fn shown(&self, width: &dyn Fn(&str) -> i32) -> std::ops::Range<usize> {
        let mut a = self.from.get().min(self.at);
        while width(&self.text[a..self.at]) > TEXT_W { a += 1; }
        while a > 0 && width(&self.text[a - 1..]) <= TEXT_W { a -= 1; }
        self.from.set(a);
        let mut b = self.at; while b < self.text.len() && width(&self.text[a..b + 1]) <= TEXT_W { b += 1; }
        a..b
    }
    pub fn draw(&self, app: &App, cv: &mut Canvas, x: i32, y: i32) {
        let a = &app.atlas; let r = self.shown(&|t| a.text_width(t)); a.gtext(cv, x, y, &self.text[r.clone()], BLACK); online::caret(cv, x + 1 + a.text_width(&self.text[r.start..self.at]), y);
    }
    /// A click `x` pixels into the text puts the cursor there.
    pub fn click(&mut self, width: &dyn Fn(&str) -> i32, x: i32) {
        let r = self.shown(width); let w = |k: usize| width(&self.text[r.start..k]);
        self.at = r.clone().chain([r.end]).min_by_key(|&k| (w(k) - x).abs()).unwrap_or(r.end); online::typed_now();
    }
    /// The text to send; the box is empty then.
    pub fn take(&mut self) -> String { self.at = 0; std::mem::take(&mut self.text).trim().to_string() }
    /// It could not be sent: back before what was typed meanwhile.
    pub fn back(&mut self, t: String) { self.text = if self.text.is_empty() { t } else { format!("{t} {}", self.text) }; self.text.truncate(MAX_TEXT); self.at = self.text.len(); }
}

impl Chat {
    fn new(with: &str, back: Back) -> Chat { Chat { with: with.into(), msgs: vec![], seen: 0, more: false, got: 0, loaded: false, ed: Edit::default(), up: 0, sending: None, older: None, back } }
    /// New messages; one that is here already (sent from here, or asked for twice) is not taken again.
    fn add(&mut self, new: Vec<Msg>) {
        for m in new { if let Err(k) = self.msgs.binary_search_by_key(&m.id, |x| x.id) { if self.up > 0 && k == self.msgs.len() { self.up += 1; } self.msgs.insert(k, m); } }
    }
    fn news(&mut self, c: ChatNews) { if !self.loaded { self.more = c.more; self.loaded = true; } self.seen = self.seen.max(c.seen); self.got = c.msgs.last().map_or(0, |m| m.id).max(self.got); self.add(c.msgs); }
}

/// "14 min", "3 hours", "2 days"
fn ago(secs: i64) -> String {
    let n = |k: i64, w: &str| format!("{k} {w}{}", if k == 1 { "" } else { "s" });
    match secs { s if s < 60 => "1 min".into(), s if s < 3600 => format!("{} min", s / 60), s if s < 86400 => n(s / 3600, "hour"), s => n(s / 86400, "day") }
}
fn status(f: &Friend) -> String { match f.state.as_str() { "online" => "Online".into(), "idle" => format!("Idle {}", ago(f.secs)), _ if f.secs == 0 => "Offline".into(), _ => format!("Offline, {}", ago(f.secs)) } }
/// The game's font has the plain ASCII characters only.
pub fn plain(s: &str) -> String { s.chars().map(|c| match c { ' '..='~' => c, '\u{2018}' | '\u{2019}' => '\'', '\u{201C}' | '\u{201D}' => '"', _ => '?' }).collect() }

/// The computer's own clock for a moment: (year, day of the year, month 0-11, day, hour, minute).
fn local(at: i64) -> (i32, i32, i32, i32, i32, i32) {
    let mut t = [0i32; 32]; // struct tm: nine ints, on Linux with two more fields behind them
    #[cfg(windows)]
    unsafe { extern "C" { fn _localtime64_s(t: *mut i32, at: *const i64) -> i32; } _localtime64_s(t.as_mut_ptr(), &at); }
    #[cfg(not(windows))]
    unsafe { extern "C" { fn localtime_r(at: *const std::ffi::c_long, t: *mut i32) -> *mut i32; } let a = at as std::ffi::c_long; localtime_r(&a, t.as_mut_ptr()); }
    (t[5] + 1900, t[7], t[4], t[3], t[2], t[1])
}
pub fn day_name(at: i64, now: i64) -> String {
    let (a, n, y) = (local(at), local(now), local(now - 86400));
    if (a.0, a.1) == (n.0, n.1) { "Today".into() } else if (a.0, a.1) == (y.0, y.1) { "Yesterday".into() }
    else { let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][a.2.clamp(0, 11) as usize]; if a.0 == n.0 { format!("{m} {}", a.3) } else { format!("{m} {}, {}", a.3, a.0) } }
}
/// "28 Dec 2026", or without the year.
pub fn day(at: i64, year: bool) -> String {
    let t = local(at); let m = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"][t.2.clamp(0, 11) as usize];
    if year { format!("{} {m} {}", t.3, t.0) } else { format!("{} {m}", t.3) }
}
/// "14:02"
pub fn clock(at: i64) -> String { let t = local(at); format!("{:02}:{:02}", t.4, t.5) }
pub fn now_unix() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

fn wrap(app: &App, t: &str, w: i32) -> Vec<String> {
    let mut o = vec![String::new()];
    for word in t.split(' ') {
        let l = o.last_mut().unwrap(); let n = if l.is_empty() { word.to_string() } else { format!("{l} {word}") };
        if app.atlas.text_width(&n) <= w { *l = n; continue; }
        if !l.is_empty() { o.push(String::new()); }
        for c in word.chars() { let l = o.last_mut().unwrap(); l.push(c); if app.atlas.text_width(l) > w { l.pop(); o.push(c.to_string()); } } // (a word longer than a line)
    }
    o
}

// ---- the screens (640 x 480, in the window of the other online screens) ----
const LIST: R4 = (104, 100, 432, 262);
const ACCEPT: R4 = (372, 132, 70, 23);
const DECLINE: R4 = (450, 132, 74, 23);
const SHOWN_AS: R4 = (104, 366, 340, 18);
const TALK: R4 = (104, 100, 432, 232);
/// the box of the text being written, and how much of it holds letters
const TEXT: R4 = (104, 342, 352, 24);
pub const TEXT_W: i32 = 330;
const SEND: R4 = (466, 342, 70, 23);
const BACK: R4 = (465, 375, 71, 44);
const ADD_OK: R4 = (190, 260, 69, 42);
const REMOVE_OK: R4 = (170, 260, 69, 42);
const BLOCK: R4 = (268, 270, 84, 23);
const FOE_ADD: R4 = (238, 390, 92, 23);
const BLOCK_OK: R4 = (190, 260, 69, 42);
const BOX_CANCEL: R4 = (380, 259, 71, 44);
const ROW: i32 = 20;

/// What stands beside Invite in a chat with an opponent who is not a friend.
#[derive(Clone, Copy, PartialEq)]
enum Bond { Friend, Stranger, Asked, AsksMe }
fn bond(s: &Social) -> Bond {
    let Some(c) = &s.chat else { return Bond::Friend }; let has = |l: &[String]| l.contains(&c.with);
    if s.is_friend(&c.with) || !s.can_chat(&c.with) { Bond::Friend } else if has(&s.incoming) { Bond::AsksMe } else if has(&s.outgoing) { Bond::Asked } else { Bond::Stranger }
}
pub fn buttons(app: &App, s: Screen) -> Vec<(R4, &'static str, u8, Key)> {
    if s == Screen::Friends { vec![((104, 390, 56, 23), "Chat", 0, Key::Enter), ((170, 390, 66, 23), "Invite", 0, Key::I), ((246, 390, 96, 23), "Add friend", 0, Key::A), ((352, 390, 76, 23), "Remove", 0, Key::R), (BACK, "Back", 2, Key::Escape)] }
    else {
        let b = bond(&app.social);
        let mut v = vec![(SEND, "Send", 0, Key::Enter), ((104, 390, if b == Bond::Friend { 130 } else { 126 }, 23), "Invite to a game", 0, Key::F3)];
        match b { Bond::Stranger => v.push((FOE_ADD, "Add friend", 0, Key::F7)), Bond::AsksMe => v.push((FOE_ADD, "Accept", 0, Key::F7)), _ => {} }
        if b != Bond::Friend { v.push(((if b == Bond::Asked { 346 } else { 338 }, 390, 56, 23), "Block", 0, Key::F8)); }
        v.push((BACK, "Back", 2, Key::Escape)); v
    }
}
pub fn dot(cv: &mut Canvas, x: i32, y: i32, state: &str) {
    let c = match state { "online" => rgb(0, 170, 0), "idle" => rgb(255, 200, 0), _ => rgb(150, 140, 140) };
    for (k, w) in [5, 7, 9, 9, 9, 9, 9, 7, 5].into_iter().enumerate() { cv.rect(x + (9 - w) / 2, y + k as i32, w, 1, BLACK); }
    for (k, w) in [5, 7, 7, 7, 7, 7, 5].into_iter().enumerate() { cv.rect(x + (9 - w) / 2, y + 1 + k as i32, w, 1, c); }
}
fn groove(cv: &mut Canvas, y: i32) { cv.rect(LIST.0 + 2, y, LIST.2 - 4, 1, SLATE); cv.rect(LIST.0 + 2, y + 1, LIST.2 - 4, 1, WHITE); }
pub fn well(cv: &mut Canvas, r: R4) { cv.rect(r.0, r.1, r.2, r.3, PINK); online::bevel(cv, r.0, r.1, r.2, r.3, false); }
/// Where the friends begin in the list and how many fit.
fn list_place(s: &Social) -> (i32, usize) { let y = if s.incoming.is_empty() { 31 } else { 69 }; (LIST.1 + y, ((LIST.3 - y - 4) / ROW) as usize) }
fn first_row(s: &Social) -> usize { online::scrolled(&s.top, s.sel, list_place(s).1) }

pub fn draw_friends(app: &App, cv: &mut Canvas) {
    let (s, a) = (&app.social, &app.atlas); let (x, y, w, _) = LIST;
    online::dialog_ex(app, cv, 90, 40, 460, 400, "Friends", (0, 1));
    a.gtext(cv, 104, 78, "Pick a friend and press Enter to chat.", MAROON);
    well(cv, LIST);
    for (cx, t) in [(26, "Name"), (186, "Status"), (330, "Messages")] { a.gtext(cv, x + cx, y + 6, t, MAROON); }
    cv.rect(x, y + 25, w - 2, 1, SLATE); cv.rect(x + 2, y + 26, w - 2, 1, WHITE);
    if let Some(n) = s.incoming.first() {
        let more = if s.incoming.len() > 1 { format!(" (+{})", s.incoming.len() - 1) } else { String::new() };
        let (mut n, mut t) = (n.clone(), String::new());
        loop { let cut = t.is_empty(); if cut { t = format!("{n} wants to be your friend{more}"); } if a.text_width(&t) <= ACCEPT.0 - x - 34 || n.pop().is_none() { break; } t = format!("{n}.. wants to be your friend{more}"); }
        a.gtext(cv, x + 26, y + 36, &t, BLUE); stats::name_at(app, cv, x + 26, y + 36, &n, &s.incoming[0], None, BLUE);
        online::button(app, cv, ACCEPT, "Accept", 0, online::in_rect(ACCEPT, app.mpos)); online::button(app, cv, DECLINE, "Decline", 0, online::in_rect(DECLINE, app.mpos));
        groove(cv, y + 62);
    }
    let (y0, n) = list_place(s); let top = first_row(s);
    for k in top..s.rows().min(top + n) {
        let ry = y0 + ROW * (k - top) as i32; let sel = k == s.sel;
        if sel { cv.rect(x + 4, ry, w - 8, 19, MAROON); }
        if let Some(f) = s.friends.get(k) {
            let c = if sel { PINK } else if f.state == "offline" { GREY } else { BLACK };
            dot(cv, x + 10, ry + 5, &f.state);
            a.gtext(cv, x + 26, ry + 2, &f.name, c); a.gtext(cv, x + 186, ry + 2, &status(f), c);
            stats::name_at(app, cv, x + 26, ry + 2, &f.name, &f.name, Some(k), c);
            if f.unread > 0 { a.gtext(cv, x + 330, ry + 2, &format!("{} new", f.unread), if sel { PINK } else { rgb(200, 0, 0) }); }
        } else if let Some(n) = s.name_at(k) { let c = if sel { PINK } else { GREY }; a.gtext(cv, x + 26, ry + 2, n, c); stats::name_at(app, cv, x + 26, ry + 2, n, n, Some(k), c); a.gtext(cv, x + 186, ry + 2, "Request sent", c); }
    }
    if s.rows() == 0 { a.gtext(cv, x + 10, y0 + 1, if s.missing { "The server does not know friends yet." } else if !s.loaded { "Loading..." } else { "No friends yet. Add friend asks a player by name." }, BLACK); }
    a.gtext(cv, 104, 368, &format!("You are shown as: {}", if s.hidden { "Offline" } else { "Online" }), MAROON);
}
/// The question before a player is blocked.
pub fn draw_block(app: &App, cv: &mut Canvas, name: &str) {
    let a = &app.atlas;
    online::dialog_ex(app, cv, 150, 140, 340, 178, &format!("Block {}?", name), (0, 1));
    well(cv, (166, 182, 308, 66));
    for (k, l) in ["No more messages, requests or invitations.", "They are not told. Your game goes on.", "Add friend undoes it."].iter().enumerate() { a.gtext(cv, 178, 191 + 16 * k as i32, l, MAROON); }
    let no = online::in_rect(BOX_CANCEL, app.mpos);
    online::button(app, cv, BLOCK_OK, "OK", 1, !no); online::button(app, cv, BOX_CANCEL, "Cancel", 2, no);
}
/// The small boxes over the Friends and Chat screens.
pub fn draw_over(app: &App, cv: &mut Canvas) {
    let a = &app.atlas;
    if app.ui.screen == Screen::Chat {
        if let Some(c) = app.social.chat.as_ref().filter(|_| app.social.blocking) { draw_block(app, cv, &c.with); }
        return;
    }
    if let Some(name) = &app.social.adding {
        online::dialog_ex(app, cv, 150, 140, 340, 178, "Add a Friend", (0, 1));
        well(cv, (166, 182, 308, 66)); a.gtext(cv, 178, 196, "Name:", MAROON);
        well(cv, (236, 190, 224, 24)); a.gtext(cv, 245, 196, name, BLACK); online::caret(cv, 246 + a.text_width(name), 196);
        a.gtext(cv, 178, 224, "They must accept before you can chat.", MAROON);
        online::button(app, cv, ADD_OK, "OK", 1, !online::in_rect(BOX_CANCEL, app.mpos)); online::button(app, cv, BOX_CANCEL, "Cancel", 2, online::in_rect(BOX_CANCEL, app.mpos));
    }
    if let Some(name) = &app.social.removing {
        online::dialog_ex(app, cv, 150, 140, 340, 178, &format!("Remove {name}?"), (0, 1));
        well(cv, (166, 182, 308, 66));
        a.gtext(cv, 178, 191, "Block also stops new requests, messages", MAROON); a.gtext(cv, 178, 207, "and invitations. Add friend undoes it.", MAROON); a.gtext(cv, 178, 223, "They are not told.", MAROON);
        let on = |r| online::in_rect(r, app.mpos);
        online::button(app, cv, REMOVE_OK, "OK", 1, !on(BOX_CANCEL) && !on(BLOCK)); online::button(app, cv, BLOCK, "Block", 0, on(BLOCK)); online::button(app, cv, BOX_CANCEL, "Cancel", 2, on(BOX_CANCEL));
    }
}

/// The line above a chat with an opponent, longest wording first.
fn foe_line(f: &Foe, asks: bool) -> Vec<String> {
    if asks { return vec![format!("{} wants to be your friend", f.name), "Wants to be your friend".into()]; }
    if f.left > 0 {
        let (n, w) = if f.left > 86400 { ((f.left + 86399) / 86400, "day") } else { ((f.left + 3599) / 3600, "hour") }; let t = format!("{n} {w}{}", if n == 1 { "" } else { "s" });
        return vec![format!("Game over. Chat closes in {t} unless you are friends."), format!("Game over. Chat closes in {t}.")];
    }
    let t = crate::net::board_turn(f.turn, true);
    vec![format!("Your opponent on {}, turn {t}", f.map), format!("Your opponent, turn {t}")]
}

/// One line of the chat window, from the bottom up: a day, a message, or the word under the last one.
struct Bub<'a> { day: Option<String>, lines: Vec<String>, m: Option<&'a Msg>, sending: bool, note: &'static str }
impl Bub<'_> { fn h(&self) -> i32 { 16 * self.lines.len() as i32 + 11 + if self.day.is_some() { 20 } else { 0 } + if self.note.is_empty() { 0 } else { 16 } } }

/// The messages in view, oldest first.
fn view<'a>(app: &App, c: &'a Chat) -> Vec<Bub<'a>> {
    let end = c.msgs.len() - c.up.min(c.msgs.len().saturating_sub(1)); let now = now_unix(); let mut room = TALK.3 - 14; let mut o: Vec<Bub> = vec![];
    let mut push = |b: Bub<'a>| { room -= b.h(); let fits = room >= 0 || o.is_empty(); if fits { o.push(b); } fits };
    let mut go = true;
    if c.up == 0 { if let Some((t, _)) = &c.sending { go = push(Bub { day: None, lines: wrap(app, &plain(t), 250), m: None, sending: true, note: "Sending..." }); } }
    for k in (0..end).rev() {
        if !go { break; }
        let m = &c.msgs[k]; let day = day_name(m.at, now);
        let first = if k == 0 { !c.more } else { day_name(c.msgs[k - 1].at, now) != day };
        go = push(Bub { day: first.then_some(day), lines: wrap(app, &plain(&m.text), 250), m: Some(m), sending: false, note: if m.mine && m.id == c.seen && !c.msgs[k + 1..].iter().any(|x| x.mine) { "Seen" } else { "" } });
    }
    o.reverse(); o
}

pub fn draw_chat(app: &App, cv: &mut Canvas) {
    let Some(c) = &app.social.chat else { return }; let a = &app.atlas; let (x, y, w, h) = TALK;
    let right = |cv: &mut Canvas, x: i32, y: i32, t: &str, col: u32| a.gtext(cv, x - a.text_width(t), y, t, col);
    online::dialog_ex(app, cv, 90, 40, 460, 400, &format!("Chat with {}", c.with), (0, 1));
    stats::name_at(app, cv, 90 + (459 - a.text_width(&format!("Chat with {}", c.with))) / 2 + a.text_width("Chat with "), 47, &c.with, &c.with, None, MAROON);
    if let Some(f) = app.social.friends.iter().find(|f| f.name == c.with) {
        dot(cv, 104, 81, &f.state);
        a.gtext(cv, 120, 78, &match f.state.as_str() { "online" => format!("{} is online", f.name), "idle" => format!("{} is idle, {}", f.name, ago(f.secs)), _ if f.secs == 0 => format!("{} is offline", f.name), _ => format!("{} is offline, {}", f.name, ago(f.secs)) }, MAROON);
    }
    let b = view(app, c); let shown = b.iter().filter(|b| b.m.is_some()).count(); let end = c.msgs.len() - c.up.min(c.msgs.len());
    if let Some(f) = app.social.foes.iter().find(|f| f.name == c.with) {
        let room = if c.up > 0 || c.more || shown < end { 425 - a.text_width("PgUp: older messages") } else { 432 };
        let l = foe_line(f, bond(&app.social) == Bond::AsksMe);
        a.gtext(cv, 104, 78, l.iter().find(|l| a.text_width(l) <= room).unwrap_or(&l[l.len() - 1]), MAROON);
    }
    if bond(&app.social) == Bond::Asked { a.gtext(cv, 246, 395, "Request sent", MAROON); }
    if c.up > 0 { right(cv, 536, 78, "PgDn: newer messages", MAROON); } else if c.more || shown < end { right(cv, 536, 78, "PgUp: older messages", MAROON); }
    well(cv, TALK);
    let full = shown < end || c.more; let mut yy = if full { y + h - 6 - b.iter().map(|b| b.h()).sum::<i32>() } else { y + 8 };
    for b in &b {
        if let Some(d) = &b.day { a.gtext(cv, x + (w - a.text_width(d)) / 2, yy, d, GREY); yy += 20; }
        let mine = b.m.map_or(true, |m| m.mine);
        let (bw, bh) = (b.lines.iter().map(|l| a.text_width(l)).max().unwrap_or(0) + 16, 16 * b.lines.len() as i32 + 6);
        let bx = if mine { x + w - 10 - bw } else { x + 10 };
        cv.rect(bx, yy, bw, bh, if b.sending { GREY } else if mine { MAROON } else { WHITE }); cv.frame(bx, yy, bw, bh, BLACK);
        for (i, l) in b.lines.iter().enumerate() { a.gtext(cv, bx + 8, yy + 3 + 16 * i as i32, l, if mine { WHITE } else { BLACK }); }
        if let Some(m) = b.m { let t = clock(m.at); if mine { right(cv, bx - 8, yy + 4, &t, GREY) } else { a.gtext(cv, bx + bw + 8, yy + 4, &t, GREY) } }
        yy += bh + 5;
        if !b.note.is_empty() { right(cv, x + w - 10, yy - 2, b.note, GREY); yy += 16; }
    }
    if c.msgs.is_empty() && c.sending.is_none() { a.gtext(cv, x + 10, y + 8, if c.loaded { "No messages yet." } else { "Loading..." }, GREY); }
    well(cv, TEXT);
    c.ed.draw(app, cv, 113, 348);
}

/// Characters of a message: those of the name boxes and the rest of the font's.
pub fn typed(k: Key, shift: bool) -> Option<char> {
    Some(match (k, shift) {
        (Key::Apostrophe, false) => '\'', (Key::Apostrophe, true) => '"', (Key::Comma, true) => '<', (Key::Period, true) => '>', (Key::LeftBracket, false) => '[', (Key::LeftBracket, true) => '{',
        (Key::RightBracket, false) => ']', (Key::RightBracket, true) => '}', (Key::Backslash, false) => '\\', (Key::Backslash, true) => '|', (Key::Backquote, false) => '`', (Key::Backquote, true) => '~',
        (Key::NumPadDot, _) => '.', (Key::NumPadSlash, _) => '/', (Key::NumPadAsterisk, _) => '*', (Key::NumPadMinus, _) => '-', (Key::NumPadPlus, _) => '+',
        (Key::NumPad0, _) => '0', (Key::NumPad1, _) => '1', (Key::NumPad2, _) => '2', (Key::NumPad3, _) => '3', (Key::NumPad4, _) => '4', (Key::NumPad5, _) => '5', (Key::NumPad6, _) => '6', (Key::NumPad7, _) => '7', (Key::NumPad8, _) => '8', (Key::NumPad9, _) => '9',
        _ => return online::typed(k, shift),
    })
}

impl App {
    pub fn open_friends(&mut self) { self.ui.screen = Screen::Friends; self.social.adding = None; self.social.removing = None; self.social.now = true; self.social.hold = None; }
    pub fn open_chat(&mut self, name: &str, back: Back) {
        self.social.chat = Some(Chat::new(name, back)); self.social.blocking = false; self.social.now = true; self.social.hold = None;
        self.ui.screen = Screen::Chat;
    }
    fn close_chat(&mut self) {
        self.social.blocking = false;
        match self.social.chat.take().map_or(Back::Friends, |c| c.back) { Back::Friends => self.open_friends(), Back::Lobby => self.ui.screen = Screen::Lobby, Back::Global => self.open_global(), Back::Board => { self.ui.screen = Screen::Lobby; self.leave_online(); } }
    }
    /// The opponent of the online match on the board, if the two can chat.
    pub fn board_foe(&self) -> Option<&String> { Some(&self.ui.foe).filter(|f| self.online.is_some() && self.title.is_none() && self.demo.is_none() && self.social.can_chat(f)) }
    /// The Chat button in the side panel, beside End Turn or in its place.
    pub fn chat_btn(&self) -> Option<R4> {
        if self.mode != Mode::Play || self.placing.is_some() || self.board_foe().is_none() { return None; }
        if self.small_team() { return Some((541, 335, 86, 25)); }
        Some(if self.opts.modern { (580, 435, 54, 25) } else { (486, 435, 148, 25) })
    }
    pub fn chat_label(&self) -> String { match self.board_foe().map_or(0, |f| self.social.unread(f)) { 0 => "Chat".into(), n if n > 9 => "Chat 9+".into(), n => format!("Chat {n}") } }
    /// From the board straight to the opponent.
    pub fn board_chat(&mut self) { if let Some(n) = self.board_foe().cloned() { self.menu = None; self.enter_online(); self.open_chat(&n, Back::Board); } }
    /// From the online list to the opponent of the selected game.
    pub fn lobby_chat(&mut self) {
        let Some(g) = self.ui.games.get(self.ui.sel) else { return }; let foe = online::foe_of(g, &self.ui.name).clone();
        if g.id >= 0 && g.status != "open" && self.social.can_chat(&foe) { return self.open_chat(&foe, Back::Lobby); }
        self.ui.status = if crate::bots::find(&foe).is_some() { "FlagBots do not chat".into() } else if g.status == "open" || g.id < 0 { "Nobody has joined this game yet".into() } else if g.invite { "You can chat after your first turn".into() }
            else if g.status == "active" && g.turn_no <= 1 && !g.your_turn { format!("You can chat after {foe}'s first turn") } else { format!("The chat with {foe} is closed") };
    }
    /// New Online Game with the friend's name in it; Cancel comes back here.
    pub fn invite(&mut self, name: String) { self.open_new(self.ui.screen, false); if self.ui.screen == Screen::NewGame { self.ui.opp = name; } }
    pub fn friend_act(&mut self, what: &'static str, act: &'static str, name: String) {
        let c = self.ui.client.clone();
        // the answer comes within a moment: the box with `what` stays long enough to be read
        self.start(what, move || { let t0 = std::time::Instant::now(); let r = c.friend(act, &name); std::thread::sleep(std::time::Duration::from_millis(1500).saturating_sub(t0.elapsed())); r }, online::Reply::Roster);
    }
    /// The server's list, after something was done to it.
    pub fn took_roster(&mut self, r: Roster) {
        if std::mem::take(&mut self.social.global.reload) { self.social.global.again(); self.social.now = true; }
        self.social.take(r); if self.social.chat.as_ref().map_or(false, |c| !self.social.can_chat(&c.with)) && self.mode == Mode::Online && self.ui.screen == Screen::Chat { self.close_chat(); } // (blocked from there)
        self.social.adding = None; self.social.rx = None; self.social.now = true; // (an answer still under way is older)
    }
    fn say(&mut self) {
        let c = self.ui.client.clone(); let Some(ch) = self.social.chat.as_mut() else { return };
        if ch.sending.is_some() || ch.ed.text.trim().is_empty() { return; }
        let (t, with) = (ch.ed.take(), ch.with.clone()); ch.up = 0;
        let t2 = t.clone(); ch.sending = Some((t, net::spawn(move || c.say(&with, &t2))));
    }
    /// By messages: up (older) or down.
    pub fn chat_scroll(&mut self, d: i32) {
        let c = self.ui.client.clone(); let Some(ch) = &self.social.chat else { return };
        let shown = view(self, ch).iter().filter(|b| b.m.is_some()).count(); let n = ch.msgs.len(); let most = n.saturating_sub(1);
        let at_top = shown + ch.up >= n;
        // the messages in view before and after overlap, or at least meet: none is skipped
        let part = |app: &App, up: usize| { let c = app.social.chat.as_ref().unwrap(); let k = view(app, c).iter().filter(|b| b.m.is_some()).count(); let end = c.msgs.len() - up; (end - k.min(end), end) };
        let was = part(self, ch.up);
        if d < 0 {
            for _ in 0..d.unsigned_abs() {
                let up = self.social.chat.as_ref().unwrap().up; if up == 0 { break; }
                self.social.chat.as_mut().unwrap().up = up - 1;
                if part(self, up - 1).0 > was.1 { self.social.chat.as_mut().unwrap().up = up; break; }
            }
            return;
        }
        let ch = self.social.chat.as_mut().unwrap();
        if !at_top { ch.up = (ch.up + (d as usize).min((was.1 - was.0).max(1))).min(most); }
        // not past the point where the first message comes into view
        while !at_top { let c = self.social.chat.as_mut().unwrap(); if c.up == 0 { break; } c.up -= 1; let c = self.social.chat.as_ref().unwrap(); let n1 = view(self, c).iter().filter(|b| b.m.is_some()).count(); if n1 + c.up < c.msgs.len() { self.social.chat.as_mut().unwrap().up += 1; break; } }
        let ch = self.social.chat.as_mut().unwrap();
        if ch.more && ch.older.is_none() && ch.up + shown + 10 >= n { if let Some(f) = ch.msgs.first() { let (w, id) = (ch.with.clone(), f.id); ch.older = Some(net::spawn(move || c.older(&w, id))); } }
    }
    fn page(&self) -> i32 { self.social.chat.as_ref().map_or(1, |c| (view(self, c).iter().filter(|b| b.m.is_some()).count() as i32 - 1).max(1)) }

    pub fn social_keys(&mut self, k: Key, shift: bool) {
        if self.ui.screen == Screen::Chat {
            let Some(with) = self.social.chat.as_ref().map(|c| c.with.clone()) else { return self.open_friends() }; let (b, busy) = (bond(&self.social), self.ui.busy.is_some());
            if self.social.blocking {
                match k { Key::Escape | Key::N => self.social.blocking = false, Key::Enter | Key::NumPadEnter | Key::O if !busy => { self.social.blocking = false; self.friend_act("Blocking", "block", with); } _ => {} }
                return;
            }
            match k {
                Key::F7 => if !busy { match b { Bond::Stranger => self.friend_act("Adding friend", "add", with), Bond::AsksMe => self.answer(with, true), _ => {} } },
                Key::F8 => if b != Bond::Friend { self.social.blocking = true },
                Key::Escape => self.close_chat(),
                Key::Enter | Key::NumPadEnter => self.say(),
                Key::F3 => self.invite(with),
                Key::PageUp => { let p = self.page(); self.chat_scroll(p) } Key::PageDown => { let p = self.page(); self.chat_scroll(-p) }
                Key::Up => self.chat_scroll(1), Key::Down => self.chat_scroll(-1),
                k => if let Some(c) = self.social.chat.as_mut() { c.ed.edit(k, shift) }
            }
            return;
        }
        let busy = self.ui.busy.is_some();
        if let Some(n) = self.social.adding.as_mut() {
            match k {
                Key::Escape => self.social.adding = None,
                Key::Enter | Key::NumPadEnter => if n.is_empty() { self.ui.status = "Must type something".into(); } else if !busy { let n = n.clone(); self.friend_act("Adding friend", "add", n); },
                Key::Backspace => { n.pop(); }
                k => if let Some(c) = online::typed(k, shift).filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')) { if n.len() < 20 { n.push(c) } }
            }
            return;
        }
        if let Some(n) = self.social.removing.clone() {
            match k {
                Key::Escape | Key::N => self.social.removing = None,
                Key::Enter | Key::NumPadEnter | Key::O if !busy => { self.social.removing = None; self.friend_act("Removing friend", "remove", n); }
                Key::B if !busy => { self.social.removing = None; self.friend_act("Blocking", "block", n); }
                _ => {}
            }
            return;
        }
        let sel = self.social.name_at(self.social.sel).cloned(); let is_friend = self.social.sel < self.social.friends.len();
        match k {
            Key::Escape => self.ui.screen = Screen::Lobby,
            Key::Up => self.social.sel = self.social.sel.saturating_sub(1),
            Key::Down => if self.social.sel + 1 < self.social.rows() { self.social.sel += 1 },
            Key::V => self.social.flip_hidden(),
            Key::A => if !self.social.missing { self.social.adding = Some(String::new()) },
            Key::Enter | Key::NumPadEnter | Key::I => if let Some(n) = sel { if !is_friend { self.ui.status = format!("{n} has not accepted yet"); } else if k == Key::I { self.invite(n) } else { self.open_chat(&n, Back::Friends) } },
            Key::R | Key::Delete => if let Some(n) = sel { self.social.removing = Some(n) },
            // the request at the top (its buttons)
            Key::Y | Key::D => if let Some(n) = self.social.incoming.first().cloned() { if !busy { self.answer(n, k == Key::Y) } },
            _ => {}
        }
    }
    pub fn answer(&mut self, name: String, yes: bool) { if yes { self.friend_act("Accepting", "add", name) } else { self.friend_act("Declining", "decline", name) } }
    /// A click beside the row of buttons.
    pub fn social_click(&mut self, p: (i32, i32)) {
        use online::in_rect;
        if self.ui.screen == Screen::Chat {
            // a click in the text puts the cursor there
            let App { atlas: a, social, .. } = self;
            if let Some(c) = social.chat.as_mut().filter(|_| in_rect(TEXT, p)) { c.ed.click(&|t| a.text_width(t), p.0 - 113); }
            return;
        }
        if self.social.incoming.first().is_some() { if in_rect(ACCEPT, p) { return self.social_keys(Key::Y, false); } if in_rect(DECLINE, p) { return self.social_keys(Key::D, false); } }
        if in_rect(SHOWN_AS, p) { return self.social_keys(Key::V, false); }
        let (y0, n) = list_place(&self.social);
        if in_rect((LIST.0 + 4, y0, LIST.2 - 8, n as i32 * ROW), p) {
            let k = first_row(&self.social) + ((p.1 - y0) / ROW) as usize;
            if k < self.social.rows() { if self.social.sel == k { self.social_keys(Key::Enter, false) } else { self.social.sel = k } }
        }
    }
    /// A click while a small box is up. True: it was the box's.
    pub fn social_box_click(&mut self, p: (i32, i32)) -> bool {
        if !matches!(self.ui.screen, Screen::Friends | Screen::Chat) { return false; }
        let hit = |l: &[(R4, Key)]| l.iter().find(|b| online::in_rect(b.0, p)).map(|b| b.1);
        let k = if self.ui.screen == Screen::Chat { if !self.social.blocking { return false; } hit(&[(BLOCK_OK, Key::Enter), (BOX_CANCEL, Key::Escape)]) } else if self.social.adding.is_some() { hit(&[(ADD_OK, Key::Enter), (BOX_CANCEL, Key::Escape)]) } else if self.social.removing.is_some() { hit(&[(REMOVE_OK, Key::Enter), (BLOCK, Key::B), (BOX_CANCEL, Key::Escape)]) } else { return false };
        if let Some(k) = k { self.social_keys(k, false); }
        true
    }
    /// Keys, clicks and mouse movement of this frame: the player is there.
    pub fn social_active(&mut self, input: bool, mouse: Option<(f32, f32)>) {
        let m = mouse.map(|m| (m.0 as i32, m.1 as i32)).unwrap_or(self.social.mouse);
        if input || m != self.social.mouse {
            // back after a while: friends see it at once
            if self.social.active.elapsed() > ms("CTF_IDLE_MS").unwrap_or(IDLE) { self.social.now = true; }
            self.social.mouse = m; self.social.active = Instant::now();
        }
    }
    /// Once a frame. `front`: the window is the one in use. Gives the text of a desktop notification to show.
    pub fn social_tick(&mut self, front: bool) -> Option<String> {
        if self.ui.client.token.is_none() || self.ui.client.base.is_empty() { if self.social.token.is_some() { self.social = Social { active: self.social.active, ..Social::default() }; } return None; }
        if self.social.token != self.ui.client.token { self.social = Social { token: self.ui.client.token.clone(), active: self.social.active, ..Social::default() }; }
        let in_chat = self.mode == Mode::Online && self.ui.screen == Screen::Chat;
        let looks = in_chat && front;
        // what the chat window asked for
        if let Some(c) = self.social.chat.as_mut() {
            if let Some(r) = c.sending.as_ref().and_then(|s| got(&s.1)) {
                let t = c.sending.take().unwrap().0;
                match r { Ok(m) => { c.add(vec![m]); c.up = 0; } Err(e) => { c.ed.back(t); if in_chat { self.ui.status = format!("Message not sent: {e}"); } } }
            }
        }
        if let Some(c) = self.social.chat.as_mut() {
            if let Some(r) = c.older.as_ref().and_then(got) { c.older = None; if let Ok(n) = r { c.more = n.more; c.add(n.msgs); } }
        }
        let mut note = None;
        if let Some(r) = self.social.rx.as_ref().and_then(got) {
            self.social.rx = None;
            match r {
                Err(e) => { let s = &mut self.social; s.fails += 1; s.refused = e.contains("invalid token"); s.missing = e.contains("server said 404"); s.hold = Some(Instant::now() + if s.missing { SLOWEST } else { (EVERY[2] * 2u32.pow(s.fails.min(8) - 1)).min(SLOWEST).min(ms("CTF_SOCIAL_MS").map_or(SLOWEST, |m| m * 4)) }); }
                Ok(mut r) => {
                    let asked = self.social.asked.take(); if let Some(a) = &asked { let k = self.social.acked.entry(a.0.clone()).or_insert(0); *k = a.2.max(*k); }
                    if !self.social.global.take(r.global.take()) { self.social.now = true; } let news = r.chat.take(); let first = !self.social.loaded;
                    { let s = &mut self.social; s.fails = 0; s.hold = None; if s.sent_hidden.is_some() && s.want_hidden == s.sent_hidden { s.want_hidden = None; } else if s.want_hidden.is_some() { s.now = true; } }
                    let was_friend = self.social.chat.as_ref().map_or(false, |c| self.social.is_friend(&c.with));
                    self.social.take(r);
                    if let Some(c) = self.social.chat.as_mut() {
                        // (an answer to a question of an earlier chat window lacks the messages before it)
                        match news { Some(n) if n.with == c.with => if asked.as_ref().map_or(false, |a| a.0 == c.with && a.1 == c.got) { c.news(n) } else { self.social.now = true; }, _ => {} }
                        let n = c.with.clone();
                        if !self.social.can_chat(&n) && in_chat { self.close_chat(); self.ui.status = if was_friend { format!("{n} is not on your friends list any more") } else { format!("The chat with {n} is closed") }; }
                    }
                    let open = self.social.chat.as_ref().filter(|_| looks).map(|c| c.with.clone());
                    let now = self.social.news(); let fresh: Vec<_> = now.iter().filter(|n| !self.social.told.contains(n) && Some(&n.0) != open.as_ref()).cloned().collect();
                    let away = !front && self.opts.alerts == 2 && !first; let gap = self.social.rang[away as usize].map_or(false, |t| t.elapsed() < RING_GAP[away as usize]); // (what waited at the start sounds too, without a notification)
                    // too soon after the last one: it stays new and has its turn at a later look
                    self.social.told = now.into_iter().filter(|n| !gap || !fresh.contains(n)).collect();
                    if let Some((n, id)) = fresh.iter().rev().find(|n| !self.social.is_later(&n.0, n.1)).filter(|_| self.opts.alerts > 0 && !gap) {
                        self.social.rang[away as usize] = Some(Instant::now());
                        if away { note = Some(if *id == 0 { format!("{n} wants to be your friend") } else { format!("{n}: {}", self.social.unread_all().find(|u| u.0 == n).map_or("", |u| u.3)) }); }
                        // a message beeps; a friend request has the jingle, also over a message of the same look
                        let s = if fresh.iter().any(|n| n.1 == 0 && !self.social.is_later(&n.0, 0)) { sound::Sfx::Intro } else { sound::Sfx::Chat };
                        if away || self.mode == Mode::Online { self.sfx(s); } else { self.alerts.ring = self.alerts.ring.filter(|r| *r == sound::Sfx::Intro).or(Some(s)); } // (or with the banner)
                    }
                }
            }
        }
        // a message that comes into view is seen; the next request says so
        // (also in a window that is not the one in use, when the wheel or the pointer moves over it)
        if in_chat && (front || self.social.active.elapsed() < Duration::from_secs(5)) { if let Some(c) = self.social.chat.as_ref().filter(|c| c.loaded) {
            let id = c.msgs.get((c.msgs.len() - c.up.min(c.msgs.len())).wrapping_sub(1)).map_or(0, |m| m.id).min(c.got); let n = c.with.clone();
            let k = self.social.read.entry(n.clone()).or_insert(0);
            if id > *k { *k = id; for f in self.social.friends.iter_mut().filter(|f| f.name == n && f.last_id <= id) { f.unread = 0; } for f in self.social.foes.iter_mut().filter(|f| f.name == n && f.last_id <= id) { f.unread = 0; } }
        } }
        self.global_tick(front || self.social.active.elapsed() < Duration::from_secs(5));
        let late = self.social.read.iter().find(|(n, id)| self.social.acked.get(*n).map_or(0, |a| *a) < **id).map(|(n, id)| (n.clone(), *id));
        let unseen = late.is_some() || self.social.global.owes();
        let due = self.social.now || unseen || self.social.sent.map_or(true, |t| t.elapsed() >= self.social_every());
        if due && self.social.rx.is_none() && !self.social.refused && self.social.hold.map_or(true, |h| Instant::now() >= h) {
            let idle = self.social.active.elapsed();
            let ask = Ask { idle: idle > ms("CTF_IDLE_MS").unwrap_or(IDLE), secs: idle.as_secs(), hidden: self.social.want_hidden, global: Some(self.social.global.ask(self.mode == Mode::Online && self.ui.screen == Screen::Global)), chat: self.social.chat.as_ref().filter(|_| in_chat).map(|c| (c.with.clone(), c.got, self.social.read.get(&c.with).copied().unwrap_or(0))).or(late.map(|(n, id)| (n, id, id))) };
            self.social.asked = ask.chat.clone();
            let c = self.ui.client.clone();
            self.social.sent_hidden = ask.hidden; self.social.now = false; self.social.sent = Some(Instant::now());
            self.social.rx = Some(net::spawn(move || c.social(&ask)));
        }
        note
    }
    fn social_every(&self) -> Duration {
        let k = if self.mode != Mode::Online || self.social.active.elapsed() > IDLE { 2 } else { match self.ui.screen { Screen::Chat | Screen::Global => 0, Screen::Friends => 1, _ => 2 } };
        ms("CTF_SOCIAL_MS").unwrap_or(EVERY[k])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn f(name: &str, state: &str, unread: i64, last_id: i64) -> Friend { Friend { name: name.into(), state: state.into(), secs: 0, unread, last_id, last: "hi".into() } }
    fn r(friends: Vec<Friend>, incoming: &[&str]) -> Roster { Roster { friends, foes: vec![], incoming: incoming.iter().map(|s| s.to_string()).collect(), outgoing: vec!["sam".into()], hidden: false, chat: None, global: None } }
    fn m(id: i64) -> Msg { Msg { id, mine: id % 2 == 0, text: String::new(), at: 0 } }
    #[test]
    fn dates() { assert_eq!(day(1798632000, true), "30 Dec 2026"); assert_eq!(day(1781524800, false), "15 Jun"); } // (noon in London)
    #[test]
    fn the_list_keeps_its_selection_and_puts_those_here_first() {
        let mut s = Social::default(); s.take(r(vec![f("ann", "offline", 0, 0), f("bob", "idle", 0, 0), f("cy", "online", 0, 0)], &[]));
        assert_eq!((0..4).map(|k| s.name_at(k).unwrap().as_str()).collect::<Vec<_>>(), ["cy", "bob", "ann", "sam"]); assert!(s.name_at(4).is_none());
        s.sel = 1; s.take(r(vec![f("ann", "online", 0, 0), f("bob", "offline", 0, 0), f("cy", "online", 0, 0)], &[])); assert_eq!(s.name_at(s.sel).unwrap(), "bob");
        s.sel = 3; s.take(Roster { outgoing: vec![], ..r(vec![f("ann", "online", 0, 0)], &[]) }); assert_eq!(s.sel, 0);
    }
    #[test]
    fn later_holds_for_one_message_and_one_request() {
        let mut s = Social::default(); s.take(r(vec![f("ann", "online", 1, 7), f("bob", "online", 2, 9)], &["dave"]));
        assert_eq!((s.count(), s.request().unwrap().as_str(), s.message().unwrap().0.as_str()), (4, "dave", "bob"));
        s.put_off("dave", 0); s.put_off("bob", 9); assert!(s.request().is_none()); assert_eq!(s.message().unwrap().0, "ann");
        s.put_off("ann", 7); assert!(s.message().is_none());
        s.take(r(vec![f("ann", "online", 2, 11), f("bob", "online", 2, 9)], &["dave"])); assert_eq!(s.message().unwrap().0, "ann", "a newer one shows again"); assert!(s.request().is_none());
        s.take(r(vec![], &[])); s.take(r(vec![], &["dave"])); assert!(s.request().is_some(), "asked again after a refusal");
    }
    #[test]
    fn the_cursor_moves_in_the_text() {
        let mut c = Edit::default(); let press = |c: &mut Edit, ks: &[Key]| for &k in ks { c.edit(k, false) };
        press(&mut c, &[Key::A, Key::B, Key::D, Key::Left, Key::C]); assert_eq!((c.text.as_str(), c.at), ("abcd", 3));
        press(&mut c, &[Key::Home, Key::Left, Key::Delete, Key::Right, Key::Backspace]); assert_eq!((c.text.as_str(), c.at), ("cd", 0));
        press(&mut c, &[Key::Backspace, Key::End, Key::Right, Key::Delete, Key::E]); assert_eq!((c.text.as_str(), c.at), ("cde", 3));
        // 10 wide letters: 33 fit
        let w = |t: &str| 10 * t.len() as i32; c.text = "x".repeat(50); c.at = 50; assert_eq!(c.shown(&w), 17..50);
        c.at = 20; assert_eq!(c.shown(&w), 17..50, "the text stands still while the cursor is in view"); c.at = 5; assert_eq!(c.shown(&w), 5..38); c.at = 50; assert_eq!(c.shown(&w), 17..50);
        c.text.truncate(20); c.at = 20; assert_eq!(c.shown(&w), 0..20);
        c.text = "y".repeat(MAX_TEXT); c.at = 3; c.edit(Key::Z, false); assert_eq!((c.text.len(), c.at), (MAX_TEXT, 3));
    }
    #[test]
    fn messages_come_once_and_in_order() {
        let mut c = Chat::new("ann", Back::Friends); c.news(ChatNews { with: "ann".into(), msgs: vec![m(3), m(4)], seen: 0, more: true }); assert!(c.more && c.loaded);
        c.add(vec![m(8)]); assert_eq!(c.got, 4, "one sent from here does not hide those that came just before it");
        c.news(ChatNews { with: "ann".into(), msgs: vec![m(7), m(8)], seen: 4, more: false }); assert!(c.more);
        c.up = 2; c.add(vec![m(1), m(2)]); assert_eq!(c.up, 2); c.add(vec![m(9)]); assert_eq!(c.up, 3, "reading older ones, the view stays");
        assert_eq!(c.msgs.iter().map(|m| m.id).collect::<Vec<_>>(), [1, 2, 3, 4, 7, 8, 9]);
    }
    #[test]
    fn opponents_chat_without_being_friends() {
        let foe = |name: &str, left, unread, last_id| Foe { name: name.into(), map: "ORCHARD1.MAP".into(), turn: 7, left, unread, last_id, last: "yo".into() };
        let mut s = Social::default(); s.take(Roster { foes: vec![foe("fox", 0, 2, 12), foe("dave", 0, 0, 0)], ..r(vec![f("ann", "online", 1, 7)], &["dave"]) });
        assert!(s.can_chat("fox") && s.can_chat("ann") && !s.can_chat("bob")); assert_eq!((s.unread("fox"), s.unread("ann"), s.unread("dave")), (2, 1, 0));
        assert_eq!((s.message().unwrap().0.as_str(), s.message().unwrap().2.as_str()), ("fox", "yo")); s.put_off("fox", 12); assert_eq!(s.message().unwrap().0, "ann");
        assert_eq!(s.count(), 2, "the Friends button counts friends and requests only");
        let mut of = |n: &str| { s.chat = Some(Chat::new(n, Back::Board)); bond(&s) };
        assert!(of("ann") == Bond::Friend && of("fox") == Bond::Stranger && of("dave") == Bond::AsksMe);
        s.outgoing = vec!["fox".into()]; s.chat = Some(Chat::new("fox", Back::Board)); assert!(bond(&s) == Bond::Asked);
        let l = |left| foe_line(&foe("fox", left, 0, 0), false).remove(0);
        assert_eq!((l(0).as_str(), l(259200).as_str()), ("Your opponent on ORCHARD1.MAP, turn 5", "Game over. Chat closes in 3 days unless you are friends."));
        assert!(l(172801).contains("3 days") && l(86401).contains("2 days") && l(86400).contains("24 hours") && l(3600).contains("1 hour ") && l(1).contains("1 hour "));
    }
    #[test]
    fn a_list_scrolls_only_as_far_as_it_must() {
        let t = std::cell::Cell::new(0); assert_eq!([3, 12, 16, 15, 5, 4, 0].map(|s| online::scrolled(&t, s, 12)), [0, 1, 5, 5, 5, 4, 0]);
    }
    #[test]
    fn words() {
        assert_eq!([0, 59, 60, 3599, 3600, 7300, 86400, 200000].map(ago), ["1 min", "1 min", "1 min", "59 min", "1 hour", "2 hours", "1 day", "2 days"]);
        assert_eq!(plain("it\u{2019}s \u{e9}"), "it's ?");
        let n = now_unix(); assert_eq!((day_name(n, n).as_str(), day_name(n - 86400 * 400, n).contains(", ")), ("Today", true)); let t = local(n); assert!((2026..2100).contains(&t.0) && (0..24).contains(&t.4) && (0..60).contains(&t.5), "{t:?}");
        assert_eq!((typed(Key::Apostrophe, false), typed(Key::Slash, true), typed(Key::A, true), typed(Key::Tab, false)), (Some('\''), Some('?'), Some('A'), None));
    }
}
