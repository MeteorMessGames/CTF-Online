//! The global chat: one conversation for everybody who is online, with the list of who is there. A click on a name opens a small menu
//! (invite, add friend, chat, stats, block). It comes and goes with the regular request of `social.rs`; its text is new at every visit.
use super::*;
use crate::net::{self, GlobalAsk, GlobalLine, GlobalNews, GlobalPage, Here};
use crate::online::{self, in_rect, Screen, MAROON, PINK, SLATE, WHITE};
use crate::social::{self, clock, day_name, dot, got, now_unix, plain, well, Back, Edit, BLACK, BLUE, GREY, R4};
use crate::stats;
use std::sync::mpsc::Receiver;

const TALK: R4 = (64, 74, 366, 300);
const HERE: R4 = (438, 74, 138, 300);
const TEXT: R4 = (64, 382, 352, 24);
const SEND: R4 = (426, 382, 64, 23);
const BACK: R4 = (505, 402, 71, 44);
const SHOWN_AS: R4 = (194, 418, 72, 15);
/// Players the list shows at a time; with more there is a button for the next ones.
const HERE_ROWS: usize = 14;
const MORE: R4 = (HERE.0 + 8, HERE.1 + 279, HERE.2 - 16, 14);
const BLOCK_OK: R4 = (190, 260, 69, 42);
const BLOCK_NO: R4 = (380, 259, 71, 44);
/// Text begins behind the time; a message uses this much of the line.
const INDENT: i32 = 52;
const WIDTH: i32 = TALK.2 - INDENT - 10;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Do { Invite, Chat, Add, Accept, Asked, Stats, Block }
pub struct Menu { name: String, at: (i32, i32), sel: usize }

#[derive(Default)]
pub struct Global {
    msgs: Vec<GlobalLine>,
    here: Vec<Here>,
    /// first player of the list in view
    from: usize,
    pub unread: i64,
    /// the server is older than this chat
    missing: bool,
    more: bool, loaded: bool,
    /// newest message that came with the regular requests (one sent from here may be newer)
    got: i64,
    /// newest message that was on the screen, and what the server knows of that
    read: i64, acked: i64,
    pub ed: Edit,
    /// messages below the last one shown (0: at the end)
    up: usize,
    sending: Option<(String, Receiver<Result<GlobalLine, String>>)>,
    older: Option<Receiver<Result<GlobalPage, String>>>,
    pub menu: Option<Menu>,
    /// the Block box
    pub blocking: Option<String>,
    /// somebody is being blocked: the messages are loaded again after that
    pub reload: bool,
    /// what the request under way asked
    asked: Option<GlobalAsk>,
}
impl Global {
    /// Forgets the messages, so that the next request brings the newest page: at every visit, and after a block.
    pub fn again(&mut self) { self.msgs.clear(); self.more = false; self.loaded = false; self.got = 0; self.up = 0; self.older = None; }
    pub fn boxed(&self) -> bool { self.menu.is_some() || self.blocking.is_some() }
    fn add(&mut self, new: Vec<GlobalLine>) {
        for m in new { if let Err(k) = self.msgs.binary_search_by_key(&m.id, |x| x.id) { if self.up > 0 && k == self.msgs.len() { self.up += 1; } self.msgs.insert(k, m); } }
    }
    /// The next request's part about this chat. `open`: it is on the screen.
    pub fn ask(&mut self, open: bool) -> GlobalAsk { let a = GlobalAsk { open, after: self.got, seen: self.read }; self.asked = Some(a.clone()); a }
    /// Something seen that the server does not know yet.
    pub fn owes(&self) -> bool { !self.missing && self.read > self.acked }
    /// The answer to it. False: it belongs to a view that is gone, ask again.
    pub fn take(&mut self, n: Option<GlobalNews>) -> bool {
        let Some(a) = self.asked.take() else { return true }; let Some(n) = n else { self.missing = true; return true };
        self.missing = false; self.acked = self.acked.max(a.seen);
        if self.read <= a.seen { self.unread = n.unread; } // (else the number is from before the last look)
        if !a.open { return true; }
        self.here = n.online; if self.from >= self.here.len() { self.from = 0; }
        if a.after != self.got { return false; }
        if !self.loaded { self.loaded = true; self.more = n.more; }
        self.got = self.got.max(n.msgs.last().map_or(0, |m| m.id)); self.add(n.msgs);
        if !n.gone.is_empty() {
            let end = self.msgs.len() - self.up.min(self.msgs.len()); let below = self.msgs[end..].iter().filter(|m| n.gone.contains(&m.id)).count();
            self.msgs.retain(|m| !n.gone.contains(&m.id)); self.up = (self.up - below.min(self.up)).min(self.msgs.len().saturating_sub(1));
        }
        true
    }
}

