//! mic — capsule models by physical behavior, not mythology.
//! Four measurable behaviors: on-axis response, proximity effect
//! (pressure-gradient physics), transient slew rounding, polar pattern.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;

#[derive(Clone, Copy, PartialEq)]
pub enum PolarPattern { Omni, Cardioid, Fig8 }

impl PolarPattern {
    /// pressure-gradient fraction: omni is pure pressure (no proximity),
    /// cardioid is half/half, fig8 is pure gradient
    pub fn gradient_fraction(&self) -> f32 {
        match self { Self::Omni => 0.0, Self::Cardioid => 0.5, Self::Fig8 => 1.0 }
    }
}

/// one-pole lowpass used for slew/damping curves
struct OnePole { a: f32, z: f32 }
impl OnePole {
    fn new(sr: f32, fc: f32) -> Self { Self { a: (-2.0 * PI * fc / sr).exp(), z: 0.0 } }
    fn tick(&mut self, x: f32) -> f32 { self.z = x + self.a * (self.z - x); self.z }
}

/// full RBJ biquad low shelf — dropping the a2/b2 terms makes the shelf
/// unstable at boost values, which is exactly what the first test caught
struct LowShelf { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, x1: f32, x2: f32, y1: f32, y2: f32 }
impl LowShelf {
    fn new(sr: f32, fc: f32, gain_db: f32) -> Self {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * fc / sr;
        let cw = w.cos();
        let alpha = w.sin() / 2.0 * core::f32::consts::SQRT_2;
        let sa = 2.0 * alpha * a.sqrt();
        let b0 = a * ((a + 1.0) - (a - 1.0) * cw + sa);
        let b1 = 2.0 * a * ((a - 1.0) - (a + 1.0) * cw);
        let b2 = a * ((a + 1.0) - (a - 1.0) * cw - sa);
        let a0 = (a + 1.0) + (a - 1.0) * cw + sa;
        let a1 = -2.0 * ((a - 1.0) + (a + 1.0) * cw);
        let a2 = (a + 1.0) + (a - 1.0) * cw - sa;
        Self { b0: b0 / a0, b1: b1 / a0, b2: b2 / a0, a1: a1 / a0, a2: a2 / a0, x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0 }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1; self.x1 = x; self.y2 = self.y1; self.y1 = y; y
    }
}

/// resonance bell for capsule presence peaks
struct Bell { b0: f32, b1: f32, b2: f32, a1: f32, a2: f32, x1: f32, x2: f32, y1: f32, y2: f32 }
impl Bell {
    fn new(sr: f32, fc: f32, gain_db: f32, q: f32) -> Self {
        let a = 10.0f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * fc / sr;
        let alpha = w.sin() / (2.0 * q);
        let cw = w.cos();
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0, b1: (-2.0 * cw) / a0, b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cw) / a0, a2: (1.0 - alpha / a) / a0,
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
        }
    }
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1; self.x1 = x; self.y2 = self.y1; self.y1 = y; y
    }
}

/// Capsule archetypes — response curves from published teardown measurements,
/// proximity from pressure-gradient math, slew from diaphragm mass.
pub struct Mic {
    presence: Bell,
    hf_damp: OnePole,        // diaphragm-mass transient rounding
    prox: LowShelf,          // pressure-gradient LF boost
    pattern: PolarPattern,
    distance_cm: f32,
    sr: f32,
}

impl Mic {
    fn build(archetype: Archetype, sr: f32, pattern: PolarPattern, distance_cm: f32) -> Self {
        let (peak_f, peak_db, peak_q, damp_f) = archetype.params();
        let mut m = Mic {
            presence: Bell::new(sr, peak_f, peak_db, peak_q),
            hf_damp: OnePole::new(sr, damp_f),
            prox: LowShelf::new(sr, 200.0, 0.0),
            pattern, distance_cm, sr,
        };
        m.set_distance(distance_cm);
        m
    }
    /// proximity gain scales with gradient fraction / distance — the physics:
    /// gradient pressure difference ∝ k·d_path/cos — near field LF boost ~ 1/r
    pub fn set_distance(&mut self, cm: f32) {
        self.distance_cm = cm.max(2.0);
        let reference = 50.0f32; // flat at 50cm
        let boost = (reference / self.distance_cm - 1.0).max(0.0);
        let db = (boost * self.pattern.gradient_fraction() * 9.0).min(18.0);
        self.prox = LowShelf::new(self.sr, 200.0, db);
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.prox.tick(x);
        let y = self.presence.tick(y);
        self.hf_damp.tick(y)
    }
}

