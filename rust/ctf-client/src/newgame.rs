//! Game > New game ...: the original's "Pick Settings" dialog, limited to what the engine models (human vs human):
//! flag captures needed, the two Customizers (capture %, movement %) and the map.
use super::*;

#[derive(Clone)]
pub struct NewGame { /// shareware folder: the two boxes of the shareware (pages 6 and 7)
    pub sw_human: bool, pub sw_easy: bool, pub page: u8, pub vision: [i32; 2], pub flagv: [bool; 2], pub peoplev: [bool; 2], pub dark: [bool; 2], pub maps: Vec<String>, pub mapname: String, /** folder the chosen map (`mapname`) is in; `maps` lists the folder shown in the box */ pub map_dir: String, pub msel: Option<usize>, pub caps: [u32; 2], pub cap_pct: [u32; 2], pub mov_pct: [i32; 2], pub focus: usize, pub col: usize, pub red: usize, pub blue: usize, pub persona: usize, pub prison: bool, pub placement: bool, pub scen: usize, pub scenarios: Vec<ctf_rules::scenario::Scenario>, pub sub: u8, pub sub_top: usize, pub scroll: usize, pub typed: String, pub caps_view: [u32; 2] }

const X: i32 = 100; const Y: i32 = 6; const W_: i32 = 358; const H_: i32 = 446;
const OK: (i32, i32, i32, i32) = (X + 40, Y + H_ - 62, 120, 44);
const CANCEL: (i32, i32, i32, i32) = (X + W_ - 160, Y + H_ - 62, 120, 44);
const COMBO: (i32, i32, i32, i32) = (X + W_ - 128, Y + 8, 116, 28);
const ROW0: i32 = Y + 144; const RH_: i32 = 27;
/// value cells: red at x+148.., blue at x+232..; each 76 wide with a "<" and ">" zone of 22
const RED_X: i32 = X + 124; const BLUE_X: i32 = X + 212; const CELL: i32 = 80;
const NROWS: usize = 8;
// "Pick Settings" as measured on the original (all coordinates on the 640x480 screen)
const PS_OK: (i32, i32, i32, i32) = (177, 401, 69, 42);
const PS_CANCEL: (i32, i32, i32, i32) = (311, 400, 71, 44);
const PS_HUMAN: (i32, i32, i32, i32) = (130, 112, 120, 16);
const PS_COMPUTER: (i32, i32, i32, i32) = (130, 132, 140, 16);
const PS_BLUE_HUMAN: (i32, i32, i32, i32) = (300, 112, 120, 16);
const PS_BLUE_COMPUTER: (i32, i32, i32, i32) = (300, 132, 140, 16);
// "Pick Location Of Opponent": dialog (100,100) 301 wide, 231 high; ours has a third line (Online), 40 px more
const PL_H: i32 = 271;
const PL_OK: (i32, i32, i32, i32) = (132, 305, 69, 42);
const PL_HELP: (i32, i32, i32, i32) = (213, 314, 71, 23);
const PL_CANCEL: (i32, i32, i32, i32) = (295, 304, 71, 44);
fn pl_box(k: usize) -> (i32, i32, i32, i32) { (171, 160 + 40 * k as i32, 150, 32) }
pub fn ps_button(k: usize) -> (i32, i32, i32, i32) { (171, 184 + 28 * k as i32, 71, 23) }

fn row_y(r: usize) -> i32 { ROW0 + r as i32 * RH_ }

impl NewGame {
    pub fn options(&self) -> Options {
        // side 0 is the red team (left half, moves first), side 1 the blue team: the dialog's first column is side 0
        Options { shareware: false, rules: ctf_rules::game::RULES_VERSION, capture_pct: self.cap_pct, move_pct: self.mov_pct, flag_captures_needed: self.caps, prison: self.prison, vision_pct: self.vision, flag_visible: self.flagv, people_visible: self.peoplev, darkness: self.dark }
    }
    /// The vision radio buttons of one side: a second press of the lit one turns it off again (100% = none lit).
    fn toggle_vision(&mut self, col: usize, v: i32) { self.vision[col] = if self.vision[col] == v { 100 } else { v }; }
    /// Letter keys of "Ten Commercial Games" (original table at 0x7684, red keys then blue keys); false when the key means nothing here.
    fn combos_letter(&mut self, c: u8) -> bool {
        match c {
            b'D' => self.dark[0] = !self.dark[0], b'K' => self.dark[1] = !self.dark[1],
            b'8' => self.toggle_vision(0, 80), b'V' => self.toggle_vision(1, 80),
            b'6' => self.toggle_vision(0, 60), b'I' => self.toggle_vision(1, 60),
            b'4' => self.toggle_vision(0, 40), b'S' => self.toggle_vision(1, 40),
            b'2' => self.toggle_vision(0, 20), b'N' => self.toggle_vision(1, 20),
            b'F' => self.flagv[0] = !self.flagv[0], b'A' => self.flagv[1] = !self.flagv[1],
            b'E' => self.peoplev[0] = !self.peoplev[0], b'L' => self.peoplev[1] = !self.peoplev[1],
            b'P' => self.prison = false, b'R' => self.prison = true,
            _ => return false,
        }
        true
    }
}

/// The key codes the original's dialogs see.  Most of them (Ten Commercial Games, Pick Settings, Pick Location Of Opponent) keep only the LOW BYTE of the
/// key: letters and digits as upper-case ASCII, Enter 0x0D, Esc 0x1B, and the extended keys by their scan code, which is also a letter, so Up acts as H,
/// Down as P, Left as K, Right as M, PgUp as I, PgDn as Q, Home as G, End as O, Ins as R and Del as S (probed: Up opens Help in the first dialog).
fn low_code(k: Key) -> u8 {
    match k {
        Key::Enter => 0x0d, Key::Escape => 0x1b, Key::Up => 0x48, Key::Down => 0x50, Key::Left => 0x4b, Key::Right => 0x4d, Key::PageUp => 0x49, Key::PageDown => 0x51,
        Key::Home => 0x47, Key::End => 0x4f, Key::Insert => 0x52, Key::Delete => 0x53, Key::Tab => 0x09, Key::Space => 0x20,
        k => key_char(k).map_or(0, |c| c.to_ascii_uppercase() as u8),
    }
}
/// The single-button dialogs (flag counts, cheat, customizers, opponents) see whole key codes: extended keys match nothing.
fn plain_code(k: Key) -> u8 { match k { Key::Enter => 0x0d, Key::Escape => 0x1b, Key::Up | Key::Down | Key::Left | Key::Right | Key::PageUp | Key::PageDown | Key::Home | Key::End | Key::Insert | Key::Delete | Key::Tab | Key::Space => 0, k => key_char(k).map_or(0, |c| c.to_ascii_uppercase() as u8) } }
/// What the name and password boxes take: every printable character.
fn name_char(k: Key) -> Option<char> { if k == Key::Space { Some(' ') } else { key_char(k).map(|c| c.to_ascii_lowercase()) } }
/// The map name box takes at most 8 characters of the DOS file-name set (no space, . / * + , : ; < = > ? [ \ ] | quotes).
fn map_char(k: Key) -> Option<char> { key_char(k).filter(|c| *c != '.').map(|c| c.to_ascii_lowercase()) }

/// The .MAP files of any folder.
pub(crate) fn maps_in(dir: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|f| f.to_ascii_lowercase().ends_with(".map")).collect()).unwrap_or_default();
    v.sort_by_key(|f| f.to_ascii_lowercase());
    v
}
pub(crate) fn list_maps(dir: &str) -> Vec<String> {
    // the shareware game's one map lives inside its picture archive
    // and a shareware folder plays only that map, under either rule set
    if crate::gamefiles::is_shareware(dir) { return vec![crate::gamefiles::BUILTIN_MAP.to_string()]; }
    maps_in(dir)
}
fn folders_path() -> String { format!("{}/.config/ctf-remake-folders.txt", home_dir()) }
/// Folders outside the game folder that maps were played from (newest first): a saved game names its map but not where it was.
pub(crate) fn map_folders() -> Vec<String> { std::fs::read_to_string(folders_path()).map(|s| s.lines().filter(|l| !l.is_empty()).map(String::from).collect()).unwrap_or_default() }
fn remember_map_folder(dir: &str) {
    let mut v = map_folders(); v.retain(|d| d != dir); v.insert(0, dir.to_string()); v.truncate(20);
    let _ = std::fs::create_dir_all(format!("{}/.config", home_dir())); let _ = std::fs::write(folders_path(), v.join("\n") + "\n");
}

impl App {
    /// The original keeps the Pick Settings values in its globals, so a later New Game opens with the last ones (first run: Computer, Grant, Scenario #1).
    fn ng_remember(&mut self) {
        if let Some(n) = self.newgame.as_ref() { self.ng_prefs = Some((n.red, n.persona, n.placement, n.scen, n.blue)); }
    }

