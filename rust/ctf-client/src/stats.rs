//! Player stats and match history, opened by a click on a player's name; and matches that end without a last turn (Resign, Claim win).
//! The screens lie over the online screen they were opened from: `OnlineUi::stats` is a stack, Back takes the top one off.
use super::*;
use crate::net::{self, GameSummary, Match, Player};
use crate::online::{self, in_rect, Reply, Screen, MAROON, PINK};
use crate::social::{day, Back};

type R4 = (i32, i32, i32, i32);
const BLACK: u32 = 0xFF_00_00_00;
const BLUE: u32 = 0xFF_00_00_FF;
const DAY: i64 = 86400;
/// The server's time to move (its `stats::IDLE`).
const IDLE: i64 = 14 * DAY;
const ROWS_IN_VIEW: usize = 12;
pub const MY_STATS: R4 = (502, 53, 74, 15);
pub const RESIGN: R4 = (500, 372, 76, 15);
pub const CLAIM: R4 = (416, 372, 76, 15);
const BACK: R4 = (465, 375, 71, 44);

pub enum View {
    Player(Player),
    /// `you`: only the matches against the one who looks
    History { name: String, head: String, vs: bool, you: bool, list: Vec<Match>, more: bool, sel: usize, top: std::cell::Cell<usize> },
    Match(String, Match),
}
#[derive(Clone, PartialEq)]
enum Do { History, Chat, Invite, Add, Accept, Details, Toggle, Stats(String), Back }

// ---- names that can be clicked ----
struct Spot { r: R4, name: String, row: Option<usize> }
thread_local! { static NAMES: std::cell::RefCell<Vec<Spot>> = const { std::cell::RefCell::new(vec![]) }; }
/// A new screen or a box over the old one: the names drawn so far are out of reach.
pub fn no_names() { NAMES.with(|n| n.borrow_mut().clear()); }
/// `shown` stands at (x, y) and is the name of a player: a click on it opens their stats, and picks `row` of the list it is in.
pub fn name_at(app: &App, cv: &mut Canvas, x: i32, y: i32, shown: &str, name: &str, row: Option<usize>, col: u32) {
    let r = (x, y, app.atlas.text_width(shown), 16);
    if in_rect(r, app.mpos) { cv.rect(x, y + 14, r.2, 1, col); }
    NAMES.with(|n| n.borrow_mut().push(Spot { r, name: name.into(), row }));
}
fn hit(p: (i32, i32)) -> Option<(String, Option<usize>)> { NAMES.with(|n| n.borrow().iter().rev().find(|s| in_rect(s.r, p)).map(|s| (s.name.clone(), s.row))) }

/// `s` cut to `w` pixels.
pub fn fit(app: &App, s: &str, w: i32) -> String {
    if app.atlas.text_width(s) <= w { return s.into(); }
    let mut t = s.to_string(); while t.pop().is_some() { let c = format!("{t}.."); if app.atlas.text_width(&c) <= w { return c; } } t
}
fn pct(n: Option<i64>) -> String { n.map_or("-".into(), |n| format!("{n}%")) }
fn turns(m: &Match) -> i64 { net::board_turn(m.turn_no, false) }
/// "#12", for a match that was played with a scenario.
fn scen(m: &Match) -> Option<String> { online::about(&m.options, "scen").map(|n| format!("#{n}")) }
fn wl(won: bool) -> &'static str { if won { "WON" } else { "LOST" } }
/// How a match ended, in a sentence. `me`: the player whose history it is.
fn ending(m: &Match, me: &str) -> String {
    let (w, l) = if m.won { (me, m.foe.as_str()) } else { (m.foe.as_str(), me) };
    match m.how.as_str() { "resign" => format!("{l} resigned."), "idle" => format!("{l} did not move for 14 days."), _ => format!("{w} took the flag.") }
}
fn days(s: i64) -> String { format!("{s} day{}", if s == 1 { "" } else { "s" }) }

