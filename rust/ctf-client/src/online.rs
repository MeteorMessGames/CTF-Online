//! Online play screens and glue: login, lobby, new game, opening the opponent's turn, sending your own.
//! The server only stores turn files (the same bytes the original game writes).

use super::*;
use crate::net::{self, Client, GameSummary};
use std::sync::mpsc::Receiver;

#[derive(PartialEq, Clone, Copy)]
pub enum Screen { Login, Lobby, NewGame, Browse, Combos, Friends, Chat }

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
    Roster(net::Roster),
}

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
    pub client: Client,
    pub screen: Screen,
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
    pub placement: bool,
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
        let ui = OnlineUi { prev: None, to_title: false, client, screen, name, password: String::new(), field: 0, games: vec![], sel: 0, opp: String::new(), open: false, open_games: vec![], open_sel: 0, placement: false, sw_rules: true, opts: Options::default(), opts_backup: Options::default(), map: "BADLAND1.MAP".into(), status: String::new(), busy: None, back: Mode::Pass, new_from: Screen::Lobby, foe: String::new(), top: Default::default(), notice: None, bg: None };
        if legacy && !ui.client.base.is_empty() { ui.save_cfg(); }
        ui
    }
    pub fn logged_out(&mut self) { self.client.token = None; self.save_cfg(); self.screen = Screen::Login; }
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
        self.ui.back = std::mem::replace(&mut self.mode, Mode::Online);
        if self.ui.bg.is_none() { self.ui.bg = load_title(&self.dir); }
    }
    /// Play on the turn banner: the waiting turn of game `id`, by way of the online list.
    pub fn play_turn(&mut self, id: i64) {
        self.picker = None; self.menu = None; self.title = None; self.tmenu = None;
        if self.mode != Mode::Online { self.enter_online(); }
        self.ui.screen = Screen::Lobby;
        if self.ui.busy.is_some() { return; }
        self.fetch_turn(id);
    }
    fn fetch_turn(&mut self, id: i64) { let c = self.ui.client.clone(); self.start("Fetching turn", move || c.get_game(id), |(s, d)| Reply::Opened(s, d)); }

    pub fn open_online(&mut self) {
        if self.mode == Mode::Online { return; }
        self.enter_online();
        if self.ui.screen == Screen::Lobby && self.ui.busy.is_none() { self.refresh_games(); }
    }

    /// Start-up: with a server address configured and nobody logged in, the login screen comes up over the title picture.
    pub fn login_on_open(&mut self) {
        if self.title.is_none() || self.ui.client.base.is_empty() || self.ui.client.token.is_some() { return; }
        self.title = None; self.tmenu = None; self.ui.to_title = true; self.open_online();
    }

    /// Forget the login here and tell the server.
    pub fn log_out(&mut self) {
        if self.ui.client.token.is_some() { let c = self.ui.client.clone(); std::thread::spawn(move || { let _ = c.logout(); }); }
        self.ui.client.token = None; self.ui.save_cfg(); self.ui.screen = Screen::Login; self.ui.games.clear();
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
    fn cycle_map(&mut self, fwd: bool) {
        let maps = crate::newgame::list_maps(&self.dir);
        if maps.is_empty() { self.ui.status = "No .MAP files in the game folder".into(); return; }
        let i = maps.iter().position(|m| m.eq_ignore_ascii_case(&self.ui.map));
        let n = match (i, fwd) { (None, _) => 0, (Some(i), true) => (i + 1) % maps.len(), (Some(i), false) => (i + maps.len() - 1) % maps.len() };
        self.ui.map = maps[n].clone();
    }

    pub fn refresh_games(&mut self) {
        let c = self.ui.client.clone();
        self.start("Loading games", move || c.list_games(), Reply::Games);
    }

    fn do_auth(&mut self, register: bool) {
        if self.ui.client.base.is_empty() { self.ui.status = "Cannot reach the game server".into(); return; }
        let (c, n, p) = (self.ui.client.clone(), self.ui.name.clone(), self.ui.password.clone());
                if register { self.start("Registering", move || c.register(&n, &p), Reply::Token); }
        else { self.start("Logging in", move || c.login(&n, &p), Reply::Token); }
    }

    /// Per-frame: collect the worker's answer.
    pub fn online_poll(&mut self) {
        let Some((what, rx)) = &self.ui.busy else { return };
        let r = match rx.try_recv() { Ok(r) => r, Err(std::sync::mpsc::TryRecvError::Empty) => return, Err(_) => Err("worker stopped".to_string()) };
        let what = *what;
        self.ui.busy = None;
        match r {
            Err(e) => { self.ui.status = format!("{what} failed: {e}"); if e.contains("invalid token") { self.ui.logged_out(); } }
            Ok(Reply::Token(t)) => {
                self.ui.client.token = Some(t); self.ui.password.clear(); self.ui.save_cfg();
                self.ui.screen = Screen::Lobby; self.ui.status = "Logged in".into(); self.refresh_games();
            }
            Ok(Reply::Games(g)) => {
                self.ui.status = if g.is_empty() { "No games yet - N invites a player, O starts an open game".into() } else { format!("{} game(s)", g.len()) };
                self.ui.sel = self.ui.sel.min(g.len().saturating_sub(1));
                self.alerts_saw(&g); self.social.now(); // (a new opponent, or one more turn: who can chat)
                self.ui.games = g;
            }
            Ok(Reply::Opened(sum, _)) if Options::decode(&sum.options).rules > ctf_rules::game::RULES_VERSION => { self.ui.status = "This game uses newer rules than this program. Update the client to play it.".into(); }
            Ok(Reply::Opened(sum, _)) if !sum.your_turn => { self.refresh_games(); } // played or ended elsewhere in the meantime
            Ok(Reply::Opened(sum, data)) => {
                let (start, done) = self.keep_open(sum.id, sum.turn_no, data.seed, (data.start.clone(), data.actions.clone()));
                let file = if start.is_empty() { &data.turn_file } else { &start };
                self.alerts_saw(std::slice::from_ref(&sum)); self.ui.foe = foe_of(&sum, &self.ui.name).clone(); self.social.now(); self.ui.to_title = false; match load_save_with(&self.dir.clone(), file, true, Some(data.terrain.clone()).filter(|t| !t.is_empty()), Some(Options::decode(&sum.options))) {
                Ok(l) => { self.apply_loaded(l, true); self.rng = ctf_verify::turn_rng(data.seed); self.actions.clear(); self.start_snapshot = Some(start.clone()).filter(|s| !s.is_empty()); self.apply_darkness(); self.update_explored(); self.online = Some(Online::Game { id: sum.id }); self.mode = if self.viewer_log.is_empty() { Mode::Play } else { Mode::Playback }; self.msgs.clear(); let n = self.side() + 1; self.msg(format!("Online game {} vs {} - your turn (player {n})", sum.id, if sum.blue == self.ui.name { &sum.red } else { &sum.blue }));
                    // (with the Placement option turns 1 and 2 begin before anybody has moved; without it the creator has played before the game is sent)
                    if done.is_empty() && self.viewer_log.is_empty() && sum.turn_no > if sum.placement { 2 } else { 0 } { self.playback_empty(); }
                    self.keep_redo(&done);
                    if sum.placement && sum.turn_no <= 2 && start.is_empty() { let a = if sum.turn_no == 1 { placement::After::SendTurn } else { placement::After::Play }; let s = self.side(); self.begin_placement(vec![s], a); } }
                Err(e) => self.ui.status = format!("Cannot open that turn: {}", e.replace('\n', " ")),
            } },
            Ok(Reply::Created(id)) => { self.online = None; self.ui.screen = Screen::Lobby; self.ui.status = if self.ui.open { format!("Open game {id} posted - waiting for someone to join") } else { format!("Game {id} created - waiting for your opponent") }; self.refresh_games(); }
            Ok(Reply::Open(g)) => {
                self.ui.status = if g.is_empty() { "No open games right now".into() } else { format!("{} open game(s) - pick one and press Enter to join", g.len()) };
                self.ui.open_sel = self.ui.open_sel.min(g.len().saturating_sub(1));
                self.ui.open_games = g;
            }
            Ok(Reply::Joined(sum)) => { self.ui.screen = Screen::Lobby; self.ui.status = format!("Joined game {} - open it from the list (it is your turn)", sum.id); self.refresh_games(); }
            Ok(Reply::Declined) => self.refresh_games(),
            Ok(Reply::Roster(r)) => { self.ui.status.clear(); self.took_roster(r); }
            Ok(Reply::Cancelled) => { self.ui.status = "Open game withdrawn".into(); self.refresh_games(); }
            Ok(Reply::Sent(_)) => { if let Some(Online::Game { id }) = self.online { crate::keep::forget(id); } self.online = None; self.ui.screen = Screen::Lobby; self.ui.status = "Turn sent - waiting for your opponent".into(); self.refresh_games(); }
        }
    }

    /// Replace the board with a loaded turn file / saved game.
    pub fn apply_loaded(&mut self, l: Loaded, turn_file: bool) {
        self.flip_col = false;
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

    fn start_new_online(&mut self) {
        let map = self.ui.map.trim().to_string();
        let opp = self.ui.opp.trim().to_string();
        let open = self.ui.open;
        if !open && opp.is_empty() { self.ui.status = "Type the name of the player to invite, or switch to an open game".into(); return; }
        let opp = if open { String::new() } else { opp };
        let find = |n: &str| std::fs::read_dir(&self.dir).ok().and_then(|d| d.filter_map(|e| e.ok()).map(|e| e.file_name().to_string_lossy().to_string()).find(|f| f.eq_ignore_ascii_case(n)));
        let builtin = map.eq_ignore_ascii_case(crate::gamefiles::BUILTIN_MAP) && crate::gamefiles::is_shareware(&self.dir);
        let Some(file) = (if builtin { Some(crate::gamefiles::BUILTIN_MAP.to_string()) } else { find(&map) }) else { self.ui.status = format!("Map {map} not found in the game folder"); return };
        let terrain = match load_terrain(&self.dir, &file) { Ok(t) => t, Err(e) => { self.ui.status = e; return } };
        let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(1);
        let sw = self.sw_game();
        // the shareware game has none of the customizing options and a fixed team of 8 a side
        let opts = if sw { ctf_rules::game::Options::shareware() } else { self.ui.opts.clone() };
        let sw_scenario = ctf_rules::scenario::shareware();
        let scenario = if sw { Some(&sw_scenario) } else { None };
        // only the invited side arranges its team, so only its layout is the fixed column
        let hand = [false, self.ui.placement && !sw];
        self.begin_board(terrain.clone(), &file, opts.clone(), seed, [7, 7], scenario, hand, [None; 2]);
        let placement = self.ui.placement && !sw;
        // the server replays the opening turn from this layout, with a seed derived from it
        let start = self.build_save(false);
        self.rng = ctf_verify::turn_rng(ctf_verify::seed_from_bytes(&start));
        self.actions.clear();
        self.start_snapshot = Some(start);
        self.online = Some(Online::New { opponent: opp, placement, options: opts.encode(), terrain });
        if placement {
            // no opening turn: the fresh layout goes to the opponent, who arranges their team first
            self.end_turn();
            return;
        }
        self.ui.to_title = false;
        self.mode = Mode::Play; self.msgs.clear(); self.msg(if open { "New open game: play your opening turn, then End turn (Enter) posts it for anyone to join".to_string() } else { "New online game: play your opening turn, then End turn (Enter) sends it".to_string() });
    }

    /// Called right after a turn ended in an online game: send the turn file and go to the lobby.
    pub fn send_turn(&mut self) {
        let Some(on) = self.online.clone() else { return };
        self.keep = None; // (the file stays until the server has the turn)
        let bytes = self.build_save(false);
        let proof = net::Proof { actions: ctf_verify::encode_actions(&self.actions), start: self.start_snapshot.take().unwrap_or_default() };
        self.actions.clear();
        let c = self.ui.client.clone();
        self.mode = Mode::Online; self.ui.back = Mode::Pass; self.ui.screen = Screen::Lobby;
        match on {
            Online::Game { id } => self.start("Sending turn", move || c.submit_turn(id, &bytes, &proof), Reply::Sent),
            Online::New { opponent, placement, options, terrain } => self.start("Creating game", move || c.create_game(&opponent, &bytes, placement, &options, &proof, &terrain), Reply::Created),
        }
    }

    /// A left click at screen point (x, y): buttons act like their keys, wells take focus, list rows select (a second click opens).
    pub fn online_click(&mut self, x: i32, y: i32) {
        if let Some(t) = self.ui.alert() { let n = self.alert_lines(t).len(); if in_rect(box_geometry(n, 1).4[0], (x, y)) { self.ui.status.clear(); self.ui.notice = None; } return; }
        if self.ui.prev.is_some() { self.ui.prev = None; return; }
        if self.social_box_click((x, y)) { return; }
        let hit = |bx: i32, by: i32, bw: i32, bh: i32| x >= bx && x < bx + bw && y >= by && y < by + bh;
        if let Some(b) = screen_buttons(self, self.ui.screen).into_iter().find(|b| in_rect(b.0, (x, y))) { self.online_keys(&[b.3], false); return; }
        match self.ui.screen {
            Screen::Friends | Screen::Chat => self.social_click((x, y)),
            Screen::Login => {
                if hit(274, 165, 198, 24) { self.ui.field = 0; }
                if hit(274, 201, 198, 24) { self.ui.field = 1; }
            }
            Screen::NewGame => {
                if hit(136, 122, 368, 23) { self.ui.open = !self.ui.open; }
                if hit(136, 186, 296, 23) { self.cycle_map(true); }
                if in_rect(VIEW_BTN, (x, y)) { self.online_keys(&[Key::F5], false); }
                if crate::gamefiles::is_shareware(&self.dir) {
                    if in_rect(SW_RULES_BTN, (x, y)) { self.online_keys(&[Key::F2], false); }
                    if !self.ui.sw_rules {
                        if in_rect(SW_PLACEMENT_BTN, (x, y)) { self.online_keys(&[Key::F3], false); }
                        if in_rect(SW_COMBOS_BTN, (x, y)) { self.online_keys(&[Key::F4], false); }
                    }
                } else {
                    if in_rect(PLACEMENT_BTN, (x, y)) { self.online_keys(&[Key::F3], false); }
                    if in_rect(COMBOS_BTN, (x, y)) { self.online_keys(&[Key::F4], false); }
                }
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
                if hit(108, 130, 424, 228) {
                    let k = ((y - 130).max(0) / 16) as usize;
                    if k < self.ui.open_games.len() { if self.ui.open_sel == k { self.online_keys(&[Key::Enter], false); } else { self.ui.open_sel = k; } }
                }
            }
            Screen::Lobby => {
                if hit(108, 130, 424, LOBBY_ROWS as i32 * 16) {
                    let k = ((y - 130).max(0) / 16) as usize + scrolled(&self.ui.top, self.ui.sel, LOBBY_ROWS);
                    if k < self.ui.games.len() { if self.ui.games[k].status == "open" && in_rect(withdraw_rect(((y - 130).max(0) / 16) as usize), (x, y)) { self.ui.sel = k; self.online_keys(&[Key::C], false); } else if self.ui.sel == k { self.online_keys(&[Key::Enter], false); } else { self.ui.sel = k; } }
                }
            }
        }
    }

    fn alert_lines(&self, t: &str) -> Vec<String> {
        let mut lines: Vec<String> = vec![]; let mut cur = String::new();
        for w in t.split_whitespace() { if !cur.is_empty() && self.atlas.text_width(&format!("{cur} {w}")) > 215 { lines.push(std::mem::take(&mut cur)); } if !cur.is_empty() { cur.push(' '); } cur.push_str(w); }
        if !cur.is_empty() { lines.push(cur); }
        lines.truncate(4); lines
    }

    pub fn online_keys(&mut self, keys: &[Key], shift: bool) {
        if self.ui.prev.is_some() { if !keys.is_empty() { self.ui.prev = None; } return; }
        if self.ui.alert().is_some() { if keys.iter().any(|k| matches!(k, Key::Enter | Key::Space | Key::Escape)) { self.ui.status.clear(); self.ui.notice = None; } return; }
        for &k in keys {
            if matches!(self.ui.screen, Screen::Friends | Screen::Chat) { self.social_keys(k, shift); continue; }
            if k == Key::Escape { if self.ui.screen == Screen::Combos { self.ui.opts = self.ui.opts_backup.clone(); self.ui.screen = Screen::NewGame; } else if self.ui.screen == Screen::NewGame { self.ui.screen = if self.ui.new_from == Screen::Chat && self.social.chat.is_none() { Screen::Friends } else { self.ui.new_from }; self.social.now(); } else if self.ui.screen == Screen::Browse { self.ui.screen = Screen::Lobby; } else { self.leave_online(); } continue; }
            let busy = self.ui.busy.is_some();
            match self.ui.screen {
                Screen::Login => {
                                        match k {
                        Key::Tab => self.ui.field = (self.ui.field + 1) % 2,
                        Key::Enter | Key::F4 if self.ui.name.is_empty() || self.ui.password.is_empty() => self.ui.status = "Must type something".into(), // as the original's empty name / password box
                        Key::Enter => self.do_auth(false),
                        Key::F4 => self.do_auth(true),
                        Key::Backspace | Key::Left => { match self.ui.field { 0 => { self.ui.name.pop(); } _ => { self.ui.password.pop(); } } }
                        k => if let Some(ch) = typed(k, shift) { match self.ui.field { 0 => if self.ui.name.len() < 20 { self.ui.name.push(ch) }, _ => if self.ui.password.len() < 128 { self.ui.password.push(ch) } } }
                    }
                }
                Screen::Lobby => match k {
                    Key::Up => self.ui.sel = self.ui.sel.saturating_sub(1),
                    Key::Down => if self.ui.sel + 1 < self.ui.games.len() { self.ui.sel += 1 },
                    Key::R | Key::F5 => if !busy { self.refresh_games() },
                    Key::N => { self.ui.new_from = Screen::Lobby; self.ui.screen = Screen::NewGame; self.ui.field = 0; self.ui.open = false; }
                    Key::O => { self.ui.new_from = Screen::Lobby; self.ui.screen = Screen::NewGame; self.ui.field = 0; self.ui.open = true; }
                    Key::J | Key::B => if !busy { self.ui.screen = Screen::Browse; self.refresh_open(); },
                    Key::C => if !busy { if let Some(g) = self.ui.games.get(self.ui.sel).cloned() {
                        if g.status == "open" { let (c, id) = (self.ui.client.clone(), g.id); self.start("Withdrawing", move || c.cancel_game(id), |_| Reply::Cancelled); }
                        else { self.ui.status = "Only an open game nobody has joined can be withdrawn".into(); }
                    } },
                    Key::F => self.open_friends(),
                    Key::F6 => self.lobby_chat(),
                    Key::D => if !busy { if let Some(g) = self.ui.games.get(self.ui.sel).filter(|g| g.invite) { let id = g.id; self.decline_invite(id); } },
                    Key::S => if !busy && self.online.is_some() { self.send_turn() },
                    Key::L => self.log_out(),
                    Key::Enter => if !busy { if let Some(g) = self.ui.games.get(self.ui.sel).cloned() {
                        if g.status == "open" { self.ui.status = "Waiting for someone to join (Withdraw takes it back)".into(); }
                        else if g.status != "active" { self.ui.status = "That game is over".into(); }
                        else if !g.your_turn { self.ui.status = "Waiting for your opponent".into(); }
                        else { self.fetch_turn(g.id); }
                    } },
                    _ => {}
                },
                Screen::NewGame => match k {
                    Key::Tab => self.ui.open = !self.ui.open,
                    Key::Left => self.cycle_map(false),
                    Key::Right | Key::Up | Key::Down => self.cycle_map(true),
                    Key::F3 => if !self.sw_game() { self.ui.placement = !self.ui.placement },
                    Key::F2 => if crate::gamefiles::is_shareware(&self.dir) { self.ui.sw_rules = !self.ui.sw_rules },
                    Key::F5 => match crate::load_terrain(&self.dir, &self.ui.map) { Ok(t) => self.ui.prev = Some(t), Err(e) => self.ui.status = e.trim_start_matches("OLD: ").trim_start_matches("BAD: ").to_string() },
                    Key::F4 | Key::C => if !self.sw_game() { self.ui.opts_backup = self.ui.opts.clone(); self.ui.screen = Screen::Combos; }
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
                Screen::Friends | Screen::Chat => {}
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
fn list_box(app: &App, cv: &mut Canvas, x: i32, y: i32, w: i32, h: i32, cols: &[(i32, &str)], rows: &[(Vec<String>, bool)], empty: &str) {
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
    let hit = tapped(r); if hit { TAP_HIT.with(|t| t.set(true)); }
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
/// Start (or end) showing a press.
pub fn set_tap(p: Option<(i32, i32)>) { TAP.with(|t| t.set(p)); TAP_HIT.with(|t| t.set(false)); }
/// A key was pressed: the text cursor shows at once, as in the original (0xC459).
pub fn typed_now() { TYPED.with(|t| t.set(Some(std::time::Instant::now()))); }
/// The original's text cursor (0xC459 / 0xC422): a 1 x 13 bar behind the text, shown after each key and flipped every 50 ticks of the 145.65 Hz timer (343 ms).
pub fn caret_on() -> bool { TYPED.with(|t| { let t0 = t.get().unwrap_or_else(|| { let n = std::time::Instant::now(); t.set(Some(n)); n }); (t0.elapsed().as_millis() / 343) % 2 == 0 }) }
pub fn caret(cv: &mut Canvas, x: i32, y: i32) { if caret_on() { cv.rect(x, y, 1, 13, 0xFF_00_00_00); } }
pub fn in_rect(r: (i32, i32, i32, i32), p: (i32, i32)) -> bool { p.0 >= r.0 && p.0 < r.0 + r.2 && p.1 >= r.1 && p.1 < r.1 + r.3 }

/// Draw a dialog's buttons; the first is the default (keyboard Enter) and is outlined unless the mouse is on one of them.
fn draw_buttons(app: &App, cv: &mut Canvas, list: &[((i32, i32, i32, i32), &str, u8)]) {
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
const PLACEMENT_BTN: (i32, i32, i32, i32) = (136, 216, 132, 23);
/// Shareware folders: a rules button, and with the full rules the two option buttons beside it.
const SW_RULES_BTN: (i32, i32, i32, i32) = (136, 216, 112, 23);
const SW_PLACEMENT_BTN: (i32, i32, i32, i32) = (256, 216, 112, 23);
const SW_COMBOS_BTN: (i32, i32, i32, i32) = (376, 216, 128, 23);
const COMBOS_BTN: (i32, i32, i32, i32) = (276, 216, 228, 23);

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
/// Rows of Your Online Games in view, and the first one of them.
const LOBBY_ROWS: usize = 12;
/// The first row in view: it moves only as far as the selected row needs, so that nothing shifts under the mouse.
pub fn scrolled(top: &std::cell::Cell<usize>, sel: usize, rows: usize) -> usize { let t = top.get().clamp((sel + 1).saturating_sub(rows), sel); top.set(t); t }

/// Button rectangles per online screen: (rect, label, icon, key it stands for).
/// Withdraw in the list, on row `k` in view.
fn withdraw_rect(k: usize) -> (i32, i32, i32, i32) { (456, 131 + 16 * k as i32, 74, 14) }
/// A flat button one text row high.
pub fn row_button(app: &App, cv: &mut Canvas, r: (i32, i32, i32, i32), label: &str) {
    let down = tapped(r) || (app.mdown && in_rect(r, app.mpos)); let k = 0xFF_00_00_00;
    cv.rect(r.0, r.1, r.2, r.3, PINK); bevel(cv, r.0, r.1, r.2, r.3, !down); cv.frame(r.0 - 1, r.1 - 1, r.2 + 2, r.3 + 2, k);
    app.atlas.gtext(cv, r.0 + (r.2 - app.atlas.text_width(label)) / 2, r.1 - 1 + down as i32, label, MAROON);
}

fn screen_buttons(app: &App, s: Screen) -> Vec<((i32, i32, i32, i32), &'static str, u8, Key)> {
    match s {
        Screen::Login => vec![((176, 321, 69, 42), "OK", 1, Key::Enter), ((260, 331, 82, 23), "Register", 0, Key::F4), ((357, 320, 126, 44), "Cancel", 2, Key::Escape)],
        Screen::NewGame => vec![((142, 348, 82, 42), "Start", 1, Key::Enter), ((380, 347, 71, 44), "Cancel", 2, Key::Escape)],
        Screen::Combos => vec![(crate::newgame::CB_OK, "OK", 1, Key::Enter), (crate::newgame::CB_CANCEL, "Cancel", 2, Key::Escape)],
        Screen::Friends | Screen::Chat => crate::social::buttons(app, s),
        Screen::Browse => vec![((104, 376, 82, 42), "Join", 1, Key::Enter), ((210, 386, 90, 23), "Refresh", 0, Key::R), ((465, 375, 71, 44), "Back", 2, Key::Escape)],
        Screen::Lobby => vec![((104, 362, 64, 23), "Play", 0, Key::Enter), ((176, 362, 88, 23), "Chat", 0, Key::F6), ((104, 393, 64, 23), "Invite", 0, Key::N), ((176, 393, 88, 23), "Open game", 0, Key::O), ((272, 393, 66, 23), "Browse", 0, Key::J), ((346, 393, 88, 23), "Friends", 0, Key::F), ((465, 375, 71, 44), "Close", 2, Key::Escape), ((272, 362, 66, 23), "Log out", 0, Key::L), ((346, 362, 88, 23), "Refresh", 0, Key::R)],
    }
}

pub fn draw_online(app: &App, cv: &mut Canvas) {
    let u = &app.ui;
    if let Some(t) = &u.bg { cv.buf[..W * H].copy_from_slice(t); } else { backdrop(cv); }
    let a = &app.atlas;
    match u.screen {
        Screen::Login => {
            dialog_ex(app, cv, 124, 101, 391, 278, "Online Play: Log In", (0, 1));
            cv.rect(157, 149, 325, 150, PINK); bevel(cv, 157, 149, 325, 150, false);
            field(app, cv, 174, 165, "Name:", &u.name, u.field == 0);
            field(app, cv, 174, 201, "Password:", &"*".repeat(u.password.len()), u.field == 1);
            a.gtext(cv, 174, 239, "New here? Pick a name and a password", MAROON);
            a.gtext(cv, 174, 255, "of 8+ characters, then press Register.", MAROON);
            if u.to_title { a.gtext(cv, 174, 275, "Esc plays without an account.", MAROON); }
        }
        Screen::NewGame => {
            dialog_ex(app, cv, 100, 70, 440, 340, "New Online Game", (0, 1));
            cv.rect(120, 110, 400, 222, PINK); bevel(cv, 120, 110, 400, 222, false);
            button(app, cv, (136, 122, 368, 23), if u.open { "Open game: anyone can join" } else { "Invite a player by name" }, 0, in_rect((136, 122, 368, 23), app.mpos));
            if u.open { a.gtext(cv, 136, 156, "It shows up under Browse for every player.", MAROON); }
            else { field(app, cv, 136, 152, "Invite:", &u.opp, true); }
            button(app, cv, (136, 186, 296, 23), &format!("Map: {}", u.map), 0, in_rect((136, 186, 296, 23), app.mpos));
            button(app, cv, VIEW_BTN, "View", 0, in_rect(VIEW_BTN, app.mpos));
            let sw_folder = crate::gamefiles::is_shareware(&app.dir);
            if sw_folder {
                button(app, cv, SW_RULES_BTN, if u.sw_rules { "Rules: Shareware" } else { "Rules: Full game" }, 0, in_rect(SW_RULES_BTN, app.mpos));
            }
            if sw_folder && u.sw_rules {
                // the shareware game has no placement and no game combinations: one rule set, 8 people a side
                a.gtext(cv, 136, 254, "Shareware rules: 8 people a side, one flag", MAROON);
                a.gtext(cv, 136, 270, "capture wins, no extra options.", MAROON);
                a.gtext(cv, 136, 294, "You play the opening turn first.", MAROON);
            } else {
                let (pb, cb) = if sw_folder { (SW_PLACEMENT_BTN, SW_COMBOS_BTN) } else { (PLACEMENT_BTN, COMBOS_BTN) };
                button(app, cv, pb, &format!("Placement {}", if u.placement { "On" } else { "Off" }), 0, in_rect(pb, app.mpos));
                button(app, cv, cb, if sw_folder { "Combinations..." } else { "Game combinations..." }, 0, in_rect(cb, app.mpos));
                let sm = combo_summary(&u.opts);
                let (l1, l2) = sm.split_at(sm.find("  Flag").unwrap_or(sm.len()));
                a.gtext(cv, 136, 254, l1, MAROON); a.gtext(cv, 136, 270, l2.trim(), MAROON);
                a.gtext(cv, 136, 294, if u.placement { "Your opponent arranges their team first." } else { "You play the opening turn first." }, MAROON);
                a.gtext(cv, 136, 310, "Red and blue are set under Game combinations.", MAROON);
            }
        }
        Screen::Combos => {
            crate::newgame::draw_combos_view(app, cv, u.opts.darkness, u.opts.flag_visible, u.opts.people_visible, u.opts.vision_pct, u.opts.prison, u.opts.flag_captures_needed, false);
        }
        Screen::Browse => {
            dialog_ex(app, cv, 90, 40, 460, 400, "Open Games", (0, 1));
            a.gtext(cv, 104, 78, "Pick a game and press Enter to join it (you move next).", MAROON);
            let rows: Vec<(Vec<String>, bool)> = u.open_games.iter().enumerate().map(|(k, g)| {
                let o = Options::decode(&g.options);
                let mut tags = vec![]; if g.placement { tags.push("placement".to_string()); } if o.darkness[0] { tags.push("dark".into()); } if o.prison { tags.push("prison".into()); } if o.vision_pct[0] < 100 { tags.push(format!("vision {}%", o.vision_pct[0])); }
                (vec![g.blue.clone(), g.map.clone(), tags.join(" ")], k == u.open_sel)
            }).collect();
            list_box(app, cv, 104, 100, 432, 262, &[(8, "Started by"), (146, "Map"), (276, "Options")], &rows, "No open games. Start one with New game and choose Open.");
        }
        Screen::Friends => crate::social::draw_friends(app, cv),
        Screen::Chat => crate::social::draw_chat(app, cv),
        Screen::Lobby => {
            dialog_ex(app, cv, 90, 40, 460, 400, "Your Online Games", (0, 1));
            a.gtext(cv, 104, 78, &format!("Logged in as {}.  Pick a game and press Enter (Play).", u.name), MAROON);
            let rows: Vec<(Vec<String>, bool)> = u.games.iter().enumerate().map(|(k, g)| {
                let opp = foe_of(g, &u.name);
                let st = if g.status == "open" { "OPEN" } else if g.status == "declined" { "declined" } else if g.status != "active" { "game over" } else if g.invite { "INVITES YOU" } else if g.your_turn { "YOUR TURN" } else { "waiting" };
                (vec![opp.clone(), g.map.clone(), net::board_turn(g.turn_no, matches!(g.status.as_str(), "active" | "open" | "declined")).to_string(), st.to_string()], k == u.sel)
            }).collect();
            let first = scrolled(&u.top, u.sel, LOBBY_ROWS);
            list_box(app, cv, 104, 100, 432, 238, &[(8, "Opponent"), (146, "Map"), (268, "Turn"), (314, "State")], &rows[first.min(rows.len())..], "No games yet. Invite, Open game or Browse.");
            // an open game of your own: Withdraw stands in its row
            for (k, g) in u.games.iter().enumerate().skip(first).take(LOBBY_ROWS) { if g.status == "open" { row_button(app, cv, withdraw_rect(k - first), "Withdraw"); } }
            // new messages, at the newest game with that player
            for (k, g) in u.games.iter().enumerate().skip(first).take(LOBBY_ROWS) {
                let foe = foe_of(g, &u.name); let n = app.social.unread(foe);
                let has = |g: &net::GameSummary| g.status != "open" && !g.invite;
                if n > 0 && has(g) && !u.games[..k].iter().any(|x| has(x) && foe_of(x, &u.name) == foe) { let t = format!("{} new", n.min(99)); a.gtext(cv, 529 - a.text_width(&t), 130 + 16 * (k - first) as i32, &t, if k == u.sel { PINK } else { rgb(200, 0, 0) }); }
            }
            a.gtext(cv, 104, 342, &if u.games.get(u.sel).map_or(false, |g| g.invite) { "Press Enter to play, or D to decline the invitation.".to_string() } else { format!("{} game(s)", u.games.len()) }, MAROON);
        }
    }
    let news = app.social.count(); let friends = if news > 0 { format!("Friends {}", news.min(99)) } else { "Friends".into() };
    let list: Vec<_> = screen_buttons(app, u.screen).into_iter().map(|b| (b.0, if u.screen == Screen::Login && u.to_title && b.3 == Key::Escape { "Single player" } else if b.3 == Key::F { &friends } else { b.1 }, b.2)).collect();
    if u.screen != Screen::Combos { draw_buttons(app, cv, &list); } else { draw_buttons(app, cv, &[]); }
    if matches!(u.screen, Screen::Friends | Screen::Chat) { crate::social::draw_over(app, cv); }
    if let Some(t) = &u.prev {
        // the chosen map as the game's global map shows it: every square as its 2 x 2 pattern
        dialog_ex(app, cv, 100, 80, 440, 311, &u.map, (0, 1));
        cv.rect(115, 118, 410, 210, PINK); bevel(cv, 115, 118, 410, 210, false);
        for y in 0..100usize { for x in 0..200usize {
            let pat = app.atlas.mini_pattern(t.get(x * 100 + y).copied().unwrap_or(46));
            for k in 0..4 { cv.buf[(123 + y * 2 + k / 2) * W + 120 + x * 2 + k % 2] = app.atlas.pal[pat[k] as usize]; }
        } }
        button(app, cv, (285, 340, 69, 42), "OK", 1, true);
    }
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
