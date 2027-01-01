//! Mouse wheel (an addition; the 1993 game predates it). Every list or text that scrolls follows the wheel.
use super::*;

impl App {
    /// `dy`: wheel notches, positive = up.
    pub fn mouse_wheel(&mut self, dy: i32) {
        if dy == 0 { return; }
        self.social.active = std::time::Instant::now();
        if self.update.is_some() { self.update_wheel(dy); return; }
        if self.guide_up() { self.guide_wheel(dy); return; }
        if let Some(e) = self.mapedit.as_mut() { e.wheel(dy); return; }
        if let Some(filedlg::Dlg::File(d)) = self.picker.as_mut() { d.wheel(dy); return; }
        if self.picker.is_some() { return; }
        if let Some(h) = self.help.as_mut() { h.wheel(dy); return; }
        if let Some(n) = self.newgame.as_mut() { if self.popup.is_none() { n.wheel(dy); } return; }
        if self.mode == Mode::Online {
            if !self.ui.stats.is_empty() { let k = if dy > 0 { Key::Up } else { Key::Down }; self.online_keys(&vec![k; dy.unsigned_abs() as usize], false); return; }
            if self.ui.over_box.is_some() || self.ui.end_ask.is_some() { return; }
            if self.ui.map_drop.is_some() { self.map_drop_scroll(-dy * 3); return; }
            if self.ui.screen == online::Screen::NewGame && self.ui.prev.is_none() && self.ui.scen_ask.is_none() { self.cycle_map(dy < 0); }
            if self.ui.screen == online::Screen::Chat { self.chat_scroll(dy * 3); }
            if self.ui.screen == online::Screen::Global { self.global_scroll(dy * 2); }
            if matches!(self.ui.screen, online::Screen::Lobby | online::Screen::Browse | online::Screen::Friends | online::Screen::Bots) {
                let k = if dy > 0 { Key::Up } else { Key::Down };
                let ks = vec![k; dy.unsigned_abs() as usize];
                self.online_keys(&ks, false);
            }
            return;
        }
        // over the small map: zoom, up is nearer
        if self.title.is_none() && !self.board_box() && self.sys.is_none() && self.menu.is_none() && !self.dialog_up() && online::in_rect((488, 3, 144, 144), self.mpos) {
            self.opts.mini = (self.opts.mini as i32 + dy).clamp(0, options::MINI.len() as i32 - 1) as u8; let _ = self.opts.save(); return;
        }
        // (the map does not follow the wheel, on purpose)
    }
}
