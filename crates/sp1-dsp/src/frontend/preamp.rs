//! preamp — the electrical stage. Three separable behaviors, no mythology:
//!   1. transformer saturation: flux ∝ V/f — lows saturate FIRST
//!   2. harmonic profile: class-A/tube asymmetric (even) vs push-pull symmetric (odd)
//!   3. impedance loading: reactive tilt from mic-coil interaction

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use core::f32::consts::PI;

/// one-pole lowpass for band split
struct Lp { a: f32, z: f32 }
impl Lp {
    fn new(sr: f32, fc: f32) -> Self { Self { a: (-2.0 * PI * fc / sr).exp(), z: 0.0 } }
    fn tick(&mut self, x: f32) -> f32 { self.z = x + self.a * (self.z - x); self.z }
}

pub struct PreAmp {
    /// input drive multiplier — the "gain" knob
    pub drive: f32,
    /// even/odd harmonic blend: 0.0 = symmetric push-pull (odd), 1.0 = asymmetric class-A (even)
    pub even_blend: f32,
    /// transformer low-band saturator input split
    low_split: Lp,
    low_split2: Lp,
    /// transformer core state — frequency-dependent flux memory
    flux: f32,
    sr: f32,
    /// impedance tilt: fractional blend, set by set_impedance
    tilt_lp: Lp,
    tilt_mix: f32,
}

impl PreAmp {
    pub fn new(sr: f32) -> Self {
        PreAmp {
            drive: 1.5,
            even_blend: 0.5,
            low_split: Lp::new(sr, 200.0),
            low_split2: Lp::new(sr, 200.0),
            flux: 0.0,
            sr,
            tilt_lp: Lp::new(sr, 4000.0),
            tilt_mix: 0.0,
        }
    }

    /// input impedance in ohms: low load damps a dynamic coil's resonance and
    /// rolls the top — modeled as reactive tilt amount
    pub fn set_impedance(&mut self, ohms: f32) {
        // 300Ω heavy load → strong damp; 10kΩ bridging → flat
        self.tilt_mix = ((10_000.0 / ohms.max(100.0)).ln() / (10_000.0f32 / 300.0).ln()).clamp(0.0, 1.0);
    }

    /// transformer saturation: the low band drives the core harder because
    /// flux density B ∝ V/f. Core memory (flux integrator) adds the mild
    /// hysteresis the hysteresis curve shows on teardown scopes.
    fn transformer_tick(&mut self, x: f32) -> f32 {
        let low = self.low_split2.tick(self.low_split.tick(x));
        let high = x - low;
        // lows hit the core with frequency-weighted extra drive
        let driven_low = low * 3.0;
        self.flux += 0.03 * (driven_low - self.flux);
        let sat_low = (driven_low - 0.4 * self.flux).tanh();
        // the highs pass nearly clean — core flux at HF is tiny because B ∝ V/f
        let sat_high = high / (1.0 + 0.02 * high.abs());
        sat_low + sat_high
    }

    /// gain stage: asymmetric even-harmonic curve blends with symmetric odd
    fn gainstage(&self, x: f32) -> f32 {
        let x = x * self.drive;
        // symmetric odd-order: 3rd dominant
        let odd = x.tanh();
        // asymmetric even-order: x + k x² is a one-sided curve — shift back to zero mean
        let even_raw = x + 0.4 * x * x - 0.4 * 0.5; // subtract DC offset term (mean of x²/2 for unit sine ≈ 0.5·0.4·0.5=0.1, keep simple)
        let even = even_raw - 0.4 * 0.5 + 0.2; // centered approximation
        let g = odd * (1.0 - self.even_blend) + even.tanh() * self.even_blend;
        g / self.drive.max(1.0).sqrt()
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let mut y = self.gainstage(x);
        y = self.transformer_tick(y);
        // impedance tilt: blend toward lowpassed (damped) signal
        if self.tilt_mix > 0.001 {
            let damped = self.tilt_lp.tick(y);
            y = y * (1.0 - self.tilt_mix * 0.5) + damped * self.tilt_mix * 0.5;
        }
        y
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn harmonic_magnitudes(out: &[f32], freq: f32, sr: f32, harmonics: usize) -> Vec<f32> {
        let n = out.len();
        (1..=harmonics).map(|h| {
            let mut re = 0.0f64; let mut im = 0.0f64;
            for (i, &y) in out.iter().enumerate() {
                let ph = 2.0 * PI * freq * h as f32 * i as f32 / sr;
                re += (y as f64) * (ph as f64).cos();
                im -= (y as f64) * (ph as f64).sin();
            }
            ((re * re + im * im).sqrt() / (n as f64 / 2.0)) as f32
        }).collect()
    }

    #[test]
    fn even_mode_produces_second_harmonic() {
        let sr = 48000.0;
        let mut p = PreAmp::new(sr);
        p.drive = 3.0; p.even_blend = 1.0;
        let n = 48000;
        let out: Vec<f32> = (0..n).map(|i| p.tick((2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.5)).collect();
        let mags = harmonic_magnitudes(&out[n / 2..], 1000.0, sr, 4);
        eprintln!("even mode harmonics: {:?}", mags);
        assert!(mags[1] > mags[2] * 0.8, "even blend must produce 2nd harmonic: {:?}", mags);
    }

    #[test]
    fn odd_mode_produces_third_harmonic() {
        let sr = 48000.0;
        let mut p = PreAmp::new(sr);
        p.drive = 3.0; p.even_blend = 0.0;
        let n = 48000;
        let out: Vec<f32> = (0..n).map(|i| p.tick((2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.5)).collect();
        let mags = harmonic_magnitudes(&out[n / 2..], 1000.0, sr, 4);
        eprintln!("odd mode harmonics: {:?}", mags);
        assert!(mags[2] > mags[1] * 2.0, "push-pull must favor 3rd over 2nd: {:?}", mags);
    }

    #[test]
    fn transformer_saturates_lows_harder() {
        let sr = 48000.0;
        // same amplitude sweep at 60Hz and 4kHz — compare relative harmonic generation
        let mut rel = |freq: f32| {
            let mut p = PreAmp::new(sr);
            // moderate drive: keeps the gainstage in its mild region so the
            // transformer is the dominant nonlinearity — the thing under test
            p.drive = 1.5; p.even_blend = 0.0;
            let n = 48000;
            let out: Vec<f32> = (0..n).map(|i| p.tick((2.0 * PI * freq * i as f32 / sr).sin() * 0.4)).collect();
            let mags = harmonic_magnitudes(&out[n / 2..], freq, sr, 4);
            mags[2] / mags[0].max(1e-9) // 3rd/fundamental ratio
        };
        let lo = rel(60.0);
        let hi = rel(4000.0);
        eprintln!("3rd/fund ratio: 60Hz {:.4} vs 4kHz {:.4}", lo, hi);
        assert!(lo > hi * 1.5, "transformer must saturate lows first (flux ∝ V/f): lo {} hi {}", lo, hi);
    }
}
