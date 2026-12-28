//! The original's PC-speaker sound driver, replayed exactly: an interrupt handler (file 0x252ED..0x2572E) that the game runs 145.65 times a second
//! (the timer is reprogrammed to count 0x2000). Each effect has its own counter; the tables are read from the player's own CAPFLAG2.EXE.
//! Priorities and quirks are kept as in the code: a flag-capture tune blocks everything, "sequence" effects (intro, fail, success, flag lost) block
//! the one-frequency-per-tick effects, the first tick effect in the list that is active wins, and a tick without any call switches the speaker off.

const DS: usize = 0x4a6b0;
pub const TICK_HZ: f64 = 1_193_182.0 / 8192.0;
const IDLE: i32 = 0x63;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fx { Tune, Intro, Fail, Success, FlagLost, Click, Beep, Blip, Whistle, Noise, Rumble, Stance }

pub struct Speaker {
    ds: Vec<u8>,
    // sequence effects: index into their byte list and a duration counter
    v1077: i32, v1079: i32, v107b: i32, v1087: i32, c100b: i32, c107f: i32, c1081: i32, c1089: i32,
    t1009: i32, t105d: bool,
    v1085: i32, v108d: i32, v108f: i32, v1065: i32, v1069: i32, f106b: bool, v1071: i32, v1067: i32,
    /// speaker state: divisor of the timer's channel 2, None = off
    pub tone: Option<u32>,
    f8ce: i32,
}

impl Speaker {
    pub fn from_module(m: &[u8]) -> Option<Speaker> {
        let mut ds = m.get(DS..)?.to_vec(); ds.resize(0x10000, 0); // the tail of the data segment is uninitialised (not in the file)
        Some(Speaker { ds, v1077: IDLE, v1079: IDLE, v107b: IDLE, v1087: IDLE, c100b: 0, c107f: 0, c1081: 0, c1089: 0, t1009: 0, t105d: false,
            v1085: IDLE, v108d: IDLE, v108f: IDLE, v1065: IDLE, v1069: 999, f106b: false, v1071: IDLE, v1067: IDLE, tone: None, f8ce: 0 })
    }

    fn byte(&self, o: i32) -> u8 { self.ds.get(o as usize).copied().unwrap_or(0) }
    fn word(&self, o: i32) -> u32 { self.byte(o) as u32 | (self.byte(o + 1) as u32) << 8 }
    fn note_hz(&self, n: u8) -> u32 { self.word(0x50be + 2 * n as i32) }

    /// 0x25730: a frequency of 0 switches the speaker off, else the timer divisor is 1193180 / frequency.
    fn sound(&mut self, hz: u32) { self.tone = if hz == 0 { None } else { Some(((1_193_180u64 / hz as u64) & 0xffff) as u32) }; }

    /// The game code that starts an effect (sets its counters to 0).
    pub fn trigger(&mut self, fx: Fx) {
        match fx {
            Fx::Tune => { self.c100b = 0; self.t1009 = 0; self.t105d = true; }
            Fx::Intro => { self.v1077 = 0; self.c100b = 0; }
            Fx::Fail => { self.c107f = 0; self.v1079 = 0; }
            Fx::Success => { self.c1081 = 0; self.v107b = 0; }
            Fx::FlagLost => { self.c1089 = 0; self.v1087 = 0; }
            Fx::Click => self.v1085 = 0,
            Fx::Beep => self.v108d = 0,
            Fx::Blip => self.v108f = 0,
            Fx::Whistle => self.v1065 = 0,
            Fx::Noise => { self.v1069 = 0; self.f106b = true; }
            Fx::Rumble => self.v1071 = 0,
            Fx::Stance => self.v1067 = 0,
        }
    }
    /// The capture animation is over (the noise loop stops).
    pub fn stop_noise(&mut self) { self.f106b = false; }
    pub fn busy(&self) -> bool { self.t105d || self.v1077 < 0xd || self.v1079 < 0xf || self.v107b < 9 || self.v1087 < 9 }

