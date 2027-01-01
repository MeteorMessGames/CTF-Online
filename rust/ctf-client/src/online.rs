//! Online play screens and glue: login, lobby, new game, opening the opponent's turn, sending your own.
//! The server only stores turn files (the same bytes the original game writes).

use super::*;
use crate::net::{self, Client, GameSummary};
use std::sync::mpsc::Receiver;

#[derive(PartialEq, Clone, Copy)]
pub enum Screen { Login, Lobby, NewGame, Browse, Combos, Friends, Chat, Bots, Global }

/// The server's scenarios, kept for a game folder that has none.
fn scens_path() -> String { format!("{}/.config/ctf-remake-scenarios.dat", crate::home_dir()) }
pub enum Reply {
    Token(String),
    Games(Vec<GameSummary>),
    Opened(GameSummary, net::GameData),
    Created(i64),
    Open(Vec<GameSummary>),
    Joined(GameSummary),
    Cancelled,
    Sent(GameSummary),
    Declined,
    Bots(Vec<net::BotInfo>),
    /// a finished game to be played again, and a game whose map is wanted
    Again(GameSummary, net::GameData),
    Map(GameSummary, net::GameData),
    /// stats.rs: a player, matches (only against you, before which one), a match resigned or claimed
    Player(net::Player),
    Matches(bool, i64, net::Matches),
    Ended(GameSummary),
    Roster(net::Roster),
}

/// An online game that has just ended on the board: won here, or lost and looked at from the list.
#[derive(Clone)]
pub struct Ended { pub id: i64, pub lost: bool }

/// Which online game the board on screen belongs to.
#[derive(Clone, PartialEq)]
pub enum Online {
    /// an existing game: ending the turn submits to it
    Game { id: i64 },
    /// a game this player is starting: ending the first turn creates it on the server
    New { opponent: String, placement: bool, options: String, terrain: Vec<u8> },
}

pub struct OnlineUi {
    /// the login screen was opened at start-up over the title picture: leaving it goes back to the title
    pub to_title: bool,
    /// the list that came up by itself at the start: without a connection the title comes back
    pub opening: bool,
    /// "Log out?" is up
    pub out_ask: bool,
    pub client: Client,
    pub screen: Screen,
    /// "Rematch?": the finished game it is about
    pub again_ask: Option<GameSummary>,
    /// Rematch was pressed on the board: it begins as soon as the list is there
    pub again_id: Option<i64>,
    /// the rematch on its way to this player; once the server has it: its game, the player, and whether the list still has to pick it
    pub again_to: Option<String>,
    pub again_sent: Option<(i64, String, bool)>,
    /// that game stays in the list until its rematch has begun
    pub again_row: Option<i64>,
    /// stats.rs: the stats screens over this one, "Resign?" (false) or "Claim the win?" (true), and the box about a match that ended without a last turn
    pub stats: Vec<crate::stats::View>, pub end_ask: Option<(GameSummary, bool)>, pub over_box: Option<GameSummary>,
    /// the maps of the game folder, and whether the map of `invite_ask` is not among them
    pub have: Vec<String>, pub ask_new: bool,
    /// the terrain of the map shown by New Game > View (None: no preview open)
    pub prev: Option<Vec<u8>>,
    pub name: String,
    pub password: String,
    pub field: usize,
    pub games: Vec<GameSummary>,
    pub sel: usize,
    pub opp: String,
    /// New game: an open game anyone can join (true) or an invitation to the player named in `opp`
    pub open: bool,
    /// open games from other players (Browse screen)
    pub open_games: Vec<GameSummary>,
    pub open_sel: usize,
    /// the FlagBots window (bots.rs)
    pub bots: Vec<net::BotInfo>, pub bot_sel: usize,
    pub placement: bool,
    /// scenario of a new online game (0 = none: 13 people a side with rolled skills), and what it was when the picker opened (None: closed)
    pub scen: usize,
    pub scen_ask: Option<usize>,
    /// the list of maps under the Map button: the row marked in it
    pub map_drop: Option<usize>, pub map_top: usize,
    /// the number being typed in the picker (None: the field shows the scenario in view)
    scen_typed: Option<String>,
    /// a finished turn the server has not taken yet, kept to be sent again
    pub unsent: Option<(Online, Vec<u8>, net::Proof)>,
    /// the new game whose opening turn is on the board or waits to be sent (see keep.rs)
    pub draft: Option<crate::keep::Draft>,
    /// an invitation just opened: its rules are shown before it is accepted
    pub invite_ask: Option<(GameSummary, net::GameData)>,
    scens: std::cell::OnceCell<Vec<ctf_rules::scenario::Scenario>>,
    /// shareware folder only: play under the shareware rules (true, the default) or the full game's
    pub sw_rules: bool,
    /// options for a new online game (F4..F8 on the New game screen; applied to both sides alike)
    pub opts: Options,
    /// the options as they were when the Combinations screen opened (Cancel puts them back)
    pub opts_backup: Options,
    pub map: String,
    pub status: String,
    pub busy: Option<(&'static str, Receiver<Result<Reply, String>>)>,
    pub back: Mode,
    /// the screen that New Online Game was opened from: Cancel goes back there
    pub new_from: Screen,
    /// the opponent of the online match on the board
    pub foe: String,
    /// first row of the list in view
    top: std::cell::Cell<usize>,
    /// a sentence for the lobby that stays until its box is closed
    pub notice: Option<String>,
    /// the title picture, drawn behind every online screen
    pub bg: Option<Vec<u32>>,
}

fn cfg_path() -> String { format!("{}/.config/ctf-remake-online.txt", crate::home_dir()) }

impl OnlineUi {
    /// A status that needs the player's eye (a failure or a refusal); plain progress and counts are not shown.
    /// New game: the FlagBot that was picked in its window.
    pub fn bot(&self) -> Option<&'static crate::bots::Bot> { if !self.open && self.new_from == Screen::Bots { crate::bots::find(&self.opp) } else { None } }
    pub fn alert(&self) -> Option<&str> {
        if self.busy.is_none() { if let Some(n) = &self.notice { return Some(n); } }
        let t = self.status.as_str();
        let quiet = t.is_empty() || t.ends_with("...") || t.starts_with("Logged in") || t.contains("game(s)") || t.starts_with("No games yet") || t.starts_with("No open games") || t.contains("open game(s)") || t.starts_with("Open game") || t.starts_with("Joined game") || t.starts_with("Turn sent");
        if quiet || self.busy.is_some() { None } else { Some(t) }
    }
    /// User name and login token are remembered in ~/.config/ctf-remake-online.txt (never the password).
    pub fn load() -> OnlineUi {
        let (mut server, mut name, mut token) = (std::env::var("CTF_SERVER").unwrap_or_default(), String::new(), None);
        if let Ok(t) = std::fs::read_to_string(cfg_path()) {
            for l in t.lines() {
                if let Some((k, v)) = l.split_once('=') {
                    match k.trim() { "link" if server.is_empty() => server = crate::addrseal::open(v).unwrap_or_default(), "server" if server.is_empty() => server = v.trim().to_string(), "name" => name = v.trim().to_string(), "token" => token = Some(v.trim().to_string()), _ => {} }
                }
            }
        }
        if server.is_empty() {
            // flag.dat next to the program holds the sealed address; a plain server.txt still works (shipped separately from the code) for builds without a key
            if let Some(t) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("flag.dat"))).and_then(|p| std::fs::read_to_string(p).ok()) { server = crate::addrseal::open(&t).unwrap_or_default(); }
        }
        if server.is_empty() {
            if let Some(t) = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("server.txt"))).and_then(|p| std::fs::read_to_string(p).ok()) { server = t.trim().to_string(); }
        }
        let legacy = crate::addrseal::available() && std::fs::read_to_string(cfg_path()).map_or(false, |t| t.lines().any(|l| l.trim_start().starts_with("server=")));
        let mut client = Client::new(&server);
        client.token = token.filter(|t| !t.is_empty());
        let screen = if client.token.is_some() { Screen::Lobby } else { Screen::Login };
        let ui = OnlineUi { map_drop: None, map_top: 0, again_ask: None, again_id: None, again_to: None, again_sent: None, again_row: None, stats: vec![], end_ask: None, over_box: None, have: vec![], ask_new: false, prev: None, to_title: false, opening: false, out_ask: false, client, screen, name, password: String::new(), field: 0, games: vec![], sel: 0, opp: String::new(), open: false, open_games: vec![], open_sel: 0, bots: vec![], bot_sel: 0, placement: false, scen: 0, scen_ask: None, scen_typed: None, unsent: None, draft: None, invite_ask: None, scens: Default::default(), sw_rules: true, opts: Options::default(), opts_backup: Options::default(), map: "BADLAND1.MAP".into(), status: String::new(), busy: None, back: Mode::Pass, new_from: Screen::Lobby, foe: String::new(), top: Default::default(), notice: None, bg: None };
        if legacy && !ui.client.base.is_empty() { ui.save_cfg(); }
        ui
    }
    /// The opening turn of a new game is played and waits to be sent.
    fn locked(&self) -> bool { matches!(self.unsent, Some((Online::New { .. }, ..))) }
    pub fn logged_out(&mut self) { self.stats.clear(); self.end_ask = None; self.over_box = None; self.client.token = None; self.save_cfg(); self.screen = Screen::Login; }
    fn save_cfg(&self) {
        let _ = std::fs::create_dir_all(format!("{}/.config", crate::home_dir()));
        let _ = std::fs::write(cfg_path(), { let srv = if crate::addrseal::available() { format!("link={}", crate::addrseal::seal(&self.client.base).unwrap_or_default()) } else { format!("server={}", self.client.base) };
            format!("{srv}\nname={}\ntoken={}\n", self.name, self.client.token.clone().unwrap_or_default()) });
    }
}

/// Character typed by a key (shift gives capitals and the common symbols).
pub fn typed(k: Key, shift: bool) -> Option<char> {
    let i = k as usize;
    if (Key::A as usize..=Key::Z as usize).contains(&i) {
        let c = (b'a' + (i - Key::A as usize) as u8) as char;
        return Some(if shift { c.to_ascii_uppercase() } else { c });
    }
    if (Key::Key0 as usize..=Key::Key9 as usize).contains(&i) {
        let d = i - Key::Key0 as usize;
        return if shift { "!@#$%^&*(".chars().nth(d.wrapping_sub(1)).or(Some(')')) } else { char::from_digit(d as u32, 10) };
    }
    Some(match (k, shift) {
        (Key::Period, _) => '.', (Key::Comma, _) => ',', (Key::Slash, false) => '/', (Key::Slash, true) => '?',
        (Key::Minus, false) => '-', (Key::Minus, true) => '_', (Key::Equal, false) => '=', (Key::Equal, true) => '+',
        (Key::Semicolon, false) => ';', (Key::Semicolon, true) => ':', (Key::Space, _) => ' ',
        _ => return None,
    })
}

impl App {
    fn ou(&mut self) -> &mut OnlineUi { &mut self.ui }

    pub fn enter_online(&mut self) {
        self.ui.back = std::mem::replace(&mut self.mode, Mode::Online); self.ui.stats.clear();
        if self.ui.bg.is_none() { self.ui.bg = load_title(&self.dir); }
    }
    /// Play on the turn banner: the waiting turn of game `id`, by way of the online list.
    pub fn play_turn(&mut self, id: i64) {
        self.picker = None; self.menu = None; self.title = None; self.tmenu = None;
        if self.mode != Mode::Online { self.enter_online(); }
        self.ui.stats.clear(); self.ui.end_ask = None; self.ui.screen = Screen::Lobby;
        if self.ui.busy.is_some() { return; }
        self.fetch_turn(id);
    }
    fn fetch_turn(&mut self, id: i64) { let c = self.ui.client.clone(); self.start("Fetching turn", move || c.get_game(id), |(s, d)| Reply::Opened(s, d)); }

    /// Online games from the menu; over the title picture, leaving leads back to it.
    pub fn online_from_title(&mut self) { if self.title.is_some() { self.ui.to_title = true; } self.title = None; self.tmenu = None; self.open_online(); }
    /// Whether a board waits behind the online screens. Without one the list of games is the first screen: only its button leaves it.
    pub fn board_behind(&self) -> bool { !self.ui.to_title && (!matches!(self.ui.back, Mode::Pass | Mode::Online) || self.online.is_some() || self.base.is_some()) }
    pub fn open_online(&mut self) {
        if self.mode == Mode::Online { return; }
        self.enter_online();
        if self.ui.screen == Screen::Lobby && self.ui.busy.is_none() { self.refresh_games(); }
    }

    /// Start-up: with a server address configured, the player's games (or the login screen) come up over the title picture.
    pub fn login_on_open(&mut self) {
        if self.title.is_none() || self.ui.client.base.is_empty() { return; }
        self.ui.opening = self.ui.client.token.is_some(); self.online_from_title();
    }

    /// Forget the login here and tell the server.
    pub fn log_out(&mut self) {
        if self.ui.client.token.is_some() { let c = self.ui.client.clone(); std::thread::spawn(move || { let _ = c.logout(); }); }
        self.ui.logged_out(); self.ui.games.clear(); self.ui.unsent = None; self.ui.draft = None; self.online = None;
    }

    /// Log out in the list of games. An online turn behind it goes with the login (its moves are kept); a game on this computer stays.
    fn out_answer(&mut self, yes: bool) {
        self.ui.out_ask = false; if !yes { return; }
        if self.online.is_some() { self.keep_tick(); self.keep = None; self.base = None; self.actions.clear(); self.start_snapshot = None; self.ui.back = Mode::Pass; }
        self.log_out(); self.ui.status.clear();
    }

    pub fn leave_online(&mut self) {
        if self.ui.to_title { self.ui.to_title = false; self.ui.back = Mode::Play; self.mode = Mode::Play; self.title = load_title(&self.dir); self.tmenu = None; return; }
        // only back to a board that exists; a finished remote turn leaves nothing to play
        self.mode = if self.ui.back == Mode::Online { Mode::Pass } else { std::mem::replace(&mut self.ui.back, Mode::Pass) };
        // nothing to go back to (no board, no session): the title picture
        if self.mode == Mode::Pass && self.online.is_none() && self.base.is_none() { self.ui.back = Mode::Play; self.mode = Mode::Play; self.title = load_title(&self.dir); self.tmenu = None; }
    }

