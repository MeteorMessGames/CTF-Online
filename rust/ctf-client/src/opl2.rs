// SPDX-License-Identifier: LGPL-2.1-or-later
//! YM3812 (OPL2) FM synthesizer: a reduced Rust version (OPL2 only, mono) of the Nuked OPL3 emulator.
//!
//! Nuked OPL3: Copyright (C) 2013-2020 Nuke.YKT, <https://github.com/nukeykt/Nuked-OPL3>.
//! Changes: Copyright (C) 2026 MeteorMessGames. December 2026: rewritten in Rust, OPL3 parts and rhythm mode left out, sine and exponent
//! tables computed at start.
//!
//! This file is free software: you can redistribute it and/or modify it under the terms of the GNU Lesser General Public License as
//! published by the Free Software Foundation, either version 2.1 of the License, or (at your option) any later version. It comes WITHOUT
//! ANY WARRANTY. The rest of this program has its own licence.
//!
//! Its output is compared sample by sample with a recording of DOSBox-X's Nuked emulation (`tools/opl/`, test `opl_reference`).

pub const RATE: f64 = 49716.0;
const KOP1: [usize; 9] = [0, 1, 2, 8, 9, 10, 16, 17, 18];
const MT: [u32; 16] = [1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 20, 24, 24, 30, 30];
const KSL_ROM: [i32; 16] = [0, 32, 40, 45, 48, 51, 53, 55, 56, 58, 59, 60, 61, 62, 63, 64];
const KSL_SHIFT: [i32; 4] = [8, 1, 2, 0];
const EG_INCSTEP: [[u8; 4]; 4] = [[0, 0, 0, 0], [1, 0, 0, 0], [1, 0, 1, 0], [1, 1, 1, 0]];
/// Slot index (0..17) of register offset 0x00..0x15 within a group of 8 (-1 = none).
const AD_SLOT: [i8; 32] = [0, 1, 2, 3, 4, 5, -1, -1, 6, 7, 8, 9, 10, 11, -1, -1, 12, 13, 14, 15, 16, 17, -1, -1, -1, -1, -1, -1, -1, -1, -1, -1];
/// Channel -> its modulator slot (carrier = +3).
const CH_SLOT: [usize; 9] = [0, 1, 2, 6, 7, 8, 12, 13, 14];

#[derive(Clone, Copy, PartialEq)]
enum Gen { Attack, Decay, Sustain, Release }

#[derive(Clone)]
struct Slot {
    out: i16, fbmod: i16, prout: i16,
    eg_rout: u16, eg_out: u16, eg_gen: Gen, eg_ksl: u8,
    pg_phase: u32, pg_phase_out: u16, pg_reset: bool,
    key: bool, am: bool, vib: bool, ksr: bool, egt: bool, mult: u8, ksl: u8, tl: u8, ar: u8, dr: u8, sl: u8, rr: u8, wf: u8,
    ch: usize, is_carrier: bool,
}
#[derive(Clone, Default)]
struct Chan { fnum: u16, block: u8, fb: u8, con: bool, ksv: u8 }

#[derive(Clone)]
pub struct Opl2 {
    exp_rom: [u16; 256], logsin: [u16; 256],
    slot: [Slot; 18], chan: [Chan; 9],
    timer: u64, eg_timer: u64, eg_timerrem: bool, eg_state: u8, eg_add: u8,
    tremolopos: u16, tremolo: u8, tremoloshift: u8, vibpos: u8, vibshift: u8,
    nts: bool,
    wr_queue: Vec<(u64, u8, u8)>, wr_last: u64, sample_cnt: u64,
}