    /// One sequence effect step (0x25402..): returns nothing, bumps f8ce while active.
    fn seq_step(&mut self, which: u8) {
        let (limit, base) = match which { 0 => (0xd, 0x5259), 1 => (0xf, 0x5266), 2 => (9, 0x5275), _ => (9, 0x527e) };
        let v = [self.v1077, self.v1079, self.v107b, self.v1087][which as usize];
        if v >= limit { return; }
        let cnt = [self.c100b, self.c107f, self.c1081, self.c1089][which as usize];
        let expired = cnt == 0;
        let ncnt = cnt - 1;
        let mut nv = v; let mut ncnt2 = ncnt;
        if expired {
            // the end test of the "flag lost" effect reads the index of the success effect (a bug in the original)
            let end_idx = if which == 3 { self.v107b } else { v };
            if self.byte(base + end_idx) == 0 {
                nv = IDLE; ncnt2 = 0; self.tone = None;
            } else {
                ncnt2 = self.byte(base + v) as i32; nv = v + 1;
                let note = self.byte(base + nv); nv += 1;
                let hz = self.note_hz(note); self.sound(hz);
            }
        }
        match which { 0 => { self.v1077 = nv; self.c100b = ncnt2; } 1 => { self.v1079 = nv; self.c107f = ncnt2; } 2 => { self.v107b = nv; self.c1081 = ncnt2; } _ => { self.v1087 = nv; self.c1089 = ncnt2; } }
        self.f8ce += 1;
    }

    /// A one-frequency-per-tick effect: plays only when nothing else called the speaker this tick; `done_at` is the last index.
    fn tick_step(&mut self, v: i32, limit: i32, table: i32, done_at: i32) -> i32 {
        if v >= limit { return v; }
        if self.f8ce == 0 { let hz = self.word(table + 2 * v); self.sound(hz); self.f8ce += 1; }
        if v == done_at { IDLE } else { v + 1 }
    }

    /// One timer interrupt (mode "PC speaker").
    pub fn tick(&mut self) {
        self.f8ce = 0;
        if self.t105d { self.tune_step(); return; }
        for k in 0..4 { self.seq_step(k); }
        self.v1085 = self.tick_step(self.v1085, 5, 0x51ff, 4);
        self.v108d = self.tick_step(self.v108d, 5, 0x51eb, 4);
        self.v108f = self.tick_step(self.v108f, 5, 0x51f5, 4);
        self.v1065 = self.tick_step(self.v1065, 0xf, 0x51a9, 0xe);
        // the noise loops while the capture animation runs (flag 0x106B)
        if self.v1069 < 0x24 && self.f106b {
            if self.f8ce == 0 { let hz = self.word(0x5211 + 2 * self.v1069); self.sound(hz); self.f8ce += 1; }
            self.v1069 += 1;
        } else if self.v1069 >= 0x24 || !self.f106b { self.v1069 = 0; }
        self.v1071 = self.tick_step(self.v1071, 0x12, 0x51c7, 0x11);
        self.v1067 = self.tick_step(self.v1067, 4, 0x5209, 3);
        if self.f8ce == 0 && self.tone.is_some() { self.tone = None; }
    }

    /// The flag-capture tune (0x2535b): (duration, note) pairs at DS:0x516C, note 47 = rest, 0 ends it.
    fn tune_step(&mut self) {
        let ax = self.c100b; self.c100b -= 1;
        if ax != 0 { return; }
        if self.byte(0x516c + self.t1009) == 0 { self.t1009 = 0; self.c100b = 0; self.t105d = false; return; }
        self.c100b = self.byte(0x516c + self.t1009) as i32; self.t1009 += 1;
        let note = self.byte(0x516c + self.t1009); self.t1009 += 1;
        if note == 0x2f { self.tone = None; } else { let hz = self.note_hz(note); self.sound(hz); }
    }
}

/// One biquad section (direct form I), also used for the 1st-order sections (b2 = a2 = 0).
#[derive(Clone, Copy, Default)]
struct Bq { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, x1: f32, x2: f32, y1: f32, y2: f32 }
impl Bq {
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1; self.x1 = x; self.y2 = self.y1; self.y1 = y; y
    }
    fn first(hp: bool, fc: f32, fs: f32) -> Bq {
        let k = (std::f32::consts::PI * fc / fs).tan(); let n = 1.0 / (1.0 + k);
        if hp { Bq { b0: n, b1: -n, a1: (k - 1.0) * n, ..Default::default() } } else { Bq { b0: k * n, b1: k * n, a1: (k - 1.0) * n, ..Default::default() } }
    }
    fn second(hp: bool, fc: f32, fs: f32) -> Bq {
        let k = (std::f32::consts::PI * fc / fs).tan(); let n = 1.0 / (1.0 + k + k * k);
        let (b0, b1) = if hp { (n, -2.0 * n) } else { (k * k * n, 2.0 * k * k * n) };
        Bq { b0, b1, b2: b0, a1: 2.0 * (k * k - 1.0) * n, a2: (1.0 - k + k * k) * n, ..Default::default() }
    }
}