// ---- a match can be ended ----
/// Both have played, and the server knows about ending a match.
pub fn can_resign(g: &GameSummary) -> bool { g.id >= 0 && g.status == "active" && g.idle.is_some() && g.turn_no >= 2 + g.placement as i64 }
pub fn can_claim(g: &GameSummary) -> bool { can_resign(g) && !g.your_turn && g.idle.map_or(false, |s| s >= IDLE) }
/// The line under the list for a running match, longest wording first.
pub fn time_lines(g: &GameSummary, me: &str) -> Vec<String> {
    let (Some(idle), true) = (g.idle, can_resign(g)) else { return vec![] }; let foe = online::foe_of(g, me);
    if idle >= IDLE { return if g.your_turn { vec!["Your 14 days are over.  Move now.".into(), "Your 14 days are over.".into()] } else { vec![format!("{foe} has not moved for {}.", days(idle / DAY)), format!("No move for {}.", days(idle / DAY))] }; }
    let left = days((IDLE - idle + DAY - 1) / DAY);
    if g.your_turn { vec![format!("You have {left} left to move.")] } else { vec![format!("{foe} has {left} left to move."), format!("{left} left to move.")] }
}
/// Over without a last turn that could be looked at.
pub fn cut_short(g: &GameSummary) -> bool { g.status == "finished" && matches!(g.how.as_str(), "resign" | "idle") }
/// The box about such an end: title and lines.
pub fn end_text(g: &GameSummary, me: &str) -> (&'static str, Vec<String>) {
    let foe = online::foe_of(g, me); let l = |a: &[String]| a.to_vec();
    match (g.your_turn, g.how.as_str()) {
        (false, "resign") => ("You WON the game!", l(&[format!("{foe} has resigned.")])),
        (false, _) => ("You WON the game!", l(&[foe.clone(), "did not move for 14 days.".into()])),
        (true, "resign") => ("You LOST the game!", l(&["You resigned.".into()])),
        (true, _) => ("You LOST the game!", l(&["You did not move for 14 days, and".into(), format!("{foe} claimed the win.")])),
    }
}
pub fn ask_text(g: &GameSummary, claim: bool, me: &str) -> (&'static str, Vec<String>) {
    let foe = online::foe_of(g, me);
    if claim { ("Claim the win?", vec![foe.clone(), format!("has not moved for {}.", days(g.idle.unwrap_or(0) / DAY))]) } else { ("Resign?", vec!["It counts as a loss for you.".into(), format!("{foe} wins.")]) }
}