    pub fn open_new_game(&mut self, at_title: bool) {
        let own = list_maps(&self.dir);
        let maps = if self.file_dirs[2].is_some() { maps_in(self.play_maps_dir()) } else { own.clone() };
        if maps.is_empty() && own.is_empty() { self.pop("New game", &["No .MAP files found in the", "game folder."]); return; }
        let stem = |m: &str| m.to_ascii_lowercase().trim_end_matches(".map").to_string();
        let cur = if self.ng_prefs.is_none() { "orchard1".to_string() } else { stem(&self.map_name) };
        // the map of the last game, where it was; else the same name, or the first map, of the game folder
        let last = self.map_dir.clone().filter(|d| maps_in(d).iter().any(|m| stem(m) == cur));
        let (map_dir, mapname) = match last {
            Some(d) => (d, cur),
            None => match own.iter().find(|m| stem(m) == cur).or(own.first()) { Some(m) => (self.dir.clone(), stem(m)), None => (self.play_maps_dir().to_string(), stem(&maps[0])) },
        };
        let scenarios = load_scenarios(&self.dir);
        let o = &self.g.opts;
        let (red, persona, placement, scen, blue) = self.ng_prefs.unwrap_or((7, 7, false, 1, 0));
        let scen = if scenarios.is_empty() { 0 } else { scen };
        self.newgame = Some(NewGame { sw_human: self.ng_sw.0, sw_easy: self.ng_sw.1, page: 0, vision: o.vision_pct, flagv: o.flag_visible, peoplev: o.people_visible, dark: o.darkness, maps, mapname, map_dir, msel: None, caps: o.flag_captures_needed, cap_pct: o.capture_pct, mov_pct: o.move_pct, focus: 0, col: 0, red, blue, persona, prison: self.g.opts.prison, placement, scen, scenarios, sub: 0, sub_top: 0, scroll: 0, typed: String::new(), caps_view: o.flag_captures_needed });
        if let Some(n) = self.newgame.as_mut() { n.page = if !at_title { 3 } else if crate::gamefiles::is_shareware(&self.dir) { 6 } else { 1 }; }
        if at_title && self.newgame.is_some() { self.mode = Mode::Play; }
    }

    /// OK on "Pick Location Of Opponent": local goes on to the name and password, online to the games list, modem is not offered by the remake.
    fn location_ok(&mut self) {
        let Some(c) = self.newgame.as_ref().map(|n| n.col) else { return };
        match c {
            0 => { let nm = self.player_name.clone(); if let Some(n) = self.newgame.as_mut() { n.page = 4; n.typed = nm; } }
            2 => { self.newgame = None; self.title = None; self.tmenu = None; self.open_online(); }
            _ => self.pop("Modem/Network", &["Modem play is not in this version.", "Pick Online to play over the internet."]),
        }
    }

    /// OK on the shareware's boxes: a game against the computer asks for the difficulty first, two humans start at once (v1.4 file 0x12EAA..0x12F11).
    fn sw_ok(&mut self) {
        let Some(n) = self.newgame.as_mut() else { return };
        if n.page == 6 && !n.sw_human { n.page = 7; return; }
        self.start_pick();
    }

    /// OK on Pick Settings: a game against the computer starts at once; two humans go on to Pick Location Of Opponent (original: 0x18F32..0x18FB2).
    fn settings_ok(&mut self) {
        let Some(n) = self.newgame.as_mut() else { return };
        if n.red > 0 || n.blue > 0 { self.start_pick(); } else { n.page = 2; n.col = 0; }
    }

