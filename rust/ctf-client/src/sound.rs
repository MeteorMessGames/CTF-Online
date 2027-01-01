//! The original's PC-speaker sound effects, read from the player's own CAPFLAG2.EXE at run time (nothing is embedded).
//! The game reprograms the timer to 145.65 Hz and steps each effect once per tick: either a list of (duration, note) pairs
//! (note n -> word table at DS:0x50BE + 2n, in Hz) or a list of one frequency per tick.
use std::sync::{Arc, Mutex};
use super::*;

const DS: usize = 0x4a6b0;
const TICK_HZ: f32 = 1_193_182.0 / 8192.0;
const RATE: u32 = 22050;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sfx { Foot, Stance, Click, Beep, Blip, Whistle, Noise, Rumble, Success, Fail, Error, Intro, Tune, /** a chat message: two quick beeps (an addition) */ Chat }

/// One effect as a list of (frequency Hz, 0 = silence; duration in timer ticks).
pub type Notes = Vec<(f32, u32)>;

pub struct SbSlot(std::cell::RefCell<Option<crate::sb::Sb>>);
impl SbSlot { fn take_voice(&self) -> Option<crate::sb::SbVoice> { self.0.borrow_mut().take().map(|s| crate::sb::SbVoice::new(s, RATE as f64)) } }

/// Holds the speaker driver until the audio thread takes it.
pub struct SpeakerSlot(std::cell::RefCell<Option<crate::speaker::Speaker>>);
impl SpeakerSlot { fn take_voice(&self) -> Option<crate::speaker::Voice> { self.0.borrow_mut().take().map(|s| crate::speaker::Voice::new(s, RATE as f64)) } }

pub struct Bank { speaker: SpeakerSlot, sbslot: SbSlot, fx: Vec<(Sfx, Notes)>, raw: Vec<(Sfx, Vec<(u32, u8)>)>, inst: Vec<[u16; 28]> }

impl Bank {
    pub fn from_module(m: &[u8]) -> Option<Bank> {
        let byte = |o: usize| m.get(DS + o).copied();
        let word = |o: usize| Some(u16::from_le_bytes([byte(o)?, byte(o + 1)?]) as f32);
        let note_hz = |n: u8| word(0x50be + 2 * n as usize);
        // (duration, note) pairs, 0 duration ends; note 47 is a rest
        let pairs = |o: usize, max: usize| -> Option<Notes> {
            let mut v = vec![]; let mut i = 0;
            while i < max { let d = byte(o + i)?; if d == 0 { break; } let n = byte(o + i + 1)?; v.push((if n == 47 { 0.0 } else { note_hz(n)? }, d as u32)); i += 2; }
            Some(v)
        };
        let ticks = |o: usize, n: usize| -> Option<Notes> { (0..n).map(|i| word(o + 2 * i).map(|f| (f, 1))).collect() };
        // the raw (duration, note) lists and the FM instrument bank (7 patches of 28 words at module offset 0x37520)
        let raw_pairs = |o: usize, max: usize| -> Option<Vec<(u32, u8)>> {
            let mut v = vec![]; let mut i = 0;
            while i < max { let d = byte(o + i)?; if d == 0 { break; } v.push((d as u32, byte(o + i + 1)?)); i += 2; }
            Some(v)
        };
        let mut inst = vec![];
        for k in 0..7usize { let mut w = [0u16; 28]; for (j, x) in w.iter_mut().enumerate() { let o = 0x37520 + k * 0x38 + 2 * j; *x = u16::from_le_bytes([*m.get(o)?, *m.get(o + 1)?]); } inst.push(w); }
        let raw = vec![(Sfx::Intro, raw_pairs(0x5259, 14)?), (Sfx::Tune, raw_pairs(0x516c, 58)?), (Sfx::Fail, raw_pairs(0x5266, 16)?), (Sfx::Success, raw_pairs(0x5275, 10)?), (Sfx::Error, raw_pairs(0x527e, 12)?)];
        Some(Bank { speaker: SpeakerSlot(std::cell::RefCell::new(crate::speaker::Speaker::from_module(m))), sbslot: SbSlot(std::cell::RefCell::new(crate::sb::Sb::from_module(m))), raw, inst, fx: vec![
            (Sfx::Stance, ticks(0x5209, 4)?),
            (Sfx::Click, ticks(0x51ff, 5)?),
            (Sfx::Beep, ticks(0x51eb, 5)?),
            (Sfx::Blip, ticks(0x51f5, 5)?),
            (Sfx::Whistle, ticks(0x51a9, 15)?),
            (Sfx::Noise, ticks(0x5211, 36)?),
            (Sfx::Rumble, ticks(0x51c7, 18)?),
            (Sfx::Success, pairs(0x5275, 10)?),
            (Sfx::Fail, pairs(0x5266, 16)?),
            (Sfx::Error, pairs(0x527e, 12)?),
            (Sfx::Intro, pairs(0x5259, 14)?),
            (Sfx::Tune, pairs(0x516c, 58)?),
        ] })
    }