// ---- the screens ----
fn buttons(app: &App, v: &View) -> Vec<(R4, String, u8, Do)> {
    let mut l: Vec<(String, Do)> = vec![];
    match v {
        View::Player(p) => {
            if p.won + p.lost > 0 { l.push(("Match history".into(), Do::History)); }
            if !p.name.eq_ignore_ascii_case(&app.ui.name) {
                let s = &app.social; let has = |v: &[String]| v.iter().any(|n| n.eq_ignore_ascii_case(&p.name));
                if s.can_chat(&p.name) { l.push(("Chat".into(), Do::Chat)); }
                l.push(("Invite".into(), Do::Invite));
                if has(&s.incoming) { l.push(("Accept".into(), Do::Accept)); } else if s.loaded && !s.missing && !s.is_friend(&p.name) && !has(&s.outgoing) { l.push(("Add friend".into(), Do::Add)); }
            }
        }
        View::History { vs, you, list, .. } => { if !list.is_empty() { l.push(("Details".into(), Do::Details)); } if *vs { l.push((if *you { "Show all matches" } else { "Only against you" }.into(), Do::Toggle)); } }
        View::Match(_, m) => l.push((format!("Stats of {}", m.foe), Do::Stats(m.foe.clone()))),
    }
    let mut x = 104; let mut o = vec![];
    for (t, d) in l { let w = app.atlas.text_width(&t) + 28; o.push(((x, 390, w, 23), t, 0, d)); x += w + 10; }
    o.push((BACK, "Back".into(), 2, Do::Back)); o
}
fn pairs(app: &App, cv: &mut Canvas, r: R4, title: &str, rows: &[(String, String)]) {
    online::group_box(app, cv, r.0, r.1, r.2, r.3, &fit(app, title, r.2 - 12));
    for (k, (l, v)) in rows.iter().enumerate() { let y = r.1 + 29 + 18 * k as i32; app.atlas.gtext(cv, r.0 + 12, y, l, MAROON); app.atlas.gtext(cv, r.0 + r.2 - 14 - app.atlas.text_width(v), y, v, BLACK); }
}
fn draw_player(app: &App, cv: &mut Canvas, p: &Player) {
    let a = &app.atlas; let n = p.won + p.lost; let row = |l: &str, v: String| (l.to_string(), v);
    online::dialog_ex(app, cv, 90, 40, 460, 400, &format!("Player Stats: {}", p.name), (0, 1));
    a.gtext(cv, 104, 78, &format!("Playing since {}", day(p.since, true)), MAROON);
    pairs(app, cv, (104, 100, 210, 144), "Matches", &[row("Played", n.to_string()), row("Won", p.won.to_string()), row("Lost", p.lost.to_string()), row("Won in percent", pct((n > 0).then(|| (p.won * 100 + n / 2) / n.max(1)))),
        row("Win streak now", p.streak.to_string()), row("Best win streak", p.best.to_string())]);
    pairs(app, cv, (326, 100, 210, 144), "On the field", &[row("Opponents captured", p.captured.to_string()), row("Own people captured", p.taken.to_string()), row("People rescued", p.rescued.to_string()), row("Flags taken", p.flags.to_string()),
        row("Territory, average", pct(p.seen_avg)), row("Territory, best", pct(p.seen_best))]);
    let r: R4 = if let Some(y) = &p.you {
        pairs(app, cv, (104, 250, 210, 122), &format!("You against {}", p.name), &[row("You won", y.won.to_string()), row("You lost", y.lost.to_string()), row("You captured", y.captured.to_string()),
            (fit(app, &format!("{} captured", p.name), 140), y.taken.to_string()), row("Last match", format!("{}, {}", day(y.last, false), wl(y.last_won)))]);
        (326, 250, 210, 122)
    } else { (104, 250, 432, 122) };
    online::group_box(app, cv, r.0, r.1, r.2, r.3, "Latest matches"); let wide = r.2 > 300;
    for (k, m) in p.matches.iter().take(5).enumerate() {
        let y = r.1 + 29 + 18 * k as i32; let x = r.0 + 62; let foe = fit(app, &m.foe, if wide { 86 } else { 72 });
        a.gtext(cv, r.0 + 12, y, &day(m.ended, false), MAROON); a.gtext(cv, x, y, &foe, BLACK); name_at(app, cv, x, y, &foe, &m.foe, None, BLACK);
        if let Some(n) = scen(m) { if wide { a.gtext(cv, r.0 + 244, y, &format!("Scenario {n}"), BLACK); } else { a.gtext(cv, r.0 + 136, y, &n, BLACK); } }
        if wide { a.gtext(cv, r.0 + 154, y, &fit(app, &m.map.to_ascii_uppercase(), 88), BLACK); let t = turns(m); a.gtext(cv, r.0 + 332, y, &format!("{t} turn{}", if t == 1 { "" } else { "s" }), BLACK); }
        let t = wl(m.won); a.gtext(cv, r.0 + r.2 - 14 - a.text_width(t), y, t, BLACK);
    }
    if p.matches.is_empty() { a.gtext(cv, r.0 + 12, r.1 + 29, "No finished matches yet.", BLACK); }
}
fn draw_match(app: &App, cv: &mut Canvas, name: &str, m: &Match) {
    let a = &app.atlas; let (x, y) = (104, 100);
    online::dialog_ex(app, cv, 90, 40, 460, 400, &format!("{name} against {}", m.foe), (0, 1));
    let t = turns(m); let head = format!("{}, {}, {t} turn{}.", day(m.ended, true), m.map.to_ascii_uppercase(), if t == 1 { "" } else { "s" }); let all = format!("{head}  {}", ending(m, name));
    a.gtext(cv, x, 78, if a.text_width(&all) <= 432 { &all } else { &head }, MAROON);
    cv.rect(x, y, 432, 144, PINK); online::bevel(cv, x, y, 432, 144, false); cv.rect(x, y + 25, 430, 1, online::SLATE); cv.rect(x + 2, y + 26, 430, 1, online::WHITE);
    let cols = [x + 176, x + 304];
    for (cx, n) in cols.iter().zip([name, &m.foe]) { let s = fit(app, n, 120); a.gtext(cv, *cx, y + 6, &s, BLUE); name_at(app, cv, *cx, y + 6, &s, n, None, BLUE); }
    let [p, q] = &m.sides; let s = |v: i64| v.to_string();
    for (k, (l, v)) in [("Result", [wl(m.won).to_string(), wl(!m.won).to_string()]), ("Opponents captured", [s(p.captured), s(q.captured)]), ("Own people captured", [s(q.captured), s(p.captured)]), ("People rescued", [s(p.rescued), s(q.rescued)]),
        ("Flags taken", [s(p.flags), s(q.flags)]), ("Territory discovered", [pct(p.seen), pct(q.seen)])].iter().enumerate() {
        let ry = y + 33 + 18 * k as i32; a.gtext(cv, x + 12, ry, l, MAROON); for (cx, t) in cols.iter().zip(v) { a.gtext(cv, *cx, ry, t, BLACK); }
    }
    let red = if m.blue == name { &m.foe } else { name };
    let g = GameSummary { id: m.id, blue: m.blue.clone(), red: red.into(), map: m.map.clone(), turn_no: m.turn_no, your_turn: false, status: "finished".into(), placement: m.placement, options: m.options.clone(), invite: false, how: m.how.clone(), idle: None };
    online::rules_box(app, cv, (x, 252, 432, 114), &g, Some(&fit(app, &format!("{} played blue, {red} played red.", m.blue), 416)));
}
pub fn draw(app: &App, cv: &mut Canvas) {
    let Some(v) = app.ui.stats.last() else { return }; let a = &app.atlas; no_names();
    match v {
        View::Player(p) => draw_player(app, cv, p),
        View::Match(n, m) => draw_match(app, cv, n, m),
        View::History { name, head, you, list, sel, top, .. } => {
            online::dialog_ex(app, cv, 90, 40, 460, 400, &format!("Match History: {name}"), (0, 1));
            a.gtext(cv, 104, 78, &if *you { fit(app, &format!("{name}'s matches against you"), 432) } else { head.clone() }, MAROON);
            let rows: Vec<(Vec<String>, bool)> = list.iter().enumerate().map(|(k, m)| (vec![day(m.ended, true), fit(app, &m.foe, 92), fit(app, &m.map.to_ascii_uppercase(), 92), scen(m).unwrap_or("-".into()), turns(m).to_string(), wl(m.won).to_string()], k == *sel)).collect();
            let first = online::scrolled(top, *sel, ROWS_IN_VIEW).min(rows.len());
            online::list_box(app, cv, 104, 100, 432, 238, &[(8, "Date"), (98, "Opponent"), (196, "Map"), (290, "Scenario"), (350, "Turns"), (392, "Result")], &rows[first..], "No finished matches yet.");
            for (k, r) in rows.iter().enumerate().skip(first).take(ROWS_IN_VIEW) { name_at(app, cv, 202, 130 + 16 * (k - first) as i32, &r.0[1], &list[k].foe, Some(k), if r.1 { PINK } else { BLACK }); }
            if let Some(m) = list.get(*sel) { a.gtext(cv, 104, 345, &ending(m, name), MAROON); }
        }
    }
    let b = buttons(app, v); let l: Vec<_> = b.iter().map(|b| (b.0, b.1.as_str(), b.2)).collect(); online::draw_buttons(app, cv, &l);
}