    pub(crate) fn start_pick(&mut self) {
        let Some(n) = self.newgame.take() else { return };
        // rules >= 3, the window version: the original draws the "Please wait" callout while it sets the game up (0x18FB2)
        if self.show_callouts && !self.start_go && n.options().rules >= 3 && self.etext.msg(10041).is_some() {
            self.callout_box = Some(10041); self.callout_since = std::time::Instant::now(); self.defer_start = Some(n);
            return;
        }
        let sw = crate::gamefiles::is_shareware(&self.dir);
        if sw { self.ng_sw = (n.sw_human, n.sw_easy); } else { self.ng_prefs = Some((n.red, n.persona, n.placement, n.scen, n.blue)); }
        let away = n.map_dir != self.dir;
        let Some(file) = if away { maps_in(&n.map_dir) } else { list_maps(&self.dir) }.iter().find(|m| m.to_ascii_lowercase().trim_end_matches(".map") == n.mapname.to_ascii_lowercase()).cloned() else { self.pop("Unable to load map", &[]); return };
        let terrain = match load_terrain_from(&self.dir, &n.map_dir, &file) { Ok(t) => t, Err(e) => { if e.starts_with("OLD:") { self.pop("Map is out of date - can't be loaded", &[]); } else if e.starts_with("BAD:") { self.pop("Map File May Be Corrupted", &[]); } else { self.pop("Unable to load map", &[]); } return } };
        self.map_dir = away.then(|| n.map_dir.clone());
        if away { remember_map_folder(&n.map_dir); }
        let seed = std::env::var("CTF_SEED").ok().and_then(|v| v.parse().ok()).unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos() as u32).unwrap_or(1));
        if sw { self.start_shareware(terrain, &file, seed, n.sw_human, n.sw_easy); return; }
        let mut def = [7, 7];
        let mut drng = Lcg(seed ^ 0xa11);
        // who plays each side: 0 = a human, else the computer with persona (value - 1). The remake runs one computer player: red (side 0,
        // left half, moves first) as in the original's default, or blue (side 1).
        let ctl = [n.red, if n.red > 0 { 0 } else { n.blue }];
        let sc = if n.scen > 0 { n.scenarios.get(n.scen - 1).cloned() } else { None };
        for s in 0..2 { if ctl[s] > 0 { def[s] = ai::defenders_for(ctl[s] - 1, &mut drng, sc.as_ref().map_or(13, |sc| sc.counts[s]), n.options().rules); } }
        self.title = None; self.tmenu = None;
        self.begin_board(terrain, &file, n.options(), seed, def, sc.as_ref(), [0, 1].map(|s| n.placement && ctl[s] == 0), [0, 1].map(|s| if ctl[s] > 0 { Some(ctl[s] - 1) } else { None }));
        self.scenario_idx = if sc.is_some() { (n.scen - 1) as u16 } else { 0 };
        self.online = None; self.flip_col = false;
        let place = n.placement;
        let ai_side = (0..2).find(|&s| ctl[s] > 0);
        // rules >= 3: the AI's defender count is the split the placement made on the board, not a second draw
        self.ai = ai_side.map(|s| ai::Ai::new(s, ctl[s] - 1, self.g.placed_defenders[s].filter(|_| self.g.opts.rules >= 3).unwrap_or(def[s])));
        if let Some(s) = ai_side { self.shuffle_names(s, seed); }
        self.mode = Mode::Pass; self.msgs.clear();
        self.msg(format!("New game on {}", file.to_ascii_lowercase().trim_end_matches(".map")));
        if place { let sides: Vec<usize> = match ai_side { Some(s) => vec![1 - s], None => vec![1, 0] }; self.begin_placement(sides, placement::After::StartLocal); }
        else { self.kickoff(); }
    }

    /// A local game under the shareware's rules: 8 fixed people a side (the computer has 6 on Easy), its placement and its one opponent.
    /// Against the computer Red, the computer, moves first; two humans start with Blue.
    pub(crate) fn start_shareware(&mut self, terrain: Vec<u8>, file: &str, seed: u32, human: bool, easy: bool) {
        let mut sc = ctf_rules::scenario::shareware();
        if easy && !human { sc.counts[0] = 6; }
        self.title = None; self.tmenu = None;
        self.begin_board(terrain, file, Options::shareware(), seed, [sc.counts[0] / 2, 4], Some(&sc), [false; 2], [None; 2]);
        self.scenario_idx = 0; self.online = None; self.flip_col = false;
        self.ai = if human { None } else { Some(ai::Ai::new(0, ai::SHAREWARE_PERSONA, self.g.placed_defenders[0].unwrap_or(sc.counts[0] / 2))) };
        if !human { self.shuffle_names(0, seed); }
        self.mode = Mode::Pass; self.msgs.clear();
        self.msg(format!("New game on {}", file.to_ascii_lowercase()));
        if human {
            self.g.side = 1; self.turn = 1; self.sel = PER_SIDE; self.picked = false;
            for (i, p) in self.g.persons.iter_mut().enumerate().filter(|(_, p)| p.status == Status::Free) { p.mp = if i < PER_SIDE { 0 } else { ctf_rules::base_speed_rs(true, p.attrs.movement) }; }
            self.update_explored(); self.center_on(PER_SIDE);
        } else { self.kickoff(); }
    }

    /// The first turn of a local game has been set up: a computer on side 0 (red moves first) plays it now, the human then sees
    /// the replay; a prison game tells the human side where its prison is.
    pub fn kickoff(&mut self) {
        self.g.side = 0; self.sel = 0; self.picked = false;
        if self.ai_active() {
            // the original's turn counter reads 1 for the first turn of the side that moves second
            self.turn = 0;
            self.ai_turn_start_memory();
            self.ai_turn();
            if self.mode != Mode::Won {
                self.end_turn();
                self.viewer_log = self.pending.clone();
                self.ai_playback = true;
            }
        }
        if self.g.opts.prison { let s = self.side(); self.prison_notice(s); }
    }

    /// The Select Map list as the original's list box moves it (Up/Down one, PgUp/PgDn nine, no wrap, no highlight until something is picked).
    fn map_list_key(n: &mut NewGame, k: Key) {
        let cnt = n.maps.len(); if cnt == 0 { return; }
        let names = map_names(n);
        let cur = n.msel;
        let new = match k {
            Key::Down => match cur { None => Some(0), Some(c) if c + 1 < cnt => Some(c + 1), _ => None },
            Key::Up => match cur { Some(c) if c > 0 => Some(c - 1), _ => None },
            Key::PageDown if cnt > 9 => { let c = cur.unwrap_or(0); if c + 1 < cnt { Some((c + 9).min(cnt - 1)) } else { None } }
            Key::PageUp if cnt > 9 => { let c = cur.unwrap_or(0); if c > 0 { Some(c.saturating_sub(9)) } else { None } }
            _ => None,
        };
        let Some(i) = new else { return };
        n.msel = Some(i); n.typed = names[i].clone();
        match k {
            Key::PageDown => n.scroll = i.saturating_sub(MAP_ROWS - 1),
            Key::PageUp => n.scroll = i,
            Key::Down => if i >= n.scroll + MAP_ROWS { n.scroll = i + 1 - MAP_ROWS },
            _ => if i < n.scroll { n.scroll = i },
        }
        n.scroll = n.scroll.min(cnt.saturating_sub(MAP_ROWS));
    }

    /// OK of Select Map: the name box is the answer (typed or picked); empty is refused.
    fn map_ok(&mut self) {
        let dir = self.play_maps_dir().to_string();
        let Some(n) = self.newgame.as_mut() else { return };
        if n.typed.is_empty() { self.pop("Must choose a game or type a name first", &[]); return; }
        n.mapname = n.typed.to_ascii_lowercase(); n.map_dir = dir; n.sub = 0;
    }

    pub fn newgame_keys(&mut self, keys: &[Key]) {
        if self.folder_ask.is_some() { self.folder_input(keys, None); return; }
        for k in keys {
            if self.popup.is_some() { if matches!(k, Key::Enter | Key::Escape | Key::O) { self.popup = None; } return; }
            self.ng_remember();
            let unfinished = self.leaves_unfinished();
            let Some(n) = self.newgame.as_mut() else { return };
            // Enter Your Name (20 characters) and Enter Your Password (10): any printable character, Backspace or Left deletes, empty is refused
            if n.page == 4 || n.page == 5 {
                match k {
                    Key::Escape => { self.newgame = None; return; }
                    Key::Enter => {
                        if n.typed.is_empty() { self.pop("Must type something", &[]); return; }
                        if n.page == 4 { self.player_name = n.typed.clone(); n.page = 5; n.typed.clear(); } else { self.start_pick(); return; }
                    }
                    Key::Backspace | Key::Left => { n.typed.pop(); }
                    k => if let Some(ch) = name_char(*k) { if n.typed.chars().count() < if n.page == 4 { 20 } else { 10 } { n.typed.push(ch); } },
                }
                continue;
            }
            // Leave Current Game?  (O or Enter: OK, N or Esc: NO)
            if n.page == 3 {
                match plain_code(*k) { 0x0d | b'O' if unfinished => { self.leave_game(menu::Leaving::New); return; } 0x0d | b'O' => n.page = if crate::gamefiles::is_shareware(&self.dir) { 6 } else { 1 }, 0x1b | b'N' => { self.newgame = None; return; } _ => {} }
                continue;
            }
            // the shareware's "Pick Shareware Game": H computer, U human, O OK, C Cancel; then "Difficulty Level": E, N, O (nothing cancels it)
            if n.page == 6 {
                match low_code(*k) {
                    b'H' => n.sw_human = false, b'U' => n.sw_human = true,
                    0x0d | b'O' => { self.sw_ok(); return; }
                    0x1b | b'C' => { self.newgame = None; return; }
                    _ => {}
                }
                continue;
            }
            if n.page == 7 {
                match low_code(*k) { b'E' => n.sw_easy = true, b'N' => n.sw_easy = false, 0x0d | b'O' => { self.sw_ok(); return; } _ => {} }
                continue;
            }
            // Pick Location Of Opponent: L Local, M Modem/Network, H Help, O OK, C Cancel (low-byte keys); N picks our extra Online line
            if n.page == 2 {
                match low_code(*k) {
                    b'L' => n.col = 0, b'M' => n.col = 1, b'N' => n.col = 2,
                    b'H' => { self.open_help(3); }
                    0x0d | b'O' => { self.location_ok(); return; }
                    0x1b | b'C' => { self.newgame = None; return; }
                    _ => {}
                }
                continue;
            }
            // Ten Commercial Games
            if n.page == 1 {
                if n.sub == 7 {
                    // Multiple Captures of Flag: R/F lower/raise the red count, B/E the blue one; O, Enter or Esc close
                    let step = |v: u32, d: i32| (v as i32 + d).clamp(1, 50) as u32;
                    match plain_code(*k) {
                        b'R' => n.caps[0] = step(n.caps[0], -1), b'F' => n.caps[0] = step(n.caps[0], 1),
                        b'B' => n.caps[1] = step(n.caps[1], -1), b'E' => n.caps[1] = step(n.caps[1], 1),
                        0x0d | 0x1b | b'O' => n.sub = 0,
                        _ => {}
                    }
                    continue;
                }
                let c = low_code(*k);
                if n.combos_letter(c) { continue; }
                match c {
                    b'M' => { n.sub = 7; n.caps_view = n.caps; }
                    b'H' => { self.open_help(11); }
                    0x0d | b'O' => { n.page = 0; n.focus = 0; }
                    0x1b | b'C' => { self.newgame = None; return; }
                    _ => {}
                }
                continue;
            }
            // Pick Settings and its sub-dialogs
            if n.sub != 0 {
                let c = plain_code(*k);
                let ok = c == 0x0d || c == 0x1b || c == b'O';
                match n.sub {
                    1 => { if c == b'C' { self.cheat = !self.cheat; } else if ok { n.sub = 0; } }
                    2 | 3 => {
                        let step = |v: i32, d: i32| (v + d).clamp(20, 200);
                        let (r, b) = match c { b'R' => (-10, 0), b'D' => (10, 0), b'B' => (0, -10), b'E' => (0, 10), _ => (0, 0) };
                        if n.sub == 2 { n.cap_pct[0] = step(n.cap_pct[0] as i32, r) as u32; n.cap_pct[1] = step(n.cap_pct[1] as i32, b) as u32; }
                        else { n.mov_pct[0] = step(n.mov_pct[0], r); n.mov_pct[1] = step(n.mov_pct[1], b); }
                        if ok { n.sub = 0; }
                    }
                    4 => match k {
                        Key::Escape => n.sub = 0,
                        Key::Enter => { self.map_ok(); }
                        Key::Backspace | Key::Left => { n.typed.pop(); }
                        Key::Up | Key::Down | Key::PageUp | Key::PageDown => Self::map_list_key(n, *k),
                        k => if let Some(ch) = map_char(*k) { if n.typed.chars().count() < 8 { n.typed.push(ch); } },
                    },
                    5 => {
                        // Choose Opponent: the first letter picks (Wildman Stonewall Tortoise Patton Tripwire McClellan Grant Lee)
                        if let Some(i) = [b'W', b'S', b'T', b'P', b'R', b'M', b'G', b'L'].iter().position(|&l| l == c) { n.persona = i + 1; if n.red > 0 { n.red = i + 1; } if n.blue > 0 { n.blue = i + 1; } }
                        else if ok { n.sub = 0; }
                    }
                    6 => {
                        // Select Scenario To Use: N/Down next, P/Up previous, T/PgDn ten on, V/PgUp ten back; O, Enter or Esc close
                        let t = n.scenarios.len() as i32;
                        let code = match k { Key::Down => b'N', Key::Up => b'P', Key::PageDown => b'T', Key::PageUp => b'V', _ => c };
                        let d = match code { b'N' => 1, b'P' => -1, b'T' => 10, b'V' => -10, _ => 0 };
                        if d != 0 && t > 0 { n.scen = ((n.scen as i32 - 1 + d).rem_euclid(t) + 1) as usize; }
                        else if ok { n.sub = 0; }
                    }
                    _ => {}
                }
                continue;
            }
            // Pick Settings itself (low-byte keys): H/P red human/computer, U/T blue human/computer, E Cheat, Z/I the two Customizers, M Maps, N Opponents, L Placement, S Scenarios
            match low_code(*k) {
                0x0d | b'O' => { self.settings_ok(); return; }
                0x1b | b'C' => { self.newgame = None; return; }
                b'H' => n.red = 0,
                b'P' => { n.red = n.persona; n.blue = 0; }
                b'U' => n.blue = 0,
                b'T' => { n.blue = n.persona; n.red = 0; }
                b'E' => { n.sub = 1; n.sub_top = 1; }
                b'Z' => { n.sub = 2; n.sub_top = 2; }
                b'I' => { n.sub = 3; n.sub_top = 3; }
                b'M' => { n.sub = 4; n.sub_top = 4; n.scroll = 0; n.typed.clear(); n.msel = None; }
                b'N' => { if n.red == 0 && n.blue == 0 { self.pop("Both players are currently human", &[]); } else { n.sub = 5; n.sub_top = 5; } }
                b'L' => n.placement = !n.placement,
                b'S' => { if n.scenarios.is_empty() { self.pop("No scenarios found", &[]); } else { n.sub = 6; n.sub_top = 7; if n.scen == 0 { n.scen = 1; } } }
                _ => {}
            }
        }
    }

    pub fn newgame_click(&mut self, p: (i32, i32)) {
        if self.folder_ask.is_some() { self.folder_input(&[], Some(p)); return; }
        if let Some(n) = self.newgame.as_mut().filter(|n| n.page == 6 || n.page == 7) {
            let which = n.page == 6;
            if online::in_rect(if which { SWG_OK } else { SWD_OK }, p) { self.sw_ok(); return; }
            if which && online::in_rect(SWG_CANCEL, p) { self.newgame = None; return; }
            for k in 0..2 {
                let (x, y) = if which { (171, 180 + 20 * k) } else { (201, 168 + 20 * k) };
                if online::in_rect((x - 3, y - 1, 123, 20), p) { if which { n.sw_human = k == 1; } else { n.sw_easy = k == 0; } }
            }
            return;
        }
        if self.newgame.as_ref().map_or(false, |n| n.page == 2) {
            if online::in_rect(PL_OK, p) { self.location_ok(); return; }
            if online::in_rect(PL_CANCEL, p) { self.newgame = None; return; }
            if online::in_rect(PL_HELP, p) { self.open_help(3); return; }
            let Some(n) = self.newgame.as_mut() else { return };
            for k in 0..3 { if online::in_rect((171, 160 + 40 * k as i32, 190, 32), p) { n.col = k; } }
            return;
        }
        if self.newgame.as_ref().map_or(false, |n| n.page == 4 || n.page == 5) {
            if online::in_rect(NM_OK, p) { self.newgame_keys(&[Key::Enter]); }
            else if online::in_rect(NM_CANCEL, p) { self.newgame = None; }
            return;
        }
        if self.newgame.as_ref().map_or(false, |n| n.page == 3) {
            if online::in_rect(self.leave_btns()[0], p) { self.newgame_keys(&[Key::Enter]); }
            else if online::in_rect(self.leave_btns()[1], p) { self.newgame = None; }
            return;
        }
        if self.newgame.as_ref().map_or(false, |n| n.page == 1) {
            let Some(n) = self.newgame.as_mut() else { return };
            if n.sub == 7 {
                if online::in_rect((244, 250, 69, 42), p) { n.sub = 0; return; }
                for k in 0..2usize { let y = 157 + 35 * k as i32; let col = k;
                    if online::in_rect((136, y, 16, 16), p) { n.caps[col] = n.caps[col].saturating_sub(1).max(1); }
                    if online::in_rect((183, y, 16, 16), p) { n.caps[col] = (n.caps[col] + 1).min(50); } }
                return;
            }
            if online::in_rect(CB_OK, p) { n.page = 0; n.focus = 0; return; }
            if online::in_rect(CB_CANCEL, p) { self.newgame = None; return; }
            if online::in_rect(CB_HELP, p) { self.open_help(11); return; }
            if online::in_rect(CB_CAPTURES, p) { n.sub = 7; n.caps_view = n.caps; return; }
            for k in 0..7usize { let y = 151 + 20 * k as i32;
                for (col, x) in [(0usize, 146), (1usize, 181)] { if online::in_rect((x, y, 16, 16), p) {
                    match k { 0 => n.dark[col] = !n.dark[col], 5 => n.flagv[col] = !n.flagv[col], 6 => n.peoplev[col] = !n.peoplev[col],
                        _ => { let v = [80, 60, 40, 20][k - 1]; n.vision[col] = if n.vision[col] == v { 100 } else { v }; } } } } }
            if online::in_rect((163, 291, 150, 16), p) { n.prison = false; }
            if online::in_rect((163, 311, 150, 16), p) { n.prison = true; }
            return;
        }
        if online::in_rect(PS_OK, p) { self.settings_ok(); return; }
        if online::in_rect(PS_CANCEL, p) { self.newgame = None; return; }
        // Select Map To Use: its list and buttons stand further right when the box is widened for a long path
        let p = if self.newgame.as_ref().map_or(false, |n| n.sub == 4) { (p.0 - map_path(self).1 / 2, p.1) } else { p };
        let Some(n) = self.newgame.as_mut() else { return };
        let npers_ = ai::PERSONAS.len();
        let _ = npers_;
        if n.sub != 0 {
            let ok = SUB_OK[n.sub as usize];
            if online::in_rect(ok, p) { if n.sub == 4 { self.map_ok(); } else { n.sub = 0; } return; }
            if n.sub == 4 && online::in_rect(MAP_CANCEL, p) { n.sub = 0; return; }
            if n.sub == 4 { for (r, drive) in [(MAP_DRIVE, true), (MAP_DIRECTORY, false)] { if online::in_rect(r, p) { self.ask_folder(drive); return; } } }
            match n.sub {
                1 => { if online::in_rect((141, 166, 140, 16), p) { self.cheat = !self.cheat; } }
                2 | 3 => {
                    let by = if n.sub == 2 { 137 } else { 167 };
                    for k in 0..2usize { let y = by + 15 + 31 * k as i32; let col = k;
                        let step = |v: i32, d: i32| (v + d).clamp(20, 200);
                        let d = if online::in_rect((136, y, 16, 16), p) { -10 } else if online::in_rect((196, y, 16, 16), p) { 10 } else { 0 };
                        if d != 0 { if n.sub == 2 { n.cap_pct[col] = step(n.cap_pct[col] as i32, d) as u32; } else { n.mov_pct[col] = step(n.mov_pct[col], d); } } }
                }
                6 => {
                    let total = n.scenarios.len() as i32;
                    let d = if online::in_rect(SC_NEXT, p) { 1 } else if online::in_rect(SC_PREV, p) { -1 } else if online::in_rect(SC_NEXT10, p) { 10 } else if online::in_rect(SC_PREV10, p) { -10 } else { 0 };
                    if d != 0 { n.scen = ((n.scen as i32 - 1 + d).rem_euclid(total) + 1) as usize; }
                    if online::in_rect(SC_OK, p) { n.sub = 0; }
                }
                4 => {
                    if online::in_rect(MAP_CANCEL, p) { n.sub = 0; return; }
                    let total = n.maps.len();
                    if online::in_rect((229, 186, 16, 16), p) { n.scroll = n.scroll.saturating_sub(1); }
                    else if online::in_rect((229, 338, 16, 16), p) { n.scroll = (n.scroll + 1).min(total.saturating_sub(MAP_ROWS)); }
                    else if online::in_rect((153, 189, 75, 16 * MAP_ROWS as i32), p) {
                        // a second click on the highlighted file is OK (original list box: 0x153A0 returns 1 when the row is already the current one)
                        let i = n.scroll + ((p.1 - 189) / 16) as usize;
                        if i < total { if n.msel == Some(i) { self.map_ok(); } else { n.msel = Some(i); n.typed = map_names(n)[i].clone(); } }
                    }
                }
                5 => { for k in 0..npers_ { if online::in_rect((170, 146 + 20 * k as i32, 230, 16), p) { n.persona = k + 1; if n.red > 0 { n.red = k + 1; } if n.blue > 0 { n.blue = k + 1; } } } }
                _ => {}
            }
            return;
        }
        let npers = ai::PERSONAS.len();
        if online::in_rect(PS_HUMAN, p) { n.red = 0; return; }
        if online::in_rect(PS_COMPUTER, p) { n.red = n.persona; n.blue = 0; return; }
        if online::in_rect(PS_BLUE_HUMAN, p) { n.blue = 0; return; }
        if online::in_rect(PS_BLUE_COMPUTER, p) { n.blue = n.persona; n.red = 0; return; }
        // each row answers over its whole width (button and value text): original regions x 170..319, 25 high from the button's top
        for k in 0..7 {
            let (_, y, _, _) = ps_button(k);
            if !online::in_rect((170, y, 150, 25), p) { continue; }
            n.focus = k; n.sub_top = k + 1;
            match k {
                0 => { n.sub = 1; }
                1 => { n.sub = 2; }
                2 => { n.sub = 3; }
                3 => { n.sub = 4; n.scroll = 0; n.typed.clear(); n.msel = None; }
                4 => { if n.red == 0 && n.blue == 0 { self.pop("Both players are currently human", &[]); } else { n.sub = 5; } }
                5 => { n.placement = !n.placement; }
                6 => { if n.scenarios.is_empty() { self.pop("No scenarios found", &[]); } else { n.sub = 6; if n.scen == 0 { n.scen = 1; } } }
                _ => {}
            }
            return;
        }
        let _ = npers;
    }
}