/// `up` after scrolling by `d` messages (up is older) through `n` of them; `shown(up)` = how many are in view then. The views before and after
/// always meet, so no message is skipped, and the first message stays at the top.
fn scrolled(up: usize, n: usize, d: i32, shown: &dyn Fn(usize) -> usize) -> usize {
    let mut u = up;
    if d > 0 { for _ in 0..(d as usize).min(shown(up).max(1)) { if u + shown(u) >= n { break; } u += 1; } }
    else { let end = n - up.min(n); for _ in 0..d.unsigned_abs() { if u == 0 || n - (u - 1) - shown(u - 1).min(n - (u - 1)) > end { break; } u -= 1; } }
    u
}

/// A message as it stands in the window: its lines, the first one behind the name.
struct Row<'a> { m: &'a GlobalLine, day: Option<String>, lines: Vec<String>, first: i32 }
impl Row<'_> { fn h(&self) -> i32 { 17 * self.lines.len() as i32 + 3 + if self.day.is_some() { 20 } else { 0 } } }
fn wrap(width: &dyn Fn(&str) -> i32, t: &str, first: i32) -> Vec<String> {
    let mut o = vec![String::new()];
    for word in t.split(' ') {
        let room = |o: &Vec<String>| if o.len() == 1 { WIDTH - first } else { WIDTH };
        let l = &o[o.len() - 1]; let n = if l.is_empty() { word.to_string() } else { format!("{l} {word}") };
        if width(&n) <= room(&o) { *o.last_mut().unwrap() = n; continue; }
        if !l.is_empty() || (o.len() == 1 && width(word) <= WIDTH) { o.push(String::new()); }
        // (a word longer than a line)
        for c in word.chars() { let r = room(&o); let l = o.last_mut().unwrap(); l.push(c); if width(l) > r { l.pop(); o.push(c.to_string()); } }
    }
    o
}
/// The messages in view with `up` of them below, oldest first.
fn view(app: &App, up: usize) -> Vec<Row<'_>> {
    let g = &app.social.global; let end = g.msgs.len() - up.min(g.msgs.len()); let now = now_unix(); let mut room = TALK.3 - 12; let mut o: Vec<Row> = vec![];
    for k in (0..end).rev() {
        let m = &g.msgs[k]; let day = day_name(m.at, now); let new = if k == 0 { !g.more } else { day_name(g.msgs[k - 1].at, now) != day };
        let first = app.atlas.text_width(&format!("{}: ", m.who));
        let r = Row { m, day: new.then_some(day), lines: wrap(&|t| app.atlas.text_width(t), &plain(&m.text), first), first };
        room -= r.h(); if room < 0 && !o.is_empty() { break; } o.push(r);
    }
    o.reverse(); o
}

