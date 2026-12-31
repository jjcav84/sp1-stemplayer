//! Moog modular primitives — the 900-series building blocks.
//! MoogFF (the 904A ladder) lives in synth::filter; here: the 914 Fixed
//! Filter Bank, the 902 VCA/ring-mod, the 911 envelope, noise source.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use core::f64::consts::PI as PI64;
use crate::synth::osc::Noise;

/// The 914 Fixed Filter Bank — 14 bandpass resonators at fixed frequencies.
/// THE signature moog-modular tone-shaper: energy through, everything else
/// carves. Frequencies are the module's actual bands.
pub const MOOG914_BANDS: [f32; 14] = [
    125.0, 175.0, 250.0, 350.0, 500.0, 700.0, 1000.0,
    1400.0, 2000.0, 2800.0, 4000.0, 5600.0, 8000.0, 11000.0,
];

/// A single band of the 914: a two-pole resonator with moderate Q — the
/// module's bands are broad (Q ≈ 4) so adjacent bands overlap and the
/// combined response stays smooth rather than comb-ringing.
struct Band914 {
    y1: f64, y2: f64,
    a0: f64, b1: f64, b2: f64,
}

impl Band914 {
    fn new(sr: f32, freq: f32, q: f32) -> Self {
        let w = 2.0 * PI64 * freq as f64 / sr as f64;
        let r = (-w / (2.0 * q as f64)).exp();
        let (b1, b2) = (2.0 * r * w.cos(), -(r * r));
        Band914 { y1: 0.0, y2: 0.0, a0: (1.0 - r) * (1.0 + r2_norm(r)), b1, b2 }
    }
    fn tick(&mut self, x: f64) -> f64 {
        let y0 = x + self.b1 * self.y1 + self.b2 * self.y2;
        let out = self.a0 * (y0 - self.y2);
        self.y2 = if self.y1.abs() < 1e-20 { 0.0 } else { self.y1 };
        self.y1 = if y0.abs() < 1e-20 { 0.0 } else { y0 };
        out
    }
}
fn r2_norm(r: f64) -> f64 { (1.0 - r * r).max(0.0).sqrt().recip() * 0.5 }

/// The full 914 — input splits into 14 bands, gains shape the carve.
/// The module's actual patch points give two half-banks + low/high shelving;
/// here a single gain per band keeps it honest and minimal.
pub struct Moog914 {
    bands: Vec<Band914>,
    gains: [f32; 14],
}

impl Moog914 {
    pub fn new(sr: f32) -> Self {
        Moog914 {
            bands: MOOG914_BANDS.iter().map(|&f| Band914::new(sr, f, 4.0)).collect(),
            gains: [1.0; 14],
        }
    }
    pub fn set_band(&mut self, i: usize, gain: f32) {
        if i < 14 { self.gains[i] = gain.clamp(0.0, 1.5); }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let mut out = 0.0;
        for (i, b) in self.bands.iter_mut().enumerate() {
            out += b.tick(x as f64) * self.gains[i] as f64;
        }
        out as f32
    }
}

/// 902 VCA — linear control × audio; switched to ring-mod when both inputs
/// are audio-rate. Linear, not exponential: moog VCAs are famously clean.
pub struct MoogVca;
impl MoogVca {
    #[inline]
    pub fn amplify(audio: f32, control: f32) -> f32 { audio * control }
    #[inline]
    pub fn ringmod(a: f32, b: f32) -> f32 { a * b }
}

/// 911 envelope generator — exponential contour, the Moog EG shape:
/// attack snaps hard (RC charge curve), decay/release are true exponential.
pub struct Moog911 {
    stage: u8,
    level: f64,
    attack_k: f64, decay_k: f64, release_k: f64,
    sustain: f64,
    pub done: bool,
}