/// Square-wave generator for the speaker state, advanced one timer tick at a time. The output goes through what DOSBox Staging does to the PC speaker
/// with the player's settings (`pcspeaker_filter = on`): a 3rd-order Butterworth high-pass at 120 Hz and low-pass at 4300 Hz. Amplitude calibrated so
/// that the level of the tones equals the recordings of the original in Staging.
pub struct Voice { pub sp: Speaker, phase: f64, acc: f64, rate: f64, amp: f32, chain: [Bq; 4] }
impl Voice {
    pub fn new(sp: Speaker, rate: f64) -> Voice {
        let fs = rate as f32;
        let amp = std::env::var("CTF_SPK_AMP").ok().and_then(|v| v.parse().ok()).unwrap_or(SPK_AMP);
        Voice { sp, phase: 0.0, acc: 0.0, rate, amp, chain: [Bq::first(true, 120.0, fs), Bq::second(true, 120.0, fs), Bq::first(false, 4300.0, fs), Bq::second(false, 4300.0, fs)] }
    }
    pub fn next(&mut self) -> i16 {
        self.acc += TICK_HZ / self.rate;
        if self.acc >= 1.0 { self.acc -= 1.0; self.sp.tick(); }
        let x = match self.sp.tone {
            None => 0.0,
            Some(d) => {
                let hz = 1_193_182.0 / d.max(1) as f64;
                self.phase += hz / self.rate; self.phase -= self.phase.floor();
                if self.phase < 0.5 { self.amp } else { -self.amp }
            }
        };
        let mut y = x; for f in self.chain.iter_mut() { y = f.run(y); }
        y.clamp(-32000.0, 32000.0) as i16
    }
}
const SPK_AMP: f32 = 4550.0; // tones: rms equals the original in Staging (ratio 1.32 at 6000); its mixer compressor holds the peaks at about 8.5k

#[cfg(test)]
mod tests {
    use super::*;
    fn load() -> Option<Speaker> {
        let dir = std::env::var("CTF_GAME_DIR").ok()?;
        let m = ctf_formats::lzexe::unpack(&std::fs::read(crate::gamefiles::exe_path(dir)).ok()?).ok()?;
        Speaker::from_module(&m)
    }
    /// Ticks at which the effect's index moved, as polled live from the original (7 ms per tick): success 0 / 21 / 42 / 63, done after 144;
    /// failure slide 0, 81, 92, 103 ...
    #[test]
    fn sequence_timing_matches_the_original() {
        let Some(mut sp) = load() else { return };
        sp.trigger(Fx::Success);
        let mut changes = vec![]; let mut last = sp.v107b;
        for t in 0..300 { sp.tick(); if sp.v107b != last { changes.push(t); last = sp.v107b; } }
        assert_eq!(changes, vec![0, 21, 42, 63, 144]);
        let mut sp = load().unwrap(); sp.trigger(Fx::Fail);
        let mut changes = vec![]; let mut last = sp.v1079;
        for t in 0..400 { sp.tick(); if sp.v1079 != last { changes.push(t); last = sp.v1079; } }
        assert_eq!(&changes[..4], &[0, 81, 92, 103]);
    }
    #[test]
    fn tick_effects_and_priorities() {
        let Some(mut sp) = load() else { return };
        // a click is 8000 Hz for three ticks then silence
        sp.trigger(Fx::Click);
        let tones: Vec<Option<u32>> = (0..6).map(|_| { sp.tick(); sp.tone }).collect();
        assert_eq!(tones[0], Some(1_193_180 / 8000)); assert_eq!(tones[2], Some(1_193_180 / 8000)); assert_eq!(tones[3], None);
        // the explosion noise loops until the animation stops it
        let mut sp = load().unwrap(); sp.trigger(Fx::Noise);
        for _ in 0..100 { sp.tick(); } assert!(sp.tone.is_some());
        sp.stop_noise(); for _ in 0..40 { sp.tick(); } assert!(sp.tone.is_none());
    }
}