fn entries(s: &social::Social, me: &str, n: &str) -> Vec<(Do, &'static str)> {
    if n.eq_ignore_ascii_case(me) { return vec![(Do::Stats, "My stats")]; }
    let has = |l: &[String]| l.iter().any(|x| x == n); let mut v = vec![(Do::Invite, "Invite to a game")];
    if s.can_chat(n) { v.push((Do::Chat, "Chat")); }
    if has(&s.incoming) { v.push((Do::Accept, "Accept as friend")); } else if has(&s.outgoing) { v.push((Do::Asked, "Request sent")); } else if !s.is_friend(n) { v.push((Do::Add, "Add friend")); }
    v.extend([(Do::Stats, "Player stats"), (Do::Block, "Block")]); v
}
/// The menu's box and its lines.
fn menu_place(app: &App, m: &Menu) -> (R4, Vec<(Do, &'static str)>) {
    let l = entries(&app.social, &app.ui.name, &m.name); let a = &app.atlas;
    let w = l.iter().map(|t| a.text_width(t.1)).max().unwrap_or(0).max(a.text_width(&m.name)) + 24; let h = 32 + 20 * l.len() as i32;
    ((m.at.0.min(632 - w), m.at.1.min(470 - h), w, h), l)
}
fn menu_row(r: R4, k: usize) -> R4 { (r.0 + 4, r.1 + 29 + 20 * k as i32, r.2 - 8, 20) }

pub fn buttons() -> Vec<(R4, &'static str, u8, Key)> { vec![(SEND, "Send", 0, Key::Enter), (BACK, "Back", 2, Key::Escape)] }

pub fn draw(app: &App, cv: &mut Canvas) {
    let (g, a, me) = (&app.social.global, &app.atlas, &app.ui.name);
    online::dialog_ex(app, cv, 50, 14, 540, 452, "Global Chat", (0, 1));
    a.gtext(cv, 64, 52, "Everyone can read this.  Click a name for more.", MAROON);
    well(cv, TALK);
    let rows = view(app, g.up); let end = g.msgs.len() - g.up.min(g.msgs.len()); let full = rows.len() < end || g.more;
    let note = if g.up > 0 { "PgDn: newer" } else if full { "PgUp: older" } else { "" }; a.gtext(cv, 576 - a.text_width(note), 52, note, MAROON);
    let mut y = if full { TALK.1 + TALK.3 - 6 - rows.iter().map(|r| r.h()).sum::<i32>() } else { TALK.1 + 6 };
    for r in &rows {
        if let Some(d) = &r.day { a.gtext(cv, TALK.0 + (TALK.2 - a.text_width(d)) / 2, y, d, GREY); y += 20; }
        a.gtext(cv, TALK.0 + 8, y, &clock(r.m.at), GREY);
        let (x, c) = (TALK.0 + INDENT, if r.m.mine { MAROON } else { BLUE }); a.gtext(cv, x, y, &format!("{}:", r.m.who), c); stats::name_at(app, cv, x, y, &r.m.who, &r.m.who, None, c);
        for (i, t) in r.lines.iter().enumerate() { a.gtext(cv, x + if i == 0 { r.first } else { 0 }, y + 17 * i as i32, t, BLACK); }
        y += 17 * r.lines.len() as i32 + 3;
    }
    if g.msgs.is_empty() { a.gtext(cv, TALK.0 + 10, TALK.1 + 8, if g.missing { "This server has no global chat yet." } else if !g.loaded { "Loading..." } else { "No messages yet.  Say hello!" }, GREY); }
    well(cv, HERE); a.gtext(cv, HERE.0 + 10, HERE.1 + 6, &format!("Online: {}", g.here.len()), MAROON);
    cv.rect(HERE.0, HERE.1 + 25, HERE.2 - 2, 1, SLATE); cv.rect(HERE.0 + 2, HERE.1 + 26, HERE.2 - 2, 1, WHITE);
    let many = g.here.len() > HERE_ROWS;
    for (k, h) in g.here.iter().skip(g.from).take(if many { HERE_ROWS - 1 } else { HERE_ROWS }).enumerate() {
        let (x, y) = (HERE.0 + 25, HERE.1 + 32 + 18 * k as i32); dot(cv, HERE.0 + 9, y + 3, if h.idle { "idle" } else { "online" });
        let s = stats::fit(app, &h.name, HERE.2 - 34); let c = if h.name.eq_ignore_ascii_case(me) { MAROON } else { BLACK };
        a.gtext(cv, x, y, &s, c); stats::name_at(app, cv, x, y, &s, &h.name, None, c);
    }
    if many { online::row_button(app, cv, MORE, "More"); }
    well(cv, TEXT); let sending = g.sending.as_ref().map(|s| s.0.as_str()).filter(|_| g.ed.text.is_empty());
    if let Some(t) = sending { a.gtext(cv, 73, 388, &stats::fit(app, &plain(t), social::TEXT_W), GREY); }
    else { g.ed.draw(app, cv, 73, 388); }
    a.gtext(cv, 64, 418, "You are shown as:", MAROON); online::row_button(app, cv, SHOWN_AS, if app.social.hidden { "Offline" } else { "Online" });
}
/// The menu on a name and the Block box, over everything else.
pub fn draw_over(app: &App, cv: &mut Canvas) {
    let (g, a) = (&app.social.global, &app.atlas);
    if let Some(n) = &g.blocking { stats::no_names(); social::draw_block(app, cv, n); }
    if let Some(m) = &g.menu {
        stats::no_names(); let (r, l) = menu_place(app, m); let (x, y, w, h) = r;
        cv.rect(x - 1, y - 1, w + 2, h + 2, BLACK); cv.rect(x, y, w, h, PINK); online::bevel(cv, x, y, w, h, true);
        a.gtext(cv, x + 12, y + 6, &m.name, BLUE); cv.rect(x + 2, y + 25, w - 4, 1, SLATE); cv.rect(x + 2, y + 26, w - 4, 1, WHITE);
        let over = (0..l.len()).find(|&k| in_rect(menu_row(r, k), app.mpos));
        for (k, (d, t)) in l.iter().enumerate() {
            let q = menu_row(r, k); let on = over.unwrap_or(m.sel) == k; if *d != Do::Asked { online::on_btn(q); }
            if on { cv.rect(q.0, q.1, q.2, 19, MAROON); } a.gtext(cv, x + 12, q.1 + 2, t, if *d == Do::Asked { GREY } else if on { PINK } else { MAROON });
        }
    }
}

impl App {
    pub fn open_global(&mut self) {
        let g = &mut self.social.global; g.again(); g.menu = None; g.blocking = None; g.from = 0;
        self.social.now = true; self.social.hold = None; self.ui.screen = Screen::Global;
    }
    /// A click on a name there.
    pub fn name_menu(&mut self, name: String, p: (i32, i32)) { self.social.global.menu = Some(Menu { name, at: (p.0 + 4, p.1 + 4), sel: 0 }); }
    fn menu_do(&mut self, d: Do, n: String) {
        if d == Do::Asked { return; } self.social.global.menu = None;
        if self.ui.busy.is_some() { return; }
        match d {
            Do::Invite => self.invite(n), Do::Chat => self.open_chat(&n, Back::Global), Do::Stats => self.open_stats(&n), Do::Block => self.social.global.blocking = Some(n),
            Do::Add => self.friend_act("Adding friend", "add", n), Do::Accept => self.answer(n, true), Do::Asked => {}
        }
    }
    fn block_done(&mut self, yes: bool) {
        if yes && self.ui.busy.is_some() { return; }
        if let Some(n) = self.social.global.blocking.take().filter(|_| yes) { self.social.global.reload = true; self.friend_act("Blocking", "block", n); }
    }
    /// A click while the menu or the Block box is up. A click beside the menu only closes it.
    fn global_box_click(&mut self, p: (i32, i32)) -> bool {
        if self.social.global.blocking.is_some() { if in_rect(BLOCK_OK, p) { self.block_done(true); } else if in_rect(BLOCK_NO, p) { self.block_done(false); } return true; }
        let Some(m) = &self.social.global.menu else { return false }; let (r, l) = menu_place(self, m); let n = m.name.clone();
        if let Some(k) = (0..l.len()).find(|&k| in_rect(menu_row(r, k), p)) { self.menu_do(l[k].0, n); } else if !in_rect(r, p) { self.social.global.menu = None; }
        true
    }
    /// Every click on this screen comes here first. True: it is used up.
    pub fn global_click(&mut self, p: (i32, i32)) -> bool {
        if self.ui.screen != Screen::Global { return false; } if self.global_box_click(p) { return true; }
        let App { atlas: a, social, .. } = self; let g = &mut social.global;
        if in_rect(TEXT, p) { g.ed.click(&|t| a.text_width(t), p.0 - 73); return true; }
        if g.here.len() > HERE_ROWS && in_rect(MORE, p) { g.from += HERE_ROWS - 1; if g.from >= g.here.len() { g.from = 0; } return true; }
        if in_rect(SHOWN_AS, p) { self.social.flip_hidden(); return true; }
        false
    }
    fn global_say(&mut self) {
        let c = self.ui.client.clone(); let g = &mut self.social.global; if g.sending.is_some() || g.missing || g.ed.text.trim().is_empty() { return; }
        let t = g.ed.take(); g.up = 0; let t2 = t.clone(); g.sending = Some((t, net::spawn(move || c.global_say(&t2))));
    }
    /// By messages: up (older) or down.
    pub fn global_scroll(&mut self, d: i32) {
        if self.social.global.boxed() { return; } let n = self.social.global.msgs.len(); let shown = |u: usize| view(self, u).len();
        let up = scrolled(self.social.global.up, n, d, &shown); let near = up + shown(up) + 10 >= n;
        let c = self.ui.client.clone(); let g = &mut self.social.global; g.up = up;
        if d > 0 && near && g.more && g.older.is_none() { if let Some(m) = g.msgs.first() { let id = m.id; g.older = Some(net::spawn(move || c.global_older(id))); } }
    }
    pub fn global_keys(&mut self, k: Key, shift: bool) {
        if self.social.global.blocking.is_some() { match k { Key::Enter => self.block_done(true), Key::Escape => self.block_done(false), _ => {} } return; }
        if let Some(m) = &self.social.global.menu {
            let l = menu_place(self, m).1; let (sel, n) = (m.sel.min(l.len() - 1), m.name.clone());
            match k {
                Key::Escape => self.social.global.menu = None, Key::Enter => self.menu_do(l[sel].0, n),
                Key::Up | Key::Down => self.social.global.menu.as_mut().unwrap().sel = (sel + if k == Key::Up { l.len() - 1 } else { 1 }) % l.len(), _ => {}
            }
            return;
        }
        let page = (view(self, self.social.global.up).len() as i32 - 1).max(1);
        match k {
            Key::Escape => { self.social.now(); self.ui.screen = Screen::Lobby; }
            Key::Enter => self.global_say(),
            Key::PageUp => self.global_scroll(page), Key::PageDown => self.global_scroll(-page), Key::Up => self.global_scroll(1), Key::Down => self.global_scroll(-1),
            k => self.social.global.ed.edit(k, shift)
        }
    }
    /// Once a frame: answers to what was sent or asked from the screen, and what has now been seen. `awake`: somebody is looking.
    pub fn global_tick(&mut self, awake: bool) {
        let here = self.mode == Mode::Online && self.ui.screen == Screen::Global; let g = &mut self.social.global;
        if let Some(r) = g.sending.as_ref().and_then(|s| got(&s.1)) {
            let t = g.sending.take().unwrap().0;
            match r {
                Ok(m) => { g.add(vec![m]); g.up = 0; }
                Err(e) => { g.ed.back(t); if here { self.ui.status = if e.starts_with("you cannot") || e.starts_with("too many") { format!("{}{}.", e[..1].to_uppercase(), &e[1..]) } else { format!("Message not sent: {e}") }; } }
            }
        }
        if let Some(r) = g.older.as_ref().and_then(got) { g.older = None; if let Ok(p) = r { g.more = p.more; g.add(p.msgs); } }
        if here && awake && g.loaded && self.ui.stats.is_empty() {
            let id = g.msgs.get((g.msgs.len() - g.up.min(g.msgs.len())).wrapping_sub(1)).map_or(0, |m| m.id).min(g.got);
            g.read = g.read.max(id); if g.up == 0 { g.unread = 0; }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn m(id: i64) -> GlobalLine { GlobalLine { id, who: "ann".into(), mine: false, text: String::new(), at: 0 } }
    fn n(ids: &[i64], gone: &[i64], unread: i64) -> Option<GlobalNews> { Some(GlobalNews { unread, msgs: ids.iter().map(|&i| m(i)).collect(), gone: gone.to_vec(), online: vec![], more: false }) }
    fn ids(g: &Global) -> Vec<i64> { g.msgs.iter().map(|m| m.id).collect() }
    #[test]
    fn answers_come_together() {
        let mut g = Global::default(); g.ask(true); assert!(g.take(n(&[1, 2], &[], 2))); assert!(g.loaded); assert_eq!((g.got, g.unread), (2, 2));
        g.add(vec![m(5)]); g.ask(true); assert!(g.take(n(&[3, 4, 5], &[], 0))); assert_eq!(ids(&g), [1, 2, 3, 4, 5], "one sent from here hides none and comes once");
        g.up = 2; g.ask(true); assert!(g.take(n(&[6], &[2, 5], 0))); assert_eq!((ids(&g), g.up), (vec![1, 3, 4, 6], 2), "the same message stays at the bottom");
        g.ask(true); g.again(); assert!(!g.take(n(&[7], &[], 0))); assert!(g.msgs.is_empty(), "an answer for the view before a block is dropped"); assert!(!g.missing);
        g.ask(true); assert!(g.take(None)); assert!(g.missing);
    }
    #[test]
    fn a_number_from_before_the_look_is_not_taken() {
        let mut g = Global::default(); g.ask(false); g.take(n(&[], &[], 3)); assert_eq!(g.unread, 3);
        g.ask(true); g.read = 9; g.unread = 0; g.take(n(&[9], &[], 1)); assert_eq!(g.unread, 0); assert!(g.owes()); g.ask(false); g.take(n(&[], &[], 0)); assert!(!g.owes());
    }
    #[test]
    fn scrolling_skips_nothing() {
        // long and short messages: 1 to 7 in view
        for n in [0usize, 1, 5, 40] { for d in [1, 3, 6, 50] {
            let shown = |u: usize| ((n - u.min(n)) * 7 % 7 + (n - u.min(n)) % 7 + 1).min(n - u.min(n)); let part = |u: usize| (n - u - shown(u), n - u);
            let mut u = 0; for _ in 0..200 { let v = scrolled(u, n, d, &shown); assert!(v >= u && part(v).1 >= part(u).0); u = v; } if n > 0 { assert_eq!(part(u).0, 0, "the first message is reached"); }
            for _ in 0..200 { let v = scrolled(u, n, -d, &shown); assert!(v <= u && part(v).0 <= part(u).1); u = v; } assert_eq!(u, 0);
        } }
    }
    #[test]
    fn long_words_break_and_names_leave_room() {
        let w = |t: &str| 10 * t.len() as i32; // 30 letters a line
        assert_eq!(wrap(&w, "hello there", 100), ["hello there"]); assert_eq!(wrap(&w, "hello there everybody", 100), ["hello there", "everybody"]);
        for t in ["x".repeat(75), format!("hi {} you", "y".repeat(61)), "a ".repeat(90)] { let l = wrap(&w, &t, 200); assert!(w(&l[0]) <= WIDTH - 200 && l.iter().all(|l| w(l) <= WIDTH), "{l:?}"); assert_eq!(l.concat().replace(' ', ""), t.replace(' ', "")); }
    }
    #[test]
    fn the_menu_fits_the_player() {
        let mut s = social::Social::default(); let f = |n: &str| net::Friend { name: n.into(), state: "online".into(), secs: 0, unread: 0, last_id: 0, last: String::new() };
        s.friends = vec![f("bob")]; s.incoming = vec!["cy".into()]; s.outgoing = vec!["dave".into()]; s.foes = vec![net::Foe { name: "fox".into(), map: String::new(), turn: 3, left: 0, unread: 0, last_id: 0, last: String::new() }];
        let e = |n: &str| entries(&s, "Me", n).into_iter().map(|e| e.0).collect::<Vec<_>>(); use Do::*;
        assert_eq!(e("me"), [Stats]); assert_eq!(e("eve"), [Invite, Add, Stats, Block]); assert_eq!(e("bob"), [Invite, Chat, Stats, Block]); assert_eq!(e("fox"), [Invite, Chat, Add, Stats, Block]);
        assert_eq!(e("cy"), [Invite, Accept, Stats, Block]); assert_eq!(e("dave"), [Invite, Asked, Stats, Block]);
    }
}