impl Opl2 {
    pub fn new() -> Opl2 {
        let mut logsin = [0u16; 256]; let mut exp_rom = [0u16; 256];
        for i in 0..256 {
            logsin[i] = (-(((i as f64 + 0.5) * std::f64::consts::PI / 512.0).sin()).log2() * 256.0).round() as u16;
            exp_rom[i] = ((2f64.powf((255 - i) as f64 / 256.0)) * 1024.0).round() as u16;
        }
        let s = |n: usize| Slot { out: 0, fbmod: 0, prout: 0, eg_rout: 0x1ff, eg_out: 0x1ff, eg_gen: Gen::Release, eg_ksl: 0, pg_phase: 0, pg_phase_out: 0, pg_reset: false, key: false, am: false, vib: false, ksr: false, egt: false, mult: 0, ksl: 0, tl: 0, ar: 0, dr: 0, sl: 0, rr: 0, wf: 0, ch: 0, is_carrier: n >= 0 };
        let mut slot: [Slot; 18] = std::array::from_fn(|_| s(0));
        for c in 0..9 { slot[CH_SLOT[c]].ch = c; slot[CH_SLOT[c] + 3].ch = c; slot[CH_SLOT[c] + 3].is_carrier = true; slot[CH_SLOT[c]].is_carrier = false; }
        Opl2 { exp_rom, logsin, slot, chan: Default::default(), timer: 0, eg_timer: 0, eg_timerrem: false, eg_state: 0, eg_add: 0, tremolopos: 0, tremolo: 0, tremoloshift: 4, vibpos: 0, vibshift: 1, nts: false, wr_queue: vec![], wr_last: 0, sample_cnt: 0 }
    }

    /// Register write, queued like the reference does: at least two samples after the previous write.
    pub fn write(&mut self, reg: usize, v: i32) {
        let t1 = (self.wr_last + 2).max(self.sample_cnt);
        self.wr_queue.push((t1, (reg & 0x1ff) as u8, v as u8));
        self.wr_last = t1;
    }
    /// Immediate write (for tests that set a state).
    pub fn write_now(&mut self, reg: usize, v: i32) { self.apply(reg as u8, v as u8); }

    fn apply(&mut self, reg: u8, v: u8) {
        let hi = reg & 0xe0;
        match reg {
            0x08 => { self.nts = v & 0x40 != 0; }
            0xbd => { self.tremoloshift = (((v >> 7) ^ 1) << 1) + 2; self.vibshift = ((v >> 6) & 1) ^ 1; }
            _ => {}
        }
        if matches!(hi, 0x20 | 0x40 | 0x60 | 0x80 | 0xe0) && reg < 0xf6 {
            let off = (reg & 0x1f) as usize;
            let sl = AD_SLOT[off];
            if sl < 0 { return; }
            let s = &mut self.slot[sl as usize];
            match hi {
                0x20 => { s.am = v & 0x80 != 0; s.vib = v & 0x40 != 0; s.egt = v & 0x20 != 0; s.ksr = v & 0x10 != 0; s.mult = v & 0xf; }
                0x40 => { s.ksl = v >> 6; s.tl = v & 0x3f; self.update_ksl(sl as usize); }
                0x60 => { s.ar = v >> 4; s.dr = v & 0xf; }
                0x80 => { s.sl = v >> 4; if s.sl == 0xf { s.sl = 0x1f; } s.rr = v & 0xf; }
                _ => { s.wf = v & 3; }
            }
            return;
        }
        if (0xa0..=0xa8).contains(&reg) { let c = (reg - 0xa0) as usize; self.chan[c].fnum = (self.chan[c].fnum & 0x300) | v as u16; self.update_chan(c); return; }
        if (0xb0..=0xb8).contains(&reg) {
            let c = (reg - 0xb0) as usize;
            self.chan[c].fnum = (self.chan[c].fnum & 0xff) | ((v as u16 & 3) << 8); self.chan[c].block = (v >> 2) & 7;
            self.update_chan(c);
            let on = v & 0x20 != 0;
            self.slot[CH_SLOT[c]].key = on; self.slot[CH_SLOT[c] + 3].key = on;
            return;
        }
        if (0xc0..=0xc8).contains(&reg) { let c = (reg - 0xc0) as usize; self.chan[c].fb = (v & 0xe) >> 1; self.chan[c].con = v & 1 != 0; }
    }
    fn update_chan(&mut self, c: usize) {
        let ch = &mut self.chan[c];
        ch.ksv = (ch.block << 1) | (((ch.fnum >> (9 - self.nts as u16)) & 1) as u8);
        self.update_ksl(CH_SLOT[c]); self.update_ksl(CH_SLOT[c] + 3);
    }
    fn update_ksl(&mut self, sl: usize) {
        let ch = &self.chan[self.slot[sl].ch];
        let ksl = (KSL_ROM[(ch.fnum >> 6) as usize] << 2) - ((8 - ch.block as i32) << 5);
        self.slot[sl].eg_ksl = ksl.max(0) as u8;
    }