impl App {
    pub fn open_stats(&mut self, name: &str) { let (c, n) = (self.ui.client.clone(), name.to_string()); self.start("Loading stats", move || c.player(&n), Reply::Player); }
    /// A click on a name. The row it stands in is picked too, so that the buttons below mean this player afterwards.
    pub fn name_click(&mut self, p: (i32, i32)) -> bool {
        let Some((name, row)) = hit(p) else { return false }; if self.ui.busy.is_some() { return true; }
        if self.ui.screen == Screen::Global && self.ui.stats.is_empty() { self.name_menu(name, p); return true; }
        if let Some(k) = row { if let Some(View::History { sel, .. }) = self.ui.stats.last_mut() { *sel = k; } else { match self.ui.screen { Screen::Lobby => self.ui.sel = k, Screen::Browse => self.ui.open_sel = k, Screen::Friends => self.social.sel = k, _ => {} } } }
        self.open_stats(&name); true
    }
    pub fn stats_click(&mut self, p: (i32, i32)) {
        if self.name_click(p) { return; } let Some(v) = self.ui.stats.last() else { return };
        if let Some(b) = buttons(self, v).into_iter().find(|b| in_rect(b.0, p)) { return self.stats_do(b.3); }
        if let View::History { list, sel, top, .. } = v { if in_rect((108, 130, 424, ROWS_IN_VIEW as i32 * 16), p) {
            let k = ((p.1 - 130) / 16) as usize + online::scrolled(top, *sel, ROWS_IN_VIEW); let same = k == *sel;
            if k < list.len() { if same { self.stats_do(Do::Details) } else { self.stats_pick(k as i32 - *sel as i32) } }
        } }
    }
    pub fn stats_keys(&mut self, keys: &[Key]) {
        for &k in keys {
            let n = ROWS_IN_VIEW as i32 - 1;
            match k {
                Key::Escape => self.stats_do(Do::Back),
                Key::Up => self.stats_pick(-1), Key::Down => self.stats_pick(1), Key::PageUp => self.stats_pick(-n), Key::PageDown => self.stats_pick(n), Key::End => self.stats_pick(i32::MAX / 2),
                Key::Enter | Key::NumPadEnter => { let d = self.ui.stats.last().and_then(|v| buttons(self, v).into_iter().next()).map(|b| b.3); if let Some(d) = d { self.stats_do(d) } }
                _ => {}
            }
            if self.ui.stats.is_empty() { return; }
        }
    }
    /// Another row of the history; the older ones come from the server when the end is near.
    fn stats_pick(&mut self, d: i32) {
        let busy = self.ui.busy.is_some(); let c = self.ui.client.clone(); let Some(View::History { name, you, list, more, sel, .. }) = self.ui.stats.last_mut() else { return };
        *sel = (*sel as i32 + d).clamp(0, (list.len() as i32 - 1).max(0)) as usize;
        if *more && !busy && *sel + 1 == list.len() { let (n, y, b) = (name.clone(), *you, list.last().map_or(0, |m| m.id)); self.start("Loading matches", move || c.matches(&n, y, b), move |l| Reply::Matches(y, b, l)); }
    }
    /// An answer from the server for the history on the screen: a page more (`before` > 0), or the other choice of matches.
    pub fn took_matches(&mut self, y: bool, before: i64, l: net::Matches) {
        self.ui.status.clear(); let Some(View::History { you, list, more, sel, top, .. }) = self.ui.stats.last_mut() else { return };
        if before == 0 { *you = y; *list = l.matches; *sel = 0; top.set(0); } else if *you == y && list.last().map(|m| m.id) == Some(before) { list.extend(l.matches); } else { return; }
        *more = l.more;
    }
    pub fn took_player(&mut self, p: Player) { self.ui.status.clear(); self.social.now(); if self.ui.stats.len() > 20 { self.ui.stats.remove(0); } self.ui.stats.push(View::Player(p)); }
    fn stats_do(&mut self, d: Do) {
        if self.ui.busy.is_some() && d != Do::Back { return; }
        if d == Do::Back { self.ui.stats.pop(); return; }
        let Some(v) = self.ui.stats.last() else { return };
        match (d, v) {
            (Do::History, View::Player(p)) => { let head = format!("{} won {} and lost {}.", p.name, p.won, p.lost); let h = View::History { name: p.name.clone(), head, vs: p.you.is_some(), you: false, list: p.matches.clone(), more: p.more, sel: 0, top: Default::default() }; self.ui.stats.push(h); }
            (Do::Details, View::History { name, list, sel, .. }) => if let Some(m) = list.get(*sel) { let m = View::Match(name.clone(), m.clone()); self.ui.stats.push(m); },
            (Do::Toggle, View::History { name, you, .. }) => { let (c, n, y) = (self.ui.client.clone(), name.clone(), !*you); self.start("Loading matches", move || c.matches(&n, y, 0), move |l| Reply::Matches(y, 0, l)); }
            (Do::Stats(n), _) => self.open_stats(&n),
            (Do::Add, View::Player(p)) => { let n = p.name.clone(); self.friend_act("Adding friend", "add", n); }
            (Do::Accept, View::Player(p)) => { let n = p.name.clone(); self.answer(n, true); }
            (Do::Chat, View::Player(p)) => {
                let n = p.name.clone(); self.ui.stats.clear(); self.ui.invite_ask = None;
                if self.ui.screen == Screen::Chat && self.social.chat.as_ref().map_or(false, |c| c.with == n) { return; }
                let b = match self.ui.screen { Screen::Friends => Back::Friends, Screen::Global => Back::Global, _ => Back::Lobby }; self.open_chat(&n, b);
            }
            (Do::Invite, View::Player(p)) => { let n = p.name.clone(); self.ui.stats.clear(); self.ui.invite_ask = None; self.invite(n); }
            _ => {}
        }
    }