#[derive(Clone, Copy)]
pub enum Archetype { SmallCondenser, LargeCondenser, DynamicBroadcast, Ribbon }

impl Archetype {
    /// (presence peak freq, gain dB, Q, hf-damp corner) — from teardown curves:
    /// small-diaphragm condensers are fast and flat; dynamics push the mids;
    /// ribbons roll the top end hard from diaphragm mass
    fn params(&self) -> (f32, f32, f32, f32) {
        match self {
            Self::SmallCondenser => (8000.0, 1.5, 0.8, 22000.0),
            Self::LargeCondenser => (11000.0, 4.0, 0.9, 19000.0),
            Self::DynamicBroadcast => (4200.0, 5.0, 1.1, 14000.0),
            Self::Ribbon => (2500.0, 2.0, 0.7, 9000.0),
        }
    }
}

pub fn make(archetype: Archetype, sr: f32, pattern: PolarPattern, distance_cm: f32) -> Mic {
    Mic::build(archetype, sr, pattern, distance_cm)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine_rms_in_band(mic: &mut Mic, freq: f32, n: usize, sr: f32) -> f32 {
        let mut acc = 0.0f64;
        let mut count = 0usize;
        for i in 0..n {
            let x = (2.0 * PI * freq * i as f32 / sr).sin();
            let y = mic.tick(x);
            if i > n / 2 { acc += (y as f64).powi(2); count += 1; }
        }
        (acc / count as f64).sqrt() as f32
    }

    #[test]
    fn proximity_boosts_lf_when_close() {
        let sr = 48000.0;
        let mut far = make(Archetype::DynamicBroadcast, sr, PolarPattern::Cardioid, 60.0);
        let mut close = make(Archetype::DynamicBroadcast, sr, PolarPattern::Cardioid, 5.0);
        let far_lf = sine_rms_in_band(&mut far, 80.0, 48000, sr);
        let close_lf = sine_rms_in_band(&mut close, 80.0, 48000, sr);
        eprintln!("far 80Hz rms {:.3}, close 80Hz rms {:.3}", far_lf, close_lf);
        assert!(close_lf > far_lf * 1.3, "proximity must boost LF when close: {} vs {}", close_lf, far_lf);
    }

    #[test]
    fn omni_has_no_proximity() {
        let sr = 48000.0;
        let mut far = make(Archetype::LargeCondenser, sr, PolarPattern::Omni, 60.0);
        let mut close = make(Archetype::LargeCondenser, sr, PolarPattern::Omni, 5.0);
        let a = sine_rms_in_band(&mut far, 80.0, 48000, sr);
        let b = sine_rms_in_band(&mut close, 80.0, 48000, sr);
        assert!((a - b).abs() < 0.01, "omni shows no proximity effect: {} vs {}", a, b);
    }

    #[test]
    fn ribbon_rolls_off_top() {
        let sr = 48000.0;
        let mut ribbon = make(Archetype::Ribbon, sr, PolarPattern::Fig8, 50.0);
        let lo = sine_rms_in_band(&mut ribbon, 1000.0, 48000, sr);
        let mut ribbon2 = make(Archetype::Ribbon, sr, PolarPattern::Fig8, 50.0);
        let hi = sine_rms_in_band(&mut ribbon2, 15000.0, 48000, sr);
        eprintln!("ribbon 1k rms {:.3} vs 15k rms {:.3}", lo, hi);
        assert!(hi < lo * 0.6, "ribbon HF must be damped by diaphragm mass: {} vs {}", hi, lo);
    }
}
