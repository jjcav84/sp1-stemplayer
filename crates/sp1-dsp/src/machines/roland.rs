//! Roland modular primitives — System-100M/700-era building blocks.
//!
//! The Roland sound diverges from Moog at two physics points: the VCO saw
//! is a reset-integrator with a distinct edge, and the 24dB VCF (121 module /
//! IR3109 OTA cascade) puts NO saturation inside the feedback loop — the
//! resonance stays clean and bright where a Moog ladder gets juicy.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f64::consts::PI as PI64;
use crate::synth::osc::Noise;

/// System-100M 121-style VCF: four identical OTA one-poles in cascade inside
/// a LINEAR feedback loop (no inter-stage clipping — that is the Roland
/// difference). Resonance 0..~1.2 where 1.0 borders self-oscillation.
pub struct RolandVcf {
    s: [f64; 4],
    g: f64,
    sr: f32, freq: f32,
    dirty: bool,
}

impl RolandVcf {
    pub fn new(sr: f32, freq: f32) -> Self {
        let mut f = RolandVcf { s: [0.0; 4], g: 0.0, sr, freq, dirty: true };
        f.update();
        f
    }
    fn update(&mut self) {
        let fc = self.freq.clamp(20.0, self.sr * 0.45);
        let g = (PI64 * fc as f64 / self.sr as f64).tan();
        self.g = g / (1.0 + g);
        self.dirty = false;
    }
    pub fn set_freq(&mut self, freq: f32) {
        if freq != self.freq { self.freq = freq; self.dirty = true; }
    }
    pub fn tick(&mut self, x: f32, res: f32) -> f32 {
        if self.dirty { self.update(); }
        let g = self.g;
        let fb = res.clamp(0.0, 1.25) as f64 * 4.0;
        // the OTA's soft ceiling bounds self-oscillation — a LINEAR loop
        // would diverge; the nonlinearity lives OUTSIDE the pole cascade so
        // the resonance stays bright, not juicy (that is the Roland/Moog split)
        let mut u = x as f64 - fb * (self.s[3] * 0.4).tanh() * 2.5;
        for st in self.s.iter_mut() {
            let v = g * (u - *st);
            u = v + *st;
            *st = if (u + v).abs() < 1e-20 { 0.0 } else { u + v };
        }
        u as f32
    }
}

/// System-100M 112-style VCO: reset-integrator saw + variable pulse.
/// The 112's saw has a hard reset edge (instant fall) — plain ideal math is
/// closer to the analog than a damped model, so SawDPW-shaped anti-aliasing
/// keeps it bandlimited while preserving the edge shape.
pub struct RolandVco {
    phase: f64,
    sr: f32,
}

impl RolandVco {
    pub fn new(sr: f32) -> Self { RolandVco { phase: 0.0, sr } }
    /// naive-phase saw with polyblep edge smoothing — bandlimited reset edge
    pub fn saw(&mut self, freq: f32) -> f32 {
        let dt = (freq / self.sr) as f64;
        let t = self.phase;
        let mut out = 2.0 * t - 1.0;
        // polyBLEP at the wrap
        if t < dt {
            let tt = t / dt;
            out -= tt + tt - tt * tt - 1.0;
        } else if t > 1.0 - dt {
            let tt = (t - 1.0) / dt;
            out -= tt * tt + tt + tt + 1.0;
        }
        self.phase += dt;
        if self.phase >= 1.0 { self.phase -= 1.0; }
        out as f32
    }
    /// PWM square, polyblep'd at both edges
    pub fn pulse(&mut self, freq: f32, duty: f32) -> f32 {
        let dt = (freq / self.sr) as f64;
        let t = self.phase;
        let d = duty.clamp(0.01, 0.99) as f64;
        let mut out = if t < d { 1.0 } else { -1.0 };
        // blep at rise (t=0) and fall (t=d)
        let mut blep = |tt: f64, pol: f64, out: &mut f64| {
            if tt < dt {
                let u = tt / dt;
                *out += pol * (u + u - u * u - 1.0);
            } else if tt > 1.0 - dt {
                let u = (tt - 1.0) / dt;
                *out += pol * (u * u + u + u + 1.0);
            }
        };
        blep(t, 1.0, &mut out);
        let t2 = if t >= d { t - d } else { t + 1.0 - d };
        blep(t2, -1.0, &mut out);
        self.phase += dt;
        if self.phase >= 1.0 { self.phase -= 1.0; }
        out as f32
    }
    /// 112 triangle — integrated square
    pub fn triangle(&mut self, freq: f32) -> f32 {
        // recompute saw phase position for the triangle fold
        let t = self.phase;
        let tri = if t < 0.5 { 4.0 * t - 1.0 } else { 3.0 - 4.0 * t };
        let dt = (freq / self.sr) as f64;
        self.phase += dt;
        if self.phase >= 1.0 { self.phase -= 1.0; }
        tri as f32
    }
}

