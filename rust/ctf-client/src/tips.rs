//! What a setting does, in a small box under it, once the pointer has rested on it for a moment. (Not in the original.)
use super::*;

type Rect = (i32, i32, i32, i32);
const REST: std::time::Duration = std::time::Duration::from_millis(400);

const MENU: [&str; 10] = [
    "Wide shows more of the field. Fill Window and Whole Number keep the original picture; Whole Number has the most even pixels.",
    "The size of the window, or of the picture in fullscreen. Native uses all the room your screen has.",
    "Makes the picture look like an old computer monitor.",
    "The game takes up the whole screen. F11 does the same.",
    "How loud the sounds of the game are.",
    "Sounds of the PC speaker, of a Soundblaster card, or none.",
    "Modern map and movement controls. Uses a more efficient movement system.",
    "How fast the field moves when the pointer is at the edge of the screen.",
    "Tells you when it is your turn in an online game: in the game, or on your desktop too.",
    "Modern shows digitized players and terrain. Classic uses the original graphics.",
];
/// Controls, while the Map Builder is open
const BUILDER: &str = "Modern adds tool buttons, undo and drawing with the mouse to the Map Builder.";
const OPTIONS: [&str; 10] = [
    "Short tips open while you play. Good for your first games.",
    "Draws thin lines between the squares, so that distances are easier to count.",
    "The field moves when the pointer is at the edge of the playing field.",
    "People walk and captures play at a slower pace.",
    "The big map also shows how many movement points each person has left.",
    "The small map at the top right follows every step, not only the end of a walk.",
    "When somebody is done, the next person is selected and the big map opens to show where.",
    "When somebody is done, the next person who can move is selected.",
    "When somebody is done, nothing happens. You pick the next person yourself.",
    "The game takes up the whole screen. F11 does the same.",
];
const SOUND: [&str; 3] = ["The beeps of a 1993 PC without a sound card.", "Fuller sounds, as from a Soundblaster card.", "The game is silent."];
const COMBOS: [&str; 10] = [
    "At the start of each turn the opponent's side goes black again, except for what this team can see.",
    "People of this team see 80% as far as normal.", "People of this team see 60% as far as normal.", "People of this team see 40% as far as normal.",
    "People of this team see only 20% as far as normal. Exploring takes very long.",
    "This team sees the opponent's flag on the maps from the start.",
    "This team sees the opponent's people on the maps all the time.",
    "Caught people go home and are back after a few turns.",
    "Caught people go to the opponent's prison until a teammate runs in and frees them.",
    "How many times a flag must be captured before its team loses.",
];

const PICK: [&str; 9] = [
    "With cheating on, key 9 gives the selected person 99 movement points, as often as you like.",
    "Makes one team better or worse at catching people. 100% is normal.",
    "Gives one team more or fewer movement points. 100% is normal.",
    "The field you play on.",
    "Which of the computer players you play against.",
    "Automatic set up places both teams for you, or you place your own flag and people.",
    "How many people each team has, and how good they are.",
    "A person at this computer plays this team.",
    "The computer plays this team. Only one team can be the computer's.",
];

/// The setting under the pointer: where it stands and what it does.
fn under(app: &App) -> Option<(Rect, &'static str)> {
    let p = app.mpos; let hit = |r: Rect| online::in_rect(r, p);
    if app.sys.is_some() { return (0..MENU.len()).map(|i| (sysmenu::row_rect(i), if i == sysmenu::CONTROLS && app.mapedit.is_some() { BUILDER } else { MENU[i] })).find(|t| hit(t.0)); }
    if app.popup.is_some() || app.help.is_some() { return None; }
    if app.opts_dlg.is_some() { return (0..10).map(|i| { let (x, y) = options::box_at(i); ((x - 2, y - 1, if i == 9 { 110 } else if i < 6 { 372 } else { 290 }, if i == 5 { 33 } else { 19 }), OPTIONS[i]) }).find(|t| hit(t.0)); }
    if app.sound_dlg.is_some() { return (0..3).map(|i| { let r = sound::row(i); ((r.0, r.1 - 1, 240, 19), SOUND[i]) }).find(|t| hit(t.0)); }
    if app.newgame.as_ref().map_or(false, |n| n.page == 1 && n.sub != 7) || app.mode == Mode::Online && app.ui.screen == online::Screen::Combos {
        return (0..10).map(|i| ((136, if i < 9 { 149 + 20 * i as i32 } else { 332 }, 292, if i < 9 { 20 } else { 23 }), COMBOS[i])).find(|t| hit(t.0));
    }
    if app.newgame.as_ref().map_or(false, |n| n.page == 0 && n.sub == 0) {
        let teams = (0..4).map(|i| ((if i < 2 { 130 } else { 300 }, 111 + 20 * (i % 2), 135, 19), PICK[7 + i as usize % 2]));
        return (0..7).map(|k| { let b = newgame::ps_button(k); ((b.0, b.1, 250, b.3), PICK[k]) }).chain(teams).find(|t| hit(t.0));
    }
    None
}

pub fn draw(app: &App, cv: &mut Canvas) {
    let now = std::time::Instant::now();
    let Some((r, text)) = under(app).filter(|_| !app.mdown) else { app.tip_at.set(None); return };
    let since = match app.tip_at.get() { Some((q, t)) if q == r => t, _ => { app.tip_at.set(Some((r, now))); now } };
    if now.duration_since(since) < REST { return; }
    const WIDE: i32 = 300;
    let mut lines = vec![String::new()];
    for w in text.split(' ') { let l = lines.last_mut().unwrap(); let t = if l.is_empty() { w.to_string() } else { format!("{l} {w}") }; if app.atlas.text_width(&t) > WIDE { lines.push(w.to_string()); } else { *l = t; } }
    let w = lines.iter().map(|l| app.atlas.text_width(l)).max().unwrap_or(0) + 16; let h = lines.len() as i32 * 15 + 11;
    let x = (app.mpos.0 - 20).clamp(4, W as i32 - w - 6);
    let y = if r.1 + r.3 + 3 + h > H as i32 - 6 { r.1 - 3 - h } else { r.1 + r.3 + 3 };
    cv.rect(x + 3, y + 3, w, h, 0xFF_00_00_00); cv.rect(x, y, w, h, 0xFF_FF_FF_DB); cv.frame(x, y, w, h, 0xFF_00_00_00);
    for (k, l) in lines.iter().enumerate() { app.atlas.gtext(cv, x + 8, y + 5 + 15 * k as i32, l, 0xFF_00_00_00); }
}