    fn calc_exp(&self, level: u32) -> i32 { let l = level.min(0x1fff); ((self.exp_rom[(l & 0xff) as usize] as i32) << 1) >> (l >> 8) }
    fn wave(&self, wf: u8, phase: i32, env: u32) -> i16 {
        let ph = (phase & 0x3ff) as usize;
        let ls = |p: usize| if p & 0x100 != 0 { self.logsin[(p & 0xff) ^ 0xff] as u32 } else { self.logsin[p & 0xff] as u32 };
        let (out, neg) = match wf {
            0 => (ls(ph), ph & 0x200 != 0),
            1 => (if ph & 0x200 != 0 { 0x1000 } else { ls(ph) }, false),
            2 => (ls(ph), false),
            _ => (if ph & 0x100 != 0 { 0x1000 } else { self.logsin[ph & 0xff] as u32 }, false),
        };
        let v = self.calc_exp(out + (env << 3));
        (if neg { !v } else { v }) as i16
    }

    fn envelope(&mut self, i: usize) {
        let (eg_add, eg_state, timer) = (self.eg_add, self.eg_state, self.timer);
        let trem = if self.slot[i].am { self.tremolo as u32 } else { 0 };
        let ksv = self.chan[self.slot[i].ch].ksv;
        let s = &mut self.slot[i];
        s.eg_out = (s.eg_rout as u32 + ((s.tl as u32) << 2) + ((s.eg_ksl as u32) >> KSL_SHIFT[s.ksl as usize]) + trem) as u16;
        let mut reset = false; let mut reg_rate = 0u8;
        if s.key && s.eg_gen == Gen::Release { reset = true; reg_rate = s.ar; }
        else { match s.eg_gen { Gen::Attack => reg_rate = s.ar, Gen::Decay => reg_rate = s.dr, Gen::Sustain => { if !s.egt { reg_rate = s.rr; } } Gen::Release => reg_rate = s.rr } }
        s.pg_reset = reset;
        let ks = ksv >> ((s.ksr as u8 ^ 1) << 1);
        let nonzero = reg_rate != 0;
        let rate = ks as u32 + ((reg_rate as u32) << 2);
        let mut rate_hi = (rate >> 2) as u8; let rate_lo = (rate & 3) as usize;
        if rate_hi & 0x10 != 0 { rate_hi = 0x0f; }
        let eg_shift = rate_hi + eg_add;
        let mut shift = 0u8;
        if nonzero {
            if rate_hi < 12 {
                if eg_state != 0 { match eg_shift { 12 => shift = 1, 13 => shift = ((rate_lo >> 1) & 1) as u8, 14 => shift = (rate_lo & 1) as u8, _ => {} } }
            } else {
                { let inc = EG_INCSTEP[rate_lo][((timer >> 1) & 3) as usize]; shift = if inc == 9 { 0 } else { (rate_hi & 3) + inc }; }
                if shift & 4 != 0 { shift = 3; }
                if shift == 0 { shift = eg_state; }
            }
        }
        let mut eg_rout = s.eg_rout; let mut eg_inc = 0i32;
        let eg_off = (s.eg_rout & 0x1f8) == 0x1f8;
        if reset && rate_hi == 0x0f { eg_rout = 0; }
        if s.eg_gen != Gen::Attack && !reset && eg_off { eg_rout = 0x1ff; }
        match s.eg_gen {
            Gen::Attack => { if s.eg_rout == 0 { s.eg_gen = Gen::Decay; } else if s.key && shift > 0 && rate_hi != 0x0f { eg_inc = ((!(s.eg_rout as i32)) << shift) >> 4; } }
            Gen::Decay => { if (s.eg_rout >> 4) == s.sl as u16 { s.eg_gen = Gen::Sustain; } else if !eg_off && !reset && shift > 0 { eg_inc = 1 << (shift - 1); } }
            Gen::Sustain | Gen::Release => { if !eg_off && !reset && shift > 0 { eg_inc = 1 << (shift - 1); } }
        }
        s.eg_rout = ((eg_rout as i32 + eg_inc) & 0x1ff) as u16;
        if reset { s.eg_gen = Gen::Attack; }
        if !s.key { s.eg_gen = Gen::Release; }
    }

