//! Game > Status and Game > Settings, as in the original.
use super::*;

const OK_BTN: (i32, i32, i32, i32) = (204, 340, 69, 42);

impl App {
    pub fn show_status(&mut self) {
        let side = self.side();
        let foes: Vec<usize> = (0..self.g.persons.len()).filter(|&i| self.g.side_of(i) != self.g.side && self.g.persons[i].status != Status::Absent).collect();
        let n = |f: &dyn Fn(Status) -> bool| foes.iter().filter(|&&i| f(self.g.persons[i].status)).count();
        // 0x23235 + 0x1C040: counts the squares still unexplored in the 98 x 98 block (columns from 1 or 100, rows 1..98) and prints (10000 - that) * 100 / 10000
        let c0 = if side == 1 { 1 } else { 100 };
        let unexplored = (c0..c0 + 98).map(|c| (1..99).filter(|&r| !self.explored[side][(c * ROWS + r) as usize]).count()).sum::<usize>();
        let pct = (10000 - unexplored) * 100 / 10000;
        // message 640 (prison games) or 401, text from the game's own file; 0x1F0E7 sorts each opponent into one of four groups
        let (jailed, going, back) = (n(&|s| s == Status::Jailed), n(&|s| matches!(s, Status::Travelling { .. })), n(&|s| matches!(s, Status::Returning { .. } | Status::Prisoner)));
        let large = foes.len() - jailed - going - back;
        let prison = self.g.opts.prison;
        let Some(mut l) = self.etext.msg(if prison { 640 } else { 401 }) else { return };
        let title = l.remove(0);
        let vals: Vec<usize> = if prison { vec![jailed, going, back, large, pct] } else { vec![large, back + going + jailed, pct] };
        let lines = l.iter().zip(vals).map(|(t, v)| t.replacen("%d", &v.to_string(), 1)).collect();
        self.popup = Some((title, lines));
    }
    pub fn show_settings(&mut self) { self.settings_dlg = true; }
    pub fn settings_keys(&mut self, keys: &[Key]) { if keys.iter().any(|k| matches!(k, Key::Enter | Key::Space | Key::Escape)) { self.settings_dlg = false; } }
    pub fn settings_click(&mut self, p: (i32, i32)) {
        if online::in_rect(OK_BTN, p) { self.settings_dlg = false; }
        else if online::in_rect((96, 120 + 16 * 8 - 2, 280, 16), p) { self.cheat = !self.cheat; }
    }
}

pub fn draw_settings(app: &App, cv: &mut Canvas) {
    if !app.settings_dlg { return; }
    online::dialog_ex(app, cv, 60, 62, 351, 340, "Settings", (0, 1));
    cv.rect(86, 107, 299, 215, online::PINK); online::bevel(cv, 86, 107, 299, 215, false);
    let o = &app.g.opts;
    let (red, blue) = (rgb(255, 0, 0), rgb(0, 0, 255));
    let yn = |b: bool| if b { "Yes".to_string() } else { "No".to_string() };
    let rows: [(String, String, &str); 7] = [
        (yn(o.darkness[1]), yn(o.darkness[0]), "Darkness"),
        (format!("{}%", o.vision_pct[1]), format!("{}%", o.vision_pct[0]), "Visibility (Dusk or Night)"),
        (yn(o.flag_visible[1]), yn(o.flag_visible[0]), "Make opponent flag visible"),
        (yn(o.people_visible[1]), yn(o.people_visible[0]), "Make opponent people visible"),
        (o.flag_captures_needed[1].to_string(), o.flag_captures_needed[0].to_string(), "Times to capture flag"),
        (format!("{}%", o.capture_pct[1]), format!("{}%", o.capture_pct[0]), "Capture Modifier"),
        (format!("{}%", o.move_pct[1]), format!("{}%", o.move_pct[0]), "Movement Modifier"),
    ];
    for (k, (a, b, l)) in rows.iter().enumerate() {
        let y = 120 + 16 * k as i32;
        app.atlas.gtext(cv, 96, y, a, red); app.atlas.gtext(cv, 143, y, b, blue); app.atlas.gtext(cv, 191, y, l, online::MAROON);
    }
    let map = app.map_name.to_ascii_lowercase(); let map = map.trim_end_matches(".map").to_string();
    for (k, (v, l)) in [(yn(o.prison), "Prison mode"), ((if app.cheat { "On" } else { "Off" }).to_string(), "Cheat mode"), (map, "Map"), ("#1".to_string(), "Scenario")].iter().enumerate() {
        let y = 120 + 16 * (7 + k) as i32;
        app.atlas.gtext(cv, 121, y, v, rgb(0, 0, 0)); app.atlas.gtext(cv, 191, y, l, online::MAROON);
    }
    let any = online::in_rect(OK_BTN, app.mpos);
    online::button(app, cv, OK_BTN, "OK", 1, true || any);
}