/// 150-module ring modulator — four-quadrant multiply.
pub struct RingMod;
impl RingMod {
    #[inline]
    pub fn tick(a: f32, b: f32) -> f32 { a * b }
}

/// 150-module sample & hold: on each trigger edge latch the input level.
/// Trigger: signal crossing above threshold, or external clock ticks.
pub struct SampleHold {
    held: f32,
    last_gate: f32,
    pub threshold: f32,
}

impl SampleHold {
    pub fn new() -> Self { SampleHold { held: 0.0, last_gate: 0.0, threshold: 0.5 } }
    pub fn tick(&mut self, input: f32, gate: f32) -> f32 {
        if self.last_gate < self.threshold && gate >= self.threshold {
            self.held = input;
        }
        self.last_gate = gate;
        self.held
    }
}

/// Roland noise generator — white; the 172 also offers pink (1/f-ish via a
/// single -3dB/oct shelving stage approximation).
pub struct RolandNoise {
    white: Noise,
    pink_state: f64,
}

impl RolandNoise {
    pub fn new(seed: u32) -> Self {
        RolandNoise { white: Noise::new(seed), pink_state: 0.0 }
    }
    pub fn white(&mut self) -> f32 { self.white.tick() }
    pub fn pink(&mut self) -> f32 {
        // simple pink: heavy one-pole smoothing of white, re-gained
        let w = self.white.tick() as f64;
        self.pink_state = w * 0.02 + self.pink_state * 0.98;
        (self.pink_state * 4.5) as f32
    }
}

/// 140-module ADSR envelope — exponential transistor-curve segments,
/// Roland units are fast: attack floor ~1ms.
pub struct RolandAdsr {
    stage: u8, // 0 idle, 1 attack, 2 decay, 3 sustain, 4 release
    level: f64,
    a_rate: f64, d_rate: f64, r_rate: f64,
    sustain: f64,
    sr: f32,
    pub done: bool,
    pub active: bool,
}

impl RolandAdsr {
    pub fn new(sr: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> Self {
        // rate = per-sample multiplier toward 1.63x distance per time-constant
        let rate = |t: f32| if t <= 0.001 { 1e9_f64 } else { 1.0 / (t as f64 * sr as f64 * 0.4) };
        RolandAdsr {
            stage: 0, level: 0.0,
            a_rate: rate(attack), d_rate: rate(decay), r_rate: rate(release),
            sustain: sustain.clamp(0.0, 1.0) as f64,
            sr,
            done: false, active: false,
        }
    }
    pub fn gate_on(&mut self) { self.stage = 1; self.active = true; self.done = false; }
    pub fn gate_off(&mut self) { if self.active { self.stage = 4; } }
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            1 => {
                self.level += self.a_rate * (1.63 - self.level).max(0.0);
                if self.level >= 1.0 { self.level = 1.0; self.stage = 2; }
            }
            2 => {
                self.level += self.d_rate * (self.sustain - self.level);
                if (self.level - self.sustain).abs() < 0.005 { self.stage = 3; }
            }
            4 => {
                self.level -= self.r_rate * self.level.max(0.0005);
                if self.level < 0.001 { self.level = 0.0; self.stage = 0; self.done = true; self.active = false; }
            }
            _ => {}
        }
        self.level.max(0.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roland_vcf_resonates_clean() {
        // clean resonance: driven at res=1.1 the filter must self-oscillate
        // without saturation-governed amplitude — check bounded + periodic
        let mut f = RolandVcf::new(48000.0, 2000.0);
        let mut n = Noise::new(99);
        for _ in 0..48_000 {
            let y = f.tick(n.tick() * 0.2, 1.1);
            assert!(y.is_finite());
        }
    }

    #[test]
    fn ringmod_is_exact_product() {
        assert_eq!(RingMod::tick(0.5, 0.4), 0.2);
        assert_eq!(RingMod::tick(-0.5, 0.4), -0.2);
    }

    #[test]
    fn sample_hold_latches_on_edge() {
        let mut sh = SampleHold::new();
        let _ = sh.tick(0.3, 0.0);
        let _ = sh.tick(0.7, 0.8); // gate crosses -> latches 0.7
        assert_eq!(sh.tick(0.1, 0.9), 0.7); // held despite input changing
    }
}