    pub fn start<T: Send + 'static>(&mut self, what: &'static str, f: impl FnOnce() -> Result<T, String> + Send + 'static, wrap: impl FnOnce(T) -> Reply + Send + 'static) {
        if self.ui.busy.is_some() { return; }
        let rx = net::spawn(move || f().map(wrap));
        self.ui.busy = Some((what, rx));
        self.ui.status = format!("{what}...");
    }

    pub fn refresh_open(&mut self) {
        let c = self.ui.client.clone();
        self.start("Loading open games", move || c.list_open(), Reply::Open);
    }

    /// New game screen: step through the .MAP files in the game folder.
    /// The list of maps under the Map button.
    fn open_maps(&mut self) {
        if self.ui.locked() { self.ui.status = LOCKED.into(); return; }
        let maps = crate::newgame::list_maps(&self.dir); if maps.is_empty() { self.ui.status = "No .MAP files in the game folder".into(); return; }
        let at = maps.iter().position(|m| m.eq_ignore_ascii_case(&self.ui.map)).unwrap_or(0);
        self.ui.map_drop = Some(at); self.ui.map_top = at.saturating_sub(DROP_ROWS / 2).min(maps.len().saturating_sub(DROP_ROWS));
    }
    /// The wheel and the bar: rows down (or up).
    pub fn map_drop_scroll(&mut self, d: i32) { let n = crate::newgame::list_maps(&self.dir).len(); self.ui.map_top = (self.ui.map_top as i32 + d).clamp(0, n.saturating_sub(DROP_ROWS) as i32) as usize; }
    fn map_drop_key(&mut self, k: Key) {
        let maps = crate::newgame::list_maps(&self.dir); let Some(at) = self.ui.map_drop else { return };
        let d = match k { Key::Up => -1, Key::Down => 1, Key::PageUp => -(DROP_ROWS as i32), Key::PageDown => DROP_ROWS as i32, Key::Home => -9999, Key::End => 9999,
            Key::Enter | Key::NumPadEnter => { if let Some(m) = maps.get(at) { self.ui.map = m.clone(); } self.ui.map_drop = None; return; }
            Key::Escape => { self.ui.map_drop = None; return; } _ => return };
        let at = (at as i32 + d).clamp(0, maps.len() as i32 - 1) as usize; self.ui.map_drop = Some(at);
        self.ui.map_top = self.ui.map_top.clamp((at + 1).saturating_sub(DROP_ROWS), at);
    }
    fn map_drop_click(&mut self, p: (i32, i32)) {
        let maps = crate::newgame::list_maps(&self.dir); let r = drop_box(crate::gamefiles::is_shareware(&self.dir), maps.len()); let bar = maps.len() > DROP_ROWS;
        if !in_rect(r, p) { self.ui.map_drop = None; return; } // (a click beside the list only closes it)
        if bar && p.0 >= r.0 + r.2 - 18 {
            let (top, h) = (r.1 + 18, r.3 - 36); let t = drop_thumb(r, self.ui.map_top, maps.len());
            self.map_drop_scroll(if p.1 < top { -1 } else if p.1 >= top + h { 1 } else if p.1 < t { -(DROP_ROWS as i32) } else if p.1 >= t + 16 { DROP_ROWS as i32 } else { 0 }); return;
        }
        let k = self.ui.map_top + ((p.1 - r.1 - 4).max(0) / 16).min(DROP_ROWS as i32 - 1) as usize;
        if let Some(m) = maps.get(k) { self.ui.map = m.clone(); self.ui.map_drop = None; }
    }
    pub fn cycle_map(&mut self, fwd: bool) { if self.ui.locked() { return; }
        let maps = crate::newgame::list_maps(&self.dir);
        if maps.is_empty() { self.ui.status = "No .MAP files in the game folder".into(); return; }
        let i = maps.iter().position(|m| m.eq_ignore_ascii_case(&self.ui.map));
        let n = match (i, fwd) { (None, _) => 0, (Some(i), true) => (i + 1) % maps.len(), (Some(i), false) => (i + maps.len() - 1) % maps.len() };
        self.ui.map = maps[n].clone();
    }

    pub fn refresh_games(&mut self) {
        let (c, want) = (self.ui.client.clone(), self.scens().is_empty()); let texts = crate::gamefiles::is_shareware(&self.dir) && !std::path::Path::new(&crate::exetext::kept_path()).exists();
        self.start("Loading games", move || {
            // a game folder without scenarios (the shareware) gets the server's, once
            if want { if let Ok(b) = c.scenarios() { if ctf_rules::scenario::parse(&b).is_some() { let _ = std::fs::create_dir_all(format!("{}/.config", crate::home_dir())); let _ = std::fs::write(scens_path(), b); } } }
            // and the full game's texts, for games by its rules
            if texts { if let Ok(b) = c.texts() { if crate::exetext::Full::parse(&b).is_some() { let _ = std::fs::create_dir_all(format!("{}/.config", crate::home_dir())); let _ = std::fs::write(crate::exetext::kept_path(), b); } } }
            c.list_games()
        }, Reply::Games);
    }

    /// The one button of the login box: a new name gets an account, a known one is logged in.
    pub fn do_auth(&mut self) {
        if self.ui.client.base.is_empty() { self.ui.status = "Cannot reach the game server".into(); return; }
        let (c, n, p) = (self.ui.client.clone(), self.ui.name.clone(), self.ui.password.clone());
        self.start("Connecting", move || c.enter(&n, &p), Reply::Token);
    }

    /// Per-frame: collect the worker's answer.
    pub fn online_poll(&mut self) {
        let Some((what, rx)) = &self.ui.busy else { return };
        let r = match rx.try_recv() { Ok(r) => r, Err(std::sync::mpsc::TryRecvError::Empty) => return, Err(_) => Err("worker stopped".to_string()) };
        let what = *what;
        self.ui.busy = None;
        match r {
            Err(e) if what == "Sending turn" && e.contains("game is over") => { if let Some((Online::Game { id }, ..)) = self.ui.unsent.take() { crate::keep::forget(id); } self.online = None; self.ui.status.clear(); self.refresh_games(); } // (resigned or claimed meanwhile: the list says so)
            Err(e) if matches!(what, "Sending turn" | "Creating game") && self.ui.unsent.is_some() => {
                self.online = None; self.ui.again_id = None; self.ui.again_to = None; self.draft_row();
                let new = matches!(self.ui.unsent, Some((Online::New { .. }, ..))); let has = |l: &[&str]| l.iter().any(|t| e.contains(t));
                match self.ui.unsent.as_ref().map(|u| &u.0) {
                    Some(Online::New { opponent, .. }) if has(&["no such opponent", "cannot play yourself", "cannot invite that player", "open games with that player"]) => {
                        self.ui.status = if has(&["no such opponent"]) { format!("There is no player named {opponent}.  Correct the name and press Start.  Your opening turn is kept.") } else { format!("The server says: {e}.  Type another name and press Start.  Your opening turn is kept.") };
                        self.ui.opp = opponent.clone(); self.ui.open = false; self.ui.new_from = Screen::Lobby; self.ui.screen = Screen::NewGame;
                    }
                    // a turn the server will never take must not stand in the way of the next game
                    _ if new && !has(&["cannot reach", "server said", "too many", "token", "older than", "worker", "internal", "error"]) => { self.ui.unsent = None; self.drop_draft(); self.ui.status = format!("The server refused this game: {e}"); }
                    _ => self.ui.status = format!("{what} failed: {e}.  Your turn is kept.  Pick the game and press Play to send it again."),
                }
                if e.contains("invalid token") { self.ui.logged_out(); }
            }
            Err(e) if std::mem::take(&mut self.ui.opening) && what == "Loading games" && e.contains("cannot reach") => { self.ui.status.clear(); if self.ui.screen == Screen::Lobby && self.ui.to_title { self.leave_online(); } }
            Err(e) => { self.ui.again_id = None; self.ui.status = format!("{what} failed: {e}"); if e.contains("invalid token") { self.ui.logged_out(); } }
            Ok(Reply::Token(t)) => {
                self.ui.client.token = Some(t); self.ui.password.clear(); self.ui.save_cfg();
                self.ui.screen = Screen::Lobby; self.ui.status = "Logged in".into(); self.refresh_games();
            }
            Ok(Reply::Games(mut g)) => {
                self.ui.opening = false;
                if self.scens().is_empty() { self.ui.scens = Default::default(); } // (they may have come with the list)
                self.alerts_saw(&g); self.social.now(); // (a new opponent, or one more turn: who can chat)
                // a finished game is gone for the winner, and for the loser once the end was shown
                self.drop_ended(&mut g);
                self.ui.status = if g.is_empty() { "No games yet".into() } else { format!("{} game(s)", g.len()) };
                let at = self.ui.games.get(self.ui.sel).map(|g| g.id);
                self.ui.have = crate::newgame::list_maps(&self.dir);
                self.ui.games = g; self.draft_row(); self.guide_list(); self.tell_ends(); self.ui.sel = at.and_then(|id| self.ui.games.iter().position(|g| g.id == id)).unwrap_or(0);
                if let Some((id, _, new)) = self.ui.again_sent.as_mut().filter(|a| a.2) { if let Some(k) = self.ui.games.iter().position(|g| g.id == *id) { self.ui.sel = k; *new = false; } }
                if let Some(k) = self.ui.again_id.take().and_then(|id| self.ui.games.iter().position(|g| g.id == id)) {
                    self.ui.sel = k; self.rematch_picked();
                }
            }
            Ok(Reply::Opened(sum, _)) if Options::decode(&sum.options).rules > ctf_rules::game::RULES_VERSION => { self.ui.status = "This game uses newer rules than this program. Update the client to play it.".into(); }
            Ok(Reply::Opened(sum, _)) if !sum.your_turn => { self.refresh_games(); } // played or ended elsewhere in the meantime
            Ok(Reply::Opened(sum, _)) if crate::stats::cut_short(&sum) => { self.ui.status.clear(); self.ui.over_box = Some(sum); }
            Ok(Reply::Opened(sum, data)) if over(&sum) => self.show_loss(sum, data),
            Ok(Reply::Opened(sum, data)) if sum.invite && data.start.is_empty() && data.actions.is_empty() => { let mut data = data; if data.terrain.is_empty() { data.terrain = self.find_map(&sum.map).and_then(|m| load_terrain(&self.dir, &m).ok()).unwrap_or_default(); } self.ui.ask_new = self.map_wanted(&sum) && !self.same_map(&sum.map, &data.terrain); self.ui.invite_ask = Some((sum, data)); }
            Ok(Reply::Opened(sum, data)) => {
                let (start, done) = self.keep_open(sum.id, sum.turn_no, data.seed, (data.start.clone(), data.actions.clone()));
                let file = if start.is_empty() { &data.turn_file } else { &start };
                self.alerts_saw(std::slice::from_ref(&sum)); self.ui.foe = foe_of(&sum, &self.ui.name).clone(); self.social.now(); self.ui.to_title = false; match load_save_with(&self.dir.clone(), file, true, Some(data.terrain.clone()).filter(|t| !t.is_empty()), Some(Options::decode(&sum.options))) {
                Ok(l) => { self.apply_loaded(l, true); self.rng = ctf_verify::turn_rng(data.seed); self.actions.clear(); self.start_snapshot = Some(start.clone()).filter(|s| !s.is_empty()); self.apply_darkness(); self.update_explored(); self.online = Some(Online::Game { id: sum.id }); self.mode = if self.viewer_log.is_empty() { Mode::Play } else { Mode::Playback }; self.pb_auto = self.mode == Mode::Playback; self.msgs.clear(); let n = self.side() + 1; self.msg(format!("Online game {} vs {} - your turn (player {n})", sum.id, if sum.blue == self.ui.name { &sum.red } else { &sum.blue }));
                    // (with the Placement option turns 1 and 2 begin before anybody has moved; without it the creator has played before the game is sent)
                    if done.is_empty() && self.viewer_log.is_empty() && sum.turn_no > if sum.placement { 2 } else { 0 } { self.playback_empty(); }
                    self.keep_redo(&done);
                    if sum.placement && sum.turn_no <= 2 && start.is_empty() { let a = if sum.turn_no == 1 { placement::After::SendTurn } else { placement::After::Play }; let s = self.side(); self.begin_placement(vec![s], a); } }
                Err(e) => self.ui.status = format!("Cannot open that turn: {}", e.replace('\n', " ")),
            } },
            Ok(Reply::Created(id)) => { self.online = None; self.ui.again_sent = self.ui.again_to.take().map(|n| (id, n, true)); self.ui.unsent = None; self.drop_draft(); self.ui.screen = Screen::Lobby; self.ui.status = if self.ui.open { format!("Open game {id} posted - waiting for someone to join") } else { format!("Game {id} created - waiting for your opponent") }; self.refresh_games(); }
            Ok(Reply::Open(g)) => {
                self.ui.status = if g.is_empty() { "No open games right now".into() } else { format!("{} open game(s) - pick one and press Join", g.len()) };
                self.ui.open_sel = self.ui.open_sel.min(g.len().saturating_sub(1));
                self.ui.open_games = g;
            }
            Ok(Reply::Joined(sum)) => { self.ui.screen = Screen::Lobby; self.ui.status = format!("Joined game {} - open it from the list (it is your turn)", sum.id); self.refresh_games(); }
            Ok(Reply::Again(sum, data)) => self.rematch(sum, data),
            Ok(Reply::Map(sum, data)) => self.keep_map(&sum.map, &data.terrain),
            Ok(Reply::Player(p)) => self.took_player(p),
            Ok(Reply::Matches(y, b, l)) => self.took_matches(y, b, l),
            Ok(Reply::Ended(g)) => self.match_ended(g),
            Ok(Reply::Bots(b)) => { self.ui.status.clear(); self.ui.bot_sel = self.ui.bot_sel.min(b.len().saturating_sub(1)); self.ui.bots = b; }
            Ok(Reply::Declined) => self.refresh_games(),
            Ok(Reply::Roster(r)) => { self.ui.status.clear(); self.took_roster(r); }
            Ok(Reply::Cancelled) => { self.ui.status = "Open game withdrawn".into(); self.refresh_games(); }
            Ok(Reply::Sent(_)) => { if let Some((Online::Game { id }, ..)) = self.ui.unsent.take() { crate::keep::forget(id); } self.online = None; self.ui.screen = Screen::Lobby; self.ui.status = "Turn sent - waiting for your opponent".into(); self.refresh_games(); }
        }
    }

    /// Replace the board with a loaded turn file / saved game.
    pub fn apply_loaded(&mut self, l: Loaded, turn_file: bool) {
        self.flip_col = false; self.ended = None;
        self.ai = None; self.ai_playback = false; // (init_from_base sets a saved game's computer)
        self.scenario_idx = u16::from_le_bytes([l.base.settings[30], l.base.settings[31]]);
        self.flag_queue = l.flag_notices.clone();
        self.g = l.game; self.explored = l.explored; self.flag_seen = l.flag_seen; self.jail_seen = [59, 61].map(|o| l.base.settings[o] == 1 && l.base.settings[o + 1] == 0); self.base = Some(l.base); self.views = l.views; self.map_name = l.map_name;
        self.pre_turn = l.pre_turn; self.turn = l.turn;
        if l.cheat { self.cheat = true; }
        self.log.clear(); self.pending.clear(); self.started = vec![false; 2 * PER_SIDE];
        self.viewer_log.clear(); self.play_next = 0; self.ghosts = vec![None; 50]; self.confirm = None;
        self.facing = vec![true; 2 * PER_SIDE];
        self.init_from_base(turn_file);
        if turn_file && !self.pending.is_empty() { self.viewer_log = self.pending.clone(); }
        let s = self.g.side as usize;
        self.sel = (s * PER_SIDE..(s + 1) * PER_SIDE).find(|&i| self.g.persons[i].status == Status::Free).unwrap_or(s * PER_SIDE);
        if turn_file { self.mark_last_seen(s); }
        self.apply_darkness(); self.update_explored(); self.center_on(self.sel);
    }

    pub fn shuffle_names(&mut self, side: usize, seed: u32) { shuffle_names_in(&mut self.name_of, side, seed); }

    /// Reset everything to a fresh board (opening turn, nothing explored).
    pub fn begin_board(&mut self, terrain: Vec<u8>, file: &str, opts: Options, seed: u32, defenders: [usize; 2], scenario: Option<&ctf_rules::scenario::Scenario>, hand: [bool; 2], personas: [Option<usize>; 2]) {
        self.last_seen = [vec![None; 50], vec![None; 50]]; self.learn_reset();
        self.ended = None;
        self.g = new_game_hand(terrain, seed, opts, defenders, scenario, hand, personas);
        self.ai = None; self.ai_playback = false; self.name_of = names_in(&[0; 48]);
        self.explored = [vec![false; 20000], vec![false; 20000]]; self.flag_seen = [false; 2]; self.jail_seen = [false; 2];
        self.base = None; self.views = [None, None]; self.map_name = file.to_ascii_lowercase();
        self.pre_turn = None; self.turn = 1;
        self.log.clear(); self.pending.clear(); self.started = vec![false; 2 * PER_SIDE];
        self.viewer_log.clear(); self.ghosts = vec![None; 50]; self.confirm = None;
        self.facing = (0..2 * PER_SIDE).map(|i| i < PER_SIDE).collect();
        self.rng = Lcg(seed ^ 0x9e37);
        self.sel = 0; self.picked = false; self.update_explored(); self.center_on(0);
    }

    /// Start a fresh board on `map` as the opening turn of a new online game.
    pub fn run_gate(&mut self, g: crate::update::Gate) {
        match g {
            crate::update::Gate::New => self.start_new_online(),
            crate::update::Gate::Join(id) => { let c = self.ui.client.clone(); self.start("Joining", move || c.join_game(id), Reply::Joined); }
        }
    }

    /// A new game is played under the shareware rules: shareware files and the rule set not switched to the full game's.
    fn sw_game(&self) -> bool { crate::gamefiles::is_shareware(&self.dir) && self.ui.sw_rules }

    /// The answer to the rules of an invitation: play, decline, or back to the list.
    pub fn ask_key(&mut self, k: Key) {
        match k {
            Key::Enter | Key::NumPadEnter | Key::P => if let Some((sum, data)) = self.ui.invite_ask.take() {
                let (tx, rx) = std::sync::mpsc::channel(); let _ = tx.send(Ok(Reply::Opened(GameSummary { invite: false, ..sum }, data)));
                self.ui.busy = Some(("Fetching turn", rx));
            },
            Key::S => if self.ui.ask_new { if let Some((sum, data)) = &self.ui.invite_ask { let (m, t) = (sum.map.clone(), data.terrain.clone()); self.keep_map(&m, &t); } },
            Key::D => if let Some((sum, _)) = self.ui.invite_ask.take() { self.decline_invite(sum.id); },
            Key::Escape => { self.ui.invite_ask = None; self.refresh_games(); }
            _ => {}
        }
    }
    /// The chosen map as the game folder spells it (its files can be in small letters).
    fn map_file(&self) -> Option<String> { self.find_map(&self.ui.map) }
    fn find_map(&self, name: &str) -> Option<String> { crate::newgame::list_maps(&self.dir).into_iter().find(|m| m.eq_ignore_ascii_case(name.trim())) }
    /// The New Online Game screen; a map that is not in the folder gives way to the first one there.
    pub fn open_new(&mut self, from: Screen, open: bool) {
        // one at a time: a new game cannot be left for another one
        if crate::keep::Draft::read(&self.ui.name).is_some() { self.ui.screen = Screen::Lobby; self.draft_row(); self.ui.sel = 0; self.ui.notice = Some(BEGUN.into()); return; }
        self.ui.new_from = from; self.ui.screen = Screen::NewGame; self.ui.field = 0; self.ui.open = open;
        if let Some(m) = self.map_file().or_else(|| crate::newgame::list_maps(&self.dir).into_iter().next()) { self.ui.map = m; }
    }
    /// Under "Leave Current Game?" of an online game.
    pub fn leave_lines(&self) -> Vec<String> { if self.online.is_some() { vec!["Your moves are kept and count.".into(), "Go on under Online games.".into()] } else { vec![] } }
    /// OK and NO of "Leave Current Game?".
    pub fn leave_btns(&self) -> Vec<(i32, i32, i32, i32)> { box_geometry(self.leave_lines().len(), 2).4 }
    pub fn drop_draft(&mut self) { self.ui.draft = None; crate::keep::Draft::forget(&self.ui.name); self.draft_row(); }
    /// A new game that is not sent yet stands first in the list.
    pub fn draft_row(&mut self) {
        let at = self.ui.games.get(self.ui.sel).map(|g| g.id);
        self.ui.games.retain(|g| g.id != DRAFT);
        if let Some(d) = crate::keep::Draft::read(&self.ui.name) {
            self.ui.games.insert(0, GameSummary { id: DRAFT, blue: self.ui.name.clone(), red: if d.opp.is_empty() { "(open)".into() } else { d.opp.clone() }, map: d.map.to_ascii_lowercase(), turn_no: 0, your_turn: true, status: "active".into(), placement: d.placement, options: d.options.clone(), how: String::new(), idle: None, invite: false });
        }
        self.ui.sel = at.and_then(|id| self.ui.games.iter().position(|g| g.id == id)).unwrap_or(self.ui.sel.min(self.ui.games.len().saturating_sub(1)));
    }
    /// The New Online Game screen as it stood when this game began.
    fn ui_of(&mut self, d: &crate::keep::Draft) {
        let u = &mut self.ui;
        u.opp = d.opp.clone(); u.open = d.opp.is_empty(); u.map = d.map.clone(); u.placement = d.placement; u.scen = d.scen; u.sw_rules = d.sw; u.opts = Options { shareware: false, ..Options::decode(&d.options) };
    }

    /// The scenarios an online game can be played with: the game folder's, or else the ones the server gave.
    fn scens(&self) -> &[ctf_rules::scenario::Scenario] { self.ui.scens.get_or_init(|| { let v = crate::newgame::load_scenarios(&self.dir); if v.is_empty() { std::fs::read(scens_path()).ok().and_then(|b| ctf_rules::scenario::parse(&b)).unwrap_or_default() } else { v } }) }
    fn open_scens(&mut self) { if self.scens().is_empty() { self.ui.status = "No scenarios found".into(); } else { self.ui.scen_ask = Some(self.ui.scen); self.ui.scen_typed = None; self.ui.scen = self.ui.scen.max(1); } }
    /// A digit or Backspace in the picker's number field; numbers beyond the last scenario are not taken.
    fn scen_type(&mut self, k: Key) {
        let total = self.scens().len();
        let mut t = match k { Key::Backspace => { let mut t = self.scen_text(); t.pop(); t } _ => self.ui.scen_typed.clone().unwrap_or_default() };
        if k != Key::Backspace { match crate::social::typed(k, false).filter(|c| c.is_ascii_digit()) { Some(c) => t.push(c), None => return } }
        let n = t.parse::<usize>().unwrap_or(0);
        if n > total || (n == 0 && !t.is_empty()) { return; }
        if n > 0 { self.ui.scen = n; }
        self.ui.scen_typed = Some(t);
    }
    fn scen_text(&self) -> String { self.ui.scen_typed.clone().unwrap_or_else(|| self.ui.scen.max(1).to_string()) }
    fn scen_by(&mut self, d: i32) { if d != 0 { self.ui.scen_typed = None; self.ui.scen = crate::newgame::scen_step(self.ui.scen, d, self.scens().len()); } }

    fn start_new_online(&mut self) {
        let map = self.ui.map.trim().to_string();
        let opp = if self.ui.open { String::new() } else { self.ui.opp.trim().to_string() };
        if !self.ui.open && opp.is_empty() { self.ui.status = "Type the name of the player to invite, or switch to an open game".into(); return; }
        // a game that was begun goes on; a finished opening turn goes out (again), to the name that stands there now
        if let Some(mut d) = crate::keep::Draft::read(&self.ui.name) {
            if d.bytes.is_empty() { self.play_draft(d); return; }
            d.opp = opp.clone(); d.write(&self.ui.name);
            self.ui.unsent = Some((Online::New { opponent: opp, placement: d.placement, options: d.options.clone(), terrain: d.terrain.clone() }, d.bytes.clone(), net::Proof { actions: d.actions.clone(), start: d.start.clone() }));
            self.ui.draft = Some(d); self.ui.screen = Screen::Lobby; self.draft_row(); self.send_again(); return;
        }
        let Some(file) = self.map_file() else { self.ui.status = format!("Map {map} not found in the game folder"); return };
        let terrain = match load_terrain(&self.dir, &file) { Ok(t) => t, Err(e) => { self.ui.status = e; return } };
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(1);
        let sw = self.sw_game();
        let scen = if self.scens().get(self.ui.scen.wrapping_sub(1)).is_none() { 0 } else { self.ui.scen };
        let opts = Options { shareware: sw, ..self.ui.opts.clone() };
        let options = opts.encode() + &if scen > 0 { format!(";scen={scen}") } else { String::new() };
        self.play_draft(crate::keep::Draft { opp, placement: self.ui.placement, sw, scen, map: file, seed, options, terrain, ..Default::default() });
    }
    /// A lost game opened from the list: the turn that lost it is played back, then the game ends here too (`loss_shown`).
    fn show_loss(&mut self, sum: GameSummary, data: net::GameData) {
        match load_save_with(&self.dir.clone(), &data.turn_file, true, Some(data.terrain).filter(|t| !t.is_empty()), Some(Options::decode(&sum.options))) {
            Ok(l) => {
                self.apply_loaded(l, true); self.apply_darkness(); self.update_explored(); self.online = None; self.keep = None; self.actions.clear(); self.start_snapshot = None; self.flag_queue.clear(); self.after_pass = None; self.msgs.clear();
                self.ended = Some(Ended { id: sum.id, lost: true }); self.ui.foe = foe_of(&sum, &self.ui.name).clone(); self.ui.to_title = false;
                self.mode = Mode::Playback; self.pb_auto = !self.viewer_log.is_empty(); if self.viewer_log.is_empty() { self.playback_empty(); }
            }
            Err(e) => self.ui.status = format!("Cannot open that turn: {}", e.replace('\n', " ")),
        }
    }
    pub fn drop_ended(&self, g: &mut Vec<GameSummary>) { let seen = self.ends_seen(); g.retain(|x| !over(x) || self.ui.again_row == Some(x.id) || ((x.your_turn || crate::stats::cut_short(x)) && !seen.contains(&x.id))); }
    /// The lost games whose end this player has seen on this computer.
    fn ends_seen(&self) -> Vec<i64> { let me = self.ui.name.to_lowercase(); std::fs::read_to_string(ends_path()).unwrap_or_default().lines().filter_map(|l| l.split_once(' ')).filter(|(_, n)| *n == me).filter_map(|(i, _)| i.parse().ok()).collect() }
    /// The end of this game was shown to the player; true when it had been before.
    pub fn end_seen(&self, id: i64) -> bool {
        if self.ends_seen().contains(&id) { return true; }
        let _ = std::fs::create_dir_all(format!("{}/.config", crate::home_dir()));
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(ends_path()) { let _ = std::io::Write::write_all(&mut f, format!("{id} {}\n", self.ui.name.to_lowercase()).as_bytes()); }
        false
    }
    /// After the playback of a lost game. Its score counts the first time only.
    pub fn loss_shown(&mut self, id: i64) {
        let again = self.end_seen(id);
        let side = self.side(); self.sfx(crate::sound::Sfx::Error);
        self.game_over(1 - side, Some(side), "You LOST the game!", &["They captured your flag!  Now that", "you have played for a while, reading", "the HELP sections are recommended."]);
        if again { if let Some(s) = self.held_scores.as_mut() { s.queue.clear(); } }
    }
    /// Rematch on the board: the score goes in under the online name, a won turn is sent, then the new game begins.
    pub fn rematch_here(&mut self) {
        let Some(e) = self.ended.clone() else { return };
        self.popup = None; self.gmap = false; self.sfx(crate::sound::Sfx::Click);
        let name = self.ui.name.clone(); if let Some(s) = self.held_scores.take() { self.keep_scores(s, &name); }
        self.scores_ui = None; self.ui.again_id = Some(e.id); self.ui.again_row = Some(e.id); self.leave_finished_game();
    }
    /// Back to the list after a lost game.
    pub fn after_loss(&mut self) {
        self.viewer_log.clear(); self.ghosts = vec![None; 50]; self.base = None; self.panel_hold = None; self.anim = None; self.cap_show = None; self.step_anim = None;
        self.mode = Mode::Online; self.ui.back = Mode::Pass; self.ui.screen = Screen::Lobby; if self.ui.bg.is_none() { self.ui.bg = load_title(&self.dir); } self.refresh_games();
    }
    /// The button itself was the answer: no question.
    pub fn rematch_picked(&mut self) { self.ask_rematch(); if self.ui.again_ask.is_some() { self.ui.status.clear(); self.online_keys(&[Key::Enter], false); } }
    /// Rematch in the list: an invitation of the same player that waits already is shown instead; one new game at a time.
    fn ask_rematch(&mut self) {
        let Some(g) = self.ui.games.get(self.ui.sel).filter(|g| over(g)).cloned() else { return };
        let foe = foe_of(&g, &self.ui.name).clone();
        if let Some(k) = self.ui.games.iter().position(|x| x.invite && foe_of(x, &self.ui.name).eq_ignore_ascii_case(&foe)) { self.ui.sel = k; let id = self.ui.games[k].id; self.fetch_turn(id); return; }
        if crate::keep::Draft::read(&self.ui.name).is_some() { self.draft_row(); self.ui.sel = 0; self.ui.notice = Some(BEGUN.into()); return; }
        self.ui.again_ask = Some(g);
    }
    fn again_lines(g: &GameSummary, me: &str) -> Vec<String> {
        vec![format!("Play {} again", foe_of(g, me)), format!("on {} with the same rules?", g.map.to_ascii_uppercase()), if g.placement { "Your opponent arranges first." } else { "Your opponent moves first." }.into()]
    }
    /// The same map, scenario and options against the same player. It goes out at once, without an opening turn: the opponent moves first.
    fn rematch(&mut self, sum: GameSummary, data: net::GameData) {
        let mut opts = Options::decode(&sum.options); let scen = about(&sum.options, "scen").and_then(|n| n.parse().ok()).unwrap_or(0);
        opts.rules = ctf_rules::game::RULES_VERSION; let sw = opts.shareware;
        if sw != (crate::gamefiles::is_shareware(&self.dir) && sw) || (scen > 0 && self.scens().get(scen - 1).is_none()) { self.ui.notice = Some("Your game folder has not got what this game was played with.".into()); return; }
        if data.terrain.len() != ctf_verify::TERRAIN_LEN { self.ui.notice = Some("The server has no map for this game.".into()); return; }
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(1);
        let options = opts.encode() + &if scen > 0 { format!(";scen={scen}") } else { String::new() };
        let map = self.find_map(&sum.map).unwrap_or_else(|| sum.map.to_ascii_uppercase()); self.ui.again_row = None;
        self.play_draft(crate::keep::Draft { opp: foe_of(&sum, &self.ui.name).clone(), placement: sum.placement, sw, scen, map, seed, options, terrain: data.terrain, ..Default::default() });
        if matches!(self.online, Some(Online::New { .. })) { self.ui.again_to = Some(foe_of(&sum, &self.ui.name).clone()); if self.mode == Mode::Play { self.end_turn(); } }
    }
    /// Could the map of this game be kept in the game folder?
    fn map_wanted(&self, g: &GameSummary) -> bool { !g.map.eq_ignore_ascii_case(crate::gamefiles::BUILTIN_MAP) }
    fn map_button(&self, g: &GameSummary) -> bool { g.id != DRAFT && !g.invite && !matches!(g.status.as_str(), "open" | "declined") && self.map_wanted(g) && !self.ui.have.iter().any(|m| m.eq_ignore_ascii_case(&g.map)) }
    fn same_map(&self, name: &str, terrain: &[u8]) -> bool { self.find_map(name).and_then(|m| load_terrain(&self.dir, &m).ok()).map_or(false, |t| t == terrain) }
    /// Download this map: into the game folder, never over a map that is there.
    fn keep_map(&mut self, name: &str, terrain: &[u8]) {
        if crate::gamefiles::is_shareware(&self.dir) && crate::gamefiles::FULL_MAPS.contains(&crate::gamefiles::ground_sum(terrain)) {
            self.ui.ask_new = false; self.ui.notice = Some("This map belongs to the full game, so it cannot be saved with the shareware.  You can still play it online.".into()); return;
        }
        let said = match self.write_map(name, terrain) {
            Ok((file, false)) => format!("{file} is now in your game folder.  You can pick it for any new game."),
            Ok((file, true)) => format!("You have another map named {}.  This one was saved as {file}.", clean_map(name)),
            Err(e) => e,
        };
        self.ui.have = crate::newgame::list_maps(&self.dir); self.ui.ask_new = false; self.ui.notice = Some(said);
    }
    /// The file's name, and whether it had to be another one than the map's.
    fn write_map(&self, name: &str, terrain: &[u8]) -> Result<(String, bool), String> {
        let bad = || "This map cannot be saved.".to_string();
        if terrain.len() != ctf_verify::TERRAIN_LEN { return Err(bad()); }
        let exe = std::fs::read(crate::gamefiles::exe_path(&self.dir)).map_err(|_| bad())?;
        let table = ctf_formats::mapcodec::Table::from_unpacked_module(&ctf_formats::lzexe::unpack(&exe).map_err(|_| bad())?).map_err(|_| bad())?; let table = crate::gamefiles::map_table(&self.dir, table);
        let bytes = ctf_formats::mapedit::Grid(terrain.to_vec()).to_file(&table);
        if ctf_formats::mapcodec::decode_map(&bytes, &table).ok().as_deref() != Some(terrain) { return Err(bad()); }
        let first = clean_map(name); let stem = first.trim_end_matches(".MAP").to_string();
        for n in 1..100 {
            let file = if n == 1 { first.clone() } else { let d = n.to_string(); format!("{}{d}.MAP", &stem[..stem.len().min(8 - d.len())]) };
            if self.find_map(&file).is_some() { if self.same_map(&file, terrain) { return Ok((file, n > 1)); } continue; }
            // (create_new: a file that is there after all stays as it is)
            return match std::fs::OpenOptions::new().write(true).create_new(true).open(std::path::Path::new(&self.dir).join(&file)).and_then(|mut f| std::io::Write::write_all(&mut f, &bytes)) { Ok(()) => Ok((file, n > 1)), Err(_) => Err("The map could not be written to your game folder.".into()) };
        }
        Err(bad())
    }
    /// The board of a new game: just begun, or as the moves made so far left it.
    pub fn play_draft(&mut self, mut d: crate::keep::Draft) {
        let sw_scenario = ctf_rules::scenario::shareware();
        let picked = self.scens().get(d.scen.wrapping_sub(1)).cloned();
        let scenario = picked.as_ref().or(d.sw.then_some(&sw_scenario));
        // only the invited side arranges its team, so only its layout is the fixed column
        self.begin_board(d.terrain.clone(), &d.map, Options::decode(&d.options), d.seed, [7, 7], scenario, [false, d.placement && crate::bots::find(&d.opp).is_none()], [None, crate::bots::find(&d.opp).map(|b| b.setup)]);
        self.scenario_idx = d.scen.saturating_sub(1) as u16;
        // the server replays the opening turn from this layout, with a seed derived from it
        // (the layout holds the place on the map that was shown at the time: a game that goes on starts from the same one)
        if let Ok(c) = ctf_formats::save::parse_core(&d.start) { self.scroll = (c.mid[1] as i16 as i32, c.mid[0] as i16 as i32); }
        let start = self.build_save(false);
        if !d.start.is_empty() && d.start != start {
            self.drop_draft(); self.online = None; self.mode = Mode::Online; self.ui.back = Mode::Pass; self.ui.screen = Screen::Lobby;
            self.ui.notice = Some("This new game was begun with other game files and cannot go on.".into()); return;
        }
        self.rng = ctf_verify::turn_rng(ctf_verify::seed_from_bytes(&start));
        self.actions.clear();
        d.start = start.clone(); d.write(&self.ui.name);
        self.start_snapshot = Some(start);
        self.online = Some(Online::New { opponent: d.opp.clone(), placement: d.placement, options: d.options.clone(), terrain: d.terrain.clone() });
        let (placement, open, done) = (d.placement, d.opp.is_empty(), ctf_verify::decode_actions(&d.actions).unwrap_or_default());
        self.ui.draft = Some(d);
        // with Placement there is no opening turn: the fresh layout goes to the opponent, who arranges their team first
        if placement { self.end_turn(); return; }
        self.ui.to_title = false; self.ui.screen = Screen::Lobby; // (Online games shows the list from here on)
        self.mode = Mode::Play; self.msgs.clear(); self.msg(if open { "New open game: play your opening turn, then End Turn (E) posts it for anyone to join".to_string() } else { "New online game: play your opening turn, then End Turn (E) sends it".to_string() });
        self.keep_redo(&done);
    }

    /// Called right after a turn ended in an online game: send the turn file and go to the lobby.
    pub fn send_turn(&mut self) {
        let Some(on) = self.online.clone() else { return };
        self.keep = None; // (the file stays until the server has the turn)
        let bytes = self.build_save(false);
        let proof = net::Proof { actions: ctf_verify::encode_actions(&self.actions), start: self.start_snapshot.take().unwrap_or_default() };
        self.actions.clear();
        self.base = None; // (nothing left to play on this board)
        if let (Online::New { .. }, Some(d)) = (&on, self.ui.draft.as_mut()) { d.actions = proof.actions.clone(); d.bytes = bytes.clone(); d.write(&self.ui.name); }
        self.mode = Mode::Online; self.ui.back = Mode::Pass; self.ui.screen = Screen::Lobby;
        self.ui.unsent = Some((on, bytes, proof));
        self.send_again();
    }
    /// Send the finished turn, or send it once more.
    fn send_again(&mut self) {
        let Some((on, bytes, proof)) = self.ui.unsent.clone() else { return };
        let c = self.ui.client.clone();
        match on {
            Online::Game { id } => self.start("Sending turn", move || c.submit_turn(id, &bytes, &proof), Reply::Sent),
            Online::New { opponent, placement, options, terrain } => self.start("Creating game", move || c.create_game(&opponent, &bytes, placement, &options, &proof, &terrain), Reply::Created),
        }
    }

    /// A left click at screen point (x, y): buttons act like their keys, wells take focus, list rows select (a second click opens).
    pub fn online_click(&mut self, x: i32, y: i32) {
        if let Some(t) = self.ui.alert() { let n = self.alert_lines(t).len(); if in_rect(box_geometry(n, 1).4[0], (x, y)) { self.ui.status.clear(); self.ui.notice = None; } return; }
        if self.ui.over_box.is_some() && self.ui.busy.is_some() { return; } // (its box is not drawn yet)
        if let Some(g) = &self.ui.over_box { let n = crate::stats::end_text(g, &self.ui.name).1.len(); if in_rect(box_geometry(n, 2).4[0], (x, y)) { self.over_done(false); } else if in_rect(again_rect(n), (x, y)) { self.over_done(true); } return; }
        if self.ui.out_ask && self.ui.alert().is_none() { let r = box_geometry(1, 2).4; if in_rect(r[0], (x, y)) { self.out_answer(true); } else if in_rect(r[1], (x, y)) { self.out_answer(false); } return; }
        if self.ui.end_ask.is_some() { let r = box_geometry(2, 2).4; if in_rect(r[0], (x, y)) { self.end_match(true); } else if in_rect(r[1], (x, y)) { self.end_match(false); } return; }
        if !self.ui.stats.is_empty() { self.stats_click((x, y)); return; }
        if self.ui.prev.is_some() { if in_rect(PREV_OK, (x, y)) { self.ui.prev = None; } return; }
        if self.ui.again_ask.is_some() && self.ui.alert().is_none() { let r = box_geometry(3, 2).4; if in_rect(r[0], (x, y)) { self.online_keys(&[Key::Enter], false); } else if in_rect(r[1], (x, y)) { self.online_keys(&[Key::Escape], false); } return; }
        if self.ui.invite_ask.is_some() && self.ui.ask_new && self.ui.alert().is_none() && in_rect(ASK_MAP, (x, y)) { self.ask_key(Key::S); return; }
        if self.ui.invite_ask.is_some() { if self.name_click((x, y)) { return; } if let Some(b) = ASK_BTNS.iter().find(|b| in_rect(b.0, (x, y))) { self.ask_key(b.3); } return; }
        if self.ui.map_drop.is_some() { self.map_drop_click((x, y)); return; }
        if self.ui.scen_ask.is_some() {
            if in_rect(crate::newgame::SC_ON_OK, (x, y)) { self.ui.scen_ask = None; }
            else if in_rect(crate::newgame::SC_ON_NONE, (x, y)) { self.ui.scen = 0; self.ui.scen_ask = None; }
            else { self.scen_by(crate::newgame::scen_click((x, y))); }
            return;
        }
        if self.social_box_click((x, y)) { return; }
        if self.global_click((x, y)) { return; }
        if self.name_click((x, y)) { return; }
        let hit = |bx: i32, by: i32, bw: i32, bh: i32| x >= bx && x < bx + bw && y >= by && y < by + bh;
        if let Some(b) = screen_buttons(self, self.ui.screen).into_iter().find(|b| in_rect(b.0, (x, y))) { self.online_keys(&[b.3], false); return; }
        match self.ui.screen {
            Screen::Friends | Screen::Chat => self.social_click((x, y)),
            Screen::Global => {}
            Screen::Bots => self.bot_click((x, y)),
            Screen::Login => {
                if hit(274, 165, 198, 24) { self.ui.field = 0; }
                if hit(274, 201, 198, 24) { self.ui.field = 1; }
            }
            Screen::NewGame => {
                if hit(136, 122, 368, 23) { self.online_keys(&[Key::Tab], false); }
                let sw = crate::gamefiles::is_shareware(&self.dir);
                if in_rect(pick_btn(sw), (x, y)) { self.open_maps(); return; }
                if in_rect(VIEW_BTN, (x, y)) { self.online_keys(&[Key::F5], false); }
                if sw && in_rect(SW_RULES_BTN, (x, y)) { self.online_keys(&[Key::F2], false); }
                if in_rect(if sw { SW_PLACEMENT_BTN } else { PLACEMENT_BTN }, (x, y)) { self.online_keys(&[Key::F3], false); }
                if in_rect(COMBOS_BTN, (x, y)) { self.online_keys(&[Key::F4], false); }
                if in_rect(if sw { SW_SCEN_BTN } else { SCEN_BTN }, (x, y)) { self.online_keys(&[Key::F6], false); }
            }
            Screen::Combos => {
                for row in 0..7usize {
                    let ry = 151 + 20 * row as i32;
                    for (side, cx) in [(0usize, 146), (1usize, 181)] { if hit(cx, ry, 16, 16) { combo_flip(&mut self.ui.opts, row, side); } }
                }
                if hit(163, 291, 150, 16) { self.ui.opts.prison = false; }
                if hit(163, 311, 150, 16) { self.ui.opts.prison = true; }
                let c = &mut self.ui.opts.flag_captures_needed;
                if in_rect(crate::newgame::CB_CAPTURES, (x, y)) { let n = c[0] % 9 + 1; *c = [n, n]; }
                else if hit(368, 332, 16, 22) { c[0] = c[0] % 9 + 1; }
                else if hit(395, 332, 16, 22) { c[1] = c[1] % 9 + 1; }
            }
            Screen::Browse => {
                if hit(108, 130, 424, BROWSE_ROWS as i32 * 16) {
                    let k = ((y - 130).max(0) / 16) as usize + scrolled(&self.ui.top, self.ui.open_sel, BROWSE_ROWS);
                    if k < self.ui.open_games.len() { if self.ui.open_sel == k { self.online_keys(&[Key::Enter], false); } else { self.ui.open_sel = k; } }
                }
            }
            Screen::Lobby => {
                if self.ui.busy.is_none() && in_rect(LOG_OUT, (x, y)) { self.ui.out_ask = true; return; }
                if self.ui.busy.is_none() && in_rect(crate::guide::AGAIN, (x, y)) { self.open_guide(); return; }
                if self.ui.busy.is_none() && in_rect(crate::stats::MY_STATS, (x, y)) { let n = self.ui.name.clone(); self.open_stats(&n); return; }
                if self.ui.busy.is_none() { if let Some(g) = self.ui.games.get(self.ui.sel).cloned() {
                    if over(&g) && in_rect(AGAIN_BTN, (x, y)) { self.ask_rematch(); return; }
                    if crate::stats::can_resign(&g) && in_rect(crate::stats::RESIGN, (x, y)) { self.ui.end_ask = Some((g, false)); return; }
                    if crate::stats::can_claim(&g) && in_rect(crate::stats::CLAIM, (x, y)) { self.ui.end_ask = Some((g, true)); return; }
                    if self.map_button(&g) && in_rect(map_btn(&g), (x, y)) { let c = self.ui.client.clone(); self.start("Getting the map", move || c.get_game(g.id), |(s, d)| Reply::Map(s, d)); return; }
                } }
                if hit(68, 104, 504, LOBBY_ROWS as i32 * 16) {
                    let k = ((y - 104).max(0) / 16) as usize + scrolled(&self.ui.top, self.ui.sel, LOBBY_ROWS);
                    if k < self.ui.games.len() { if self.ui.games[k].status == "open" && in_rect(withdraw_rect(((y - 104).max(0) / 16) as usize), (x, y)) { self.ui.sel = k; self.online_keys(&[Key::C], false); } else if self.ui.sel == k { self.online_keys(&[Key::Enter], false); } else { self.ui.sel = k; } }
                }
            }
        }
    }

    fn alert_lines(&self, t: &str) -> Vec<String> {
        let mut lines: Vec<String> = vec![]; let mut cur = String::new();
        for w in t.split_whitespace() { if !cur.is_empty() && self.atlas.text_width(&format!("{cur} {w}")) > 215 { lines.push(std::mem::take(&mut cur)); } if !cur.is_empty() { cur.push(' '); } cur.push_str(w); }
        if !cur.is_empty() { lines.push(cur); }
        lines.truncate(6); lines
    }

    /// The keyboard on the online screens: typing in a box, arrows, Enter and Esc. No letter or function key stands for a button (the codes in
    /// `online_keys` are what the buttons send).
    pub fn online_typed(&mut self, keys: &[Key], shift: bool) {
        for &k in keys {
            if self.mode != Mode::Online { return; }
            let k = if k == Key::NumPadEnter { Key::Enter } else { k };
            let moves = matches!(k, Key::Enter | Key::Escape | Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::End);
            let ch = crate::social::typed(k, shift).or(typed(k, shift));
            let u = &self.ui;
            let edits = if u.alert().is_some() || !u.stats.is_empty() || u.over_box.is_some() || u.end_ask.is_some() || u.prev.is_some() || u.invite_ask.is_some() || u.again_ask.is_some() { false }
                else if u.scen_ask.is_some() { k == Key::Backspace || ch.map_or(false, |c| c.is_ascii_digit()) }
                else { (k == Key::Backspace || ch.is_some() || (k == Key::Tab && u.screen == Screen::Login) || (matches!(k, Key::Home | Key::Delete) && matches!(u.screen, Screen::Chat | Screen::Global))) && match u.screen { Screen::Login => true, Screen::NewGame => !u.open, Screen::Chat => !self.social.blocking, Screen::Global => !self.social.global.boxed(), Screen::Friends => self.social.adding.is_some(), _ => false } };
            if k == Key::Escape && u.screen == Screen::Lobby && u.alert().is_none() && u.stats.is_empty() && u.over_box.is_none() && u.end_ask.is_none() && !u.out_ask && u.invite_ask.is_none() && u.again_ask.is_none() && !self.board_behind() { self.open_sys(); return; }
            if moves || edits { self.online_keys(&[k], shift); }
        }
    }
    pub fn online_keys(&mut self, keys: &[Key], shift: bool) {
        if self.ui.alert().is_none() {
            let (yes, no) = (keys.iter().any(|k| matches!(k, Key::Enter | Key::NumPadEnter)), keys.contains(&Key::Escape));
            if self.ui.over_box.is_some() { if (yes || no) && self.ui.busy.is_none() { self.over_done(false); } return; }
            if self.ui.out_ask { if yes || no { self.out_answer(yes && !no); } return; }
            if self.ui.end_ask.is_some() { if yes || no { self.end_match(yes && !no); } return; }
            if !self.ui.stats.is_empty() { self.stats_keys(keys); return; }
        } else if self.ui.over_box.is_some() || !self.ui.stats.is_empty() { if keys.iter().any(|k| matches!(k, Key::Enter | Key::Space | Key::Escape)) { self.ui.status.clear(); self.ui.notice = None; } return; }
        if self.ui.prev.is_some() { if keys.iter().any(|k| matches!(k, Key::Enter | Key::NumPadEnter | Key::Space | Key::Escape | Key::O)) { self.ui.prev = None; } return; }
        if let Some(g) = self.ui.again_ask.clone() {
            if keys.iter().any(|k| matches!(k, Key::Enter | Key::NumPadEnter | Key::Escape)) { self.ui.again_ask = None; }
            if keys.iter().any(|k| matches!(k, Key::Enter | Key::NumPadEnter)) { let c = self.ui.client.clone(); self.start("Starting the rematch", move || c.get_game(g.id), |(s, d)| Reply::Again(s, d)); }
            return;
        }
        if self.ui.invite_ask.is_some() && self.ui.alert().is_none() { if let Some(&k) = keys.first() { self.ask_key(k); } return; }
        if self.ui.map_drop.is_some() { for &k in keys { self.map_drop_key(k); } return; }
        if let Some(was) = self.ui.scen_ask {
            for &k in keys { match k { Key::Enter | Key::NumPadEnter | Key::O => { self.ui.scen_ask = None; return; } Key::Escape => { self.ui.scen = was; self.ui.scen_ask = None; return; } k => { self.scen_type(k); self.scen_by(crate::newgame::scen_key(k)) } } }
            return;
        }
        if self.ui.alert().is_some() { if keys.iter().any(|k| matches!(k, Key::Enter | Key::Space | Key::Escape)) { self.ui.status.clear(); self.ui.notice = None; } return; }
        for &k in keys {
            if matches!(self.ui.screen, Screen::Friends | Screen::Chat) { self.social_keys(k, shift); continue; }
            if self.ui.screen == Screen::Global { self.global_keys(k, shift); continue; }
            if k == Key::Escape { if self.ui.screen == Screen::Combos { self.ui.opts = self.ui.opts_backup.clone(); self.ui.screen = Screen::NewGame; } else if self.ui.screen == Screen::NewGame { self.ui.screen = if self.ui.new_from == Screen::Chat && self.social.chat.is_none() { Screen::Friends } else { self.ui.new_from }; self.social.now(); } else if matches!(self.ui.screen, Screen::Browse | Screen::Bots) { self.ui.screen = Screen::Lobby; } else { self.leave_online(); } continue; }
            let busy = self.ui.busy.is_some();
            match self.ui.screen {
                Screen::Login => {
                                        match k {
                        Key::Tab => self.ui.field = (self.ui.field + 1) % 2,
                        Key::Enter if self.ui.name.is_empty() => { self.ui.field = 0; self.ui.status = "Choose a name".into(); }
                        Key::Enter if self.ui.password.is_empty() => { self.ui.field = 1; self.ui.status = "Choose a password".into(); }
                        Key::Enter if self.ui.password.len() < 8 => { self.ui.field = 1; self.ui.status = "Choose a password of 8 or more characters".into(); }
                        Key::Enter => self.do_auth(),
                        Key::Backspace | Key::Left => { match self.ui.field { 0 => { self.ui.name.pop(); } _ => { self.ui.password.pop(); } } }
                        k => if let Some(ch) = typed(k, shift) { match self.ui.field { 0 => if self.ui.name.len() < 20 { self.ui.name.push(ch) }, _ => if self.ui.password.len() < 128 { self.ui.password.push(ch) } } }
                    }
                }
                Screen::Lobby => match k {
                    Key::Up => self.ui.sel = self.ui.sel.saturating_sub(1),
                    Key::Down => if self.ui.sel + 1 < self.ui.games.len() { self.ui.sel += 1 },
                    Key::R | Key::F5 => if !busy { self.refresh_games() },
                    Key::N => self.open_new(Screen::Lobby, false),
                    Key::O => self.open_new(Screen::Lobby, true),
                    Key::J | Key::B => if !busy { self.ui.screen = Screen::Browse; self.refresh_open(); },
                    Key::C => if !busy { if let Some(g) = self.ui.games.get(self.ui.sel).cloned() {
                        if g.status == "open" { let (c, id) = (self.ui.client.clone(), g.id); self.start("Withdrawing", move || c.cancel_game(id), |_| Reply::Cancelled); }
                        else { self.ui.status = "Only an open game nobody has joined can be withdrawn".into(); }
                    } },
                    Key::F => self.open_friends(),
                    Key::F6 => self.lobby_chat(),
                    Key::F8 => self.open_global(),
                    Key::F7 => if !busy { self.open_bots() },
                    Key::D => if !busy { if let Some(g) = self.ui.games.get(self.ui.sel).filter(|g| g.invite) { let id = g.id; self.decline_invite(id); } },
                    Key::Enter => if !busy { if let Some(g) = self.ui.games.get(self.ui.sel).cloned() {
                        if g.id == DRAFT { if let Some(d) = crate::keep::Draft::read(&self.ui.name) { self.ui_of(&d); } self.gated(crate::update::Gate::New); }
                        else if matches!(self.ui.unsent, Some((Online::Game { id }, ..)) if id == g.id) { self.send_again(); }
                        else if g.status == "open" { self.ui.status = "Waiting for someone to join (Withdraw takes it back)".into(); }
                        else if crate::stats::cut_short(&g) { self.ui.over_box = Some(g); }
                        else if over(&g) && g.your_turn { self.fetch_turn(g.id); }
                        else if g.status != "active" { self.ui.status = if over(&g) { "You won that game" } else { "That game is over" }.into(); }
                        else if !g.your_turn { self.ui.status = "Waiting for your opponent".into(); }
                        else { self.fetch_turn(g.id); }
                    } },
                    _ => {}
                },
                // the opening turn is played: only the name can still be put right
                Screen::NewGame if self.ui.locked() && matches!(k, Key::Tab | Key::Left | Key::Right | Key::Up | Key::Down | Key::F2 | Key::F3 | Key::F4 | Key::F6) => self.ui.status = LOCKED.into(),
                Screen::NewGame if self.ui.bot().is_some() && (k == Key::Tab || k == Key::Backspace || typed(k, shift).is_some()) => {}
                Screen::NewGame => match k {
                    Key::Tab => self.ui.open = !self.ui.open,
                    Key::Left | Key::Up => self.cycle_map(false),
                    Key::Right | Key::Down => self.cycle_map(true),
                    Key::F3 => self.ui.placement = !self.ui.placement,
                    Key::F2 => if crate::gamefiles::is_shareware(&self.dir) { self.ui.sw_rules = !self.ui.sw_rules },
                    Key::F5 => match crate::load_terrain(&self.dir, &self.map_file().unwrap_or_else(|| self.ui.map.clone())) { Ok(t) => self.ui.prev = Some(t), Err(e) => self.ui.status = e.trim_start_matches("OLD: ").trim_start_matches("BAD: ").to_string() },
                    Key::F4 => { self.ui.opts_backup = self.ui.opts.clone(); self.ui.screen = Screen::Combos; }
                    Key::F6 => self.open_scens(),
                    Key::Enter => self.gated(crate::update::Gate::New),
                    Key::Backspace => { if !self.ui.open { self.ui.opp.pop(); } }
                    k => if let Some(ch) = typed(k, shift) { if !self.ui.open && self.ui.opp.len() < 20 { self.ui.opp.push(ch) } },
                },
                Screen::Combos => match k {
                    Key::Enter => self.ui.screen = Screen::NewGame,
                    Key::D => combo_flip(&mut self.ui.opts, 0, 0),
                    Key::P => self.ui.opts.prison ^= true,
                    _ => {}
                },
                Screen::Browse => match k {
                    Key::Up => self.ui.open_sel = self.ui.open_sel.saturating_sub(1),
                    Key::Down => if self.ui.open_sel + 1 < self.ui.open_games.len() { self.ui.open_sel += 1 },
                    Key::R | Key::F5 => if !busy { self.refresh_open() },
                    Key::Enter => if !busy { if let Some(g) = self.ui.open_games.get(self.ui.open_sel).cloned() {
                        self.gated(crate::update::Gate::Join(g.id));
                    } },
                    _ => {}
                },
                Screen::Bots => match k {
                    Key::Up => self.ui.bot_sel = self.ui.bot_sel.saturating_sub(1),
                    Key::Down => if self.ui.bot_sel + 1 < self.bot_rows().len() { self.ui.bot_sel += 1 },
                    Key::Enter => self.bot_play(),
                    _ => {}
                },
                Screen::Friends | Screen::Chat | Screen::Global => {}
            }
        }
        let _ = self.ou();
    }
}