pub fn draw_new_game(app: &App, cv: &mut Canvas) {
    let Some(n) = &app.newgame else { return };
    if n.page == 0 { draw_pick_settings(app, cv, n); draw_sub(app, cv, n); return; }
    if n.page == 2 { draw_pick_location(app, cv, n); return; }
    if n.page == 1 { draw_combos(app, cv, n); if n.sub == 7 { draw_sub7(app, cv, n); } return; }
    if n.page == 4 || n.page == 5 { draw_name(app, cv, n); return; }
    if n.page == 6 || n.page == 7 { draw_shareware(app, cv, n); return; }
    if n.page == 3 { online::message_box(app, cv, "Leave Current Game?", &app.leave_lines(), &[("OK", 1), ("NO", 2)]); }
}

// "Ten Commercial (non shareware) Games": the game combinations, measured on the original
pub const CB_OK: (i32, i32, i32, i32) = (147, 377, 69, 42);
const CB_HELP: (i32, i32, i32, i32) = (244, 387, 71, 23);
pub const CB_CANCEL: (i32, i32, i32, i32) = (341, 376, 71, 44);
pub const CB_CAPTURES: (i32, i32, i32, i32) = (136, 332, 71, 23);
const CB_ROWS: [&str; 7] = ["Darkness", "Dusk Option (80% vision)", "Dusk Option (60% vision)", "Dusk Option (40% vision)", "Night Option (20% vision)", "Make opponent's flag visible", "Make opponent's people visible"];

fn draw_combos(app: &App, cv: &mut Canvas, n: &NewGame) {
    // while the Multiple Captures box is open the original leaves the old counts on the screen and draws the Captures button pressed
    let shown = if n.sub == 7 { n.caps_view } else { n.caps };
    draw_combos_view(app, cv, n.dark, n.flagv, n.peoplev, n.vision, n.prison, shown, true);
    if n.sub == 7 {
        let r = CB_CAPTURES;
        let mut ink = vec![];
        for y in r.1..r.1 + r.3 { for x in r.0..r.0 + r.2 { if cv.buf[y as usize * W + x as usize] == online::MAROON { ink.push((x, y)); } } }
        let kk = 0xFF_00_00_00;
        cv.rect(r.0, r.1 - 1, r.2, 1, kk); cv.rect(r.0, r.1 + r.3, r.2, 1, kk);
        cv.rect(r.0 - 1, r.1, r.2 + 2, r.3, kk);
        cv.rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2, online::PINK);
        cv.rect(r.0 + 1, r.1 + 1, r.2 - 2, 1, online::SLATE); cv.rect(r.0 + 1, r.1 + 1, 1, r.3 - 2, online::SLATE);
        for (x, y) in ink { cv.rect(x, y + 1, 1, 1, online::MAROON); }
    }
}