    // ---- Resign, Claim win, and the boxes about them ----
    /// The answer to "Resign?" or "Claim the win?".
    pub fn end_match(&mut self, yes: bool) {
        let Some((g, claim)) = self.ui.end_ask.take() else { return }; if !yes { return; }
        let c = self.ui.client.clone(); let (what, how) = if claim { ("Claiming the win", "claim") } else { ("Resigning", "resign") };
        self.start(what, move || c.end_game(g.id, how), Reply::Ended);
    }
    pub fn match_ended(&mut self, g: GameSummary) {
        self.ui.status.clear(); crate::keep::forget(g.id);
        if matches!(self.ui.unsent, Some((online::Online::Game { id }, ..)) if id == g.id) { self.ui.unsent = None; }
        // the one who resigned knows; a claimed win gets its box from the list
        if g.your_turn { self.end_seen(g.id); }
        self.refresh_games();
    }
    /// A match in the list that ended without a last turn is told once.
    pub fn tell_ends(&mut self) { if self.ui.over_box.is_none() { self.ui.over_box = self.ui.games.iter().find(|g| cut_short(g) && self.ui.again_row != Some(g.id)).cloned(); } }
    pub fn over_done(&mut self, again: bool) {
        let Some(g) = self.ui.over_box.take() else { return }; self.end_seen(g.id);
        if again { self.ui.again_row = Some(g.id); if let Some(k) = self.ui.games.iter().position(|x| x.id == g.id) { self.ui.sel = k; self.rematch_picked(); } }
        else { self.ui.games.retain(|x| x.id != g.id); self.ui.sel = self.ui.sel.min(self.ui.games.len().saturating_sub(1)); self.tell_ends(); }
    }
}

