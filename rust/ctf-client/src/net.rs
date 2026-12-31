//! Online play: a small blocking HTTP client for `ctf-server`. Calls are meant to run on a worker
//! thread (`spawn`) so the window keeps drawing. The server stores opaque turn files; this module only moves them.

use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver};
use std::time::Duration;

#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct GameSummary {
    pub id: i64,
    pub blue: String,
    pub red: String,
    pub map: String,
    pub turn_no: i64,
    pub your_turn: bool,
    pub status: String,
    /// game uses the Placement option: turn 1 is the opponent's placement, turn 2 starts with the creator's
    #[serde(default)]
    pub placement: bool,
    /// game options as `Options::encode` text (empty for games made before options were carried online)
    #[serde(default)]
    pub options: String,
    /// an invitation this player has not answered yet
    #[serde(default)]
    pub invite: bool,
    /// how a finished game ended: flag, resign or idle (empty: a server or a game from before)
    #[serde(default)]
    pub how: String,
    /// seconds without a move (None: a server that does not know Resign and Claim win)
    #[serde(default)]
    pub idle: Option<i64>,
}

/// The board's turn number (one round of both sides) for the server's, which counts every turn sent. A finished game shows the last turn played.
pub fn board_turn(turn_no: i64, running: bool) -> i64 { (turn_no + if running { 3 } else { 2 }) / 2 }

/// A friend as the server tells it: state online, idle or offline; `last` is the newest unread message.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Friend { pub name: String, pub state: String, pub secs: i64, pub unread: i64, pub last_id: i64, pub last: String }
/// An opponent who is not a friend. `left`: the match is over and the chat closes in so many seconds (0: the match runs).
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Foe { pub name: String, pub map: String, pub turn: i64, pub left: i64, pub unread: i64, pub last_id: i64, pub last: String }
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Msg { pub id: i64, pub mine: bool, pub text: String, pub at: i64 }
#[derive(Deserialize, Clone, Debug)]
pub struct ChatNews { pub with: String, pub msgs: Vec<Msg>, pub seen: i64, pub more: bool }
#[derive(Deserialize, Clone, Debug)]
pub struct Roster { pub friends: Vec<Friend>, /** (none from a server before 0.9.30) */ #[serde(default)] pub foes: Vec<Foe>, pub incoming: Vec<String>, pub outgoing: Vec<String>, pub hidden: bool, pub chat: Option<ChatNews>, /** (none from a server before 0.9.49) */ #[serde(default)] pub global: Option<GlobalNews> }
/// A message of the global chat.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct GlobalLine { pub id: i64, pub who: String, pub mine: bool, pub text: String, pub at: i64 }
/// A player in the global chat's list.
#[derive(Deserialize, Clone, Debug)]
pub struct Here { pub name: String, pub idle: bool }
/// `gone`: messages the server's owner took out. All but `unread` is empty while the chat is not on the screen.
#[derive(Deserialize, Clone, Debug)]
pub struct GlobalNews { pub unread: i64, pub msgs: Vec<GlobalLine>, pub gone: Vec<i64>, pub online: Vec<Here>, pub more: bool }
#[derive(Deserialize, Clone, Debug)]
pub struct GlobalPage { pub msgs: Vec<GlobalLine>, pub more: bool }
#[derive(Serialize, Clone, Default, Debug)]
pub struct GlobalAsk { pub open: bool, pub after: i64, pub seen: i64 }
/// What a player did in a match; `seen` = percent of the other half uncovered at the end.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Nums { pub captured: i64, pub rescued: i64, pub flags: i64, pub seen: Option<i64> }
/// A finished match of a player: `sides` = theirs, then the opponent's.
#[derive(Deserialize, Clone, Debug, PartialEq)]
pub struct Match { pub id: i64, pub foe: String, pub map: String, pub turn_no: i64, pub ended: i64, pub won: bool, pub how: String, pub sides: [Nums; 2], pub blue: String, pub placement: bool, pub options: String }
/// A FlagBot as the server tells it: its program runs, the caller's running games with it, games allowed at a time.
#[derive(Deserialize, Clone, Debug)]
pub struct BotInfo { pub name: String, pub online: bool, pub games: i64, pub most: i64 }
#[derive(Deserialize, Clone, Debug)]
pub struct Matches { pub matches: Vec<Match>, pub more: bool }
/// This player against the one looked at.
#[derive(Deserialize, Clone, Debug)]
pub struct Pair { pub won: i64, pub lost: i64, pub captured: i64, pub taken: i64, pub last: i64, pub last_won: bool }
#[derive(Deserialize, Clone, Debug)]
pub struct Player { pub name: String, pub since: i64, pub won: i64, pub lost: i64, pub streak: i64, pub best: i64, pub captured: i64, pub taken: i64, pub rescued: i64, pub flags: i64, pub seen_avg: Option<i64>, pub seen_best: Option<i64>,
    pub you: Option<Pair>, pub matches: Vec<Match>, pub more: bool }
/// The regular request; `chat` = friend, newest message known, newest message seen.
#[derive(Clone, Default, Debug)]
pub struct Ask { pub idle: bool, pub secs: u64, pub hidden: Option<bool>, pub chat: Option<(String, i64, i64)>, pub global: Option<GlobalAsk> }

/// What the server needs to replay a turn: the encoded actions and, when the turn began from a board the player arranged
/// (a new game, or the Placement option), that board as a turn file.
#[derive(Clone, Default, Debug)]
pub struct Proof { pub actions: Vec<u8>, pub start: Vec<u8> }

/// An opened game: the current turn file, the game's terrain and the seed for this turn's random events.
/// `start` and `actions`: what the player already did this turn (see keep.rs).
pub struct GameData { pub turn_file: Vec<u8>, pub terrain: Vec<u8>, pub seed: u32, pub start: Vec<u8>, pub actions: Vec<u8> }

#[derive(Clone)]
pub struct Client {
    /// e.g. `https://host/ctf` (no trailing slash); `/api/...` is appended
    pub base: String,
    pub token: Option<String>,
}

/// Tells the TLS library to use ring. Every agent needs it before it connects.
pub fn tls() { static ONCE: std::sync::Once = std::sync::Once::new(); ONCE.call_once(|| { let _ = rustls::crypto::ring::default_provider().install_default(); }); }

/// What the game calls itself in requests: version and system, for the server's log.
pub fn agent_name() -> String { format!("CTF-Online/{} ({})", option_env!("CTF_BUILD").unwrap_or("dev"), std::env::consts::OS) }

fn agent() -> ureq::Agent {
    tls();
    ureq::Agent::config_builder()
        .user_agent(agent_name())
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .into()
}

impl Client {
    pub fn new(base: &str) -> Client { Client { base: base.trim().trim_end_matches('/').to_string(), token: None } }