/// The combinations dialog from plain values (the online screen shares it).
pub fn draw_combos_view(app: &App, cv: &mut Canvas, dark: [bool; 2], flagv: [bool; 2], peoplev: [bool; 2], vision: [i32; 2], prison: bool, caps: [u32; 2], help: bool) {
    let (red, blue, black) = (0xFF_FF_00_00u32, 0xFF_00_00_FFu32, 0xFF_00_00_00u32);
    online::dialog_ex(app, cv, 100, 37, 358, 401, "Ten Commercial (non shareware) Games", (0, 1));
    cv.rect(126, 82, 306, 286, online::PINK); online::bevel(cv, 126, 82, 306, 286, false);
    let hw = app.atlas.text_width("Choose games combinations");
    app.atlas.gtext(cv, 126 + (306 - hw) / 2 - 1, 91, "Choose games combinations", blue);
    cv.rect(126, 110, 304, 1, online::SLATE); cv.rect(128, 111, 304, 1, online::WHITE);
    for (x, w1, c) in [(144, "Red", red), (181, "Blue", blue)] {
        app.atlas.gtext(cv, x, 119, w1, c); app.atlas.gtext(cv, x, 131, "Side", c);
    }
    for (k, l) in CB_ROWS.iter().enumerate() {
        let y = 151 + 20 * k as i32;
        for (col, x) in [(0usize, 146), (1usize, 181)] {
            let on = match k { 0 => dark[col], 5 => flagv[col], 6 => peoplev[col], _ => vision[col] == [80, 60, 40, 20][k - 1] };
            options::checkbox(cv, x, y, on, false);
        }
        app.atlas.gtext(cv, 217, y, l, black);
        let ul: &[(i32, i32)] = [&[(215, 10), (235, 10)][..], &[(291, 10), (319, 10)], &[(291, 10), (326, 7)], &[(291, 10), (329, 9)], &[(291, 10), (347, 10)], &[(317, 8), (327, 8)], &[(325, 9), (345, 7)]][k];
        for &(ux, uw) in ul { cv.rect(ux, y + 14, uw, 1, online::SLATE); }
    }
    options::checkbox(cv, 163, 291, !prison, false); app.atlas.gtext(cv, 217, 291, "Prisonless game", black); cv.rect(215, 305, 9, 1, online::SLATE);
    options::checkbox(cv, 163, 311, prison, false); app.atlas.gtext(cv, 217, 311, "Prison game", black); cv.rect(222, 325, 8, 1, online::SLATE);
    online::button(app, cv, CB_CAPTURES, "Captures", 0, false);
    app.atlas.gtext(cv, 217, 336, "Multiple flag captures", black); cv.rect(215, 350, 13, 1, online::SLATE);
    app.atlas.gtext(cv, 372 - 1, 336, &caps[0].to_string(), red); app.atlas.gtext(cv, 399 - 1, 336, &caps[1].to_string(), blue);
    online::button(app, cv, CB_OK, "OK", 1, true);
    if help { online::button(app, cv, CB_HELP, "Help", 0, false); }
    online::button_ex(app, cv, CB_CANCEL, "Cancel", 2, false, Some((31, 14)));
}

fn draw_sub7(app: &App, cv: &mut Canvas, n: &NewGame) {
    let (red, blue, black) = (0xFF_FF_00_00u32, 0xFF_00_00_FFu32, 0xFF_00_00_00u32);
    online::dialog_ex(app, cv, 100, 97, 358, 215, "Multiple Captures of Flag", (0, 1));
    cv.rect(126, 142, 306, 90, online::PINK); online::bevel(cv, 126, 142, 306, 90, false);
    for (k, (who, v, c)) in [("Red", n.caps[0], red), ("Blue", n.caps[1], blue)].iter().enumerate() {
        let y = 157 + 35 * k as i32;
        spinner_ex(app, cv, 136, y, &v.to_string(), *c, 31, 163);
        app.atlas.gtext(cv, 213, y, &format!("Number of times {} flag can be", who), black);
        app.atlas.gtext(cv, 213, y + 13, &format!("captured before {} team loses", who), black);
        let ul: [(i32, i32); 2] = if k == 0 { [(315, 10), (340, 8)] } else { [(315, 10), (334, 10)] };
        for (ux, uw) in ul { cv.rect(ux, y + 13, uw, 1, black); }
    }
    online::button(app, cv, (244, 250, 69, 42), "OK", 1, true);
}

fn draw_pick_settings(app: &App, cv: &mut Canvas, n: &NewGame) {
    let (red, blue, maroon, black) = (0xFF_FF_00_00u32, 0xFF_00_00_FFu32, online::MAROON, 0xFF_00_00_00u32);
    online::dialog_ex(app, cv, 100, 37, 358, 421, "Pick Settings", (0, 1));
    // team boxes
    for (k, (title, col, bx)) in [("Red Team", red, 115), ("Blue Team", blue, 285)].iter().enumerate() {
        cv.rect(*bx, 82, 156, 76, online::PINK); online::bevel(cv, *bx, 82, 156, 76, false);
        app.atlas.gtext(cv, *bx + (156 - app.atlas.text_width(title)) / 2, 87, title, *col);
        cv.rect(*bx, 104, 154, 1, online::SLATE); cv.rect(*bx + 2, 105, 154, 1, online::WHITE);
        let human = [n.red, n.blue][k] == 0;
        options::checkbox(cv, bx + 15, 112, human, false); options::checkbox(cv, bx + 15, 132, !human, false);
        let (tx, hu, cu) = if k == 0 { (155, (-1, 8), (22, 9)) } else { (325, (6, 9), (38, 7)) };
        app.atlas.gtext(cv, tx, 112, "Human Player", *col); cv.rect(tx + hu.0, 125, hu.1, 1, *col);
        app.atlas.gtext(cv, tx, 132, "Computer Player", *col); cv.rect(tx + cu.0, 145, cu.1, 1, *col);
    }
    cv.rect(145, 171, 272, 215, online::PINK); online::bevel(cv, 145, 171, 272, 215, false);
    // (label, label x offset in the button, underline x offset from the label, underline width, underline y below the label)
    let labels: [(&str, i32, i32, i32, i32); 7] = [("Cheat", 19, 12, 8, 13), ("Customizer", 2, 44, 10, 14), ("Customizer", 2, 41, 6, 13), ("Maps", 20, -1, 11, 13), ("Opponents", 5, 27, 8, 13), ("Placement", 5, 4, 8, 13), ("Scenarios", 7, -1, 8, 13)];
    for (k, (l, lx, ux, uw, uy)) in labels.iter().enumerate() {
        let r = ps_button(k);
        if n.sub_top == k + 1 && (n.sub != 0 || app.popup.is_some()) {
            // the button whose dialog is open is drawn pressed: black ring, flat face with a slate top and left edge, label one pixel down and right
            let kk = 0xFF_00_00_00;
            cv.rect(r.0, r.1 - 1, r.2, 1, kk); cv.rect(r.0, r.1 + r.3, r.2, 1, kk);
            cv.rect(r.0 - 1, r.1, r.2 + 2, r.3, kk);
            cv.rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2, online::PINK);
            cv.rect(r.0 + 1, r.1 + 1, r.2 - 2, 1, online::SLATE); cv.rect(r.0 + 1, r.1 + 1, 1, r.3 - 2, online::SLATE);
            app.atlas.gtext(cv, r.0 + lx, r.1 + 6, l, maroon);
            continue;
        }
        online::button_ex(app, cv, r, l, 0, false, Some((*lx, 4)));
        cv.rect(r.0 + lx + ux, r.1 + 4 + uy, *uw, 1, maroon);
    }
    let ty = |k: usize| 188 + 28 * k as i32;
    app.atlas.gtext(cv, 260, ty(0), if app.cheat { "On" } else { "Off" }, black);
    for (k, (cap, word)) in [(&n.cap_pct, "Capture"), (&n.mov_pct.map(|v| v as u32), "Movement")].iter().enumerate() {
        app.atlas.gtext(cv, 260, ty(k + 1), &format!("{:>3}%", cap[0]), red);
        app.atlas.gtext(cv, 300, ty(k + 1), &format!("{:>3}%", cap[1]), blue);
        app.atlas.gtext(cv, 342, ty(k + 1), word, black);
    }
    app.atlas.gtext(cv, 260, ty(3), &n.mapname, black);
    app.atlas.gtext(cv, 260, ty(4), ai::PERSONAS[n.persona - 1].name, black);
    app.atlas.gtext(cv, 260, ty(5), if n.placement { "You place the flag/people" } else { "Automatic set up" }, black);
    app.atlas.gtext(cv, 260, ty(6), &if n.scen == 0 { "None".to_string() } else { format!("Scenario #{}", n.scen) }, black);
    online::button(app, cv, PS_OK, "OK", 1, true);
    online::button_ex(app, cv, PS_CANCEL, "Cancel", 2, false, Some((31, 14)));
}