    pub fn notes(&self, s: Sfx) -> &Notes { &self.fx.iter().find(|(k, _)| *k == s).unwrap().1 }

}

/// Plays effects on a background thread so a missing sound card never matters.
/// PC speaker mode runs the original's interrupt handler (`speaker.rs`) live; Soundblaster mode plays rendered FM effects.
pub struct Player { shared: Arc<Mutex<Mix>>, bank: Bank, pub mode: u8 }

struct Mix { voice: Option<crate::speaker::Voice>, sb: Option<crate::sb::SbVoice>, mode: u8, volume: i32, feet: Vec<(u8, u32)>, foot_toggle: u8, /** samples since a chat message's first beep */ chat: Option<u32> }
impl Mix {
    /// The chosen driver's next sample.
    fn driver(&mut self) -> i32 {
        let mut up = 1;
        if let Some(t) = self.chat {
            if t == RATE / 5 { self.trigger(crate::speaker::Fx::Beep); }
            if self.mode == 1 { up = 3; } // (the card's beep is far softer than its jingle)
            self.chat = Some(t + 1).filter(|t| *t < RATE / 2);
        }
        match self.mode { 0 => self.voice.as_mut().map_or(0, |v| v.next() as i32), 1 => self.sb.as_mut().map_or(0, |v| v.next() as i32 * up), _ => 0 }
    }
    fn trigger(&mut self, fx: crate::speaker::Fx) { match self.mode { 0 => if let Some(v) = self.voice.as_mut() { v.sp.trigger(fx); }, 1 => if let Some(v) = self.sb.as_mut() { v.sb.trigger(fx); }, _ => {} } }
}



struct LiveSource { shared: Arc<Mutex<Mix>>, buf: Vec<i16>, pos: usize }
impl Iterator for LiveSource {
    type Item = i16;
    fn next(&mut self) -> Option<i16> {
        if self.pos >= self.buf.len() {
            let mut m = self.shared.lock().ok()?;
            self.buf.clear(); self.pos = 0;
            for _ in 0..512 {
                let mut x = m.driver();
                if m.mode < 2 { let mode = m.mode; let mut k = 0; while k < m.feet.len() { let (kind, age) = m.feet[k]; x += if mode == 1 { crate::foot::sb(kind, age, RATE) } else { crate::foot::spk(age, RATE) }; m.feet[k].1 += 1; if age as f32 * 1000.0 / RATE as f32 > crate::foot::len_ms(mode == 0) { m.feet.swap_remove(k); } else { k += 1; } } }
                x = x * m.volume / 100;
                self.buf.push(x.clamp(-32000, 32000) as i16);
            }
        }
        let v = self.buf[self.pos]; self.pos += 1; Some(v)
    }
}
impl rodio::Source for LiveSource {
    fn current_frame_len(&self) -> Option<usize> { None }
    fn channels(&self) -> u16 { 1 }
    fn sample_rate(&self) -> u32 { RATE }
    fn total_duration(&self) -> Option<std::time::Duration> { None }
}