// ---- the original's window style: pink title bar, hatched gold body, inset wells, raised buttons ----
pub const PINK: u32 = 0xFF_D7_C2_C2;
pub const MAROON: u32 = 0xFF_82_00_00;
pub const SLATE: u32 = 0xFF_45_51_59;
pub const WHITE: u32 = 0xFF_FF_FF_FF;

pub fn bevel(cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, raised: bool) {
    // 2 px bevel with the original's mitred corners: light/dark swap at the top-right and bottom-left
    let (a, b) = if raised { (WHITE, SLATE) } else { (SLATE, WHITE) };
    cv.rect(x, y, w, 1, a); cv.rect(x, y + 1, w - 1, 1, a); cv.rect(x + w - 1, y + 1, 1, 1, b);
    cv.rect(x, y, 2, h - 1, a);
    cv.rect(x + w - 2, y + 2, 2, h - 2, b);
    cv.rect(x + 1, y + h - 2, w - 1, 1, b); cv.rect(x, y + h - 1, w, 1, b);
}

/// The original's gold hatched fill.
pub fn hatch(cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32) {
    for yy in y.max(0)..(y + h).min(cv.h as i32) { for xx in x.max(0)..(x + w).min(cv.w as i32) {
        cv.buf[yy as usize * cv.w + xx as usize] = if (xx + yy) & 1 == 0 { 0xFF_AA_8A_00 } else { PINK };
    } }
}