// the shareware's two boxes, measured on v1.4 (code: file 0x5594 and 0x6BAA)
const SWG_OK: (i32, i32, i32, i32) = (152, 250, 69, 42);
const SWG_CANCEL: (i32, i32, i32, i32) = (275, 249, 71, 44);
const SWD_OK: (i32, i32, i32, i32) = (212, 233, 69, 42);
fn draw_shareware(app: &App, cv: &mut Canvas, n: &NewGame) {
    let black = 0xFF_00_00_00;
    let mut line = |cv: &mut Canvas, x: i32, y: i32, on: bool, t: &str, ux: i32, uw: i32| {
        options::checkbox(cv, x, y, on, false); app.atlas.gtext(cv, x + 25, y, t, black); cv.rect(x + 24 + ux, y + 14, uw, 1, black);
    };
    if n.page == 6 {
        online::dialog_ex(app, cv, 100, 100, 301, 216, "Pick Shareware Game", (0, 1));
        cv.rect(156, 145, 186, 81, online::PINK); online::bevel(cv, 156, 145, 186, 81, false);
        app.atlas.gtext(cv, 156 + (186 - app.atlas.text_width("Which Game")) / 2, 150, "Which Game", 0xFF_00_00_FF);
        cv.rect(158, 167, 182, 1, online::SLATE); cv.rect(158, 168, 182, 1, online::WHITE);
        line(cv, 171, 180, !n.sw_human, "Human vs. Computer", 0, 9); line(cv, 171, 200, n.sw_human, "Human vs. Human", 7, 9);
        online::button(app, cv, SWG_OK, "OK", 1, true);
        online::button_ex(app, cv, SWG_CANCEL, "Cancel", 2, false, Some((31, 14)));
    } else {
        online::dialog_ex(app, cv, 160, 114, 177, 181, "Difficulty Level", (0, 1));
        cv.rect(186, 159, 122, 55, online::PINK); online::bevel(cv, 186, 159, 122, 55, false);
        line(cv, 201, 168, n.sw_easy, "Easy", 0, 7); line(cv, 201, 188, !n.sw_easy, "Normal", 0, 10);
        online::button(app, cv, SWD_OK, "OK", 1, true);
    }
}

fn draw_pick_location(app: &App, cv: &mut Canvas, n: &NewGame) {
    online::dialog_ex(app, cv, 100, 100, 301, PL_H, "Pick Location Of Opponent", (0, 1));
    cv.rect(156, 145, 186, 96 + 40, online::PINK); online::bevel(cv, 156, 145, 186, 96 + 40, false);
    let lines: [(&str, &str); 3] = [("Local: Both using same", "computer"), ("Modem/Network: Using", "different computers"), ("Online: Play through", "the game server")];
    for (k, (a, b)) in lines.iter().enumerate() {
        let y = 160 + 40 * k as i32;
        options::checkbox(cv, 171, y, n.col == k, false);
        app.atlas.gtext(cv, 196, y, a, 0xFF_00_00_00); app.atlas.gtext(cv, 196, y + 15, b, 0xFF_00_00_00);
        // L, M are the original's hotkeys; O means OK there, so our extra Online line takes its second letter
        let (ux, uw) = [(0, 8), (0, 11), (app.atlas.text_width("O"), app.atlas.text_width("n"))][k];
        cv.rect(195 + ux, y + 14, uw, 1, 0xFF_00_00_00);
    }
    online::button(app, cv, PL_OK, "OK", 1, true);
    online::button(app, cv, PL_HELP, "Help", 0, false);
    online::button_ex(app, cv, PL_CANCEL, "Cancel", 2, false, Some((31, 14)));
}

// ---- the sub-dialogs opened from Pick Settings (all measured on the original) ----
const SUB_OK: [(i32, i32, i32, i32); 7] = [(0, 0, 0, 0), (244, 276, 69, 42), (244, 316, 69, 42), (244, 271, 69, 42), (282, 167, 69, 42), (244, 336, 69, 42), SC_OK];
const MAP_CANCEL: (i32, i32, i32, i32) = (281, 311, 71, 44);
const MAP_DRIVE: (i32, i32, i32, i32) = (281, 228, 71, 23);
const MAP_DIRECTORY: (i32, i32, i32, i32) = (281, 268, 71, 23);
const MAP_ROWS: usize = 10;
// "Select Scenario To Use": a full-width screen; buttons are 71 wide
const SC_NEXT: (i32, i32, i32, i32) = (203, 246, 71, 23);
const SC_PREV: (i32, i32, i32, i32) = (203, 273, 71, 23);
const SC_NEXT10: (i32, i32, i32, i32) = (203, 308, 71, 23);
const SC_PREV10: (i32, i32, i32, i32) = (203, 335, 71, 23);
const SC_OK: (i32, i32, i32, i32) = (203, 370, 71, 44);

fn spinner(app: &App, cv: &mut Canvas, x: i32, y: i32, val: &str, col: u32, tx: i32) { spinner_ex(app, cv, x, y, val, col, 44, tx) }
fn spinner_ex(app: &App, cv: &mut Canvas, x: i32, y: i32, val: &str, col: u32, fw: i32, tx: i32) {
    let (k, s) = (0xFF_00_00_00u32, online::SLATE);
    let ub = x + 16 + fw;
    cv.rect(x, y, 32 + fw, 16, online::PINK);
    online::on_btn((x, y, 16, 16)); online::on_btn((ub, y, 16, 16));
    online::bevel(cv, x, y, 16, 16, true); online::bevel(cv, ub, y, 16, 16, true);
    let edge = if fw == 44 { s } else { k };
    cv.rect(x + 16, y, fw, 1, edge); cv.rect(x + 16, y + 15, fw, 1, edge);
    // arrows: (row, [(offset from the button, width, colour)])
    let down: [(i32, i32, i32, u32); 9] = [(5, 3, 9, s), (6, 4, 1, s), (6, 5, 5, k), (6, 10, 1, s), (7, 5, 1, s), (7, 6, 3, k), (7, 9, 1, s), (8, 6, 1, s), (8, 7, 1, k)];
    for &(r, dx, w, c) in &down { cv.rect(x + dx, y + r, w, 1, c); }
    cv.rect(x + 8, y + 8, 1, 1, s); cv.rect(x + 7, y + 9, 1, 1, s);
    let up: [(i32, i32, i32, u32); 9] = [(5, 7, 1, s), (6, 6, 1, s), (6, 7, 1, k), (6, 8, 1, s), (7, 5, 1, s), (7, 6, 3, k), (7, 9, 1, s), (8, 4, 1, s), (8, 5, 5, k)];
    for &(r, dx, w, c) in &up { cv.rect(ub + dx, y + r, w, 1, c); }
    cv.rect(ub + 10, y + 8, 1, 1, s); cv.rect(ub + 3, y + 9, 9, 1, s);
    app.atlas.gtext(cv, tx, y + 1, val, col);
}

fn draw_sub(app: &App, cv: &mut Canvas, n: &NewGame) {
    let (red, blue, maroon, black) = (0xFF_FF_00_00u32, 0xFF_00_00_FFu32, online::MAROON, 0xFF_00_00_00u32);
    match n.sub {
        1 => {
            online::dialog_ex(app, cv, 100, 112, 358, 226, "Cheat Mode", (0, 1));
            cv.rect(126, 157, 306, 101, online::PINK); online::bevel(cv, 126, 157, 306, 101, false);
            cv.rect(126, 191, 304, 1, online::SLATE); cv.rect(128, 192, 304, 1, online::WHITE);
            options::checkbox(cv, 141, 166, app.cheat, false);
            online::label(app, cv, 166, 166, "Cheat Mode On", Some((0, -1, 7, 14)));
            for (i, l) in ["Press the 9 key to give your selected person 99", "movement points.  Use as often as you wish.", "Can even be used after failed capture attempts."].iter().enumerate() { app.atlas.gtext(cv, 141, 202 + 15 * i as i32, l, maroon); }
            online::button(app, cv, SUB_OK[1], "OK", 1, true);
        }
        2 | 3 => {
            let cap = n.sub == 2;
            let (dy, bh) = if cap { (92, 286) } else { (122, 211) };
            online::dialog_ex(app, cv, 100, dy, 358, bh, if cap { "Capture Modifier Mode" } else { "Movement Modifier Mode" }, (0, 1));
            let by = dy + 45;
            cv.rect(126, by, 306, if cap { 161 } else { 86 }, online::PINK); online::bevel(cv, 126, by, 306, if cap { 161 } else { 86 }, false);
            let (r, b) = if cap { (n.cap_pct[0] as i32, n.cap_pct[1] as i32) } else { (n.mov_pct[0], n.mov_pct[1]) };
            for (k, (v, c, who)) in [(r, red, "Red"), (b, blue, "Blue")].iter().enumerate() {
                let y = by + 15 + 31 * k as i32;
                spinner(app, cv, 136, y, &format!("{:>3}%", v), *c, 159);
                let (a, bline) = if cap { (format!("{} Probability of successful", who), "capture attempt".to_string()) } else { (format!("{} movement increased or", who), "decrease by this percent".to_string()) };
                app.atlas.gtext(cv, 223, y, &a, black);
                app.atlas.gtext(cv, if cap { 396 - app.atlas.text_width(&bline) } else { 261 }, y + 12, &bline, black);
                let (u1, u2) = if k == 0 { ((221, 9), (236, 9)) } else { ((221, 10), (240, 9)) };
                cv.rect(u1.0, y + 14, u1.1, 1, black); cv.rect(u2.0, y + 14, u2.1, 1, black);
            }
            if cap {
                cv.rect(126, by + 78, 304, 1, online::SLATE); cv.rect(128, by + 79, 304, 1, online::WHITE);
                for (i, l) in ["100% is normal, 200% increases by 100% the", "probability of a successful capture.  20%", "decreases by 80% the probability of a successful", "capture attempt."].iter().enumerate() { app.atlas.gtext(cv, 136, by + 90 + 15 * i as i32, l, black); }
            }
            let mut ok = SUB_OK[n.sub as usize]; if !cap { ok.1 = 271; }
            online::button(app, cv, ok, "OK", 1, true);
        }
        4 => draw_map_dialog(app, cv, n),
        6 => draw_scenario_dialog(app, cv, n),
        5 => {
            online::dialog_ex(app, cv, 125, 82, 308, 316, "Choose Opponent", (0, 1));
            cv.rect(151, 127, 256, 191, online::PINK); online::bevel(cv, 151, 127, 256, 191, false);
            for (k, per) in ai::PERSONAS.iter().enumerate() {
                let y = 146 + 20 * k as i32;
                options::checkbox(cv, 170, y, n.persona == k + 1, false);
                let name = if k == 7 { "Lee (best, unpredictable)" } else { per.name };
                let (ux, uw) = [(0, 11), (0, 8), (0, 8), (0, 8), (6, 7), (0, 11), (0, 8), (0, 8)][k];
                online::label(app, cv, 202, y, name, Some((0, ux - 1, uw, 14)));
            }
            online::button(app, cv, SUB_OK[5], "OK", 1, true);
        }
        _ => {}
    }
}