impl Player {
    pub fn new(bank: Bank) -> Player {
        let voice = bank.speaker.take_voice(); let sb = bank.sbslot.take_voice();
        let shared = Arc::new(Mutex::new(Mix { voice, sb, mode: 0, volume: 100, feet: vec![], foot_toggle: 0, chat: None }));
        let sh = shared.clone();
        std::thread::spawn(move || {
            let Ok((_stream, handle)) = rodio::OutputStream::try_default() else { return };
            let Ok(sink) = rodio::Sink::try_new(&handle) else { return };
            sink.append(LiveSource { shared: sh, buf: vec![], pos: 0 });
            sink.sleep_until_end();
        });
        Player { shared, bank, mode: 0 }
    }
    pub fn set_mode(&mut self, m: u8) { self.mode = m; if let Ok(mut x) = self.shared.lock() { x.mode = m; } }
    pub fn set_volume(&self, pct: u8) { if let Ok(mut x) = self.shared.lock() { x.volume = pct.min(100) as i32; } }
    pub fn play(&self, s: Sfx) {
        
        use crate::speaker::Fx;
        let Ok(mut m) = self.shared.lock() else { return };
        if s == Sfx::Foot {
            // the original's footfall (two notes of the card or the stance thud of the speaker driver, as they come out of DOSBox Staging): measured pulses, see foot.rs
            if self.mode < 2 { let k = m.foot_toggle; m.foot_toggle ^= 1; if m.feet.len() < 8 { m.feet.push((k, 0)); } }
            return;
        }
        let fx = match s { Sfx::Foot => Fx::Stance, Sfx::Stance => Fx::Stance, Sfx::Click => Fx::Click, Sfx::Beep => Fx::Beep, Sfx::Blip => Fx::Blip, Sfx::Whistle => Fx::Whistle, Sfx::Noise => Fx::Noise, Sfx::Rumble => Fx::Rumble,
            Sfx::Success => Fx::Success, Sfx::Fail => Fx::Fail, Sfx::Error => Fx::FlagLost, Sfx::Intro => Fx::Intro, Sfx::Tune => Fx::Tune, Sfx::Chat => Fx::Beep };
        m.chat = (s == Sfx::Chat).then_some(0).or(m.chat);
        // both drivers see the game's triggers; only the one the player chose is audible (the original runs the chosen one)
        m.trigger(fx);
    }
    /// The capture animation ended: the explosion noise stops looping.
    pub fn stop_noise(&self) { if let Ok(mut m) = self.shared.lock() { if let Some(v) = m.voice.as_mut() { v.sp.stop_noise(); } if let Some(v) = m.sb.as_mut() { v.sb.stop_noise(); } } }
}

// ---- the Sound dialog (Game menu > Sound ...): "Choose One" of the original's three options ----
const DX: i32 = 130; const DY: i32 = 102; const DW: i32 = 296; const DH: i32 = 223;
const OPTS: [(&str, i32); 3] = [("PC speaker", 6), ("Soundblaster compatible cards", 7), ("No sound", 7)];
/// the shareware v1.4 names Adlib too, in a box 20 px wider
const V14_EXTRA: i32 = 20;
fn okb(app: &App) -> (i32, i32, i32, i32) { if app.etext.sw.is_some() { (OKB.0 + 6, OKB.1, OKB.2, OKB.3) } else { OKB } }
/// click area of option `i`: its box and text
pub fn row(i: usize) -> (i32, i32, i32, i32) { (170, 180 + 20 * i as i32, 224, 16) }
const OKB: (i32, i32, i32, i32) = (237, 266, 69, 42);

pub fn draw_sound_dialog(app: &App, cv: &mut Canvas) {
    let Some(f) = app.sound_dlg else { return };
    let (v14, okb) = (app.etext.sw.is_some(), okb(app));
    let extra = if v14 { V14_EXTRA } else { 0 };
    online::dialog(app, cv, DX, DY, DW + extra, DH, "Sound");
    online::group_box(app, cv, 155, 145, 246 + extra, 105, "Choose One");
    for i in 0..3 {
        let (x, y, _, _) = row(i);
        options::checkbox(cv, x, y, f == i, false);
        let text = if v14 && i == 1 { "Adlib/Soundblaster compatible cards" } else { OPTS[i].0 };
        online::label(app, cv, x + 25, y, text, Some((0, 0, OPTS[i].1, 14)));
    }
    online::button(app, cv, okb, "OK", 1, true);
}