/// The original's dialog frame: a raised pink title bar (29 px) over a gold hatched body with a 1 px black edge on the left, right and bottom.
pub fn dialog(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str) { dialog_ex(app, cv, x, y, w, h, title, (0, 0)) }
pub fn dialog_ex(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str, off: (i32, i32)) {
    ON_BTN.with(|b| b.set(false));
    cv.rect(x, y + 29, w, h - 29, 0xFF_00_00_00);
    for yy in y + 29..y + h - 1 { for xx in x + 1..x + w - 1 {
        cv.buf[yy as usize * cv.w + xx as usize] = if (xx + yy) & 1 == 0 { 0xFF_AA_8A_00 } else { PINK };
    } }
    cv.rect(x, y, w, 29, PINK); bevel(cv, x, y, w, 29, true);
    // the original centres between x and x + w - 1 (draw_text_centered)
    app.atlas.gtext(cv, x + (w - 1 - app.atlas.text_width(title)) / 2 + off.0, y + 6 + off.1, title, MAROON);
}

/// A sunken group box with a centred blue heading over a groove, as in the original's option dialogs.
pub fn group_box(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str) { group_box_ex(app, cv, x, y, w, h, title, 0) }
pub fn group_box_ex(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, title: &str, dy: i32) {
    cv.rect(x, y, w, h, PINK); bevel(cv, x, y, w, h, false);
    app.atlas.gtext(cv, x + (w - app.atlas.text_width(title)) / 2, y + 5 + dy, title, 0xFF_00_00_FF);
    cv.rect(x, y + 22, w - 2, 1, SLATE); cv.rect(x + 2, y + 23, w - 2, 1, WHITE);
}