// ---- the GLOBAL MAP: the whole 200 x 100 field at 2 px a cell, shown over the board ----
const GM: (i32, i32) = (40, 80); // top-left of the 400 x 200 map (its outermost cells are the blue water border: there is no separate frame)

impl App {
    /// The view frame follows the mouse, one square for each point it moves (0x11719); at the edge of the picture it goes on as long as the pointer stays there.
    pub fn gmap_follow(&mut self) {
        let m = self.mpos;
        let Some(o) = self.gm_mouse.replace(m) else { self.gm_info = false; return };
        let push = |v: i32, max: i32| if v <= 0 { -1 } else if v >= max - 1 { 1 } else { 0 };
        let moved = |d: i32, p: i32| if d != 0 { d } else { p };
        let (dy, dx) = (moved(m.1 - o.1, push(m.1, crate::H as i32)), moved(m.0 - o.0, push(m.0, crate::W as i32)));
        self.gmap_frame(dy, dx);
    }
    fn gmap_frame(&mut self, dy: i32, dx: i32) {
        let f = self.gm_frame.unwrap_or(self.scroll);
        self.gm_frame = Some(((f.0 + dy).clamp(-1, ROWS - self.view.0), (f.1 + dx).clamp(0, COLS - self.view.1)));
    }
    /// Keys: the arrows and their diagonals move the frame (with Shift or Ctrl 8 squares), Space shows or hides points and letters, any other key closes.
    pub fn gmap_keys(&mut self, keys: &[Key], big: bool) {
        for k in keys { match k {
            Key::Up | Key::NumPad8 => self.gmap_frame(if big { -8 } else { -1 }, 0), Key::Down | Key::NumPad2 => self.gmap_frame(if big { 8 } else { 1 }, 0),
            Key::Left | Key::NumPad4 => self.gmap_frame(0, if big { -8 } else { -1 }), Key::Right | Key::NumPad6 => self.gmap_frame(0, if big { 8 } else { 1 }),
            Key::Home | Key::NumPad7 => self.gmap_frame(-1, -1), Key::PageUp | Key::NumPad9 => self.gmap_frame(-1, 1),
            Key::End | Key::NumPad1 => self.gmap_frame(1, -1), Key::PageDown | Key::NumPad3 => self.gmap_frame(1, 1),
            Key::Space => self.gm_info = !self.gm_info,
            Key::LeftShift | Key::RightShift | Key::LeftCtrl | Key::RightCtrl | Key::LeftAlt | Key::RightAlt => {}
            _ => { self.gmap_close(); return; }
        } }
    }
    /// Closing keeps the frame's view. With the selected person outside it, the free person nearest to its middle is selected, if one is in view (0x1251E).
    pub fn gmap_close(&mut self) {
        self.scroll = self.gm_frame.take().unwrap_or(self.scroll);
        self.gmap = false; self.gm_mouse = None; self.gm_info = false;
        self.learn_map_closed();
        if self.mode != Mode::Play { return; }
        let (r0, c0) = self.scroll;
        let at = |i: usize| (self.g.persons[i].row, self.g.persons[i].col);
        let seen = |i: usize| self.g.persons[i].status == Status::Free && (r0 + 1..r0 + self.view.0).contains(&at(i).0) && (c0..c0 + self.view.1).contains(&at(i).1);
        if seen(self.sel) { return; }
        let mid = (r0 + self.view.0 / 2 - 1, c0 + self.view.1 / 2 - 1);
        if let Some(n) = self.mine().filter(|&i| seen(i)).min_by_key(|&i| (at(i).0 - mid.0).abs().max((at(i).1 - mid.1).abs())) { self.sel = n; self.picked = true; self.confirm = None; }
    }
    pub fn gmap_click(&mut self, p: (i32, i32)) {
        self.learn_map_closed();
        let (c, r) = ((p.0 - GM.0) / 2, (p.1 - GM.1) / 2);
        if (0..COLS).contains(&c) && (0..ROWS).contains(&r) { self.scroll = (self.mid_row(r), self.mid_col(c)); }
        self.gmap = false; self.gm_frame = None;
    }
}