/// `CTF_STATTEST=1` with a private server in CTF_SERVER, its database in CTF_DB: three players play, resign, claim a win and look at every screen, all by clicks.
pub fn stat_test(app: &mut App) {
    assert!(app.ui.client.base.starts_with("http://127.0.0.1"), "private server only");
    fn wait(app: &mut App) { for _ in 0..800 { if app.ui.busy.is_none() { return; } std::thread::sleep(std::time::Duration::from_millis(10)); app.online_poll(); } panic!("no answer"); }
    fn login(app: &mut App, name: &str) {
        app.ui.client.token = None; app.title = None; app.tmenu = None; app.popup = None; app.online = None; app.actions.clear(); app.mode = Mode::Online; app.ui.stats.clear(); app.ui.over_box = None; app.ui.games.clear(); app.ui.notice = None; app.ui.status.clear();
        app.ui.name = name.into(); app.ui.password = "abcdefgh12".into(); app.do_auth(); for _ in 0..3 { wait(app); } assert!(app.ui.client.token.is_some(), "{}", app.ui.status); app.ui.screen = Screen::Lobby;
    }
    fn pic(app: &mut App, n: &str) { let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H }; crate::draw(app, &mut cv, crate::Filter::Off, false); let mut b = format!("P6 {W} {H} 255\n").into_bytes(); for p in &cv.buf { b.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]); } let _ = std::fs::write(format!("{}/{n}.ppm", crate::home_dir()), b); }
    fn click(app: &mut App, r: R4) { app.online_click(r.0 + r.2 / 2, r.1 + r.3 / 2); for _ in 0..3 { wait(app); } }
    fn name(app: &mut App, n: &str) { pic(app, "tmp"); let r = NAMES.with(|v| v.borrow().iter().find(|s| s.name == n).map(|s| s.r)).unwrap_or_else(|| panic!("{n} is not on the screen")); click(app, r); assert!(matches!(app.ui.stats.last(), Some(View::Player(p)) if p.name == n), "{n}: {}", app.ui.status); }
    fn press(app: &mut App, t: &str) { let r = buttons(app, app.ui.stats.last().expect("no stats screen")).into_iter().find(|b| b.1 == t).unwrap_or_else(|| panic!("no button {t}")).0; click(app, r); }
    fn has(app: &App, t: &str) -> bool { buttons(app, app.ui.stats.last().unwrap()).iter().any(|b| b.1 == t) }
    fn sql(q: &str) { let s = std::process::Command::new("python3").args(["-c", "import sqlite3,sys; c=sqlite3.connect(sys.argv[1],timeout=9); c.execute(sys.argv[2]); c.commit()", &std::env::var("CTF_DB").unwrap(), q]).status().unwrap(); assert!(s.success()); }
    let ask = online::box_geometry(2, 2).4; let one = |n| online::box_geometry(n, 2).4[0];
    // as the end panel counts it (eog_show)
    let uncovered = |app: &App| { let s = app.side(); let c0 = if s == 1 { 1 } else { 100 }; (10000 - (c0..c0 + 98).flat_map(|c| (1..99).map(move |r| (c * ROWS + r) as usize)).filter(|&k| !app.explored[s][k]).count() as i64) / 100 };
    // a match in which both have played; Alice is to move. What both have uncovered.
    let map = std::env::var("CTF_STATMAP").unwrap_or("BADLAND1.MAP".into());
    let begin = |app: &mut App, foe: &str| {
        login(app, "Alice"); let t = load_terrain(&app.dir, &map).unwrap();
        app.play_draft(crate::keep::Draft { opp: foe.into(), map: map.clone(), seed: 9, options: Options::default().encode(), terrain: t, ..Default::default() }); let a = uncovered(app); app.end_turn(); for _ in 0..3 { wait(app); } assert!(app.ui.notice.is_none() && app.ui.unsent.is_none(), "{:?} {}", app.ui.notice, app.ui.status);
        login(app, foe); if app.ui.over_box.is_some() { app.over_done(false); } // (resigned on another computer)
        app.ui.sel = app.ui.games.iter().position(|g| g.invite).expect("no invitation"); app.online_keys(&[Key::Enter], false); wait(app); assert!(app.ui.invite_ask.is_some(), "{}", app.ui.status); pic(app, "invite");
        name(app, "Alice"); press(app, "Back"); assert!(app.ui.invite_ask.is_some());
        app.ask_key(Key::Enter); wait(app); assert!(app.mode == Mode::Playback && app.popup.as_ref().map_or(false, |p| p.0 == "Playback Mode empty"), "{:?}", app.popup); app.mode = Mode::Play; app.popup = None; let b = uncovered(app); app.end_turn(); for _ in 0..3 { wait(app); } app.mode = Mode::Online; (a, b)
    };
    login(app, "Bob"); login(app, "Carol");
    // nobody has finished anything; the first turn alone cannot be resigned
    click(app, MY_STATS); pic(app, "none"); assert!(!has(app, "Match history") && !has(app, "Invite")); press(app, "Back"); assert!(app.ui.stats.is_empty());
    let seen = begin(app, "Bob"); login(app, "Alice"); pic(app, "lobby"); assert!(can_resign(&app.ui.games[0]) && !can_claim(&app.ui.games[0]));
    // Resign: NO keeps the match, OK ends it; it leaves the list without a box
    click(app, RESIGN); assert!(app.ui.end_ask.is_some()); pic(app, "ask"); click(app, ask[1]); assert!(app.ui.end_ask.is_none() && app.ui.games[0].status == "active");
    click(app, RESIGN); click(app, ask[0]); assert!(app.ui.games.is_empty() && app.ui.over_box.is_none(), "{}", app.ui.status);
    login(app, "Bob"); assert!(app.ui.over_box.is_some(), "Bob is not told"); pic(app, "won"); click(app, one(1)); assert!(app.ui.over_box.is_none() && app.ui.games.is_empty()); app.refresh_games(); wait(app); assert!(app.ui.over_box.is_none() && app.ui.games.is_empty(), "told twice");
    let m = app.ui.client.player("Alice").unwrap().matches[0].clone(); assert_eq!((m.sides[0].seen, m.sides[1].seen), (Some(seen.0), Some(seen.1)), "territory"); assert!(seen.0 > 0);
    println!("STATTEST resign ok, uncovered {seen:?}");
    // Claim win: only after 14 days
    begin(app, "Bob"); app.refresh_games(); wait(app); pic(app, "left"); assert!(!can_claim(&app.ui.games[0]));
    sql("UPDATE games SET moved_at=moved_at-86400*15 WHERE status='active'"); app.refresh_games(); wait(app); assert!(can_claim(&app.ui.games[0])); pic(app, "claim");
    click(app, CLAIM); pic(app, "claimask"); click(app, ask[0]); assert!(app.ui.over_box.is_some(), "{}", app.ui.status); pic(app, "claimed"); click(app, one(2)); assert!(app.ui.games.is_empty());
    login(app, "Alice"); assert!(app.ui.over_box.as_ref().map_or(false, |g| g.your_turn)); pic(app, "idle");
    // Rematch in that box
    app.over_done(true); for _ in 0..4 { wait(app); } for _ in 0..3 { wait(app); } assert!(app.online.is_none() && app.ui.unsent.is_none() && app.ui.again_sent.as_ref().map_or(false, |a| a.1 == "Bob") && app.ui.games.get(app.ui.sel).map_or(false, |g| g.red == "Bob" && !g.your_turn && g.turn_no == 1), "no rematch: {} {:?}", app.ui.status, app.ui.notice); pic(app, "again");
    sql("DELETE FROM turns WHERE game_id=(SELECT MAX(id) FROM games)"); sql("DELETE FROM games WHERE id=(SELECT MAX(id) FROM games)"); app.ui.again_sent = None; app.refresh_games(); wait(app);
    println!("STATTEST claim ok");
    // the opponent resigns while a turn is being played: with the turn sent, and with a move on its way
    for k in 0..2 {
        begin(app, "Bob"); let mut bob = app.ui.client.clone(); bob.token = app.ui.client.token.clone(); login(app, "Alice"); let id = app.ui.games[0].id;
        app.online_keys(&[Key::Enter], false); wait(app); app.popup = None; app.playback_cancel(); app.mode = Mode::Play; app.popup = None; assert!(matches!(app.online, Some(online::Online::Game { .. })), "{}", app.ui.status);
        bob.end_game(id, "resign").unwrap();
        if k == 0 { app.end_turn(); for _ in 0..4 { wait(app); } }
        else {
            let who = app.mine().find(|&i| app.g.persons[i].status == Status::Free).unwrap(); app.sel = who; let s = app.g.persons[who].stance; app.set_stance(if s == 3 { 2 } else { 3 }); assert!(!app.actions.is_empty());
            for _ in 0..300 { if app.mode != Mode::Play { break; } app.keep_tick(); std::thread::sleep(std::time::Duration::from_millis(10)); } for _ in 0..3 { wait(app); }
        }
        assert!(app.mode == Mode::Online && app.ui.unsent.is_none() && app.online.is_none() && app.ui.over_box.as_ref().map_or(false, |g| g.id == id && !g.your_turn), "way {k}: {:?} {}", app.ui.notice, app.ui.status); pic(app, "midturn"); app.over_done(false); app.online_keys(&[Key::Escape], false); assert!(app.title.is_some(), "way {k}: the old board is still there");
    }
    println!("STATTEST resigned during a turn ok");
    // the screens; Bob lost two and won two against Alice
    begin(app, "Carol"); for _ in 0..200 { let _ = app.social_tick(true); if app.social.loaded { break; } std::thread::sleep(std::time::Duration::from_millis(20)); } assert!(app.social.loaded, "no friends list");
    app.refresh_games(); wait(app); assert!(app.ui.games.len() == 1); name(app, "Alice"); pic(app, "stranger"); assert!(app.ui.sel == 0 && has(app, "Invite") && has(app, "Add friend"));
    press(app, "Add friend"); app.social.now(); for _ in 0..200 { let _ = app.social_tick(true); wait(app); if !app.social.outgoing.is_empty() { break; } std::thread::sleep(std::time::Duration::from_millis(20)); } assert!(!app.social.outgoing.is_empty()); assert!(!has(app, "Add friend"));
    press(app, "Match history"); pic(app, "history"); assert!(matches!(app.ui.stats.last(), Some(View::History { list, vs: false, .. }) if list.len() == 4));
    let mut top = 0; for _ in 0..3 { app.online_keys(&[Key::Down], false); wait(app); if let Some(View::History { sel, .. }) = app.ui.stats.last() { top = *sel; } } assert_eq!(top, 3);
    press(app, "Details"); pic(app, "match"); press(app, "Stats of Bob"); pic(app, "bob"); assert_eq!(app.ui.stats.len(), 4);
    for left in (0..4).rev() { press(app, "Back"); assert_eq!(app.ui.stats.len(), left); }
    login(app, "Alice"); name(app, "Alice"); assert!(!has(app, "Invite") && !has(app, "Chat")); pic(app, "me"); press(app, "Match history"); assert!(matches!(app.ui.stats.last(), Some(View::History { vs: false, .. }))); name(app, "Bob");
    pic(app, "against"); let Some(View::Player(p)) = app.ui.stats.last() else { panic!() }; let y = p.you.as_ref().expect("no numbers against each other"); assert_eq!((y.won, y.lost, p.won, p.lost), (2, 2, 2, 2));
    press(app, "Match history"); press(app, "Only against you"); pic(app, "onlyyou"); assert!(matches!(app.ui.stats.last(), Some(View::History { you: true, list, .. }) if list.len() == 4)); press(app, "Show all matches"); assert!(matches!(app.ui.stats.last(), Some(View::History { you: false, .. })));
    app.online_keys(&[Key::Escape], false); assert!(matches!(app.ui.stats.last(), Some(View::Player(_)))); app.ui.stats.clear();
    // a friend request, the friends list, the chat
    app.ui.screen = Screen::Friends; app.social.now(); for _ in 0..200 { let _ = app.social_tick(true); wait(app); if !app.social.incoming.is_empty() { break; } std::thread::sleep(std::time::Duration::from_millis(20)); }
    pic(app, "request"); name(app, "Carol"); assert!(has(app, "Accept")); press(app, "Accept"); for _ in 0..200 { let _ = app.social_tick(true); wait(app); if app.social.is_friend("Carol") { break; } std::thread::sleep(std::time::Duration::from_millis(20)); } assert!(app.social.is_friend("Carol")); press(app, "Back");
    pic(app, "friends"); name(app, "Carol"); press(app, "Chat"); assert!(app.ui.screen == Screen::Chat && app.ui.stats.is_empty()); pic(app, "chat"); name(app, "Carol"); press(app, "Back"); assert!(app.ui.screen == Screen::Chat);
    name(app, "Carol"); press(app, "Invite"); assert!(app.ui.stats.is_empty() && app.ui.screen == Screen::NewGame, "{:?}", app.ui.notice);
    println!("STATTEST screens ok");
}