/// A label in the dialog's black text with its hot letter underlined: `hot` is (character index, x offset of the underline from the glyph, underline width, y below the text top), as measured on the original.
pub fn label(app: &App, cv: &mut Canvas, x: i32, y: i32, s: &str, hot: Option<(usize, i32, i32, i32)>) {
    app.atlas.gtext(cv, x, y, s, 0xFF_00_00_00);
    if let Some((i, dx, w, dy)) = hot {
        let pre: String = s.chars().take(i).collect();
        cv.rect(x + app.atlas.text_width(&pre) + dx, y + dy, w, 1, 0xFF_00_00_00);
    }
}

pub fn well(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, text: &str, selected: bool) {
    cv.rect(x, y, w, h, if selected { MAROON } else { PINK });
    bevel(cv, x, y, w, h, false);
    app.atlas.gtext(cv, x + 8, y + (h - 15) / 2, text, if selected { PINK } else { MAROON });
}

fn field(app: &App, cv: &mut Canvas, x: i32, y: i32, label: &str, val: &str, focus: bool) {
    app.atlas.gtext(cv, x, y + 6, label, MAROON);
    cv.rect(x + 100, y, 198, 24, PINK); bevel(cv, x + 100, y, 198, 24, false);
    let shown: String = { let mut s = val.to_string(); while app.atlas.text_width(&s) > 176 { s.remove(0); } s };
    app.atlas.gtext(cv, x + 109, y + 6, &shown, 0xFF_00_00_00);
    if focus { caret(cv, x + 109 + app.atlas.text_width(&shown) + 1, y + 6); }
}

/// A list in the original's style: sunken pink box, maroon heading over a groove, 16 px rows, the selected row a maroon bar.
pub fn list_box(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, cols: &[(i32, &str)], rows: &[(Vec<String>, bool)], empty: &str) {
    cv.rect(x, y, w, h, PINK); bevel(cv, x, y, w, h, false);
    for (cx, t) in cols { app.atlas.gtext(cv, x + cx, y + 6, t, MAROON); }
    cv.rect(x, y + 25, w - 2, 1, SLATE); cv.rect(x + 2, y + 26, w - 2, 1, WHITE);
    for (k, (cells, sel)) in rows.iter().enumerate().take(((h - 34) / 16) as usize) {
        let ry = y + 30 + 16 * k as i32;
        if *sel { cv.rect(x + 4, ry + 1, w - 8, 15, MAROON); }
        for ((cx, _), c) in cols.iter().zip(cells) { app.atlas.gtext(cv, x + cx, ry, c, if *sel { PINK } else { 0xFF_00_00_00 }); }
    }
    if rows.is_empty() { app.atlas.gtext(cv, x + 10, y + 32, empty, 0xFF_00_00_00); }
}