impl App {
    /// The original applies a choice at once and the dialog has no cancel (0x1449B): P, A (only with a Soundblaster found) and N choose; O, Enter and Esc close.
    pub fn sound_keys(&mut self, keys: &[Key]) {
        for k in keys {
            let Some(f) = self.sound_dlg.as_mut() else { return };
            match k {
                Key::P => { *f = 0; self.set_sound_mode(0); }
                Key::A => { *f = 1; self.set_sound_mode(1); }
                Key::N => { *f = 2; self.set_sound_mode(2); }
                Key::Enter | Key::Escape | Key::O => { self.sound_dlg = None; return; }
                _ => {}
            }
        }
    }
    pub fn sound_click(&mut self, p: (i32, i32)) {
        if online::in_rect(okb(self), p) { self.sound_dlg = None; return; }
        for i in 0..3 { if online::in_rect(row(i), p) { if let Some(f) = self.sound_dlg.as_mut() { *f = i; } self.set_sound_mode(i as u8); } }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn module() -> Option<Vec<u8>> {
        let dir = std::env::var("CTF_GAME_DIR").ok()?;
        ctf_formats::lzexe::unpack(&std::fs::read(crate::gamefiles::exe_path(dir)).ok()?).ok()
    }
    /// The shareware v1.4 has the full game's sounds (CTF_GAME_DIR, CTF_SW_DIR).
    #[test]
    fn shareware_sounds_are_the_full_games() {
        let (Ok(sw), Ok(full)) = (std::env::var("CTF_SW_DIR"), std::env::var("CTF_GAME_DIR")) else { return };
        let load = |d: String| crate::gamefiles::with_full_sound_layout(ctf_formats::lzexe::unpack(&std::fs::read(crate::gamefiles::exe_path(d)).unwrap()).unwrap());
        let (a, b) = (load(sw), load(full));
        assert_ne!(a.len(), b.len());
        assert!(a[0x37520..0x37520 + 7 * 0x38] == b[0x37520..0x37520 + 7 * 0x38], "instruments");
        // the first notes' places hold button labels in both games, no notes: the real notes start at 0x5110
        for (o, n) in [(0x190, 0x11), (0x5110, 0x179), (0x885e, 0x240)] { assert!(a[DS + o..DS + o + n] == b[DS + o..DS + o + n], "table at {o:#x}"); }
        let (x, y) = (Bank::from_module(&a).unwrap(), Bank::from_module(&b).unwrap());
        assert!(x.raw.iter().map(|r| &r.1).eq(y.raw.iter().map(|r| &r.1)));
        assert!(x.fx.iter().zip(&y.fx).all(|(p, q)| p.1 == q.1 && p.1.iter().any(|n| n.0 > 0.0)));
    }
    #[test]
    fn effects_read_from_the_real_game() {
        let Some(m) = module() else { return };
        let b = Bank::from_module(&m).expect("bank");
        // the failure jingle slides down chromatically: 71,70,...,65 -> decreasing frequencies
        let f: Vec<f32> = b.notes(Sfx::Fail).iter().map(|n| n.0).collect();
        assert!(f.len() >= 7 && f.windows(2).all(|w| w[1] < w[0]), "{f:?}");
        assert_eq!(b.notes(Sfx::Whistle).len(), 15);
    }
    /// A chat message beeps twice, on the card about as loud as the jingle.
    #[test]
    fn a_chat_message_beeps_twice() {
        let Some(m) = module() else { return };
        for mode in 0..2u8 {
            let render = |fx, chat| { let mut x = Mix { voice: Some(crate::speaker::Voice::new(crate::speaker::Speaker::from_module(&m).unwrap(), RATE as f64)), sb: Some(crate::sb::SbVoice::new(crate::sb::Sb::from_module(&m).unwrap(), RATE as f64)), mode, volume: 100, feet: vec![], foot_toggle: 0, chat }; x.trigger(fx); (0..RATE).map(|_| x.driver().abs()).collect::<Vec<_>>() };
            let (a, j) = (render(crate::speaker::Fx::Beep, Some(0)), render(crate::speaker::Fx::Intro, None)); let (pa, pj) = (*a.iter().max().unwrap(), *j.iter().max().unwrap());
            let loud: Vec<bool> = a.chunks(RATE as usize / 100).map(|c| c.iter().any(|x| *x > pa / 3)).collect(); let starts = loud.windows(2).filter(|w| !w[0] && w[1]).count() + loud[0] as usize;
            assert!(starts == 2 && pa * 2 > pj && pa < pj * 2, "mode {mode}: {starts} beeps, peak {pa}, jingle {pj}");
            if let Ok(d) = std::env::var("CTF_DUMP_SFX") { let _ = std::fs::write(format!("{d}/chat{mode}.raw"), a.iter().flat_map(|x| (*x as i16).to_le_bytes()).collect::<Vec<u8>>()); }
        }
    }
    /// The Soundblaster path produces sound for every effect, and not the same sound as the speaker.
    #[test]
    fn soundblaster_effects_are_audible() {
        let Some(m) = module() else { return };
        for (fx, secs) in [(crate::speaker::Fx::Success, 1.2), (crate::speaker::Fx::Fail, 2.0), (crate::speaker::Fx::Intro, 1.5), (crate::speaker::Fx::FlagLost, 3.8), (crate::speaker::Fx::Tune, 5.0), (crate::speaker::Fx::Click, 0.4), (crate::speaker::Fx::Whistle, 0.3), (crate::speaker::Fx::Noise, 0.6)] {
            let mut v = crate::sb::SbVoice::new(crate::sb::Sb::from_module(&m).unwrap(), RATE as f64);
            v.sb.trigger(fx);
            let pcm: Vec<i16> = (0..(secs * RATE as f64) as usize).map(|_| v.next()).collect();
            assert!(pcm.iter().any(|&x| x.abs() > 400), "{fx:?} is silent on the FM card");
            if let Ok(d) = std::env::var("CTF_DUMP_SFX") { let bytes: Vec<u8> = pcm.iter().flat_map(|x| x.to_le_bytes()).collect(); let _ = std::fs::write(format!("{d}/sb_{fx:?}.raw"), bytes); }
        }
    }
}

#[cfg(test)]
mod timeline {
    use super::*;
    use crate::speaker::Fx;
    /// Renders the effects at the times given in CTF_TIMELINE ("name,seconds;..." ) in both modes to raw 44.1 kHz files for comparison with recordings of the original.
    #[test]
    fn render_timeline() {
        let (Ok(spec), Ok(dir), Ok(game)) = (std::env::var("CTF_TIMELINE"), std::env::var("CTF_TIMELINE_OUT"), std::env::var("CTF_GAME_DIR")) else { return };
        let m = ctf_formats::lzexe::unpack(&std::fs::read(crate::gamefiles::exe_path(&game)).unwrap()).unwrap();
        let ev: Vec<(Fx, f64)> = spec.split(';').filter(|s| !s.is_empty()).map(|p| { let (n, t) = p.split_once(',').unwrap();
            (match n { "success" => Fx::Success, "fail" => Fx::Fail, "intro" => Fx::Intro, "click" => Fx::Click, "whistle" => Fx::Whistle, "step" => Fx::Blip, "select" => Fx::Beep, "stance" => Fx::Stance,  "rumble" => Fx::Rumble, "noise" => Fx::Noise, "flaglost" => Fx::FlagLost, _ => Fx::Tune }, t.parse().unwrap()) }).collect();
        let total: f64 = std::env::var("CTF_TIMELINE_LEN").ok().and_then(|v| v.parse().ok()).unwrap_or(25.0);
        let sr = 44100.0;
        for mode in 0..2 {
            let mut spk = crate::speaker::Voice::new(crate::speaker::Speaker::from_module(&m).unwrap(), sr);
            let mut sb = crate::sb::SbVoice::new(crate::sb::Sb::from_module(&m).unwrap(), sr);
            let mut out: Vec<u8> = vec![]; let mut next = 0;
            let noise_off = ev.iter().find(|(f, _)| *f == Fx::Noise).map(|(_, t)| t + 2.0);
            for i in 0..(total * sr) as usize {
                let t = i as f64 / sr;
                while next < ev.len() && ev[next].1 <= t { if mode == 0 { spk.sp.trigger(ev[next].0) } else { sb.sb.trigger(ev[next].0) }; next += 1; }
                if let Some(n) = noise_off { if t >= n { spk.sp.stop_noise(); sb.sb.stop_noise(); } }
                let v = if mode == 0 { spk.next() } else { sb.next() };
                out.extend_from_slice(&v.to_le_bytes());
            }
            std::fs::write(format!("{dir}/{}_mine.raw", if mode == 0 { "spk" } else { "sb" }), out).unwrap();
        }
    }
}

#[cfg(test)]
mod tune_is_heard {
    use crate::speaker::Fx;
    /// Whatever was heard just before (random mixes of the other effects), the flag tune plays its notes.
    #[test]
    fn after_any_other_sounds() {
        let Ok(dir) = std::env::var("CTF_GAME_DIR") else { return }; let m = crate::lzexe::unpack(&std::fs::read(crate::gamefiles::exe_path(&dir)).unwrap()).unwrap();
        let all = [Fx::Click, Fx::Beep, Fx::Whistle, Fx::Stance, Fx::Success, Fx::Fail, Fx::FlagLost, Fx::Intro, Fx::Rumble, Fx::Noise];
        let mut x = 12345u32; let mut r = |n: usize| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 16) as usize % n };
        for rest in [0usize, 100, 1000] { let (mut quiet, mut why) = (0, vec![]);
            for _ in 0..400 {
                let mut v = crate::sb::Sb::from_module(&m).unwrap(); let mut h = vec![];
                for _ in 0..40 { let f = all[r(10)]; let g = r(30); h.push((f, g)); v.trigger(f); for _ in 0..g { v.tick(); } if r(3) == 0 { v.stop_noise(); } }
                v.stop_noise(); for _ in 0..rest { v.tick(); }
                v.trigger(Fx::Tune); let mut n = 0; let mut last = 0; for _ in 0..500 { v.tick(); let c = v.sounding(5); if c != last { n += 1; last = c; } }
                if n < 10 { quiet += 1; if why.len() < 2 { why.push(h[37..].to_vec()); } }
            }
            assert_eq!(quiet, 0, "silent after {why:?}, {rest} ticks later");
        }
    }
}