    fn phase_gen(&mut self, i: usize) {
        let ch = self.chan[self.slot[i].ch].clone();
        let (vibpos, vibshift) = (self.vibpos, self.vibshift);
        let s = &mut self.slot[i];
        let mut f_num = ch.fnum as i32;
        if s.vib {
            let mut range = ((f_num >> 7) & 7) as i32;
            if vibpos & 3 == 0 { range = 0; } else if vibpos & 1 != 0 { range >>= 1; }
            range >>= vibshift;
            if vibpos & 4 != 0 { range = -range; }
            f_num += range;
        }
        let basefreq = ((f_num as u32) << ch.block) >> 1;
        let phase = (s.pg_phase >> 9) as u16;
        if s.pg_reset { s.pg_phase = 0; }
        s.pg_phase = s.pg_phase.wrapping_add((basefreq * MT[s.mult as usize]) >> 1);
        s.pg_phase_out = phase;
    }

    fn process(&mut self, i: usize) {
        // feedback
        let fb = self.chan[self.slot[i].ch].fb;
        let con = self.chan[self.slot[i].ch].con;
        {
            let s = &mut self.slot[i];
            s.fbmod = if fb != 0 { ((s.prout as i32 + s.out as i32) >> (9 - fb)) as i16 } else { 0 };
            s.prout = s.out;
        }
        self.envelope(i); self.phase_gen(i);
        let modv: i32 = if !self.slot[i].is_carrier { self.slot[i].fbmod as i32 } else if con { 0 } else { self.slot[i - 3].out as i32 };
        let s = &self.slot[i];
        let out = self.wave(s.wf, s.pg_phase_out as i32 + modv, s.eg_out as u32);
        self.slot[i].out = out;
    }

    fn mix(&self) -> i32 {
        let mut acc = 0i32;
        for c in 0..9 {
            let m = &self.slot[CH_SLOT[c]]; let k = &self.slot[CH_SLOT[c] + 3];
            acc += k.out as i32 + if self.chan[c].con { m.out as i32 } else { 0 };
        }
        acc
    }

    /// One output sample (the reference's pipeline: channels 6..8's carriers lag one sample).
    pub fn sample(&mut self) -> i16 {
        for i in 0..15 { self.process(i); }
        let mixed = self.mix();
        for i in 15..18 { self.process(i); }
        // global counters
        if self.timer & 0x3f == 0x3d { self.tremolopos = (self.tremolopos + 1) % 210; }
        self.tremolo = if self.tremolopos < 105 { (self.tremolopos >> self.tremoloshift) as u8 } else { ((210 - self.tremolopos) >> self.tremoloshift) as u8 };
        if self.timer & 0x3ff == 0x3fd { self.vibpos = (self.vibpos + 1) & 7; }
        self.timer += 1;
        self.eg_add = 0;
        if self.eg_timer != 0 {
            let mut sh = 0; while sh < 36 && (self.eg_timer >> sh) & 1 == 0 { sh += 1; }
            self.eg_add = if sh > 12 { 0 } else { sh as u8 + 1 };
        }
        if self.eg_timerrem || self.eg_state != 0 {
            if self.eg_timer == 0xf_ffff_ffff { self.eg_timer = 0; self.eg_timerrem = true; } else { self.eg_timer += 1; self.eg_timerrem = false; }
        }
        self.eg_state ^= 1;
        // delayed register writes
        while let Some(&(t, r, v)) = self.wr_queue.first() { if t <= self.sample_cnt { self.wr_queue.remove(0); self.apply(r, v); } else { break; } }
        self.sample_cnt += 1;
        mixed.clamp(-32768, 32767) as i16
    }

    pub fn generate(&mut self, out: &mut [f32]) { for o in out.iter_mut() { *o = self.sample() as f32 / 4096.0; } }

    pub fn clone_chip(&self) -> Opl2 { self.clone() }