/// `icon`: 0 none, 1 check mark, 2 red cross (cropped from the game's own sheet).
/// The button under the mouse (or, with the mouse elsewhere, the default one) gets the original's black outline; a pressed button's label drops 1 px.
pub fn button(app: &App, cv: &mut Canvas, r: (i32, i32, i32, i32), label: &str, icon: u8, outline: bool) { button_ex(app, cv, r, label, icon, outline, None) }
/// `lab`: (x, y) of the label from the button's corner where the original places it off the usual rule.
pub fn button_ex(app: &App, cv: &mut Canvas, r: (i32, i32, i32, i32), label: &str, icon: u8, outline: bool, lab: Option<(i32, i32)>) { button_at(app, cv, r, label, icon, outline, lab, app.mdown && in_rect(r, app.mpos)) }
/// `down`: the button is held under the pointer.
pub fn button_at(app: &App, cv: &mut Canvas, r: (i32, i32, i32, i32), label: &str, icon: u8, outline: bool, lab: Option<(i32, i32)>, down: bool) {
    let (x, y, w, h) = r;
    let hit = tapped(r); if hit { TAP_HIT.with(|t| t.set(true)); } on_btn(r);
    let pressed = hit || down;
    let outline = if TAP_HIT.with(|t| t.get()) { hit } else { outline }; // a pressed button takes the black outline from the default one
    if outline {
        let k = 0xFF_00_00_00; // two rings of black with the corner pixel cut
        cv.rect(x - 1, y - 2, w + 2, 1, k); cv.rect(x - 1, y + h + 1, w + 2, 1, k); cv.rect(x - 2, y - 1, 1, h + 2, k); cv.rect(x + w + 1, y - 1, 1, h + 2, k);
        cv.frame(x - 1, y - 1, w + 2, h + 2, k);
    } else {
        let k = 0xFF_00_00_00;
        cv.rect(x, y - 1, w, 1, k); cv.rect(x, y + h, w, 1, k); cv.rect(x - 1, y, 1, h, k); cv.rect(x + w, y, 1, h, k);
    }
    cv.rect(x, y, w, h, PINK); bevel(cv, x, y, w, h, !pressed);
    let tw = app.atlas.text_width(label);
    let oy = pressed as i32;
    if icon > 0 {
        // the original puts the icon 5 px in from the left edge and the label 30 px after it
        let sx = x + 5 + pressed as i32;
        // the cross sits centred in the button (5/5 in the 71 x 44 NO button, 4/4 in the 69 x 42 Cancel of the name entry)
        let (cdx, cdy) = if icon == 2 && w > 100 { (0, (h - 34) / 2 - 5) } else if icon == 2 { ((w - 61) / 2 - 5, (h - 34) / 2 - 5) } else { (0, 0) };
        match icon { 1 => app.atlas.blit_rect(cv, 11, 283, 31, 32, sx, y + 5 + oy, PINK), _ => app.atlas.blit_rect(cv, 6, 329, 30, 32, sx + cdx, y + 5 + oy + cdy, PINK) }
        if icon == 1 && label != "OK" && lab.is_none() { cv.rect(x + 34, y + 5 + oy, 5, 32, PINK); }
        else if icon == 1 && label != "OK" { cv.rect(x + 34 + oy, y + 15 + oy, 5, 22, PINK); } // (the sheet's own "OK" begins there)
        let (lx, ly) = lab.unwrap_or_else(|| if icon == 2 && w == 71 { (if label == "NO" { 39 } else { 31 }, 14 + (h - 44) / 2) } else if w == 69 { (if label == "OK" { 35 } else { 39 }, 14 + (h - 42) / 2) } else { let l0 = if icon == 2 { 31 } else { 35 }; (l0 + ((w - l0 - 5) - tw).max(0) / 2, 14 + (h - 42) / 2) });
        app.atlas.gtext(cv, x + lx + pressed as i32, y + ly + oy, label, MAROON);
    } else {
        let (lx, ly) = lab.unwrap_or(((w - tw) / 2, (h - 15) / 2));
        app.atlas.gtext(cv, x + lx + pressed as i32, y + ly + oy, label, MAROON);
    }
}
// TAP: the place of the press that is being shown before it acts (see TAP_MS in main.rs); TAP_HIT: it is on a button; TYPED: the last key press.
thread_local!(pub static TAP: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) }; static TAP_HIT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; static TYPED: std::cell::Cell<Option<std::time::Instant>> = const { std::cell::Cell::new(None) });
pub fn tapped(r: (i32, i32, i32, i32)) -> bool { TAP.with(|t| t.get()).map_or(false, |p| in_rect(r, p)) }
thread_local!(static ON_BTN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
/// Every drawn button passes here: a press on it sounds (main loop). A box drawn afterwards covers what is behind it.
pub fn on_btn(r: (i32, i32, i32, i32)) { if tapped(r) { ON_BTN.with(|b| b.set(true)); } }
pub fn btn_hit() -> bool { ON_BTN.with(|b| b.get()) }
/// Start (or end) showing a press.
pub fn set_tap(p: Option<(i32, i32)>) { ON_BTN.with(|b| b.set(false)); TAP.with(|t| t.set(p)); TAP_HIT.with(|t| t.set(false)); }
/// A key was pressed: the text cursor shows at once, as in the original (0xC459).
pub fn typed_now() { TYPED.with(|t| t.set(Some(std::time::Instant::now()))); }
/// The original's text cursor (0xC459 / 0xC422): a 1 x 13 bar behind the text, shown after each key and flipped every 50 ticks of the 145.65 Hz timer (343 ms).
pub fn caret_on() -> bool { TYPED.with(|t| { let t0 = t.get().unwrap_or_else(|| { let n = std::time::Instant::now(); t.set(Some(n)); n }); (t0.elapsed().as_millis() / 343) % 2 == 0 }) }
pub fn caret(cv: &mut Canvas, x: i32, y: i32) { if caret_on() { cv.rect(x, y, 1, 13, 0xFF_00_00_00); } }
pub fn in_rect(r: (i32, i32, i32, i32), p: (i32, i32)) -> bool { p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3 }

/// Draw a dialog's buttons; the first is the default (keyboard Enter) and is outlined unless the mouse is on one of them.
pub fn draw_buttons(app: &App, cv: &mut Canvas, list: &[((i32, i32, i32, i32), &str, u8)]) {
    let any = list.iter().any(|b| in_rect(b.0, app.mpos));
    for (k, (r, l, i)) in list.iter().enumerate() {
        // our own wide buttons: the label stands in the middle of the room right of the icon
        let lab = if *i > 0 && r.2 > 100 { Some((36 + (r.2 - 40 - app.atlas.text_width(l)) / 2, (r.3 - 15) / 2)) } else { None };
        button_ex(app, cv, *r, l, *i, in_rect(*r, app.mpos) || (k == 0 && !any), lab);
    }
}

/// An in-game looking backdrop for dialogs: black board, gold side panel with its empty frames, black status bar.
pub fn backdrop(cv: &mut Canvas) {
    cv.rect(0, 0, W as i32, H as i32, 0xFF_00_00_00);
}

/// New Game screen: the Placement toggle and the button that opens the Game combinations screen.
const VIEW_BTN: (i32, i32, i32, i32) = (440, 186, 64, 23);
const PLACEMENT_BTN: (i32, i32, i32, i32) = (136, 216, 112, 23);
const SCEN_BTN: (i32, i32, i32, i32) = (256, 216, 112, 23);
/// OK of the map preview
const PREV_OK: (i32, i32, i32, i32) = (285, 340, 69, 42);
/// Shareware folders have a rules button too: Placement stands beside it, and Scenario beside the map.
const SW_RULES_BTN: (i32, i32, i32, i32) = (136, 216, 112, 23);
const SW_PLACEMENT_BTN: (i32, i32, i32, i32) = (256, 216, 112, 23);
const SW_SCEN_BTN: (i32, i32, i32, i32) = (320, 186, 112, 23);
fn pick_btn(sw: bool) -> (i32, i32, i32, i32) { (136, 186, if sw { 176 } else { 296 }, 23) }
/// Rows of the list of maps in view; its box for `n` maps, and where the bar's thumb stands.
const DROP_ROWS: usize = 11;
fn drop_box(sw: bool, n: usize) -> (i32, i32, i32, i32) { let b = pick_btn(sw); (b.0, b.1 + b.3 + 1, b.2, 8 + 16 * n.min(DROP_ROWS) as i32) }
fn drop_thumb(r: (i32, i32, i32, i32), top: usize, n: usize) -> i32 { r.1 + 18 + (r.3 - 52) * top as i32 / n.saturating_sub(DROP_ROWS).max(1) as i32 }
fn draw_maps(app: &App, cv: &mut Canvas, at: usize) {
    let maps = crate::newgame::list_maps(&app.dir); let r = drop_box(crate::gamefiles::is_shareware(&app.dir), maps.len()); let bar = maps.len() > DROP_ROWS; let k = 0xFF_00_00_00;
    if in_rect(r, app.mpos) { ON_BTN.with(|b| b.set(false)); }
    cv.rect(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2, k); cv.rect(r.0, r.1, r.2, r.3, PINK); bevel(cv, r.0, r.1, r.2, r.3, false);
    let w = r.2 - if bar { 20 } else { 4 };
    let over = in_rect((r.0, r.1 + 4, w, r.3 - 8), app.mpos).then(|| app.ui.map_top + ((app.mpos.1 - r.1 - 4) / 16) as usize);
    for (i, m) in maps.iter().enumerate().skip(app.ui.map_top).take(DROP_ROWS) {
        let y = r.1 + 4 + 16 * (i - app.ui.map_top) as i32; let sel = i == over.unwrap_or(at);
        if sel { cv.rect(r.0 + 4, y, w - 6, 16, MAROON); }
        app.atlas.gtext(cv, r.0 + 10, y, m, if sel { PINK } else { k });
    }
    if bar {
        let x = r.0 + r.2 - 18; cv.rect(x - 1, r.1 + 2, 1, r.3 - 4, k); cv.rect(x, r.1 + 2, 16, r.3 - 4, PINK);
        bevel(cv, x, r.1 + 2, 16, 16, true); crate::newgame::arrow(cv, x, r.1 + 2, true); bevel(cv, x, r.1 + r.3 - 18, 16, 16, true); crate::newgame::arrow(cv, x, r.1 + r.3 - 18, false);
        bevel(cv, x, drop_thumb(r, app.ui.map_top, maps.len()), 16, 16, true);
    }
}
const COMBOS_BTN: (i32, i32, i32, i32) = (376, 216, 128, 23);

// Game combinations screen (laid out like the original's "Choose games combinations"): per-side checkboxes, Red column then Blue.
const CB_RED_X: i32 = 56; const CB_BLUE_X: i32 = 106; const CB_ROW0: i32 = 112; const CB_RH: i32 = 28;
const CB_LABELS: [&str; 7] = ["Darkness", "Dusk Option (80% vision)", "Dusk Option (60% vision)", "Dusk Option (40% vision)", "Night Option (20% vision)", "Make opponent's flag visible", "Make opponent's people visible"];
const CB_CAPS: (i32, i32, i32, i32) = (36, 360, 104, 30);
/// side index: 0 = Red (the creator, left half, moves first), 1 = Blue
fn combo_get(o: &Options, row: usize, side: usize) -> bool {
    match row { 0 => o.darkness[side], 1..=4 => o.vision_pct[side] == [80, 60, 40, 20][row - 1], 5 => o.flag_visible[side], _ => o.people_visible[side] }
}
fn combo_flip(o: &mut Options, row: usize, side: usize) {
    match row {
        0 => o.darkness[side] ^= true,
        1..=4 => { let v = [80, 60, 40, 20][row - 1]; o.vision_pct[side] = if o.vision_pct[side] == v { 100 } else { v }; }
        5 => o.flag_visible[side] ^= true,
        _ => o.people_visible[side] ^= true,
    }
}
fn combo_summary(o: &Options) -> String {
    let t = |a: [bool; 2]| match (a[0], a[1]) { (false, false) => "-", (true, true) => "both", (true, false) => "red", _ => "blue" };
    format!("Dark {}  Vision {}/{}  Flag seen {}  People seen {}  {}  Captures {}/{}", t(o.darkness), o.vision_pct[0], o.vision_pct[1], t(o.flag_visible), t(o.people_visible), if o.prison { "Prison" } else { "Prisonless" }, o.flag_captures_needed[0], o.flag_captures_needed[1])
}

/// The other player of a game.
pub fn foe_of<'a>(g: &'a net::GameSummary, me: &str) -> &'a String { if g.blue.eq_ignore_ascii_case(me) { &g.red } else { &g.blue } }
/// Rows of Open Games in view.
const BROWSE_ROWS: usize = 7;
/// What the server says of a game besides its options: `scen` the scenario's number, `team` the size of the teams (red,blue).
pub fn about<'a>(options: &'a str, key: &str) -> Option<&'a str> { options.split(';').find_map(|p| p.strip_prefix(key).and_then(|v| v.strip_prefix('='))) }
/// The rules of a game someone else started, for the player who may join: they play blue.
pub fn rules_of(g: &GameSummary) -> (String, [[String; 2]; 5]) {
    let o = Options::decode(&g.options);
    let who = |a: [bool; 2]| match a { [false, false] => "Nobody", [true, true] => "Both", [true, false] => "Red", _ => "Blue" };
    let per = |a: [i64; 2], unit: &str| if a[0] == a[1] { format!("{}{unit}", a[0]) } else { format!("red {}{unit}, blue {}{unit}", a[0], a[1]) };
    let team = about(&g.options, "team").and_then(|t| t.split_once(',')).and_then(|(r, b)| Some([r.parse().ok()?, b.parse().ok()?])).unwrap_or(if o.shareware { [8, 8] } else { [13, 13] });
    let sw = "Shareware rules".to_string();
    let (scen, more) = match about(&g.options, "scen") { Some(n) => (format!("Scenario #{n}"), if o.shareware { sw } else { String::new() }), None if o.shareware => (sw, String::new()), None => ("Scenario: None".into(), String::new()) };
    (format!("You play blue, {} plays red.", g.blue), [
        [scen, format!("People: red {}, blue {}", team[0], team[1])],
        [format!("Prison: {}", if o.prison { "Yes" } else { "No" }), format!("Captures to win: {}", per(o.flag_captures_needed.map(i64::from), ""))],
        [format!("Placement: {}", if g.placement { "On" } else { "Off" }), format!("Vision: {}", per(o.vision_pct.map(i64::from), "%"))],
        [format!("Darkness: {}", if o.darkness == [false; 2] { "None" } else { who(o.darkness) }), format!("Sees enemy flag: {}", who(o.flag_visible))],
        [more, format!("Sees enemy people: {}", who(o.people_visible))],
    ])
}
/// A whole map in a sunken frame of 410 x 210.
fn draw_map(app: &App, cv: &mut Canvas, fx: usize, fy: usize, t: &[u8]) {
    cv.rect(fx as i32, fy as i32, 410, 210, PINK); bevel(cv, fx as i32, fy as i32, 410, 210, false);
    for y in 0..100usize { for x in 0..200usize {
        let pat = app.atlas.mini_pattern(t.get(x * 100 + y).copied().unwrap_or(46));
        for k in 0..4 { cv.buf[(fy + 5 + y * 2 + k / 2) * W + fx + 5 + x * 2 + k % 2] = app.atlas.pal[pat[k] as usize]; }
    } }
}
const BEGUN: &str = "You already began a new game.  It is first in the list.  Finish and send it before you start another one.";
fn ends_path() -> String { format!("{}/.config/ctf-remake-ended.txt", crate::home_dir()) }
/// A game that was played to its end.
fn over(g: &GameSummary) -> bool { g.status == "finished" }
/// The file name for a map somebody else named: at most 8 letters or digits, as DOS has them.
fn clean_map(name: &str) -> String {
    let up = name.trim().to_ascii_uppercase(); let s: String = up.trim_end_matches(".MAP").chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-')).take(8).collect();
    format!("{}.MAP", if s.is_empty() || matches!(s.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (s.len() == 4 && (s.starts_with("COM") || s.starts_with("LPT"))) { "ONLINE" } else { &s })
}
/// Under the list, for the picked game: Rematch and Download this map; and the latter under an invitation.
const AGAIN_BTN: (i32, i32, i32, i32) = (340, 372, 76, 15);
const MAP_BTN: (i32, i32, i32, i32) = (426, 372, 150, 15);
const ASK_MAP: (i32, i32, i32, i32) = (308, 410, 149, 23);
/// The row of a new game that the server does not have yet.
const DRAFT: i64 = -1;
const LOCKED: &str = "The opening turn is already played.  Only the name can be changed.";
/// The buttons under the rules of an invitation, and the keys they stand for.
const ASK_BTNS: [((i32, i32, i32, i32), &str, u8, Key); 3] = [((104, 400, 82, 42), "Play", 1, Key::Enter), ((210, 410, 90, 23), "Decline", 0, Key::D), ((465, 399, 71, 44), "Back", 2, Key::Escape)];
/// Where Download this map stands for `g`: beside Resign in a running match.
fn map_btn(g: &GameSummary) -> (i32, i32, i32, i32) { if crate::stats::can_resign(g) { (342, MAP_BTN.1, MAP_BTN.2, MAP_BTN.3) } else { MAP_BTN } }
/// `other`: another first line than "You play blue, ...".
pub fn rules_box(app: &App, cv: &mut Canvas, r: (i32, i32, i32, i32), g: &GameSummary, other: Option<&str>) {
    cv.rect(r.0, r.1, r.2, r.3, PINK); bevel(cv, r.0, r.1, r.2, r.3, false);
    let (head, rows) = rules_of(g);
    app.atlas.gtext(cv, r.0 + 8, r.1 + 6, other.unwrap_or(&head), MAROON);
    for (k, [a, b]) in rows.iter().enumerate() { let y = r.1 + 26 + 17 * k as i32; app.atlas.gtext(cv, r.0 + 8, y, a, 0xFF_00_00_00); app.atlas.gtext(cv, r.0 + 168, y, b, 0xFF_00_00_00); }
}
/// Rows of Your Online Games in view, and the first one of them.
const LOBBY_ROWS: usize = 15;
const LOG_OUT: (i32, i32, i32, i32) = (420, 53, 74, 15);
/// The first row in view: it moves only as far as the selected row needs, so that nothing shifts under the mouse.
pub fn scrolled(top: &std::cell::Cell<usize>, sel: usize, rows: usize) -> usize { let t = top.get().clamp((sel + 1).saturating_sub(rows), sel); top.set(t); t }

/// Button rectangles per online screen: (rect, label, icon, key it stands for).
/// Withdraw in the list, on row `k` in view.
fn withdraw_rect(k: usize) -> (i32, i32, i32, i32) { (496, 105 + 16 * k as i32, 74, 14) }
/// A flat button one text row high.
pub fn row_button(app: &App, cv: &mut Canvas, r: (i32, i32, i32, i32), label: &str) {
    on_btn(r); let down = tapped(r) || (app.mdown && in_rect(r, app.mpos)); let k = 0xFF_00_00_00;
    cv.rect(r.0, r.1, r.2, r.3, PINK); bevel(cv, r.0, r.1, r.2, r.3, !down); cv.frame(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2, k);
    app.atlas.gtext(cv, r.0 + (r.2 - app.atlas.text_width(label)) / 2, r.1 - 1 + down as i32, label, MAROON);
}

fn screen_buttons(app: &App, s: Screen) -> Vec<((i32, i32, i32, i32), &'static str, u8, Key)> {
    match s {
        Screen::Login => vec![((156, 321, 112, 42), "Register", 1, Key::Enter), ((357, 320, 126, 44), "Cancel", 2, Key::Escape)],
        Screen::NewGame => vec![((142, 348, 82, 42), "Start", 1, Key::Enter), ((380, 347, 71, 44), "Cancel", 2, Key::Escape)],
        Screen::Combos => vec![(crate::newgame::CB_OK, "OK", 1, Key::Enter), (crate::newgame::CB_CANCEL, "Cancel", 2, Key::Escape)],
        Screen::Friends | Screen::Chat => crate::social::buttons(app, s),
        Screen::Global => crate::global::buttons(),
        Screen::Bots => vec![(crate::bots::PLAY, "Play", 1, Key::Enter), (crate::bots::BACK, "Back", 2, Key::Escape)],
        Screen::Browse => vec![((104, 376, 82, 42), "Join", 1, Key::Enter), ((210, 386, 90, 23), "Refresh", 0, Key::R), ((465, 375, 71, 44), "Back", 2, Key::Escape)],
        Screen::Lobby => vec![((64, 392, 72, 23), "Play", 0, Key::Enter), ((144, 392, 80, 23), "FlagBots", 0, Key::F7), ((232, 392, 56, 23), "Chat", 0, Key::F6), ((296, 392, 72, 23), "Refresh", 0, Key::R), ((376, 392, 121, 23), "Global chat", 0, Key::F8), ((64, 423, 72, 23), "Invite", 0, Key::N), ((144, 423, 98, 23), "Open game", 0, Key::O), ((250, 423, 74, 23), "Browse", 0, Key::J), ((332, 423, 96, 23), "Friends", 0, Key::F), if app.board_behind() { ((505, 402, 71, 44), "Back", 2, Key::Escape) } else { ((505, 402, 71, 44), "Close", 2, Key::Escape) }],
    }
}

pub fn draw_online(app: &App, cv: &mut Canvas) {
    let u = &app.ui;
    if let Some(t) = &u.bg { cv.buf[..W * H].copy_from_slice(t); } else { backdrop(cv); }
    let a = &app.atlas; crate::stats::no_names();
    if !u.stats.is_empty() { crate::stats::draw(app, cv); return draw_notes(app, cv); }
    match u.screen {
        Screen::Login => {
            dialog_ex(app, cv, 124, 101, 391, 278, "Online Play", (0, 1));
            cv.rect(157, 149, 325, 150, PINK); bevel(cv, 157, 149, 325, 150, false);
            field(app, cv, 174, 165, "Name:", &u.name, u.field == 0);
            field(app, cv, 174, 201, "Password:", &"*".repeat(u.password.len()), u.field == 1);
            a.gtext(cv, 174, 239, "New here? Pick a name and a password", MAROON);
            a.gtext(cv, 174, 255, "of 8+ characters, then press Register.", MAROON);
            a.gtext(cv, 174, 275, "Have an account? Log in the same way.", MAROON);
        }
        Screen::NewGame => {
            let bot = u.bot(); dialog_ex(app, cv, 100, 70, 440, 340, if bot.is_some() { "New Game Against a FlagBot" } else { "New Online Game" }, (0, 1));
            cv.rect(120, 110, 400, 222, PINK); bevel(cv, 120, 110, 400, 222, false);
            if let Some(b) = bot { a.gtext(cv, 136, 126, &format!("Opponent: {}  ({})", b.name, b.level), MAROON); a.gtext(cv, 136, 150, b.style, MAROON); }
            else { button(app, cv, (136, 122, 368, 23), if u.open { "Open game: anyone can join" } else { "Invite a player by name" }, 0, in_rect((136, 122, 368, 23), app.mpos));
            if u.open { a.gtext(cv, 136, 156, "It shows up under Browse for every player.", MAROON); }
            else { field(app, cv, 136, 152, "Invite:", &u.opp, true); } }
            let sw_folder = crate::gamefiles::is_shareware(&app.dir); let mb = pick_btn(sw_folder);
            button(app, cv, mb, &format!("Map: {}", u.map), 0, in_rect(mb, app.mpos));
            { let (x, y) = (mb.0 + mb.2 - 20, mb.1 + 9); cv.rect(x - 6, mb.1 + 4, 1, 15, SLATE); cv.rect(x - 5, mb.1 + 4, 1, 15, WHITE); for i in 0..5 { cv.rect(x + i, y + i, 9 - 2 * i, 1, 0xFF_00_00_00); } }
            button(app, cv, VIEW_BTN, "View", 0, in_rect(VIEW_BTN, app.mpos));
            if sw_folder {
                button(app, cv, SW_RULES_BTN, if u.sw_rules { "Rules: Shareware" } else { "Rules: Full game" }, 0, in_rect(SW_RULES_BTN, app.mpos));
            }
            let (pb, sb) = if sw_folder { (SW_PLACEMENT_BTN, SW_SCEN_BTN) } else { (PLACEMENT_BTN, SCEN_BTN) };
            button(app, cv, pb, &format!("Placement {}", if u.placement { "On" } else { "Off" }), 0, in_rect(pb, app.mpos));
            button(app, cv, COMBOS_BTN, "Combinations...", 0, in_rect(COMBOS_BTN, app.mpos));
            let sm = combo_summary(&u.opts);
            let (l1, l2) = sm.split_at(sm.find("  Flag").unwrap_or(sm.len()));
            a.gtext(cv, 136, 254, l1, MAROON); a.gtext(cv, 136, 270, l2.trim(), MAROON);
            a.gtext(cv, 136, 294, if u.placement && bot.is_some() { "The FlagBot arranges its team first." } else if u.placement { "Your opponent arranges their team first." } else { "You play the opening turn first." }, MAROON);
            button(app, cv, sb, &if u.scen == 0 { "Scenario: None".to_string() } else { format!("Scenario #{}", u.scen) }, 0, in_rect(sb, app.mpos));
            a.gtext(cv, 136, 310, &match app.scens().get(u.scen.wrapping_sub(1)) { Some(s) => format!("People: you {} (red), opponent {} (blue).", s.counts[0], s.counts[1]), None if sw_folder && u.sw_rules => "People: 8 a side.".to_string(), None => "Red and blue are set under Combinations.".to_string() }, MAROON);
        }
        Screen::Combos => {
            crate::newgame::draw_combos_view(app, cv, u.opts.darkness, u.opts.flag_visible, u.opts.people_visible, u.opts.vision_pct, u.opts.prison, u.opts.flag_captures_needed, false);
        }
        Screen::Browse => {
            dialog_ex(app, cv, 90, 40, 460, 400, "Open Games", (0, 1));
            a.gtext(cv, 104, 78, "Pick a game and press Join (you move next).", MAROON);
            let rows: Vec<(Vec<String>, bool)> = u.open_games.iter().enumerate().map(|(k, g)| {
                let o = Options::decode(&g.options);
                (vec![g.blue.clone(), g.map.clone(), about(&g.options, "scen").map_or("None".into(), |n| format!("#{n}")), if o.prison { "Yes" } else { "No" }.into()], k == u.open_sel)
            }).collect();
            let first = scrolled(&u.top, u.open_sel, BROWSE_ROWS).min(rows.len());
            list_box(app, cv, 104, 100, 432, 146, &[(8, "Started by"), (146, "Map"), (286, "Scenario"), (372, "Prison")], &rows[first..], "No open games. Start one with Open game.");
            for (k, g) in u.open_games.iter().enumerate().skip(first).take(BROWSE_ROWS) { crate::stats::name_at(app, cv, 112, 130 + 16 * (k - first) as i32, &g.blue, &g.blue, Some(k), if k == u.open_sel { PINK } else { 0xFF_00_00_00 }); }
            if let Some(g) = u.open_games.get(u.open_sel) { rules_box(app, cv, (104, 252, 432, 114), g, None); }
        }
        Screen::Bots => crate::bots::draw(app, cv),
        Screen::Friends => crate::social::draw_friends(app, cv),
        Screen::Chat => crate::social::draw_chat(app, cv),
        Screen::Global => crate::global::draw(app, cv),
        Screen::Lobby => {
            dialog_ex(app, cv, 50, 14, 540, 452, "Your Online Games", (0, 1));
            let t = format!("Logged in as {}.  Pick a game and press Play.", u.name); a.gtext(cv, 64, 52, if a.text_width(&t) <= 350 { &t } else { t.split("  ").next().unwrap_or("") }, MAROON);
            crate::stats::name_at(app, cv, 64 + a.text_width("Logged in as "), 52, &u.name, &u.name, None, MAROON); row_button(app, cv, crate::stats::MY_STATS, "My stats"); row_button(app, cv, LOG_OUT, "Log out");
            let rows: Vec<(Vec<String>, bool)> = u.games.iter().enumerate().map(|(k, g)| {
                let opp = foe_of(g, &u.name);
                let st = if g.id == DRAFT { "NOT SENT" } else if g.status == "open" { "OPEN" } else if g.status == "declined" { "declined" } else if over(g) { if g.your_turn { "YOU LOST" } else { "YOU WON" } } else if g.status != "active" { "game over" } else if g.invite { "INVITES YOU" } else if g.your_turn { "YOUR TURN" } else { "waiting" };
                (vec![opp.clone(), g.map.clone(), net::board_turn(g.turn_no, matches!(g.status.as_str(), "active" | "open" | "declined")).to_string(), st.to_string()], k == u.sel)
            }).collect();
            let first = scrolled(&u.top, u.sel, LOBBY_ROWS);
            list_box(app, cv, 64, 74, 512, 276, &[(8, "Opponent"), (160, "Map"), (296, "Turn"), (352, "State")], &rows[first.min(rows.len())..], "No games yet. Invite, Open game or Browse.");
            // an open game of your own: Withdraw stands in its row
            for (k, g) in u.games.iter().enumerate().skip(first).take(LOBBY_ROWS) { if g.status == "open" { row_button(app, cv, withdraw_rect(k - first), "Withdraw"); } }
            for (k, g) in u.games.iter().enumerate().skip(first).take(LOBBY_ROWS) { if g.id != DRAFT && g.status != "open" { let foe = foe_of(g, &u.name); crate::stats::name_at(app, cv, 72, 104 + 16 * (k - first) as i32, foe, foe, Some(k), if k == u.sel { PINK } else { 0xFF_00_00_00 }); } }
            a.gtext(cv, 64, 354, "Move within 14 days, or your opponent can claim the win.", MAROON); row_button(app, cv, crate::guide::AGAIN, "How to play");
            // new messages, at the newest game with that player
            for (k, g) in u.games.iter().enumerate().skip(first).take(LOBBY_ROWS) {
                let foe = foe_of(g, &u.name); let n = app.social.unread(foe);
                let has = |g: &net::GameSummary| g.status != "open" && !g.invite;
                if n > 0 && has(g) && !u.games[..k].iter().any(|x| has(x) && foe_of(x, &u.name) == foe) { let t = format!("{} new", n.min(99)); a.gtext(cv, 569 - a.text_width(&t), 104 + 16 * (k - first) as i32, &t, if k == u.sel { PINK } else { rgb(200, 0, 0) }); }
            }
            if let Some(g) = u.games.get(u.sel) { if over(g) { row_button(app, cv, AGAIN_BTN, "Rematch"); } let claim = crate::stats::can_claim(g); if claim { row_button(app, cv, crate::stats::CLAIM, "Claim win"); } if crate::stats::can_resign(g) { row_button(app, cv, crate::stats::RESIGN, "Resign"); }
                if !claim && app.map_button(g) { row_button(app, cv, map_btn(g), "Download this map"); } }
            a.gtext(cv, 64, 372, &match u.games.get(u.sel) { Some(g) if g.invite => "Press Play to see the rules, then play or decline.".to_string(), Some(g) if g.id == DRAFT => "Not sent yet.  Press Play to go on.".to_string(), Some(g) if u.again_sent.as_ref().map_or(false, |a| a.0 == g.id) && g.turn_no < 2 && !g.your_turn => format!("Rematch sent to {}.  Your opponent moves first.", foe_of(g, &u.name)), Some(g) if crate::stats::can_resign(g) => { let l = crate::stats::time_lines(g, &u.name); let room = if crate::stats::can_claim(g) { 266 } else if app.map_button(g) { 192 } else { 350 }; l.iter().find(|t| a.text_width(t) <= room).or(l.last()).cloned().unwrap_or_default() }, _ => format!("{} game(s)", u.games.len()) }, MAROON);
        }
    }
    let news = app.social.count(); let friends = if news > 0 { format!("Friends {}", news.min(99)) } else { "Friends".into() }; let n = app.social.global.unread; let global = if n > 0 { format!("Global chat {}", n.min(99)) } else { "Global chat".into() };
    let list: Vec<_> = screen_buttons(app, u.screen).into_iter().map(|b| (b.0, if u.screen == Screen::Login && u.to_title && b.3 == Key::Escape { "Single player" } else if b.3 == Key::F { &friends } else if b.3 == Key::F8 && u.screen == Screen::Lobby { &global } else { b.1 }, b.2)).collect();
    if u.screen != Screen::Combos && u.prev.is_none() { draw_buttons(app, cv, &list); } else { draw_buttons(app, cv, &[]); }
    if matches!(u.screen, Screen::Friends | Screen::Chat) { crate::social::draw_over(app, cv); }
    if u.screen == Screen::Global { crate::global::draw_over(app, cv); }
    if let Some(t) = &u.prev {
        // the chosen map as the game's global map shows it: every square as its 2 x 2 pattern
        dialog_ex(app, cv, 100, 70, 440, 340, &u.map, (0, 1)); // (as large as the screen it lies on)
        draw_map(app, cv, 115, 118, t);
        button(app, cv, PREV_OK, "OK", 1, true);
    }
    if let Some((g, d)) = &u.invite_ask {
        dialog_ex(app, cv, 90, 26, 460, 426, &format!("{} invites you to play on {}", g.blue, g.map), (0, 1));
        crate::stats::no_names(); let t = format!("{} invites you to play on {}", g.blue, g.map); crate::stats::name_at(app, cv, 90 + (459 - a.text_width(&t)) / 2, 33, &g.blue, &g.blue, None, MAROON);
        rules_box(app, cv, (104, 62, 432, 114), g, None);
        draw_map(app, cv, 115, 183, &d.terrain);
        let mut list = ASK_BTNS.map(|b| (b.0, b.1, b.2)).to_vec(); if u.ask_new { list.push((ASK_MAP, "Download this map", 0)); }
        draw_buttons(app, cv, &list);
    }
    if let Some(at) = u.map_drop.filter(|_| u.screen == Screen::NewGame) { draw_maps(app, cv, at); }
    if u.scen_ask.is_some() { crate::newgame::draw_scenario(app, cv, app.scens(), u.scen, Some(&app.scen_text())); }
    if u.out_ask { message_box(app, cv, "Log out?", &["You will need your password again.".to_string()], &[("OK", 1), ("NO", 2)]); }
    if let Some(g) = &u.again_ask { message_box(app, cv, "Rematch?", &App::again_lines(g, &u.name), &[("OK", 1), ("NO", 2)]); }
    draw_notes(app, cv);
}
/// The boxes over every online screen.
fn draw_notes(app: &App, cv: &mut Canvas) {
    let u = &app.ui;
    if let Some((g, claim)) = &u.end_ask { let (t, l) = crate::stats::ask_text(g, *claim, &u.name); message_box(app, cv, t, &l, &[("OK", 1), ("NO", 2)]); }
    if let Some(g) = u.over_box.as_ref().filter(|_| u.busy.is_none() && u.alert().is_none()) { let (t, l) = crate::stats::end_text(g, &u.name); end_box(app, cv, t, &l); }
    // no message banner: waiting is a title-only box, problems are a box with OK
    if let Some((w, _)) = &u.busy { message_box(app, cv, &format!("{w}..."), &[], &[]); }
    else if let Some(t) = u.alert() {
        let lines = app.alert_lines(t);
        message_box(app, cv, "Online Play", &lines, &[("OK", 1)]);
    }
}

/// A message box in the original's geometry (show_message 0x1C040 and the yes/no box 0x0CB06): 281 px wide at x 130, y 130; 103 px high with a title only,
/// 49 px more for a body of one line and 16 px per further line (text from y+52 at x+30 in a sunken inner box). One button: OK 69x42 centred 3 px right of
/// the middle; two buttons: OK 69x42 and NO 71x44 (a yes/no box is only 93 px high).
pub fn box_geometry(lines: usize, nbuttons: usize) -> (i32, i32, i32, i32, Vec<(i32, i32, i32, i32)>) {
    let (x, y, w) = (130, 130, 281);
    if nbuttons >= 2 {
        if lines == 0 {
            let h = 93; let by = y + h - 56;
            let mut v = vec![(x + 50, by + 2, 69, 42), (x + 159, by + 1, 71, 44)]; v.truncate(nbuttons);
            return (x, y, w, h, v);
        }
        let h = 140 + 16 * (lines as i32 - 1);
        let mut v = vec![(x + 50, y + h - 58, 69, 42), (x + 159, y + h - 59, 71, 44)]; v.truncate(nbuttons);
        return (x, y, w, h, v);
    }
    let h = if lines == 0 { 103 } else { 103 + 49 + 16 * (lines as i32 - 1) };
    (x, y, w, h, vec![(x + 103, y + (h - 1) - if lines == 0 { 60 } else { 58 } + 2, 69, 42)])
}
pub fn message_box(app: &App, cv: &mut Canvas, title: &str, lines: &[String], buttons: &[(&str, u8)]) {
    let (x, y, w, h, rects) = box_geometry(lines.len(), buttons.len());
    dialog_ex(app, cv, x, y, w, h, title, (0, 1));
    if !lines.is_empty() {
        let (bx, by) = (x + 15, y + 40);
        let bh = if buttons.len() >= 2 { 11 + 16 * lines.len() as i32 } else { (h - 1) - 71 - 40 + 1 };
        cv.rect(bx, by, w - 30, bh, PINK); bevel(cv, bx, by, w - 30, bh, false);
        for (i, l) in lines.iter().enumerate() { app.atlas.gtext(cv, x + 30, y + if buttons.len() >= 2 { 45 } else { 52 } + i as i32 * 16, l, MAROON); }
    }
    let list: Vec<_> = rects.iter().zip(buttons).map(|(r, b)| (*r, b.0, b.1)).collect();
    if buttons.len() >= 2 && !lines.is_empty() {
        // boxes with body lines (Probability, Look At Other Side?): the NO label sits 1 px lower than in the title-only boxes (checked against captures of both)
        let any = list.iter().any(|b| in_rect(b.0, app.mpos));
        for (k, (r, l, i)) in list.iter().enumerate() { let o = in_rect(*r, app.mpos) || (k == 0 && !any); if k == 1 { button_ex(app, cv, *r, l, *i, o, Some((if *l == "NO" { 39 } else { 31 }, 15))); } else { button(app, cv, *r, l, *i, o); } }
        return;
    }
    if buttons.len() >= 2 {
        // title-only yes/no boxes: the NO label sits 1 px lower than the generic rule (checked on Stop Demo? and the playback boxes)
        let any = list.iter().any(|b| in_rect(b.0, app.mpos));
        for (k, (r, l, i)) in list.iter().enumerate() { let o = in_rect(*r, app.mpos) || (k == 0 && !any); if k == 1 && *l == "NO" { button_ex(app, cv, *r, l, *i, o, Some((39, 15))); } else { button(app, cv, *r, l, *i, o); } }
        return;
    }
    draw_buttons(app, cv, &list);
}

/// The button beside OK in the box at the end of an online game (`lines` of text), and the one in the panel of the review.
pub fn again_rect(lines: usize) -> (i32, i32, i32, i32) { let r = box_geometry(lines, 2).4[1]; (r.0 - 9, r.1 + 11, 89, 23) }
pub const REVIEW_AGAIN: (i32, i32, i32, i32) = (512, 255, 89, 21);
/// "You WON the game!" / "You LOST the game!" of an online game: as the original's box, with Rematch.
pub fn end_box(app: &App, cv: &mut Canvas, title: &str, lines: &[String]) {
    let (x, y, w, h, r) = box_geometry(lines.len(), 2); let again = again_rect(lines.len());
    dialog_ex(app, cv, x, y, w, h, title, (0, 1));
    let bh = 11 + 16 * lines.len() as i32; cv.rect(x + 15, y + 40, w - 30, bh, PINK); bevel(cv, x + 15, y + 40, w - 30, bh, false);
    for (i, l) in lines.iter().enumerate() { app.atlas.gtext(cv, x + 30, y + 45 + i as i32 * 16, l, MAROON); }
    let on = in_rect(again, app.mpos); button(app, cv, r[0], "OK", 1, !on); button(app, cv, again, "Rematch", 0, on);
}

/// The name table of a saved game; the plain order unless it holds every name of each side once.
pub fn names_in(t: &[u8; 48]) -> [u8; 48] {
    let plain: [u8; 48] = std::array::from_fn(|i| i as u8);
    let whole = |s: usize| { let mut v = t[s * PER_SIDE..(s + 1) * PER_SIDE].to_vec(); v.sort(); v == plain[s * PER_SIDE..(s + 1) * PER_SIDE] };
    if whole(0) && whole(1) { *t } else { plain }
}

/// A computer's team gets its 24 names in a new order (0x22550): for each person rand() % 24, or the next name still free.
pub fn shuffle_names_in(t: &mut [u8; 48], side: usize, seed: u32) {
    let mut r = Lcg(seed ^ 0x2255);
    let mut used = [false; PER_SIDE];
    for i in 0..PER_SIDE {
        let mut n = (r.next() % PER_SIDE as i32) as usize;
        while used[n] { n = (n + 1) % PER_SIDE; }
        used[n] = true; t[side * PER_SIDE + i] = (side * PER_SIDE + n) as u8;
    }
}

/// `CTF_AGAINTEST=<step>` with a private server in CTF_SERVER and a game folder that may be written to: step 1 starts a game on a map of its own;
/// after that game was marked as finished in the database, step 2 downloads the map and plays the rematch up to the invitation, all by clicks.
pub fn again_test(app: &mut App) {
    assert!(app.ui.client.base.starts_with("http://127.0.0.1"), "private server only");
    fn wait(app: &mut App) { for _ in 0..500 { if app.ui.busy.is_none() { return; } std::thread::sleep(std::time::Duration::from_millis(10)); app.online_poll(); } panic!("no answer"); }
    fn login(app: &mut App, name: &str) { app.title = None; app.tmenu = None; app.mode = Mode::Online; app.ui.name = name.into(); app.ui.password = "abcdefgh12".into(); app.ui.status.clear(); app.do_auth(); wait(app); wait(app); assert!(app.ui.client.token.is_some(), "{}", app.ui.status); app.ui.screen = Screen::Lobby; }
    fn click(app: &mut App, r: (i32, i32, i32, i32)) { app.online_click(r.0 + r.2 / 2, r.1 + r.3 / 2); wait(app); }
    fn notice(app: &mut App) -> String { let t = app.ui.alert().unwrap_or("").to_string(); app.ui.notice = None; app.ui.status.clear(); t }
    use crate::PER_SIDE;
    let dir = app.dir.clone(); let mut t = load_terrain(&dir, "BADLAND1.MAP").unwrap(); for k in 0..40 { t[5000 + k] = 46; }
    let sw = crate::gamefiles::is_shareware(&dir);
    let opts = Options { prison: true, vision_pct: [80, 80], shareware: sw, ..Default::default() }.encode() + ";scen=2";
    if std::env::var("CTF_AGAINTEST").as_deref() == Ok("1") {
        login(app, "Bob"); login(app, "Alice");
        app.play_draft(crate::keep::Draft { opp: "Bob".into(), sw, scen: 2, map: "HILLFORT.MAP".into(), seed: 5, options: opts, terrain: t, ..Default::default() });
        app.end_turn(); wait(app); wait(app); assert!(app.ui.games.len() == 1, "{}", app.ui.status); println!("AGAINTEST step 1 ok"); return;
    }
    let pic = |app: &mut App, n: &str| { let mut cv = Canvas { buf: vec![0; W * H], w: W, h: H }; crate::draw(app, &mut cv, crate::Filter::Off, false); let mut b = format!("P6 {W} {H} 255\n").into_bytes(); for p in &cv.buf { b.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]); } let _ = std::fs::write(format!("{}/{n}.ppm", crate::home_dir()), b); };
    // "3": the winning walk with keys; "3m" / "3c": with the mouse, modern and original controls; "3w" / "3w2": stops before it, for a try by hand (Dora); 2 = two captures to win
    let how = std::env::var("CTF_AGAINTEST").unwrap_or_default();
    if how.starts_with('3') {
        // a game with Alice's flag near the line and a runner of Bob's beside it: Bob wins with his first turn, the server agrees
        let mut t = load_terrain(&dir, "BADLAND1.MAP").unwrap(); for c in 92..108usize { for r in 44..56usize { t[c * 100 + r] = 46; } }
        login(app, "Dora"); login(app, "Carl");
        app.play_draft(crate::keep::Draft { opp: "Dora".into(), map: "HILLFORT.MAP".into(), seed: 9, options: Options { flag_captures_needed: [1 + how.ends_with('2') as u32; 2], ..Default::default() }.encode(), terrain: t.clone(), ..Default::default() });
        let who = (PER_SIDE..2 * PER_SIDE).filter(|&i| app.g.persons[i].status == Status::Free).max_by_key(|&i| app.g.persons[i].attrs.movement).unwrap();
        for i in 0..2 * PER_SIDE { let p = &mut app.g.persons[i]; if i != who && p.status == Status::Free && (90..110).contains(&p.col) && (44..56).contains(&p.row) { p.row = if i < PER_SIDE { 10 } else { 12 }; p.col = if i < PER_SIDE { 10 + i as i32 } else { 150 + i as i32 - PER_SIDE as i32 }; } }
        app.g.flags[0] = (50, 98); app.g.persons[who].row = 50; app.g.persons[who].col = 101; app.g.persons[who].stance = 3;
        app.actions.clear(); app.log.clear(); let start = app.build_save(false); app.rng = ctf_verify::turn_rng(ctf_verify::seed_from_bytes(&start)); app.start_snapshot = Some(start.clone()); app.ui.draft.as_mut().unwrap().start = start;
        app.end_turn(); wait(app); wait(app); assert!(app.ui.games.len() == 1, "{}", app.ui.status);
        if how.starts_with("3w") { println!("AGAINTEST ready"); return; }
        app.ui.client.token = None; login(app, "Dora"); app.online_keys(&[Key::Enter], false); wait(app); assert!(app.ui.invite_ask.is_some(), "{}", app.ui.status); app.ask_key(Key::Enter); wait(app);
        app.mode = Mode::Play; app.popup = None; app.sel = who; if app.g.persons[who].stance != 3 { app.set_stance(3); }
        if how == "3" { for _ in 0..3 { app.popup = None; app.step_now(ctf_rules::game::Dir::W); app.step_anim = None; app.anim = None; } }
        else {
            app.opts.modern = how == "3m"; app.center_on(who); app.hold = Some((50, 98));
            for _ in 0..3 { app.popup = None; app.hold_step(); app.step_anim = None; app.anim = None; }
        }
        assert!(app.won_fill.is_some() && app.filled() == 0.0 && app.filling(), "the flags do not fill in"); app.fill_t = None;
        assert!(app.mode == Mode::Won && app.end_box() && app.ended.as_ref().map_or(false, |e| !e.lost), "not won: {:?} {:?}", app.g.persons[who], app.popup); pic(app, "won");
        app.rematch_here(); for _ in 0..4 { wait(app); }
        // one press: the won turn and the rematch are both with the server, and the list shows the new game
        for _ in 0..3 { wait(app); }
        let one = |app: &App, foe: &str| app.mode == Mode::Online && app.online.is_none() && app.ui.unsent.is_none() && crate::keep::Draft::read(&app.ui.name).is_none() && app.ui.games.iter().filter(|g| g.status == "active").count() == 1 && app.ui.games.get(app.ui.sel).map_or(false, |g| !over(g) && !g.your_turn && g.turn_no == 1 && foe_of(g, &app.ui.name) == foe) && app.ui.again_sent.as_ref().map_or(false, |a| a.1 == foe);
        assert!(one(app, "Carl") && app.ui.games.len() == 1, "no rematch after the win: {} {:?} {:?}", app.ui.status, app.ui.notice, app.ui.games); pic(app, "sent");
        app.alerts_look(); assert!(app.ui.games.len() == 1, "a won game came back"); app.ui.client.token = None; login(app, "Carl"); app.ui.sel = app.ui.games.iter().position(over).unwrap(); let g = app.ui.games[app.ui.sel].clone(); assert!(g.your_turn); pic(app, "list");
        // the rematch opens, and the opponent makes the first real move
        { let inv = app.ui.games.iter().find(|g| g.invite).unwrap().id; app.fetch_turn(inv); wait(app); assert!(app.ui.invite_ask.is_some()); pic(app, "invite"); app.ui.invite_ask = None; let c = app.ui.client.clone(); c.decline_game(inv).unwrap(); app.refresh_games(); wait(app); app.ui.sel = app.ui.games.iter().position(over).unwrap(); }
        for k in 0..2 {
            app.ui.sel = app.ui.games.iter().position(over).unwrap(); app.online_keys(&[Key::Enter], false); wait(app); assert!(app.mode == Mode::Playback && app.online.is_none(), "{}", app.ui.status);
            app.popup = None; app.playback_cancel(); assert!(app.end_box() && app.ended.as_ref().map_or(false, |e| e.lost)); assert!(k == 0 || app.held_scores.as_ref().map_or(false, |s| s.queue.is_empty()), "the score is offered twice");
            if k == 0 { pic(app, "lost"); app.popup = None; app.eog = 1; app.eog_keys(&[Key::Enter]); app.gmap = false; pic(app, "review"); app.eog_keys(&[Key::E]); app.scores_ui = None; app.leave_finished_game(); wait(app); assert!(app.mode == Mode::Online && app.ended.is_none() && !app.ui.games.iter().any(over), "a lost game that was seen is still listed"); app.alerts_look(); assert!(!app.ui.games.iter().any(over), "a lost game came back"); app.ui.again_row = Some(g.id); app.refresh_games(); wait(app); }
        }
        app.rematch_here(); for _ in 0..6 { wait(app); }
        assert!(one(app, "Dora"), "no rematch after the loss: {} {:?} {:?}", app.ui.status, app.ui.notice, app.ui.games);
        // a rematch that cannot begin leaves the game in the list
        app.play_draft(crate::keep::Draft { opp: "Dora".into(), map: "HILLFORT.MAP".into(), seed: 3, options: Options::default().encode(), terrain: t.clone(), ..Default::default() });
        app.mode = Mode::Online; app.online = None; app.ui.screen = Screen::Lobby; app.ui.again_row = Some(g.id); app.ui.again_id = Some(g.id); app.refresh_games(); wait(app); assert!(app.ui.notice.is_some() && app.ui.games.iter().any(over));
        println!("AGAINTEST step 3 ok"); return;
    }
    if std::env::var("CTF_AGAINTEST").as_deref() == Ok("4") {
        // Gina captures (or loses) one of Fred's people beside her runner: Fred's next turn waits, its playback shows it
        let mut t = load_terrain(&dir, "BADLAND1.MAP").unwrap(); for c in 92..118usize { for r in 40..60usize { t[c * 100 + r] = 46; } }
        login(app, "Gina"); login(app, "Fred");
        app.play_draft(crate::keep::Draft { opp: "Gina".into(), map: "BADLAND1.MAP".into(), seed: 9, options: Options::default().encode(), terrain: t, ..Default::default() });
        let pick = |app: &App, r: std::ops::Range<usize>| r.filter(|&i| app.g.persons[i].status == Status::Free).max_by_key(|&i| app.g.persons[i].attrs.movement).unwrap();
        let (a, d) = (pick(app, PER_SIDE..2 * PER_SIDE), pick(app, 0..PER_SIDE));
        for (i, c) in [(a, 108), (d, 98)] { let p = &mut app.g.persons[i]; p.row = 50; p.col = c; p.stance = 3; }
        app.actions.clear(); app.log.clear(); let start = app.build_save(false); app.rng = ctf_verify::turn_rng(ctf_verify::seed_from_bytes(&start)); app.start_snapshot = Some(start.clone()); app.ui.draft.as_mut().unwrap().start = start;
        app.mode = Mode::Play; app.sel = d; for _ in 0..6 { app.popup = None; app.step_now(ctf_rules::game::Dir::E); app.step_anim = None; }
        app.end_turn(); wait(app); wait(app); assert!(app.ui.games.len() == 1, "{}", app.ui.status);
        app.ui.client.token = None; login(app, "Gina"); app.online_keys(&[Key::Enter], false); wait(app); app.ask_key(Key::Enter); wait(app);
        app.mode = Mode::Play; app.popup = None; app.sel = a; if app.g.persons[a].stance != 3 { app.set_stance(3); }
        for _ in 0..4 { app.popup = None; if app.confirm.is_none() { app.step_now(ctf_rules::game::Dir::W); } app.step_anim = None; app.anim = None; }
        assert!(app.confirm.is_some(), "nobody to capture"); app.do_capture(); app.end_turn(); wait(app); wait(app); assert!(app.ui.unsent.is_none(), "{}", app.ui.status);
        app.ui.client.token = None; login(app, "Fred"); println!("AGAINTEST step 4 ok"); return;
    }
    login(app, "Bob"); assert!(over(&app.ui.games[0]) && app.map_button(&app.ui.games[0].clone()));
    click(app, MAP_BTN); let n = notice(app); assert!(n.starts_with("HILLFORT.MAP is now"), "{n}");
    assert!(load_terrain(&dir, "HILLFORT.MAP").unwrap() == t, "the saved map differs"); assert!(!app.map_button(&app.ui.games[0].clone()));
    // another map under that name stays as it is
    let mut u = t.clone(); u[7000] = 46; u[7001] = 46; u[7002] = 47; let mine = std::fs::read(format!("{dir}/HILLFORT.MAP")).unwrap();
    app.keep_map("hillfort.map", &u); let n = notice(app); assert!(n.ends_with("saved as HILLFOR2.MAP."), "{n}");
    assert!(load_terrain(&dir, "HILLFOR2.MAP").unwrap() == u && std::fs::read(format!("{dir}/HILLFORT.MAP")).unwrap() == mine);
    app.keep_map("../../x y/..\\evil.sh", &u); let n = notice(app); assert!(n.starts_with("XYEVILSH.MAP"), "{n}"); std::fs::remove_file(format!("{dir}/XYEVILSH.MAP")).unwrap(); std::fs::remove_file(format!("{dir}/HILLFOR2.MAP")).unwrap(); std::fs::remove_file(format!("{dir}/HILLFORT.MAP")).unwrap();
    // NO leaves everything as it is; OK begins the opening turn, without the map in the folder
    let rects = box_geometry(3, 2).4;
    click(app, AGAIN_BTN); assert!(app.ui.again_ask.is_some()); click(app, rects[1]); assert!(app.ui.again_ask.is_none() && app.online.is_none());
    click(app, AGAIN_BTN); click(app, rects[0]);
    wait(app); wait(app); assert!(app.ui.games.len() == 2 && app.online.is_none() && app.ui.unsent.is_none(), "{}", app.ui.status);
    let g = app.ui.games[app.ui.sel].clone(); assert!(app.ui.again_sent.as_ref().map(|a| (a.0, a.1.as_str(), a.2)) == Some((g.id, "Alice", false)) && !g.placement && about(&g.options, "scen") == Some("2") && Options::decode(&g.options).encode() == Options::decode(&opts).encode(), "{g:?}");
    // the other player asks for a rematch too: the invitation comes up, with its map to download
    app.ui.client.token = None; login(app, "Alice"); assert!(!app.ui.games.iter().any(over), "a won game is still listed"); app.ui.again_row = Some(1); app.refresh_games(); wait(app); app.ui.sel = app.ui.games.iter().position(over).unwrap();
    click(app, AGAIN_BTN); assert!(app.ui.invite_ask.is_some() && app.ui.ask_new && app.ui.again_ask.is_none());
    click(app, ASK_MAP); let n = notice(app); assert!(n.starts_with("HILLFORT.MAP is now"), "{n}"); assert!(load_terrain(&dir, "HILLFORT.MAP").unwrap() == t && !app.ui.ask_new && app.ui.invite_ask.is_some());
    click(app, ASK_BTNS[0].0); assert!(matches!(app.online, Some(Online::Game { .. })), "{}", app.ui.status);
    println!("AGAINTEST step 2 ok");
}