    /// One request, with a line in the game's log. The regular `/social` one is logged only when it starts or stops working.
    fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        use std::sync::atomic::{AtomicBool, Ordering};
        static DOWN: AtomicBool = AtomicBool::new(false);
        let from = std::time::Instant::now();
        let r = self.send(method, path, body);
        let shown = if path.starts_with("/chat/") { "/chat/..." } else { path };
        let ms = from.elapsed().as_millis();
        let quiet = path == "/social" && DOWN.swap(r.is_err(), Ordering::Relaxed) == r.is_err();
        if !quiet {
            crate::gamelog::say(&match &r {
                Ok(_) => format!("{method} {shown}: ok in {ms} ms"),
                Err(e) => format!("{method} {shown}: FAILED after {ms} ms: {}", crate::gamelog::hide(&self.base, e)),
            });
        }
        r
    }
    fn send(&self, method: &str, path: &str, body: Option<Value>) -> Result<Value, String> {
        if self.base.is_empty() { return Err("no server address set".into()); }
        let url = format!("{}/api{}", self.base, path);
        let a = agent();
        let auth = self.token.as_ref().map(|t| format!("Bearer {t}"));
        let mut resp = match (method, body) {
            ("GET", _) => { let mut r = a.get(&url); if let Some(h) = &auth { r = r.header("Authorization", h); } r.call() }
            (_, Some(b)) => { let mut r = a.post(&url); if let Some(h) = &auth { r = r.header("Authorization", h); } r.send_json(&b) }
            (_, None) => { let mut r = a.post(&url); if let Some(h) = &auth { r = r.header("Authorization", h); } r.send_empty() }
        }.map_err(|e| format!("cannot reach the server: {e}"))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().map_err(|e| format!("bad reply: {e}"))?;
        if !(200..300).contains(&status) {
            return Err(if text.is_empty() { format!("server said {status}") } else { text });
        }
        serde_json::from_str(&text).map_err(|e| format!("bad reply: {e}"))
    }

    /// Tell the server to forget this login token (best effort; the client forgets it either way).
    pub fn logout(&self) -> Result<(), String> { self.call("POST", "/logout", None).map(|_| ()) }

    pub fn health(&self) -> Result<(), String> {
        let url = format!("{}/api/health", self.base);
        let mut r = agent().get(&url).call().map_err(|e| format!("cannot reach the server: {e}"))?;
        if r.status().as_u16() == 200 { let _ = r.body_mut().read_to_string(); Ok(()) } else { Err(format!("server said {}", r.status())) }
    }