/// the arrow of a scroll bar button at (x, y), 16x16 (5 rows of triangle and a base line)
pub fn arrow(cv: &mut Canvas, x: i32, y: i32, up: bool) {
    online::on_btn((x, y, 16, 16)); if online::tapped((x, y, 16, 16)) { online::bevel(cv, x, y, 16, 16, false); }
    let (k, s) = (0xFF_00_00_00u32, online::SLATE);
    // rows of the triangle from tip to base: (slate left offset, black width)
    let tri: [(i32, i32); 5] = [(7, 0), (6, 1), (5, 3), (4, 5), (3, 7)];
    for (i, &(l, kw)) in tri.iter().enumerate() {
        let ry = if up { 4 + i as i32 } else { 10 - i as i32 };
        if kw == 0 { cv.rect(x + l, y + ry, 1, 1, s); }
        else { cv.rect(x + l, y + ry, 1, 1, s); cv.rect(x + l + 1, y + ry, kw, 1, k); cv.rect(x + l + 1 + kw, y + ry, 1, 1, s); }
    }
    cv.rect(x + 2, y + if up { 9 } else { 5 }, 11, 1, s);
}

fn map_names(n: &NewGame) -> Vec<String> { n.maps.iter().map(|m| m.to_ascii_lowercase().trim_end_matches(".map").to_string()).collect() }

