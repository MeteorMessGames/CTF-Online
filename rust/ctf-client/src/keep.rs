//! An online turn in progress is kept: every move goes to the server as it is made (and to a small file here, for the last ones before the
//! program ends). Opening the game again goes on from there, so closing it does not take a move back.
use super::*;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

/// As the server words it (`ctf_server::MOVES_DIFFER`).
const MOVES_DIFFER: &str = "moves already made cannot be taken back";
/// The server may take this long before the next move has to wait for it.
const PATIENCE: Duration = Duration::from_secs(3);

pub struct Keep {
    pub id: i64, pub turn: i64, seed: u32,
    /// actions the server has, and whether it has the arranged board
    sent: usize, start_sent: bool,
    filed: Option<usize>,
    busy: Option<(usize, Receiver<Result<usize, String>>)>,
    since: Option<Instant>, retry: Option<Instant>, failed: bool,
    /// a server from before moves were kept
    off: bool,
}
impl Keep {
    pub fn new(id: i64, turn: i64, seed: u32, sent: usize, start_sent: bool) -> Keep { Keep { id, turn, seed, sent, start_sent, filed: None, busy: None, since: None, retry: None, failed: false, off: false } }
    fn waits(&self) -> bool { !self.off && (self.failed || self.since.map_or(false, |t| t.elapsed() > PATIENCE)) }
}

fn path(id: i64) -> String { format!("{}/.config/ctf-remake-turn-{id}.txt", home_dir()) }
pub fn forget(id: i64) { let _ = std::fs::remove_file(path(id)); }
/// The moves kept in the file for exactly this turn: (arranged board, actions).
fn read(id: i64, turn: i64, seed: u32, user: &str) -> Option<(Vec<u8>, Vec<u8>)> {
    let t = std::fs::read_to_string(path(id)).ok()?;
    let get = |k: &str| t.lines().find_map(|l| l.strip_prefix(k).and_then(|l| l.strip_prefix('=')));
    if get("user")? != user || get("turn")? != turn.to_string() || get("seed")? != seed.to_string() || get("end")? != "1" { return None; }
    Some((STANDARD.decode(get("start")?).ok()?, STANDARD.decode(get("actions")?).ok()?))
}
/// What the turn goes on from: the server's moves, and those of the file when they follow on.
fn merge(server: (Vec<u8>, Vec<u8>), file: Option<(Vec<u8>, Vec<u8>)>) -> (Vec<u8>, Vec<u8>) {
    match file {
        Some(f) if f.1.starts_with(&server.1) && (f.0 == server.0 || server.0.is_empty() && server.1.is_empty()) => f,
        _ => server,
    }
}

impl App {
    /// The moves to go on from for a game that was just fetched: (arranged board or empty, actions). Starts keeping the turn.
    pub fn keep_open(&mut self, id: i64, turn: i64, seed: u32, server: (Vec<u8>, Vec<u8>)) -> (Vec<u8>, Vec<ctf_verify::Action>) {
        self.keep = Some(Keep::new(id, turn, seed, server.1.len() / 3, !server.0.is_empty()));
        let (start, acts) = merge(server, read(id, turn, seed, &self.ui.name));
        (start, ctf_verify::decode_actions(&acts).unwrap_or_default())
    }

    /// Every frame, before the picture is drawn: file and send what is new.
    pub fn keep_tick(&mut self) {
        if self.keep.is_none() || self.placing.is_some() { return; }
        let Some(online::Online::Game { id }) = self.online else { return };
        let have = self.actions.len();
        let k = self.keep.as_mut().unwrap();
        if k.id != id || k.off { return; }
        let answer = k.busy.as_ref().and_then(|(n, rx)| match rx.try_recv() { Ok(r) => Some((*n, r)), Err(std::sync::mpsc::TryRecvError::Empty) => None, Err(_) => Some((*n, Err("worker stopped".into()))) });
        if let Some((n, r)) = answer {
            k.busy = None;
            match r {
                Ok(_) => { k.sent = n; k.start_sent = true; k.failed = false; k.since = None; }
                Err(e) if e == "server said 404" => { k.off = true; return; }
                Err(e) if e.contains(MOVES_DIFFER) || e.contains("not your turn") || e.contains("no such game") || e.contains("token") => { self.keep_lost(&e); return; }
                Err(_) => { k.failed = true; k.retry = Some(Instant::now() + Duration::from_secs(2)); }
            }
        }
        let start = self.start_snapshot.as_ref();
        let new_start = start.is_some() && !k.start_sent;
        if have <= k.sent && !new_start { return; }
        if k.filed != Some(have) {
            k.filed = Some(have);
            let _ = std::fs::create_dir_all(format!("{}/.config", home_dir()));
            let _ = std::fs::write(path(id), format!("user={}\nturn={}\nseed={}\nstart={}\nactions={}\nend=1\n", self.ui.name, k.turn, k.seed, start.map_or(String::new(), |s| STANDARD.encode(s)), STANDARD.encode(ctf_verify::encode_actions(&self.actions))));
        }
        if k.since.is_none() { k.since = Some(Instant::now()); }
        if k.busy.is_some() || k.retry.map_or(false, |t| Instant::now() < t) || self.ui.client.token.is_none() { return; }
        let (c, turn, at) = (self.ui.client.clone(), k.turn, k.sent);
        let (acts, start) = (ctf_verify::encode_actions(&self.actions[at.min(have)..]), if new_start { start.cloned().unwrap_or_default() } else { vec![] });
        k.busy = Some((have, net::spawn(move || c.save_progress(id, turn, at, &acts, &start))));
    }