    fn token_of(v: Value) -> Result<String, String> { v["token"].as_str().map(|s| s.to_string()).ok_or_else(|| "no token in reply".to_string()) }
    pub fn register(&self, name: &str, password: &str) -> Result<String, String> { Self::token_of(self.call("POST", "/register", Some(json!({"name": name, "password": password})))?) }
    pub fn login(&self, name: &str, password: &str) -> Result<String, String> { Self::token_of(self.call("POST", "/login", Some(json!({"name": name, "password": password})))?) }
    /// A new account, or the login of the one that has this name.
    pub fn enter(&self, name: &str, password: &str) -> Result<String, String> {
        match self.register(name, password) {
            // (registering too often from one address must not keep an old account out)
            Err(e) if e.contains("name taken") || e.contains("too many registrations") => self.login(name, password).map_err(|l| if l.contains("cannot reach") || l.contains("too many") { l } else if e.contains("name taken") { "that name is taken, or the password is wrong".into() } else { e }),
            r => r,
        }
    }
    pub fn list_games(&self) -> Result<Vec<GameSummary>, String> {
        serde_json::from_value(self.call("GET", "/games", None)?).map_err(|e| format!("bad reply: {e}"))
    }
    /// The server's scenario file.
    pub fn scenarios(&self) -> Result<Vec<u8>, String> {
        STANDARD.decode(self.call("GET", "/scenarios", None)?["scenarios_b64"].as_str().unwrap_or("")).map_err(|_| "bad scenarios in reply".to_string())
    }
    /// The full game's texts (`exetext::Full`).
    pub fn texts(&self) -> Result<Vec<u8>, String> {
        STANDARD.decode(self.call("GET", "/texts", None)?["texts_b64"].as_str().unwrap_or("")).map_err(|_| "bad texts in reply".to_string())
    }
    /// The current turn file of a game.
    pub fn get_game(&self, id: i64) -> Result<(GameSummary, GameData), String> {
        let v = self.call("GET", &format!("/games/{id}"), None)?;
        let blob = STANDARD.decode(v["state_b64"].as_str().unwrap_or("")).map_err(|_| "bad turn file in reply".to_string())?;
        let terrain = STANDARD.decode(v["terrain_b64"].as_str().unwrap_or("")).map_err(|_| "bad map in reply".to_string())?;
        let kept = |k: &str| STANDARD.decode(v[k].as_str().unwrap_or("")).map_err(|_| "bad moves in reply".to_string());
        let (start, actions) = (kept("start_b64")?, kept("actions_b64")?);
        let seed = v["seed"].as_u64().unwrap_or(0) as u32;
        Ok((serde_json::from_value(v).map_err(|e| format!("bad reply: {e}"))?, GameData { turn_file: blob, terrain, seed, start, actions }))
    }
    pub fn create_game(&self, opponent: &str, turn_file: &[u8], placement: bool, options: &str, proof: &Proof, terrain: &[u8]) -> Result<i64, String> {
        let v = self.call("POST", "/games", Some(json!({"opponent": opponent, "state_b64": STANDARD.encode(turn_file), "placement": placement, "options": options,
            "start_b64": STANDARD.encode(&proof.start), "actions_b64": STANDARD.encode(&proof.actions), "terrain_b64": STANDARD.encode(terrain)})))?;
        v["id"].as_i64().ok_or_else(|| "no game id in reply".to_string())
    }
    /// Open games from other players that still have an empty seat.
    pub fn list_open(&self) -> Result<Vec<GameSummary>, String> {
        serde_json::from_value(self.call("GET", "/open", None)?).map_err(|e| format!("bad reply: {e}"))
    }
    pub fn join_game(&self, id: i64) -> Result<GameSummary, String> {
        serde_json::from_value(self.call("POST", &format!("/games/{id}/join"), None)?).map_err(|e| format!("bad reply: {e}"))
    }
    /// Turn an invitation down (before the first turn).
    pub fn decline_game(&self, id: i64) -> Result<(), String> { self.call("POST", &format!("/games/{id}/decline"), None).map(|_| ()) }
    /// `how`: resign or claim
    pub fn end_game(&self, id: i64, how: &str) -> Result<GameSummary, String> { serde_json::from_value(self.call("POST", &format!("/games/{id}/{how}"), None)?).map_err(|e| format!("bad reply: {e}")) }
    fn stats<T: serde::de::DeserializeOwned>(&self, path: &str) -> Result<T, String> {
        let v = self.call("GET", path, None).map_err(|e| if e == "server said 404" { "the server does not know stats yet".into() } else { e })?;
        serde_json::from_value(v).map_err(|e| format!("bad reply: {e}"))
    }
    pub fn player(&self, name: &str) -> Result<Player, String> { self.stats(&format!("/players/{name}")) }
    /// Finished matches, newest first: the page before match `before` (0: the first). `you`: only those against this player.
    pub fn matches(&self, name: &str, you: bool, before: i64) -> Result<Matches, String> { self.stats(&format!("/players/{name}/matches?you={you}&before={before}")) }
    pub fn social(&self, a: &Ask) -> Result<Roster, String> {
        let chat = a.chat.as_ref().map(|c| json!({"with": c.0, "after": c.1, "seen": c.2}));
        serde_json::from_value(self.call("POST", "/social", Some(json!({"idle": a.idle, "secs": a.secs, "hidden": a.hidden, "chat": chat, "global": a.global})))?).map_err(|e| format!("bad reply: {e}"))
    }
    /// add (or accept), decline, remove, block
    pub fn friend(&self, act: &str, name: &str) -> Result<Roster, String> { serde_json::from_value(self.call("POST", "/friends", Some(json!({"act": act, "name": name})))?).map_err(|e| format!("bad reply: {e}")) }
    pub fn say(&self, to: &str, text: &str) -> Result<Msg, String> { serde_json::from_value(self.call("POST", &format!("/chat/{to}"), Some(json!({"text": text})))?).map_err(|e| format!("bad reply: {e}")) }
    pub fn global_say(&self, text: &str) -> Result<GlobalLine, String> { serde_json::from_value(self.call("POST", "/global", Some(json!({"text": text})))?).map_err(|e| format!("bad reply: {e}")) }
    pub fn global_older(&self, before: i64) -> Result<GlobalPage, String> { serde_json::from_value(self.call("GET", &format!("/global?before={before}"), None)?).map_err(|e| format!("bad reply: {e}")) }
    pub fn older(&self, with: &str, before: i64) -> Result<ChatNews, String> { serde_json::from_value(self.call("GET", &format!("/chat/{with}?before={before}"), None)?).map_err(|e| format!("bad reply: {e}")) }
    /// The server's FlagBots; none from a server that does not know them.
    pub fn bots(&self) -> Result<Vec<BotInfo>, String> { match self.call("GET", "/bots", None) { Ok(v) => serde_json::from_value(v).map_err(|e| format!("bad reply: {e}")), Err(e) if e == "server said 404" => Ok(vec![]), Err(e) => Err(e) } }
    pub fn cancel_game(&self, id: i64) -> Result<(), String> { self.call("POST", &format!("/games/{id}/cancel"), None).map(|_| ()) }
    /// Report moves of the turn being played; `at` = how many the server already has. Answers with how many it has now.
    pub fn save_progress(&self, id: i64, turn: i64, at: usize, actions: &[u8], start: &[u8]) -> Result<usize, String> {
        let v = self.call("POST", &format!("/games/{id}/progress"), Some(json!({"turn_no": turn, "at": at, "actions_b64": STANDARD.encode(actions), "start_b64": STANDARD.encode(start)})))?;
        v.as_u64().map(|n| n as usize).ok_or_else(|| "bad reply".to_string())
    }
    pub fn submit_turn(&self, id: i64, turn_file: &[u8], proof: &Proof) -> Result<GameSummary, String> {
        let v = self.call("POST", &format!("/games/{id}/turn"), Some(json!({"state_b64": STANDARD.encode(turn_file),
            "start_b64": if proof.start.is_empty() { String::new() } else { STANDARD.encode(&proof.start) }, "actions_b64": STANDARD.encode(&proof.actions)})))?;
        serde_json::from_value(v).map_err(|e| format!("bad reply: {e}"))
    }
}

/// Run `f` on a worker thread; poll the receiver once per frame.
pub fn spawn<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Receiver<Result<T, String>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || { let _ = tx.send(f()); });
    rx
}

#[cfg(test)]
mod turn_tests {
    /// The numbers the board showed when turn files were passed back and forth (TURN 2, 2, 3, 3 ...); a finished game shows the turn just played.
    #[test]
    fn list_matches_board() {
        assert_eq!((1..=8).map(|n| super::board_turn(n, true)).collect::<Vec<_>>(), [2, 2, 3, 3, 4, 4, 5, 5]);
        assert_eq!((2..=8).map(|n| super::board_turn(n, false)).collect::<Vec<_>>(), [2, 2, 3, 3, 4, 4, 5]);
    }
}