    /// Set the free-running counters (for aligning with a recording whose chip had been running for `n` samples).
    pub fn set_phase(&mut self, n: u64) { self.timer = n; self.eg_state = (n & 1) as u8; self.eg_timer = n >> 1; self.sample_cnt = n; self.wr_last = n; self.tremolopos = (((n + 2) >> 6) % 210) as u16; self.vibpos = (((n + 2) >> 10) & 7) as u8; self.eg_timerrem = false;
        self.tremolo = if self.tremolopos < 105 { (self.tremolopos >> self.tremoloshift) as u8 } else { ((210 - self.tremolopos) >> self.tremoloshift) as u8 };
        let prev = n.saturating_sub(1) >> 1; self.eg_add = 0;
        if n > 0 && prev != 0 { let mut sh = 0; while sh < 36 && (prev >> sh) & 1 == 0 { sh += 1; } self.eg_add = if sh > 12 { 0 } else { sh as u8 + 1 }; } }
    /// Like `set_phase` but keeps the write queue clock relative (used when the counters are re-aligned mid-run).
    pub fn set_counters(&mut self, n: u64) { let d = self.sample_cnt as i64 - self.wr_last as i64; self.set_phase(n); self.wr_last = (self.sample_cnt as i64 - d).max(0) as u64; }

    /// Register offset of channel `c`'s modulator (the carrier is +3).
    pub fn mod_off(c: usize) -> usize { KOP1[c] }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tables_match_the_chip_rom() {
        let o = Opl2::new();
        assert_eq!(&o.logsin[..4], &[0x859, 0x6c3, 0x607, 0x58b]);
        assert_eq!(o.logsin[255], 0);
        assert_eq!((o.exp_rom[0], o.exp_rom[255]), (0x7fa, 0x400));
    }
    #[test]
    fn counters_free_run_like_set_phase() {
        for &n in &[0u64, 1, 2, 5, 63, 64, 1023, 1024, 4097, 70000] {
            let mut a = Opl2::new(); a.set_phase(n);
            let mut b = Opl2::new();
            for _ in 0..n.min(3000) { b.sample(); }
            if n > 3000 { b.set_phase(n - 2000); for _ in 0..2000 { b.sample(); } }
            for k in 0..40u64 { a.sample(); b.sample();
                assert_eq!((a.timer, a.eg_timer, a.eg_state, a.eg_add, a.tremolopos, a.tremolo, a.vibpos), (b.timer, b.eg_timer, b.eg_state, b.eg_add, b.tremolopos, b.tremolo, b.vibpos), "n={n} k={k}");
            }
        }
    }
}

/// Reference comparison against a DOSBox-X (Nuked) recording made by `tools/opl/` (set CTF_OPL_DIR to the folder with
/// `ref_nuked.wav` and `tests.txt`). Skipped without it. The recording passed through the mixer's gain (1.5) and a DC blocker
/// (y = x - x' + 0.99998 y'), floored to 16 bit; the model below reproduces that so chip output can be compared sample by sample.
#[cfg(test)]
mod reference {
    use super::*;
    struct Test { name: String, blocks: Vec<(u32, Vec<(u8, u8)>)> }
    fn load(dir: &str) -> (Vec<i16>, Vec<Test>) {
        let w = std::fs::read(format!("{dir}/ref_nuked.wav")).unwrap();
        let mut p = 12; let mut data = &w[0..0];
        while p + 8 <= w.len() { let id = &w[p..p + 4]; let n = u32::from_le_bytes(w[p + 4..p + 8].try_into().unwrap()) as usize; if id == b"data" { data = &w[p + 8..(p + 8 + n).min(w.len())]; break; } p += 8 + n; }
        let l: Vec<i16> = data.chunks_exact(4).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        let mut tests: Vec<Test> = vec![];
        for line in std::fs::read_to_string(format!("{dir}/tests.txt")).unwrap().lines() {
            if let Some(n) = line.strip_prefix("T ") { tests.push(Test { name: n.to_string(), blocks: vec![] }); }
            else if let Some(b) = line.strip_prefix("B ") {
                let mut it = b.split_whitespace(); let wait: u32 = it.next().unwrap().parse().unwrap();
                let w = it.map(|x| { let (r, v) = x.split_once(':').unwrap(); (r.parse().unwrap(), v.parse().unwrap()) }).collect();
                tests.last_mut().unwrap().blocks.push((wait, w));
            }
        }
        (l, tests)
    }
    /// Compares chip output with the recording without accumulating filter state: the mixer applies gain 1.5 and
    /// y[n] = x[n] - x[n-1] + 0.99998 y[n-1] (floored), so c[n] - 0.99998 c[n-1] must equal 1.5 (s[n] - s[n-1]) within the floor error (< 1).
    #[derive(Clone)]
    struct Rig { chip: Opl2, prev: i32, pos: usize, bad: usize, n: usize }
    impl Rig {
        fn step(&mut self, cap: &[i16]) -> bool { self.dev(cap).abs() < 1.0001 }
        fn dev(&mut self, cap: &[i16]) -> f64 {
            let s = self.chip.sample() as i32;
            let c = cap.get(self.pos).copied().unwrap_or(0) as f64;
            let cp = if self.pos > 0 { cap[self.pos - 1] as f64 } else { 0.0 };
            self.pos += 1;
            let dev = (c - 0.99998 * cp) - 1.5 * (s - self.prev) as f64; self.prev = s;
            dev
        }
    }
    const TICK: f64 = 49716.0 / 18.2065;

