//! The FlagBots window: training opponents that are always there. Their moves come from a program beside the server; here they are only picked.
use crate::*;
use crate::online::{dialog_ex, in_rect, list_box, Reply, Screen, MAROON, PINK, bevel};

/// name (the account), computer opponent whose set-up its side gets, how hard, how it plays (one line for the list, then two more)
pub struct Bot { pub name: &'static str, pub setup: usize, pub level: &'static str, pub style: &'static str, pub more: [&'static str; 2] }
pub const BOTS: [Bot; 5] = [
    Bot { name: "FlagBot-Rookie", setup: 6, level: "Easiest", style: "Is still learning the game", more: ["Uses only part of its movement, tries poor captures and soon", "forgets where it saw your people.  Good for a first game."] },
    Bot { name: "FlagBot-Guard", setup: 5, level: "Easy", style: "Stays home and hunts intruders", more: ["Most of its team stands around its flag, only a few attack.", "Practise getting past a defense."] },
    Bot { name: "FlagBot-Rush", setup: 3, level: "Medium", style: "Runs for your flag at once", more: ["Nearly everybody comes over the line in the first turns.", "Practise defending."] },
    Bot { name: "FlagBot-Scout", setup: 6, level: "Hard", style: "Searches well, forgets little", more: ["Takes the cheapest ways, never looks in the same place twice", "and only tries captures that are likely to work."] },
    Bot { name: "FlagBot-General", setup: 6, level: "Hardest", style: "Changes its plan as you play", more: ["Plays like Scout, and moves people between attack and", "defense, whichever the game needs."] },
];
pub fn find(name: &str) -> Option<&'static Bot> { BOTS.iter().find(|b| b.name.eq_ignore_ascii_case(name.trim())) }

pub const PLAY: (i32, i32, i32, i32) = (78, 366, 82, 42);
pub const BACK: (i32, i32, i32, i32) = (491, 365, 71, 44);
const LIST: (i32, i32, i32, i32) = (78, 100, 484, 114);

impl App {
    pub fn open_bots(&mut self) { self.ui.screen = Screen::Bots; let c = self.ui.client.clone(); self.start("Loading FlagBots", move || c.bots(), Reply::Bots); }
    /// The bots this server has, easiest first.
    pub fn bot_rows(&self) -> Vec<(&'static Bot, &net::BotInfo)> { self.ui.bots.iter().filter_map(|b| find(&b.name).map(|f| (f, b))).collect() }
    pub fn bot_click(&mut self, p: (i32, i32)) {
        if in_rect((LIST.0 + 4, LIST.1 + 30, LIST.2 - 8, 80), p) { let k = ((p.1 - LIST.1 - 30) / 16) as usize; if k < self.bot_rows().len() { if self.ui.bot_sel == k { self.bot_play(); } else { self.ui.bot_sel = k; } } }
    }
    pub fn bot_play(&mut self) {
        if self.ui.busy.is_some() { return; }
        let Some((name, games, most, online)) = self.bot_rows().get(self.ui.bot_sel).map(|(b, i)| (b.name, i.games, i.most, i.online)) else { return };
        if games >= most { self.ui.status = format!("You have {games} games with {name} already.  Finish one first."); return; }
        if !online { self.ui.status = format!("{name} is away at the moment.  Try again later."); return; }
        self.open_new(Screen::Bots, false); if self.ui.screen == Screen::NewGame { self.ui.opp = name.into(); }
    }
}

pub fn draw(app: &App, cv: &mut Canvas) {
    let a = &app.atlas; let rows = app.bot_rows();
    dialog_ex(app, cv, 64, 40, 512, 384, "FlagBots", (0, 1));
    a.gtext(cv, 78, 78, "Training opponents.  They answer within seconds.", MAROON);
    let list: Vec<(Vec<String>, bool)> = rows.iter().enumerate().map(|(k, (b, i))| (vec![b.name.into(), b.level.into(), b.style.into(), if !i.online { "away".into() } else if i.games > 0 { i.games.to_string() } else { "-".into() }], k == app.ui.bot_sel)).collect();
    list_box(app, cv, LIST.0, LIST.1, LIST.2, LIST.3, &[(8, "Name"), (136, "Level"), (212, "Style"), (430, "Games")], &list, if app.ui.busy.is_some() { "" } else { "This server has no FlagBots." });
    cv.rect(78, 226, 484, 124, PINK); bevel(cv, 78, 226, 484, 124, false);
    if let Some((b, _)) = rows.get(app.ui.bot_sel) {
        a.gtext(cv, 92, 234, b.name, 0xFF_00_00_00); for (k, l) in b.more.iter().enumerate() { a.gtext(cv, 92, 254 + 16 * k as i32, l, MAROON); }
        for (k, l) in ["A FlagBot sees only what its own team sees, like you.", "Games against FlagBots do not count in your stats.", "You can have two games at a time with each of them."].iter().enumerate() { a.gtext(cv, 92, 294 + 16 * k as i32, l, MAROON); }
    }
}
