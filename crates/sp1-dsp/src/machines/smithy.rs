//! smithy — the Neve channel. the sound is three physical facts:
//!   - transformer input: iron saturation even at moderate levels,
//!     LF hits the core hardest (∝ V/f — saturation rises as frequency falls)
//!   - inductor-based mid EQ: the 1073's mid band is a resonant inductor
//!     circuit — it RINGS, and that resonance is why Neve mids sound
//!     like they do. capacitor mid EQs can't do this
//!   - class-A gain: asymmetric transfer curvature — even harmonics
//!     accumulate through the gain stages

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use crate::machines::vt5::LcBand;

pub struct SmithyChannel {
    // transformer input state — LF-heavy saturation
    core_dc: f32,
    pub drive: f32,
    // EQ: HPF, low shelf, inductor mid bell, high shelf
    hpf_x1: f32, hpf_y1: f32,
    low: LcBand,
    mid: LcBand,
    high: LcBand,
    sr: f32,
}

impl SmithyChannel {
    pub fn new(sr: f32) -> Self {
        SmithyChannel {
            core_dc: 0.0,
            drive: 1.4,
            hpf_x1: 0.0, hpf_y1: 0.0,
            low: LcBand::lowshelf(110.0, 0.0, sr),
            mid: LcBand::peaking(1600.0, 1.4, 0.0, sr),
            high: LcBand::highshelf(10000.0, 0.0, sr),
            sr,
        }
    }

    pub fn set_low(&mut self, db: f32) { self.low = LcBand::lowshelf(110.0, db, self.sr); }
    /// the mid band is inductor-based: it rings. narrower than a capacitor
    /// EQ at the same nominal Q, with resonant character
    pub fn set_mid(&mut self, freq: f32, db: f32) {
        // inductor resonance: Q is inherently higher than the panel suggests
        self.mid = LcBand::peaking(freq, 1.8, db, self.sr);
    }
    pub fn set_high(&mut self, db: f32) { self.high = LcBand::highshelf(10000.0, db, self.sr); }

    pub fn tick(&mut self, x: f32) -> f32 {
        // transformer input: saturation ∝ V/f — implement as amplitude-
        // dependent curve acting harder on integrated (LF-weighted) content
        self.core_dc += (x - self.core_dc) * (1.0 - (-1.0 / (0.02 * self.sr)).exp());
        // core flux ∝ V/f: low frequencies push the core deep into its
        // curved region where high frequencies barely register. the LF-
        // weighted drive IS the physics, not a tone control
        let lf_weight = self.core_dc.abs();
        let sat_amount = 0.04 + lf_weight * 1.8;
        let driven = x * self.drive;
        // asymmetric class-A curvature — even harmonics from the iron
        let mut y = if driven > 0.0 {
            driven / (1.0 + sat_amount * driven)
        } else {
            driven / (1.0 - sat_amount * 1.3 * driven)
        };
        y /= self.drive;

        // HPF at 80Hz lineage (1073 has 50/80/160/300 steps)
        let rc = 1.0 / (2.0 * PI * 80.0);
        let dt = 1.0 / self.sr;
        let a = rc / (rc + dt);
        y = a * (self.hpf_y1 + y - self.hpf_x1);
        self.hpf_x1 = y;
        self.hpf_y1 = y;

        y = self.low.tick(y);
        y = self.mid.tick(y);
        y = self.high.tick(y);
        // output transformer — gentler than input but present
        let driven2 = y * 1.1;
        (driven2 / (1.0 + 0.05 * driven2 * driven2).sqrt()) / 1.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transformer_saturates_lows_harder() {
        // the iron physics: ∝ V/f means a 60Hz sine distorts more than a
        // 4kHz sine at the same amplitude. measure 2nd harmonic ratios
        let sr = 48000.0;
        let measure = |freq: f32| -> f32 {
            let mut ch = SmithyChannel::new(sr);
            let n = 48000;
            let mut out = alloc::vec::Vec::with_capacity(n);
            for i in 0..n {
                out.push(ch.tick((2.0 * PI * freq * i as f32 / sr).sin() * 0.85));
            }
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (j, &y) in out[n/2..].iter().enumerate() {
                let t = (j + n/2) as f32 / sr;
                re += (y * (2.0 * PI * freq * 2.0 * t).cos()) as f64;
                im += (y * (2.0 * PI * freq * 2.0 * t).sin()) as f64;
            }
            ((re * re + im * im).sqrt() / (n/2) as f64) as f32
        };
        let low_h = measure(60.0);
        let high_h = measure(4000.0);
        eprintln!("neve iron 2nd harmonic: 60Hz {:.4} vs 4kHz {:.4}", low_h, high_h);
        assert!(low_h > high_h * 1.5, "lows must saturate the core harder: {} vs {}", low_h, high_h);
    }

    #[test]
    fn inductor_mid_is_narrower_than_capacitor() {
        // the inductor mid band rings — measure bandwidth at a fixed boost:
        // the smithy mid must be tighter than a standard Q1.0 biquad
        let sr = 48000.0;
        let bandwidth = |q: f32, use_smithy: bool| -> f32 {
            let mut ch = SmithyChannel::new(sr);
            if use_smithy {
                ch.set_mid(1600.0, 9.0);
            } else {
                ch.mid = LcBand::peaking(1600.0, 1.0, 9.0, sr);
            }
            // measure gain 1 octave out vs at center
            let gain_at = |ch: &mut SmithyChannel, freq: f32| -> f32 {
                let mut pi = 0.0f32;
                let mut po = 0.0f32;
                for i in 0..48000 {
                    let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.2;
                    let y = ch.tick(x);
                    if i > 40000 { pi = pi.max(x.abs()); po = po.max(y.abs()); }
                }
                20.0 * (po / pi.max(1e-9)).log10()
            };
            let center = gain_at(&mut ch.clone_shallow(), 1600.0);
            let oct_out = gain_at(&mut ch.clone_shallow(), 3200.0);
            center - oct_out
        };
        // simplified: compare selectivity directly
        let mut narrow = SmithyChannel::new(sr);
        narrow.set_mid(1600.0, 9.0);
        let selectivity = |ch: &mut SmithyChannel| -> f32 {
            let g = |freq: f32, ch: &mut SmithyChannel| -> f32 {
                let mut po = 0.0f32;
                for i in 0..48000 {
                    let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.2;
                    let y = ch.tick(x);
                    if i > 40000 { po = po.max(y.abs()); }
                }
                po
            };
            g(1600.0, ch) / g(3200.0, ch).max(1e-9)
        };
        let mut wide = SmithyChannel::new(sr);
        wide.mid = LcBand::peaking(1600.0, 1.0, 9.0, sr);
        let s_narrow = selectivity(&mut narrow);
        let s_wide = selectivity(&mut wide);
        eprintln!("mid selectivity: inductor {:.2} vs capacitor-q1 {:.2}", s_narrow, s_wide);
        assert!(s_narrow > s_wide, "inductor mid must be more selective: {} vs {}", s_narrow, s_wide);
    }
}

impl SmithyChannel {
    #[cfg(test)]
    fn clone_shallow(&self) -> Self { SmithyChannel::new(self.sr) }
}