    #[test]
    fn opl_reference() {
        let Ok(dir) = std::env::var("CTF_OPL_DIR") else { return };
        let (cap, tests) = load(&dir);
        let only: Option<usize> = std::env::var("CTF_OPL_TESTS").ok().and_then(|v| v.parse().ok());
        let first = cap.iter().position(|&x| x != 0).unwrap();
        eprintln!("{} samples, {} tests, first sound at {first}", cap.len(), tests.len());
        let mut rig = Rig { chip: Opl2::new(), prev: 0, pos: 0, bad: 0, n: 0 };
        // DOS waits are whole PIT ticks measured from a tick boundary, so every burst lands on a predictable sample (+ a few for the writes).
        let tick = 49716.0 * 65536.0 / 1193181.8182;
        let mut cands: Option<Vec<u64>> = None;
        let mut t_first: Option<f64> = None;
        let (mut last_t, mut last_wait) = (0usize, 0u32);
        let (mut tot_bad, mut tot_n) = (0usize, 0usize);
        for (ti, t) in tests.iter().enumerate() {
            if let Some(o) = only { if ti > o { break; } }
            let mut report = format!("{:14}", t.name);
            for (bi, (wait, writes)) in t.blocks.iter().enumerate() {
                if writes.is_empty() { report += " (wait)"; continue; }
                let audible_first = t_first.is_none() && bi == 0;
                if audible_first { t_first = Some(first as f64 - 34.0); }
                // the burst shows up where the recording departs from the running chip (beyond the tiny tail blips)
                let kill = bi == 2;
                // DOS waits are whole PIT ticks, so each burst follows the previous one by a fixed number of samples
                // (the on-block's 16 slow writes shift the key-on ~1150 samples after the first write: observed constants)
                let base_t = last_t as f64 + last_wait as f64 * tick;
                let (lo, hi) = if audible_first { (first.saturating_sub(120), first.saturating_sub(10)) } else {
                    let (c, w) = match bi { 0 => (base_t + 31.0, 320.0), 1 => (base_t - if ti == 0 { 1151.0 } else { 72.0 }, 320.0), _ => (base_t + 41.0, 450.0) };
                    (((c - w).max(rig.pos as f64)) as usize, (c + w) as usize)
                };
                let pred = (lo + hi) as f64 / 2.0;
                while rig.pos < lo { let ok = rig.step(&cap); rig.n += 1; if !ok { rig.bad += 1; } }
                // search the burst time and chip counter phase: score = exact prefix length over the next 2500 samples
                let mut best = (0usize, lo, 0u64);
                let mut base = rig.clone();
                let search_noff = false;
                if cands.is_none() && ti == 0 && bi == 1 { cands = Some(match std::env::var("CTF_OPL_PH").ok().and_then(|v| v.parse::<u64>().ok()) { Some(p) => vec![p], None => vec![660347] }); }
                let all: Vec<u64> = cands.clone().unwrap_or_else(|| vec![0]);
                let mut narrow = !search_noff && all.len() > 1;
                let mut per: std::collections::HashMap<u64, usize> = Default::default();
                let mut per_t: std::collections::HashMap<u64, usize> = Default::default();
                loop {
                let list: Vec<u64> = if narrow { vec![all[0]] } else { all.clone() };
                let mut tcur = lo;
                while tcur <= hi {
                    for &no in &list {
                        let mut r = base.clone();
                        if cands.is_some() { let abs = r.pos as u64 + no; r.chip.set_counters(abs); }
                        for &(rg, v) in writes { r.chip.write(rg as usize, v as i32); }
                        let mut run = 0usize;
                        let mut miss = 0; for _ in 0..(if kill { 7500 } else { 2500 }) { if r.step(&cap) { run += 1; } else { miss += 1; if miss > (if kill { 0 } else { 12 }) { break; } } }
                        let e = per.entry(no).or_insert(0); if run > *e { *e = run; per_t.insert(no, tcur); }
                        if run > best.0 { best = (run, tcur, no); }
                    }
                    let ok = base.step(&cap); let _ = ok; tcur += 1;
                }
                if narrow && best.0 < 1500 && !kill { narrow = false; best = (0usize, lo, 0u64); continue; }
                break;
                }
                if narrow && !kill {
                    // time found with the first phase; now test every other phase at that time
                    let mut r0 = rig.clone(); while r0.pos < best.1 { r0.step(&cap); }
                    for &no in &all {
                        let mut r = r0.clone(); r.chip.set_counters(r.pos as u64 + no);
                        for &(rg, v) in writes { r.chip.write(rg as usize, v as i32); }
                        let mut run = 0usize; let mut miss = 0;
                        for _ in 0..2500 { if r.step(&cap) { run += 1; } else { miss += 1; if miss > 12 { break; } } }
                        per.insert(no, run); per_t.insert(no, best.1);
                    }
                }
                if cands.is_some() && best.0 >= 1500 && !kill {
                    let keep: Vec<u64> = all.iter().copied().filter(|n| per.get(n).copied().unwrap_or(0) >= best.0).collect();
                    if search_noff || keep.len() != all.len() { eprintln!("chip phase candidates: {} left (prefix {}) first {:?}", keep.len(), best.0, &keep[..keep.len().min(6)]); }
                    // one counter phase for the whole run: continue with the first survivor, at its own best time
                    best.2 = keep[0]; best.1 = per_t[&keep[0]];
                    cands = Some(keep);
                }
                // commit: run rig to best.1 then queue writes
                while rig.pos < best.1 { let ok = rig.step(&cap); rig.n += 1; if !ok { rig.bad += 1; } }
                if cands.is_some() { rig.chip.set_counters(rig.pos as u64 + best.2); }
                for &(rg, v) in writes { rig.chip.write(rg as usize, v as i32); }
                if t.name == std::env::var("CTF_OPL_V").unwrap_or_default() {
                    let mut r = rig.clone(); let mut out = String::new(); let st = r.pos; let mut shown = 0;
                    for _ in 0..(tick as usize * 8) { let before = r.chip.clone_chip(); let pos = r.pos; if !r.step(&cap) && shown < 3 { let mut b = before; let sv = b.sample(); out += &format!(" [pos+{} cap {} prev {} ours {} prev_ours {}]", pos - st, cap[pos], cap[pos-1], sv, r.prev); shown += 1; } }
                    eprintln!("   [{}] {out}", t.name);
                }
                last_t = if best.0 >= 150 { best.1 } else { pred as usize }; last_wait = *wait;
                report += &format!(" b{bi}@{}({:+}) prefix {:4}", best.1, best.1 as f64 - pred, best.0);
            }
            eprintln!("{report}  (cumulative mismatches {} of {})", rig.bad, rig.n);
            tot_bad = rig.bad; tot_n = rig.n;
        }
        eprintln!("TOTAL mismatches {tot_bad} of {tot_n}");
        assert!(tot_bad < 6000, "{tot_bad} of {tot_n} samples differ from the reference");
    }
}
