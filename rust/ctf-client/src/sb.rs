//! The Soundblaster (OPL2 FM) sound path of the original, replayed from its code: the timer-interrupt sequencer (file 0x4E2D..0x5471), the small
//! FM driver (0x4448..0x5583: instrument load, volume, note on/off, pitch through the tables at DS:0x885E/0x89DE/0x8A3E) and the game's own
//! instrument bank (module offset 0x37520). The chip itself is `opl2.rs`.
use crate::opl2::{Opl2, RATE as OPL_RATE};
use crate::speaker::{Fx, TICK_HZ};

const DS: usize = 0x4a6b0;
const IDLE: i32 = 0x63;
const REST: i32 = 0x2f;

pub struct Sb {
    ds: Vec<u8>,
    inst: Vec<[u16; 28]>,
    pub opl: Opl2,
    // driver state
    slots: [[(i32, usize); 2]; 16],
    in_use: [bool; 9],
    chan_inst: [usize; 16],
    vol: [i32; 9],
    key_b0: [i32; 9],
    // sequencer state (the game's own variables)
    v1077: i32, v1079: i32, v107b: i32, v1087: i32, c100b: i32, c107f: i32, c1081: i32, c1089: i32,
    t1009: i32, t105d: bool,
    v1085: i32, v108d: i32, v108f: i32, v1065: i32, v1069: i32, f106b: bool, v1071: i32, v1067: i32,
    n180: i32, n182: i32, n184: i32, n186: i32, c19d: i32,
    f19f: bool, f1a1: bool, f1a0: bool, f1a2: bool, f1a3: bool, f1a4: bool,
}

impl Sb {
    pub fn from_module(m: &[u8]) -> Option<Sb> {
        let mut ds = m.get(DS..)?.to_vec(); ds.resize(0x10000, 0);
        let mut inst = vec![];
        for k in 0..7usize { let mut w = [0u16; 28]; for (j, x) in w.iter_mut().enumerate() { let o = 0x37520 + k * 0x38 + 2 * j; *x = u16::from_le_bytes([*m.get(o)?, *m.get(o + 1)?]); } inst.push(w); }
        let mut chan_inst = [3usize; 16];
        for (ch, i) in [0usize, 1, 1, 2, 2, 3, 4, 6, 5].iter().enumerate() { chan_inst[ch] = *i; }
        let mut opl = Opl2::new();
        opl.write(0x01, 0x20); // waveform select enabled
        Some(Sb { ds, inst, opl, slots: [[(0, 0); 2]; 16], in_use: [false; 9], chan_inst, vol: [0x7f; 9], key_b0: [0; 9],
            v1077: IDLE, v1079: IDLE, v107b: IDLE, v1087: IDLE, c100b: 0, c107f: 0, c1081: 0, c1089: 0, t1009: 0, t105d: false,
            v1085: IDLE, v108d: IDLE, v108f: IDLE, v1065: IDLE, v1069: 999, f106b: false, v1071: IDLE, v1067: IDLE,
            n180: REST, n182: REST, n184: REST, n186: REST, c19d: 0, f19f: false, f1a1: false, f1a0: false, f1a2: false, f1a3: false, f1a4: false })
    }

    fn byte(&self, o: i32) -> i32 { self.ds.get(o as usize).copied().unwrap_or(0) as i32 }
    fn word(&self, o: i32) -> i32 { self.byte(o) | self.byte(o + 1) << 8 }

    // ---- FM driver ----
    fn op_regs(&mut self, voice: usize, carrier: bool, w: &[u16; 28], vol: i32) {
        let base = if carrier { 13 } else { 0 };
        let r = |i: usize| w[base + i] as i32 & 0xff;
        let wave = (w[26 + carrier as usize] as i32) & 3;
        let off = Opl2::mod_off(voice) + if carrier { 3 } else { 0 };
        // 0x48b5: level register; the carrier (or an additive modulator) is scaled by the voice volume
        let mut cx = 0x3f - (r(8) & 0x3f);
        if carrier || r(12) != 0 { cx = (cx * vol + 0x40) >> 7; }
        cx = 0x3f - cx;
        self.opl.write(0x40 + off, (r(0) << 6) | cx);
        if !carrier { self.opl.write(0xc0 + voice, (r(2) << 1) | (r(12) & 1)); }
        self.opl.write(0x60 + off, (r(3) << 4) | (r(6) & 0xf));
        self.opl.write(0x80 + off, (r(4) << 4) | (r(7) & 0xf));
        self.opl.write(0x20 + off, (r(9) << 7) + (r(10) << 6) + (r(5) << 5) + (r(11) << 4) + (r(1) & 0xf));
        self.opl.write(0xe0 + off, wave);
    }