#[cfg(test)]
mod tests {
    use super::*;
    fn g(turn_no: i64, your_turn: bool, idle: Option<i64>, status: &str, how: &str) -> GameSummary { GameSummary { id: 7, blue: "Ann".into(), red: "Bob".into(), map: "M.MAP".into(), turn_no, your_turn, status: status.into(), placement: false, options: String::new(), invite: false, how: how.into(), idle } }
    #[test]
    fn when_a_match_can_be_ended() {
        let on = |t, y, i| { let g = g(t, y, i, "active", ""); (can_resign(&g), can_claim(&g)) };
        assert_eq!(on(1, true, Some(0)), (false, false)); assert_eq!(on(2, true, Some(0)), (true, false));
        assert_eq!(on(2, false, Some(IDLE - 1)), (true, false)); assert_eq!(on(2, false, Some(IDLE)), (true, true)); assert_eq!(on(2, true, Some(IDLE)), (true, false));
        assert_eq!(on(2, false, None), (false, false)); // (a server that does not know it)
        assert!(!can_resign(&GameSummary { placement: true, ..g(2, true, Some(0), "active", "") }));
        assert!(!can_resign(&g(9, true, Some(0), "finished", "flag")));
    }
    #[test]
    fn days_left() {
        let t = |y, i| time_lines(&g(5, y, Some(i), "active", ""), "ann")[0].clone();
        assert_eq!(t(true, 0), "You have 14 days left to move."); assert_eq!(t(true, 1), "You have 14 days left to move."); assert_eq!(t(true, IDLE - 5), "You have 1 day left to move.");
        assert_eq!(t(false, 3 * DAY), "Bob has 11 days left to move."); assert_eq!(t(false, IDLE + DAY), "Bob has not moved for 15 days."); assert_eq!(t(true, IDLE), "Your 14 days are over.  Move now.");
    }
    #[test]
    fn who_is_told_what() {
        let t = |y, h| end_text(&g(5, y, None, "finished", h), "Ann"); assert_eq!(t(false, "resign"), ("You WON the game!", vec!["Bob has resigned.".into()])); assert_eq!(t(true, "idle").0, "You LOST the game!");
        assert!(cut_short(&g(5, true, None, "finished", "idle")) && !cut_short(&g(5, true, None, "finished", "flag")) && !cut_short(&g(5, true, None, "finished", "")));
    }
}
