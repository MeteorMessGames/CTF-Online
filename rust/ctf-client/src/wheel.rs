//! Mouse wheel (an addition; the 1993 game predates it). Every list or text that scrolls follows the wheel.
use super::*;

impl App {
    /// `dy`: wheel notches, positive = up; `dx`: positive = right.
    pub fn mouse_wheel(&mut self, dy: i32, dx: i32) {
        if dy == 0 && dx == 0 { return; }
        self.social.active = std::time::Instant::now();
        if self.update.is_some() { self.update_wheel(dy); return; }
        if let Some(filedlg::Dlg::File(d)) = self.picker.as_mut() { d.wheel(dy); return; }
        if self.picker.is_some() { return; }
        if let Some(h) = self.help.as_mut() { h.wheel(dy); return; }
        if let Some(n) = self.newgame.as_mut() { if self.popup.is_none() { n.wheel(dy); } return; }
        if self.mode == Mode::Online {
            if self.ui.screen == online::Screen::Chat { self.chat_scroll(dy * 3); }
            if matches!(self.ui.screen, online::Screen::Lobby | online::Screen::Browse | online::Screen::Friends) {
                let k = if dy > 0 { Key::Up } else { Key::Down };
                let ks = vec![k; dy.unsigned_abs() as usize];
                self.online_keys(&ks, false);
            }
            return;
        }
        // the map: four squares a notch
        if self.mode == Mode::Play && self.title.is_none() && self.popup.is_none() && self.menu.is_none() && self.step_anim.is_none() && !self.gmap && self.callout_box.is_none() {
            self.scroll.0 = (self.scroll.0 - 4 * dy).clamp(-1, ROWS - self.view.0);
            self.scroll.1 = (self.scroll.1 + 4 * dx).clamp(0, COLS - self.view.1);
        }
    }
}