    fn load_instrument(&mut self, voice: usize, id: usize) { if let Some(w) = self.inst.get(id).copied() { let v = self.vol[voice]; self.op_regs(voice, false, &w, v); self.op_regs(voice, true, &w, v); } }

    fn set_volume(&mut self, voice: usize, vol: i32) { self.vol[voice] = vol.min(0x7f); }
    fn reapply_levels(&mut self, voice: usize, id: usize) {
        if let Some(w) = self.inst.get(id).copied() { let v = self.vol[voice]; self.op_regs(voice, false, &w, v); self.op_regs(voice, true, &w, v); }
    }

    /// 0x4585 + 0x37448: pitch tables -> A0/B0.
    fn key_on(&mut self, voice: usize, note: i32) {
        let n = (note - 12).max(0).min(95);
        let row = self.byte(0x8a3e + n);
        let mut fnum = self.word(0x885e + row * 32) as i16 as i32; // a signed word: a negative entry marks a block one higher (0x37448)
        let mut block = self.byte(0x89de + n) - 1;
        if fnum < 0 { block += 1; }
        if block < 0 { block += 1; fnum >>= 1; }
        self.opl.write(0xa0 + voice, fnum & 0xff);
        let b0 = ((fnum >> 8) & 3) + (block << 2) + 0x20;
        self.key_b0[voice] = b0;
        self.opl.write(0xb0 + voice, b0);
    }

    /// 0x5478: start a note on a game channel.
    fn note_on(&mut self, vol: i32, note: i32, ch: usize) {
        let Some(slot) = (0..2).find(|&d| self.slots[ch][d].0 == 0) else { return };
        let Some(voice) = (0..9).find(|&v| !self.in_use[v]) else { return };
        self.slots[ch][slot] = (note, voice); self.in_use[voice] = true;
        let id = self.chan_inst[ch];
        self.load_instrument(voice, id);
        self.set_volume(voice, vol); self.reapply_levels(voice, id);
        self.key_on(voice, note);
    }

    /// 0x5521: end a note on a game channel (key off; the release runs on).
    fn note_off(&mut self, note: i32, ch: usize) {
        let Some(slot) = (0..2).find(|&d| self.slots[ch][d].0 == note) else { return };
        let voice = self.slots[ch][slot].1;
        self.slots[ch][slot].0 = 0; self.in_use[voice] = false;
        self.opl.write(0xb0 + voice, self.key_b0[voice] & !0x20);
    }