#[cfg(test)]
mod rules_tests {
    use super::*;
    #[test]
    fn the_rules_before_joining() {
        let g = |o: &str| GameSummary { id: 1, blue: "ann".into(), red: "(open)".into(), map: "m".into(), turn_no: 1, your_turn: false, status: "open".into(), placement: false, options: o.into(), invite: false, how: String::new(), idle: None };
        let (h, r) = rules_of(&g("rules=5;caps=1,2;prison=1;vis=100,60;flag=0,1;ppl=0,0;dark=1,1;team=12,6;scen=5"));
        assert_eq!(h, "You play blue, ann plays red.");
        assert_eq!(r.concat(), ["Scenario #5", "People: red 12, blue 6", "Prison: Yes", "Captures to win: red 1, blue 2", "Placement: Off", "Vision: red 100%, blue 60%", "Darkness: Both", "Sees enemy flag: Blue", "", "Sees enemy people: Nobody"]);
        // a game from before the server told the teams
        assert_eq!(rules_of(&g("rules=5")).1[0], ["Scenario: None", "People: red 13, blue 13"]);
        assert_eq!(rules_of(&g("rules=5;sw=1")).1[0], ["Shareware rules", "People: red 8, blue 8"]);
        let r = rules_of(&g("rules=6;sw=1;team=24,20;scen=12")).1; assert_eq!((r[0][0].as_str(), r[4][0].as_str()), ("Scenario #12", "Shareware rules"));
    }
    #[test]
    fn map_names_from_outside() {
        for (a, b) in [("hillfort.map", "HILLFORT.MAP"), ("..\\..\\a/b.map", "AB.MAP"), ("", "ONLINE.MAP"), ("con.map", "ONLINE.MAP"), ("averylongname.map", "AVERYLON.MAP")] { assert_eq!(super::clean_map(a), b); }
    }
}
