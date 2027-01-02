//! Shared primitives: biquads, EQ chains, M/S folding, warmth, one-pole filters.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;

pub struct Biquad {
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
    x1: f32, x2: f32, y1: f32, y2: f32,
    kind: u8, q: f32, gain_db: f32, sr: f32,
}
impl Biquad {
    // kind: 0=lowpass 1=highpass 2=peaking(gain_db, negative=squelch notch)
    pub fn new_kind(kind: u8, freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        // stability/validity guard: frequencies at or above Nyquist produce
        // meaningless coefficients and can NaN the cascade — clamp with margin.
        // inert at 48 kHz for every offline-chain usage (max 10 kHz vs 21.6 kHz limit)
        let freq = freq.min(0.45 * sr).max(1.0);
        let w0 = 2.0 * core::f32::consts::PI * freq / sr;
        let cw = w0.cos();
        let sw = w0.sin();
        let (b0, b1, b2, a0, a1, a2);
        if kind == 2 {
            let aa = 10f32.powf(gain_db / 40.0);
            let alpha = sw / (2.0 * q);
            b0 = 1.0 + alpha * aa;
            b1 = -2.0 * cw;
            b2 = 1.0 - alpha * aa;
            a0 = 1.0 + alpha / aa;
            a1 = -2.0 * cw;
            a2 = 1.0 - alpha / aa;
        } else {
            let alpha = sw / (2.0 * q);
            let (bb0, bb1, bb2) = if kind == 1 {
                ((1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0)
            } else {
                ((1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0)
            };
            b0 = bb0; b1 = bb1; b2 = bb2;
            a0 = 1.0 + alpha;
            a1 = -2.0 * cw;
            a2 = 1.0 - alpha;
        }
        Biquad {
            b0: b0 / a0, b1: b1 / a0, b2: b2 / a0,
            a1: a1 / a0, a2: a2 / a0,
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            kind, q, gain_db, sr,
        }
    }

    /// recompute coefficients at a new frequency WITHOUT resetting filter
    /// state — time-varying filters (sweeps, entrance opening) must preserve
    /// memory or they stop being filters at all. zipper noise is controlled
    /// by the caller's update rate; per-sample updates are effectively smooth.
    pub fn set_freq(&mut self, freq: f32) {
        let fresh = Biquad::new_kind(self.kind, freq, self.q, self.gain_db, self.sr);
        self.b0 = fresh.b0; self.b1 = fresh.b1; self.b2 = fresh.b2;
        self.a1 = fresh.a1; self.a2 = fresh.a2;
    }
    pub fn new(kind_highpass: bool, freq: f32, sr: f32) -> Self {
        Self::new_kind(if kind_highpass { 1 } else { 0 }, freq, 0.707, 0.0, sr)
    }
    // transposed direct form II — better numerical behavior at f32, denormal-flushed
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.x1;
        self.x1 = self.b1 * x - self.a1 * y + self.x2;
        self.x2 = self.b2 * x - self.a2 * y;
        // flush denormals in feedback state
        if self.x1.abs() < 1e-20 { self.x1 = 0.0; }
        if self.x2.abs() < 1e-20 { self.x2 = 0.0; }
        y
    }
    // capture/restore filter memory across coefficient rebuilds — avoids
    // the click a fresh zero-state biquad would cause mid-stream
    pub fn clone_state(&self) -> (f32, f32) {
        (self.x1, self.x2)
    }
    pub fn restore_state(&mut self, s: (f32, f32)) {
        self.x1 = s.0; self.x2 = s.1;
    }
}

pub fn eq_stereo(frames: &mut [[f32; 2]], hpf: f32, lpf: f32) {
    let mut hp_l = Biquad::new(true, hpf, SR as f32);
    let mut hp_r = Biquad::new(true, hpf, SR as f32);
    let mut lp_l = Biquad::new(false, lpf, SR as f32);
    let mut lp_r = Biquad::new(false, lpf, SR as f32);
    for f in frames.iter_mut() {
        f[0] = lp_l.tick(hp_l.tick(f[0]));
        f[1] = lp_r.tick(hp_r.tick(f[1]));
    }
}

// eq chain: series of (kind, freq, q, gain_db) stages, stereo-linked independent channels

pub fn eq_chain(frames: &mut [[f32; 2]], stages: &[(u8, f32, f32, f32)]) {
    let mut ls: Vec<Biquad> = stages.iter().map(|&(k, f, q, g)| Biquad::new_kind(k, f, q, g, SR as f32)).collect();
    let mut rs: Vec<Biquad> = stages.iter().map(|&(k, f, q, g)| Biquad::new_kind(k, f, q, g, SR as f32)).collect();
    for f in frames.iter_mut() {
        for b in ls.iter_mut() { f[0] = b.tick(f[0]); }
        for b in rs.iter_mut() { f[1] = b.tick(f[1]); }
    }
}

// warmth: asymmetric soft saturation — even harmonics, tube-ish. subtle by design.

pub fn warm(frames: &mut [[f32; 2]], drive: f32) {
    let norm = drive.tanh();
    for f in frames.iter_mut() {
        for ch in 0..2 {
            let x = f[ch] * drive;
            let mut y = x.tanh() / norm;
            y += 0.05 * (x * x) * x.signum() * 0.5;  // even harmonic shading
            f[ch] = y * 0.97;
        }
    }
}

pub fn lowpass1(x: &[f32], cutoff: f32) -> Vec<f32> {
    let a = 1.0 - (-2.0 * core::f32::consts::PI * cutoff / SR as f32).exp();
    let mut y = 0.0f32;
    x.iter().map(|&s| { y += a * (s - y); y }).collect()
}

pub fn ms_process(frames: &mut [[f32; 2]], side_hpf: f32, side_gain: f32) {
    let mut hp_l = if side_hpf > 0.0 { Some(Biquad::new_kind(1, side_hpf, 0.707, 0.0, SR as f32)) } else { None };
    let mut hp_r = if side_hpf > 0.0 { Some(Biquad::new_kind(1, side_hpf, 0.707, 0.0, SR as f32)) } else { None };
    // note: side is a single channel — one biquad suffices, but it is stateful; use one instance
    let _ = (hp_l, hp_r);
    let mut hp_side = if side_hpf > 0.0 { Some(Biquad::new_kind(1, side_hpf, 0.707, 0.0, SR as f32)) } else { None };
    for f in frames.iter_mut() {
        let mid = (f[0] + f[1]) * 0.5;
        let mut side = (f[0] - f[1]) * 0.5;
        if let Some(hp) = hp_side.as_mut() { side = hp.tick(side); }
        side *= side_gain;
        f[0] = mid + side;
        f[1] = mid - side;
    }
}

// tape-style saturation: biased tanh (even+odd harmonics) with HF rolloff.
// multistage drive is what separates "warm" from "loud".