fn right(r: (i32, i32, i32, i32), m: i32) -> (i32, i32, i32, i32) { (r.0 + m, r.1, r.2, r.3) }
/// Windows gives a resolved path in its long form (\\?\C:\... or \\?\UNC\server\...), in which ".." and "/" do not work.
pub fn plain_path(p: String) -> String { match p.strip_prefix(r"\\?\UNC\") { Some(s) => format!(r"\\{s}"), None => p.strip_prefix(r"\\?\").unwrap_or(&p).to_string() } }

/// The folder the maps are read from, written out in full with "*.map".
fn folder_line(dir: &str, pat: &str) -> String {
    let full = plain_path(std::fs::canonicalize(dir).map(|p| p.display().to_string()).unwrap_or_else(|_| dir.to_string()));
    let sep = if full.contains('\\') { '\\' } else { '/' };
    format!("{}{sep}{pat}", full.trim_end_matches(sep))
}
/// Cut the middle out of a path wider than `max` (start and end stay).
fn fit_path(s: &str, max: i32, width: impl Fn(&str) -> i32) -> String {
    if width(s) <= max { return s.to_string(); }
    let c: Vec<char> = s.chars().collect();
    let head: String = c[..c.len().min(3)].iter().collect();
    (4..c.len()).map(|k| format!("{head}...{}", c[k..].iter().collect::<String>())).find(|t| width(t) <= max).unwrap_or_else(|| "*.map".into())
}
/// The directory line of Select Map To Use, and how much wider than the original's the box must be to hold it (0 for a short path).
fn map_path(app: &App) -> (String, i32) { path_line(app, app.play_maps_dir(), "*.map") }
/// The same for any folder and file pattern (Load, Save and the map builder too).
pub fn path_line(app: &App, dir: &str, pat: &str) -> (String, i32) {
    const ROOM: i32 = 152; const MAX_WIDER: i32 = 214;
    let t = fit_path(&folder_line(dir, pat), ROOM + MAX_WIDER, |s| app.atlas.text_width(s));
    let wide = (app.atlas.text_width(&t) - ROOM).max(0);
    (t, wide)
}

fn draw_map_dialog(app: &App, cv: &mut Canvas, n: &NewGame) {
    let (maroon, black) = (online::MAROON, 0xFF_00_00_00u32);
    let (path, wide) = map_path(app); let m = wide / 2;
    online::dialog_ex(app, cv, 100, 37, 301 + wide, 339, "Select Map To Use", (0, 1));
    cv.rect(133, 85, 235 + wide, 59, online::PINK); online::bevel(cv, 133, 85, 235 + wide, 59, false);
    app.atlas.gtext(cv, 143, 92, "Directory:", maroon); app.atlas.gtext(cv, 208, 92, &path, maroon);
    app.atlas.gtext(cv, 164, 114, "Name:", maroon);
    cv.rect(208, 112, 108, 24, online::PINK); online::bevel(cv, 208, 112, 108, 24, false);
    app.atlas.gtext(cv, 218, 117, &n.typed, black);
    if app.folder_ask.is_none() && app.popup.is_none() { online::caret(cv, 218 + app.atlas.text_width(&n.typed) + 1, 117); }
    // list
    cv.rect(152 + m, 159, 96, 197, online::PINK); online::bevel(cv, 152 + m, 159, 96, 197, false);
    app.atlas.gtext(cv, 152 + m + (96 - app.atlas.text_width("Maps")) / 2, 166, "Maps", maroon); // ("List of Files" in the original)
    cv.rect(152 + m, 184, 94, 1, online::SLATE); cv.rect(154 + m, 185, 94, 1, online::WHITE);
    let names = map_names(n);
    for (i, nm) in names.iter().skip(n.scroll).take(MAP_ROWS).enumerate() {
        let y = 189 + 16 * i as i32;
        let sel = n.msel == Some(n.scroll + i);
        if sel { cv.rect(154 + m, y, 74, 16, online::SLATE); }
        app.atlas.gtext(cv, 167 + m, y, nm, if sel { online::WHITE } else { black });
    }
    // scroll bar: up button, thumb, track, down button
    cv.rect(229 + m, 186, 16, 168, online::PINK); cv.rect(228 + m, 186, 1, 168, black); cv.rect(245 + m, 186, 1, 168, black);
    online::bevel(cv, 229 + m, 186, 16, 16, true); arrow(cv, 229 + m, 186, true);
    online::bevel(cv, 229 + m, 338, 16, 16, true); arrow(cv, 229 + m, 338, false);
    let span = 338 - 202 - 16;
    let maxs = names.len().saturating_sub(MAP_ROWS).max(1);
    online::bevel(cv, 229 + m, 202 + (span * n.scroll.min(maxs) / maxs) as i32, 16, 16, true);
    online::button(app, cv, right(SUB_OK[4], m), "OK", 1, true);
    online::button(app, cv, right(MAP_DRIVE, m), "Drive", 0, false);
    online::button(app, cv, right(MAP_DIRECTORY, m), "Directory", 0, false);
    online::button_ex(app, cv, right(MAP_CANCEL, m), "Cancel", 2, false, Some((31, 14)));
    if let Some((drive, t)) = &app.folder_ask { crate::filedlg::draw_folder_ask(app, cv, *drive, t); }
}

/// The scenario list's person letters A..X as the original draws them (read off its screen, 8 x 16 cells, set bits are the letter)
const SC_GLYPH: [[u8; 16]; 24] = [
    [0x00, 0x00, 0x10, 0x38, 0x6C, 0xC6, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xFC, 0x66, 0x66, 0x66, 0x7C, 0x66, 0x66, 0x66, 0x66, 0xFC, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x3C, 0x66, 0xC2, 0xC0, 0xC0, 0xC0, 0xC0, 0xC2, 0x66, 0x3C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xF8, 0x6C, 0x66, 0x66, 0x66, 0x66, 0x66, 0x66, 0x6C, 0xF8, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xFE, 0x66, 0x62, 0x68, 0x78, 0x68, 0x60, 0x62, 0x66, 0xFE, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xFE, 0x66, 0x62, 0x68, 0x78, 0x68, 0x60, 0x60, 0x60, 0xF0, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x3C, 0x66, 0xC2, 0xC0, 0xC0, 0xDE, 0xC6, 0xC6, 0x66, 0x3A, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xFE, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x3C, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x1E, 0x0C, 0x0C, 0x0C, 0x0C, 0x0C, 0xCC, 0xCC, 0xCC, 0x78, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xE6, 0x66, 0x66, 0x6C, 0x78, 0x78, 0x6C, 0x66, 0x66, 0xE6, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xF0, 0x60, 0x60, 0x60, 0x60, 0x60, 0x60, 0x62, 0x66, 0xFE, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xEE, 0xFE, 0xFE, 0xD6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xE6, 0xF6, 0xFE, 0xDE, 0xCE, 0xC6, 0xC6, 0xC6, 0xC6, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xFC, 0x66, 0x66, 0x66, 0x7C, 0x60, 0x60, 0x60, 0x60, 0xF0, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x7C, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xD6, 0xDE, 0x7C, 0x0C, 0x0E, 0x00, 0x00],
    [0x00, 0x00, 0xFC, 0x66, 0x66, 0x66, 0x7C, 0x6C, 0x66, 0x66, 0x66, 0xE6, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x7C, 0xC6, 0xC6, 0x60, 0x38, 0x0C, 0x06, 0xC6, 0xC6, 0x7C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0x7E, 0x7E, 0x5A, 0x18, 0x18, 0x18, 0x18, 0x18, 0x18, 0x3C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x7C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0xC6, 0x6C, 0x38, 0x10, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xC6, 0xC6, 0xC6, 0xD6, 0xD6, 0xD6, 0xFE, 0xEE, 0x6C, 0x00, 0x00, 0x00, 0x00],
    [0x00, 0x00, 0xC6, 0xC6, 0x6C, 0x7C, 0x38, 0x38, 0x7C, 0x6C, 0xC6, 0xC6, 0x00, 0x00, 0x00, 0x00],
];
/// The scenarios of the game folder's CAPFLAG2.SCE (none without the file).
pub fn load_scenarios(dir: &str) -> Vec<ctf_rules::scenario::Scenario> {
    std::fs::read_dir(dir).ok().and_then(|d| d.flatten().map(|e| e.path()).find(|p| p.file_name().map_or(false, |f| f.to_string_lossy().eq_ignore_ascii_case("capflag2.sce"))))
        .and_then(|p| std::fs::read(p).ok()).and_then(|b| ctf_rules::scenario::parse(&b)).unwrap_or_default()
}
/// The scenario after a step of `d`, around at the ends (numbers from 1).
pub fn scen_step(now: usize, d: i32, total: usize) -> usize { ((now.max(1) as i32 - 1 + d).rem_euclid(total.max(1) as i32) + 1) as usize }
pub fn scen_key(k: Key) -> i32 { match k { Key::N | Key::Down => 1, Key::P | Key::Up => -1, Key::T | Key::PageDown => 10, Key::V | Key::PageUp => -10, _ => 0 } }
pub fn scen_click(p: (i32, i32)) -> i32 { [(SC_NEXT, 1), (SC_PREV, -1), (SC_NEXT10, 10), (SC_PREV10, -10)].iter().find(|b| online::in_rect(b.0, p)).map_or(0, |b| b.1) }
/// The online game's picker has a None button beside OK (13 people a side with rolled skills).
pub const SC_ON_OK: (i32, i32, i32, i32) = (162, 370, 71, 44);
pub const SC_ON_NONE: (i32, i32, i32, i32) = (243, 370, 71, 44);
fn draw_scenario_dialog(app: &App, cv: &mut Canvas, n: &NewGame) { draw_scenario(app, cv, &n.scenarios, n.scen, None) }
pub fn draw_scenario(app: &App, cv: &mut Canvas, scenarios: &[ctf_rules::scenario::Scenario], scen: usize, online: Option<&str>) {
    let none = online.is_some();
    let (red, blue, maroon, black) = (0xFF_FF_00_00u32, 0xFF_00_00_FFu32, online::MAROON, 0xFF_00_00_00u32);
    online::dialog_ex(app, cv, 10, 37, 461, 409, "Select Scenario To Use", (0, 1));
    cv.rect(30, 85, 421, 341, online::PINK); online::bevel(cv, 30, 85, 421, 341, false);
    let Some(sc) = scenarios.get(scen.max(1) - 1) else { return };
    match online {
        None => app.atlas.gtext(cv, 200, 100, &format!("Scenario #{}", scen.max(1)), maroon),
        // online: the number can be typed
        Some(typed) => {
            app.atlas.gtext(cv, 175, 100, "Scenario #", maroon);
            cv.rect(256, 94, 48, 24, online::PINK); online::bevel(cv, 256, 94, 48, 24, false);
            app.atlas.gtext(cv, 264, 100, typed, black); online::caret(cv, 265 + app.atlas.text_width(typed), 100);
        }
    }
    let pts = |v: u8| [33u32, 66, 100][(v as usize).min(2)];
    // left side red (side 0), right side blue (side 1)
    let mut sums = [[0u32; 4]; 2];
    for (col, (side, colr, lx)) in [(0usize, red, 0i32), (1, blue, 280)].iter().enumerate() {
        let list = &sc.attrs[*side][..sc.counts[*side].min(sc.attrs[*side].len())];
        for (k, a) in list.iter().enumerate() {
            let (cx, row) = (65 * (k as i32 / 12), k as i32 % 12);
            let (x, y) = (lx + 43 + cx, 97 + 27 * row);
            for (ry, bits) in SC_GLYPH[k].iter().enumerate() { for rx in 0..8 { if bits >> (7 - rx) & 1 == 1 { cv.rect(x + rx, y - 2 + ry as i32, 1, 1, *colr); } } }
            app.atlas.sprite(cv, if *side == 0 { 10 } else { 0 }, x + 9, y - 7);
            let bh = |v: u8| [3, 7, 12][(v as usize).min(2)];
            for (j, (v, c)) in [(a.agility, rgb(255, 0, 0)), (a.movement, rgb(255, 255, 0)), (a.stealth, rgb(130, 0, 0)), (a.vision, rgb(255, 223, 190))].iter().enumerate() {
                cv.rect(x + 37 + j as i32 * 3, y + 10 - bh(*v), 3, bh(*v), *c);
                sums[col][j] += pts(*v);
            }
        }
    }
    let names = ["Agility", "Movement", "Stealth", "Vision"];
    for (r, nm) in names.iter().enumerate() { app.atlas.gtext(cv, 175, 130 + 15 * r as i32, nm, black); }
    app.atlas.gtext(cv, 175, 192, "Average", black); app.atlas.gtext(cv, 175, 207, "People", black);
    cv.rect(240, 190, 70, 1, black);
    for (col, (side, colr, x)) in [(0usize, red, 249i32), (1, blue, 284)].iter().enumerate() {
        let cnt = sc.counts[*side].max(1) as u32;
        for r in 0..4 { app.atlas.gtext(cv, *x, 130 + 15 * r as i32, &format!("{}%", sums[col][r] / cnt), *colr); }
        let avg = sums[col].iter().sum::<u32>() / (4 * cnt);
        app.atlas.gtext(cv, *x, 192, &format!("{}%", avg), *colr);
        app.atlas.gtext(cv, *x, 207, &format!("{}", sc.counts[*side]), *colr);
    }
    for (r, l, lx, ux, uw) in [(SC_NEXT, "Next", 21, 222, 0), (SC_PREV, "Prev", 21, 222, 8), (SC_NEXT10, "Next 10", 12, 236, 0), (SC_PREV10, "Prev 10", 12, 234, 8)] {
        online::button_ex(app, cv, r, l, 0, false, Some((lx, 4))); cv.rect(ux, r.1 + 17, uw, 1, maroon);
    }
    let ok = if none { SC_ON_OK } else { SC_OK };
    online::button_ex(app, cv, ok, "", 0, false, None);
    app.atlas.blit_rect(cv, 11, 283, 31, 32, ok.0 + 6, ok.1 + 6, online::PINK);
    app.atlas.gtext(cv, ok.0 + 36, ok.1 + 15, "OK", maroon);
    if none { online::button(app, cv, SC_ON_NONE, "None", 0, false); }
}

const NM_OK: (i32, i32, i32, i32) = (152, 262, 69, 42);
const NM_CANCEL: (i32, i32, i32, i32) = (281, 261, 71, 44);
/// "Enter Your Name" (page 4) and "Enter Your Password" (page 5, the dialog is 301 wide and its box and field are the Select Map ones; the password is shown as typed)
fn draw_name(app: &App, cv: &mut Canvas, n: &NewGame) {
    let pw = n.page == 5;
    // the original does not repaint under the Name box when the narrower Password box replaces it: its right strip stays on screen
    if pw { let mut m = NewGame { typed: String::new(), page: 4, ..n.clone() }; m.page = 4; draw_name(app, cv, &m); }
    let w = if pw { 301 } else { 391 };
    online::dialog_ex(app, cv, 100, 127, w, 229, if pw { "Enter Your Password" } else { "Enter Your Name" }, (0, 1));
    cv.rect(100, 156, w, 1, 0xFF_00_00_00);
    let bw = if pw { 235 } else { 325 };
    cv.rect(133, 175, bw, 59, online::PINK); online::bevel(cv, 133, 175, bw, 59, false);
    app.atlas.gtext(cv, 164 - if pw { 21 } else { 0 }, 204, if pw { "Password:" } else { "Name:" }, online::MAROON);
    let fw = if pw { 108 } else { 198 };
    cv.rect(208, 197, fw, 24, online::PINK); online::bevel(cv, 208, 197, fw, 24, false);
    app.atlas.gtext(cv, 218, 202, &n.typed, 0xFF_00_00_00);
    if (pw || app.newgame.as_ref().map_or(true, |g| g.page == 4)) && app.popup.is_none() { online::caret(cv, 218 + app.atlas.text_width(&n.typed) + 1, 202); }
    online::button(app, cv, NM_OK, "OK", 1, true);
    online::button_ex(app, cv, NM_CANCEL, "Cancel", 2, false, Some((31, 14)));
}

impl NewGame {
    /// Mouse wheel on the map list (Select Map page): three rows a notch.
    pub fn wheel(&mut self, notches: i32) {
        if self.sub != 4 { return; }
        let total = map_names(self).len();
        self.scroll = (self.scroll as i32 - 3 * notches).clamp(0, total.saturating_sub(MAP_ROWS) as i32) as usize;
    }
}

#[cfg(test)]
mod path_tests {
    use super::*;
    #[test]
    fn map_folder_is_written_in_full() {
        // folders that do not exist here are taken as they are
        assert_eq!(folder_line(r"\\?\C:\Games\flag", "*.map"), r"C:\Games\flag\*.map");
        assert_eq!(folder_line(r"\\?\UNC\pc\share", "*.map"), r"\\pc\share\*.map");
        assert_eq!(folder_line(r"C:\", "*.map"), r"C:\*.map");
        assert_eq!(folder_line("/no/such/place/", "*.map"), "/no/such/place/*.map");
        let (t, sep) = (folder_line("src", "*.map"), std::path::MAIN_SEPARATOR);
        assert!(std::path::Path::new(&t).is_absolute() && t.ends_with(&format!("{sep}src{sep}*.map")), "{t}");
        let w = |s: &str| s.chars().count() as i32;
        assert_eq!(fit_path(r"C:\a\*.map", 20, w), r"C:\a\*.map");
        let t = fit_path(r"C:\one\two\three\four\*.map", 20, w);
        assert!(w(&t) <= 20 && t.starts_with(r"C:\...") && t.ends_with(r"four\*.map"), "{t}");
    }
}