    /// The turn went on somewhere else (or the login ended): the board here is not the real one any more.
    fn keep_lost(&mut self, e: &str) {
        let gone = e.contains("token");
        self.keep = None; self.online = None; self.actions.clear(); self.start_snapshot = None; self.hold = None; self.auto = false; self.confirm = None; self.popup = None; self.move_dlg = false;
        self.mode = Mode::Online; self.ui.back = Mode::Pass;
        if gone { self.ui.logged_out(); } else { self.ui.screen = online::Screen::Lobby; self.refresh_games(); self.ui.notice = Some("This turn went on from another computer.  Open the game again.".into()); }
    }

    /// Moves wait while the server does not answer; says so. (Otherwise a pulled cable would give the moves back.)
    pub fn keep_waits(&mut self) -> bool {
        if !matches!(self.online, Some(online::Online::Game { .. })) || self.mode != Mode::Play || !self.keep.as_ref().map_or(false, |k| k.waits()) { return false; }
        self.hold = None; self.auto = false; self.confirm = None;
        self.pop("No answer from the game server", &["Your moves are kept.  You can go on", "as soon as the server answers."]);
        true
    }

    /// Make the moves of a kept turn again, without their boxes, sounds and pictures.
    pub fn keep_redo(&mut self, acts: &[ctf_verify::Action]) {
        if acts.is_empty() { return; }
        let learn = std::mem::replace(&mut self.opts.learn, false);
        self.mute = true; self.mode = Mode::Play; self.viewer_log.clear(); self.init_spotted();
        for a in acts {
            if self.mode != Mode::Play { break; }
            match *a {
                ctf_verify::Action::Step { person, dir } => { self.sel = person as usize; self.step_now(ctf_verify::dir_of(dir)); }
                ctf_verify::Action::Stance { person, stance } => {
                    let who = person as usize; self.sel = who;
                    if self.g.set_stance(who, stance) { self.actions.push(*a); self.update_explored(); self.log_stance(who); self.check_spotted(who); }
                }
                ctf_verify::Action::Capture { attacker, defender } => { self.sel = attacker as usize; self.capture_core(attacker as usize, defender as usize); }
            }
            if self.mode == Mode::Play { self.popup = None; self.won_fill = None; self.panel_hold = None; }
            self.confirm = None; self.step_anim = None; self.pending_slide = None; self.pending_step = None;
        }
        self.opts.learn = learn; self.mute = false; self.whistles = 0; self.whistle_at = None; self.flag_queue.clear();
        if self.mode != Mode::Play { return; }
        if self.g.persons[self.sel].status != Status::Free { let s = self.side(); self.sel = self.mine().find(|&i| self.g.persons[i].status == Status::Free).unwrap_or(s * PER_SIDE); }
        self.picked = true; self.update_explored(); self.init_spotted(); self.center_on(self.sel); self.msgs.clear();
        self.pop("Your turn goes on", &["The moves you already made count."]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_file_only_adds_to_the_servers_moves() {
        let s = |a: &[u8]| (vec![], a.to_vec());
        assert_eq!(merge(s(&[0, 1, 2]), None).1, [0, 1, 2]);
        assert_eq!(merge(s(&[0, 1, 2]), Some(s(&[0, 1, 2, 0, 1, 3]))).1, [0, 1, 2, 0, 1, 3]);
        assert_eq!(merge(s(&[0, 1, 2, 0, 1, 3]), Some(s(&[0, 1, 2]))).1, [0, 1, 2, 0, 1, 3]);
        assert_eq!(merge(s(&[0, 1, 2]), Some(s(&[0, 1, 4, 0, 1, 3]))).1, [0, 1, 2]);
        assert_eq!(merge((vec![7], vec![]), Some((vec![8], vec![0, 1, 2]))), (vec![7], vec![]));
        assert_eq!(merge(s(&[]), Some((vec![8], vec![]))), (vec![8], vec![]));
    }
}