    pub fn trigger(&mut self, fx: Fx) {
        match fx {
            Fx::Tune => { self.free_tune_channel(); self.c100b = 0; self.t1009 = 0; self.t105d = true; }
            Fx::Intro => { self.free_tune_channel(); self.v1077 = 0; self.c100b = 0; }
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

    /// A channel holds two notes. Two short effects cut off by a tune (a whistle and a click) kept both, and the whole tune was silent.
    fn free_tune_channel(&mut self) {
        for (on, count, note) in [(&mut self.f1a1, &mut self.v1085, 0x5a), (&mut self.f1a0, &mut self.v1065, 0x3c), (&mut self.f1a2, &mut self.v108f, 0x46), (&mut self.f1a3, &mut self.v108d, 0x56)] {
            if std::mem::take(on) { *count = IDLE; if let Some(s) = self.slots[5].iter_mut().find(|s| s.0 == note) { s.0 = 0; self.in_use[s.1] = false; self.opl.write(0xb0 + s.1, self.key_b0[s.1] & !0x20); } }
        }
    }

    pub fn stop_noise(&mut self) { self.f106b = false; }
    #[cfg(test)]
    pub fn sounding(&self, ch: usize) -> i32 { if self.t105d { self.slots[ch].iter().filter(|s| s.0 == self.n180).map(|s| s.0).sum() } else { 0 } }

    /// One (duration, note) effect on a channel (0x4E46..): the previous note is ended after the next one starts.
    fn seq(&mut self, which: u8, ch: usize, vol: i32, minus: i32, active: &mut bool) {
        let (limit, base) = match which { 0 => (0xd, 0x5259), 1 => (0xf, 0x5266), 2 => (9, 0x5275), _ => (9, 0x527e) };
        let v = [self.v1077, self.v1079, self.v107b, self.v1087][which as usize];
        if v >= limit { return; }
        let cnt = [self.c100b, self.c107f, self.c1081, self.c1089][which as usize];
        let prev = [self.n180, self.n182, self.n184, self.n184][which as usize];
        let (mut nv, mut ncnt, mut nprev) = (v, cnt - 1, prev);
        if cnt == 0 {
            if self.byte(base + v) == 0 {
                nv = IDLE; ncnt = 0;
                if prev != REST { self.note_off(prev - minus, ch); nprev = REST; }
            } else {
                ncnt = self.byte(base + v); nv = v + 1;
                nprev = self.byte(base + nv); nv += 1;
                if nprev != REST { self.note_on(vol, nprev - minus, ch); }
                // the original compares the previous note after the -12 of the failure slide with 0x2f (harmless)
                if (if which == 1 { prev - minus } else { prev }) != REST { self.note_off(prev - minus, ch); }
            }
        }
        match which { 0 => { self.v1077 = nv; self.c100b = ncnt; self.n180 = nprev; } 1 => { self.v1079 = nv; self.c107f = ncnt; self.n182 = nprev; } 2 => { self.v107b = nv; self.c1081 = ncnt; self.n184 = nprev; } _ => { self.v1087 = nv; self.c1089 = ncnt; self.n184 = nprev; } }
        *active = true;
    }

    /// One timer interrupt in Soundblaster mode.
    pub fn tick(&mut self) {
        let (mut f188, mut f18c, mut f18e) = (false, false, false);
        let mut _f18a = false;
        self.seq(0, 5, 0x78, 0, &mut f188);
        if self.t105d && !f188 {
            let ax = self.c100b; self.c100b -= 1;
            if ax == 0 {
                if self.byte(0x516c + self.t1009) == 0 {
                    self.t1009 = 0; self.c100b = 0; self.t105d = false;
                    if self.n180 != REST { let n = self.n180; self.note_off(n, 5); self.n180 = REST; }
                } else {
                    let prev = self.n180;
                    self.c100b = self.byte(0x516c + self.t1009); self.t1009 += 1;
                    self.n180 = self.byte(0x516c + self.t1009); self.t1009 += 1;
                    if self.n180 != REST { let n = self.n180; self.note_on(0x7f, n, 5); }
                    if prev != REST { self.note_off(prev, 5); }
                }
            }
            f188 = true;
        }
        self.seq(1, 6, 0x7f, 12, &mut _f18a);
        self.seq(2, 7, 0x78, 0, &mut f18c);
        if !f18c { self.seq(3, 7, 0x78, 0, &mut f18c); }
        // the explosion: a looping arpeggio on channel 8 while the capture animation runs
        if self.f106b {
            let ax = self.c19d; self.c19d -= 1;
            if ax == 0 {
                let prev = self.n186;
                if self.v1069 > 0xd { self.v1069 = 0; }
                if self.byte(0x190 + self.v1069) == 0 { self.v1069 = 0; }
                self.c19d = self.byte(0x190 + self.v1069); self.v1069 += 1;
                self.n186 = self.byte(0x190 + self.v1069); self.v1069 += 1;
                if self.n186 != REST { let n = self.n186; self.note_on(0x6c, n, 8); }
                if prev != REST { self.note_off(prev, 8); }
            }
            f18e = true;
        } else { if self.n186 != REST { let n = self.n186; self.note_off(n, 8); self.n186 = REST; } self.c19d = 0; }
        // the hit rumble (channel 0)
        if self.v1071 == 0 { if self.f19f { self.note_off(0x30, 0); } self.note_on(0x6e, 0x30, 0); self.f19f = true; self.v1071 += 1; }
        else if self.v1071 == 0xf { self.f19f = false; self.note_off(0x30, 0); }
        else if self.v1071 < 0x10 { self.v1071 += 1; }
        // the one-note effects share channel 5 and give way to the sequences
        if !f188 { self.held(1085, &mut f188); }
        if !f188 { self.held(1065, &mut f188); }
        if !f188 { self.held(108, &mut f188); }
        if !f188 { self.held(109, &mut f188); }
        if !f18e { self.held(1067, &mut f18e); }
    }

    /// A held single note: started when its counter is 0, released at its last count (0x52C ..0x5470).
    fn held(&mut self, which: i32, flag: &mut bool) {
        // (counter, note, channel, volume, release count, "on" flag)
        let (note, ch, vol, last) = match which { 1085 => (0x5a, 5, 0x6c, 0x1f), 1065 => (0x3c, 5, 0x75, 0xf), 108 => (0x46, 5, 0x60, 0x1f), 109 => (0x56, 5, 0x60, 0x1f), _ => (0x24, 8, 0x54, 7) };
        let (v, on) = match which { 1085 => (self.v1085, self.f1a1), 1065 => (self.v1065, self.f1a0), 108 => (self.v108f, self.f1a2), 109 => (self.v108d, self.f1a3), _ => (self.v1067, self.f1a4) };
        let limit = if which == 1067 { 8 } else if which == 1065 { 0x10 } else { 0x20 };
        let mut nv = v; let mut non = on;
        if v == 0 {
            if on { self.note_off(note, ch); }
            self.note_on(vol, note, ch); *flag = true; non = true; nv = v + 1;
        } else if v == last {
            self.note_off(note, ch); non = false; nv = IDLE;
        } else if v < limit { *flag = true; nv = v + 1; }
        match which { 1085 => { self.v1085 = nv; self.f1a1 = non; } 1065 => { self.v1065 = nv; self.f1a0 = non; } 108 => { self.v108f = nv; self.f1a2 = non; } 109 => { self.v108d = nv; self.f1a3 = non; } _ => { self.v1067 = nv; self.f1a4 = non; } }
    }
}

fn gain() -> f32 { static G: std::sync::OnceLock<f32> = std::sync::OnceLock::new(); *G.get_or_init(|| std::env::var("CTF_SB_GAIN").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(3000.0)) }

/// Renders the chip between timer ticks as mono (box-filtered down from the chip's 49716 Hz).
pub struct SbVoice { pub sb: Sb, acc_tick: f64, acc_opl: f64, rate: f64, buf: Vec<f32>, hp: (f32, f32) }
impl SbVoice {
    pub fn new(sb: Sb, rate: f64) -> SbVoice { SbVoice { sb, acc_tick: 0.0, acc_opl: 0.0, rate, buf: vec![], hp: (0.0, 0.0) } }
    pub fn next(&mut self) -> i16 {
        self.acc_tick += TICK_HZ / self.rate;
        if self.acc_tick >= 1.0 { self.acc_tick -= 1.0; self.sb.tick(); }
        self.acc_opl += OPL_RATE / self.rate;
        let n = self.acc_opl as usize; self.acc_opl -= n as f64;
        self.buf.resize(n.max(1), 0.0);
        self.sb.opl.generate(&mut self.buf[..n.max(1)]);
        let m: f32 = self.buf.iter().sum::<f32>() / self.buf.len() as f32;
        // 3000: the original through DOSBox Staging with the player's settings (compressor, SB16 filter) is 2.05 times softer than the DOSBox-X reference of 6144 = 4096 x 1.5 (measured on ten effects); the card's output stage is AC coupled: the chip's rectified waveforms must not leave a constant offset
        let y = m - self.hp.0 + 0.995 * self.hp.1; self.hp = (m, y);
        (y * gain()).clamp(-32000.0, 32000.0) as i16
    }
}