impl Moog911 {
    pub fn new(sr: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> Self {
        // per-sample multiplier: k = exp(-1/(t*sr)) — true RC curves
        let k = |t: f32| (-1.0 / (t.max(0.0003) * sr) as f64).exp();
        Moog911 {
            stage: 0, level: 0.0,
            attack_k: k(attack.max(0.0003)), decay_k: k(decay), release_k: k(release),
            sustain: sustain.clamp(0.0, 1.0) as f64,
            done: false,
        }
    }
    pub fn gate_on(&mut self) { self.stage = 1; self.done = false; }
    pub fn gate_off(&mut self) { if self.stage > 0 { self.stage = 3; } }
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            1 => {
                // attack charges toward the supply rail (~1.63x range) —
                // asymptotic RC rise that the comparator catches at 1.0
                self.level += (1.63 - self.level) * (1.0 - self.attack_k);
                if self.level >= 1.0 { self.level = 1.0; self.stage = 2; }
            }
            2 => {
                self.level = self.sustain + (self.level - self.sustain) * self.decay_k;
                if (self.level - self.sustain).abs() < 0.002 { self.stage = 0; }
                // stage 0 in a held envelope = sustain hold (level = sustain)
                // gate_off external call moves to release
                if self.stage == 0 { self.stage = 2; } // hold at sustain until gate_off
            }
            3 => {
                self.level *= self.release_k;
                if self.level < 0.001 { self.level = 0.0; self.stage = 0; self.done = true; }
            }
            _ => {}
        }
        self.level as f32
    }
}

/// 923 noise source — white and "slow" (lowpass noise for random CV).
pub struct MoogNoise {
    white: Noise,
    slow_state: f64,
}

impl MoogNoise {
    pub fn new(seed: u32) -> Self { MoogNoise { white: Noise::new(seed), slow_state: 0.0 } }
    pub fn white(&mut self) -> f32 { self.white.tick() }
    /// slow random — the 923's second output, used for vibrato-like wobble
    pub fn slow(&mut self) -> f32 {
        let w = self.white.tick() as f64;
        self.slow_state = w * 0.001 + self.slow_state * 0.999;
        (self.slow_state * 30.0).clamp(-1.0, 1.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filterbank_passes_signal() {
        let mut fb = Moog914::new(48000.0);
        let mut n = Noise::new(1);
        let mut energy = 0.0;
        for _ in 0..96_000 {
            energy += (fb.tick(n.tick()) as f64).powi(2);
        }
        assert!(energy > 1.0, "914 ate the signal");
    }

    #[test]
    fn filterbank_carves() {
        let mut fb = Moog914::new(48000.0);
        for i in 0..14 { fb.set_band(i, 0.0); }
        fb.set_band(6, 1.0); // only the 1kHz band open
        let mut peak = 0.0f32;
        for i in 0..96_000 {
            let t = i as f32 / 48000.0;
            peak = peak.max(fb.tick((2.0 * core::f32::consts::PI * 1000.0 * t).sin() * 0.5));
        }
        assert!(peak > 0.01, "open band silent");
        let mut peak2 = 0.0f32;
        let mut fb2 = Moog914::new(48000.0);
        for i in 0..14 { fb2.set_band(i, 0.0); }
        fb2.set_band(6, 1.0);
        for i in 0..96_000 {
            let t = i as f32 / 48000.0;
            peak2 = peak2.max(fb2.tick((2.0 * core::f32::consts::PI * 40.0 * t).sin() * 0.5));
        }
        assert!(peak2 < peak * 0.3, "40Hz leaking through 1kHz band: {}", peak2);
    }

    #[test]
    fn env_holds_then_releases() {
        let mut e = Moog911::new(48000.0, 0.01, 0.1, 0.7, 0.2);
        e.gate_on();
        for _ in 0..96_000 { e.tick(); }
        assert!((e.tick() - 0.7).abs() < 0.05, "not at sustain");
        e.gate_off();
        // 0.7 -> <0.001 at tau=0.2s is ln(700)*tau*sr ≈ 63k samples
        for _ in 0..96_000 { e.tick(); }
        assert!(e.done, "never released");
    }
}