pub fn on_gmap(p: (i32, i32)) -> bool { online::in_rect((GM.0, GM.1, 2 * COLS, 2 * ROWS), p) }

pub fn draw_gmap(app: &App, cv: &mut Canvas) {
    if !app.gmap { return; }
    let side = app.side();
    let (x0, y0) = GM;
    // every cell is the 2 x 2 pattern of the minimap
    for y in 0..ROWS { for x in 0..COLS {
        let cell: [u8; 4] = if app.ground(side)[(x * ROWS + y) as usize] { app.atlas.mini_pattern(app.g.tile(y, x)) } else { [0; 4] };
        for k in 0..4 { cv.buf[(y0 + y * 2 + k as i32 / 2) as usize * crate::W + (x0 + x * 2 + k as i32 % 2) as usize] = app.atlas.pal[cell[k] as usize]; }
    } }
    let (own_c, foe_c) = if app.is_red(side) { (rgb(255, 0, 0), rgb(0, 0, 255)) } else { (rgb(0, 0, 255), rgb(255, 0, 0)) };
    let cell = |r: i32, c: i32| (x0 + c * 2, y0 + r * 2);
    for (r, c) in app.jails_on_maps(side) { let (x, y) = cell(r, c); cv.frame(x, y, 13, 13, app.atlas.pal[14]); }
    for fs in 0..2usize { let (fr, fc) = app.g.flags[fs]; if fs == side || app.enemy_flag_known(side) { let (x, y) = cell(fr, fc); cv.rect(x, y, 3, 3, rgb(255, 255, 0)); } }
    for d in app.drawn_enemies() { let p = &app.g.persons[d]; let (x, y) = cell(p.row, p.col); cv.rect(x, y, 3, 3, foe_c); }
    for i in app.mine() { let p = &app.g.persons[i]; if p.status == Status::Free {
        let (x, y) = cell(p.row, p.col);
        cv.rect(x, y, 3, 3, if i == app.sel { rgb(255, 255, 255) } else { own_c });
        if app.opts.mp_global != app.gm_info {
            let t = format!("{} {}", p.mp, app.letter(i));
            cv.rect(x + 30, y - 7, app.atlas.text_width(&t), 15, rgb(255, 255, 255));
            app.atlas.gtext(cv, x + 30, y - 7, &t, rgb(0, 0, 0));
        }
    } }
    // the view: a white frame, 42 x 40 px (the original inverts the map under it)
    let f = app.gm_frame.unwrap_or(app.scroll);
    let (bx, by) = (x0 + f.1 * 2 - 1, y0 + (f.0 + 1) * 2 - 1);
    let mut dot = |x: i32, y: i32| if x >= 0 && y >= 0 && (x as usize) < crate::W && (y as usize) < crate::H { cv.buf[y as usize * crate::W + x as usize] = 0xFF_FF_FF_FF; };
    let (fw, fh) = (app.view.1 * 2 + 2, app.view.0 * 2);
    for x in bx..bx + fw { dot(x, by); dot(x, by + fh - 1); }
    for y in by + 1..by + fh - 1 { dot(bx, y); dot(bx + fw - 1, y); }
}
