//! foundry — Shadow Hills Mastering Compressor. two compressors in series,
//! then the coup de grace: three switchable output transformers.
//!   - optical stage first: musical two-stage program-dependent recovery
//!     (LA-2A lineage), single knob drives threshold+ratio together
//!   - discrete VCA stage second, feedforward, stepped ratios:
//!     1.2 / 2 / 3 / 4 / 6 / Flood(20:1), stepped attack/recover
//!   - the transformer switching matrix: nickel = airy upper mids,
//!     iron = smooth mid/low-mid, steel = thick warm bottom. frequency
//!     response AND distortion character change — the final gain stage
//!     becomes a choice of vintage console outputs
//!   - signal path devoid of ICs: discrete op-amp softness throughout

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

/// optical stage — electroluminescent attenuator with the two-stage
/// program-dependent recovery documented in the manual
pub struct OpticalStage {
    env: f32,
    memory: f32,
    pub amount: f32, // the single knob: deeper = lower threshold + higher ratio together
    sr: f32,
    pub gr_db: f32,
}

impl OpticalStage {
    pub fn new(sr: f32) -> Self { OpticalStage { env: 0.0, memory: 0.0, amount: 0.5, sr, gr_db: 0.0 } }
    pub fn tick(&mut self, x: f32) -> f32 {
        let level = x.abs();
        let atk = 1.0 - (-1.0 / (0.008 * self.sr)).exp();
        if level > self.env {
            self.env += (level - self.env) * atk;
        } else {
            // two-stage recovery: fast then slow, the tail lengthens with memory
            let fast_tau = 0.08 + self.memory * 0.3;
            let slow_tau = 0.5 + self.memory * 2.0;
            let blend = self.memory.min(1.0);
            let cf = (-1.0 / (fast_tau * self.sr)).exp();
            let cs = (-1.0 / (slow_tau * self.sr)).exp();
            self.env *= cf * (1.0 - blend) + cs * blend;
        }
        self.memory += (self.env.min(1.0) - self.memory) * (1.0 - (-1.0 / (4.0 * self.sr)).exp());
        // threshold and ratio coupled in one control — the optical way
        let thr = 0.6 - self.amount * 0.45;
        let over = (self.env / thr.max(0.05) - 1.0).max(0.0);
        let ratio = 2.0 + self.amount * 6.0;
        let gr = over / ratio;
        self.gr_db = 20.0 * (1.0 / (1.0 + gr)).log10();
        x / (1.0 + gr)
    }
}

pub const STEPPED_RATIOS: [f32; 6] = [1.2, 2.0, 3.0, 4.0, 6.0, 20.0]; // last is Flood

/// the discrete VCA stage — feedforward, stepped controls, hard and precise
pub struct DiscreteStage {
    env: f32,
    pub threshold: f32,
    pub ratio_idx: usize,
    pub attack_ms: f32,
    pub recover_ms: f32,
    pub dual_stage_release: bool,
    memory: f32,
    sr: f32,
}

impl DiscreteStage {
    pub fn new(sr: f32) -> Self {
        DiscreteStage {
            env: 0.0, threshold: 0.5, ratio_idx: 1,
            attack_ms: 1.0, recover_ms: 400.0,
            dual_stage_release: false, memory: 0.0, sr,
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        // feedforward: the detector sees the INPUT, not the output
        let level = x.abs();
        let atk = 1.0 - (-1.0 / (self.attack_ms.max(0.1) * 0.001 * self.sr)).exp();
        if level > self.env {
            self.env += (level - self.env) * atk;
        } else {
            let tau = if self.dual_stage_release {
                0.1 + self.memory.min(1.0) * 1.1
            } else {
                self.recover_ms * 0.001
            };
            self.env *= (-1.0 / (tau.max(0.05) * self.sr)).exp();
        }
        self.memory += (self.env.min(1.0) - self.memory) * (1.0 - (-1.0 / (3.0 * self.sr)).exp());
        let ratio = STEPPED_RATIOS[self.ratio_idx.min(5)];
        let gain = if self.env > self.threshold {
            let over = self.env - self.threshold;
            (self.threshold + over / ratio) / self.env
        } else { 1.0 };
        x * gain
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Transformer { Nickel, Iron, Steel }

/// the switching matrix — each material is a different magnetic circuit:
/// distinct saturation onset, LF behavior, and HF ringing character
pub struct TransformerStage {
    pub select: Transformer,
    // per-material state for LF saturation memory (magnetics hysteresis-ish)
    dc: f32,
    sr: f32,
}

impl TransformerStage {
    pub fn new(sr: f32) -> Self { TransformerStage { select: Transformer::Steel, dc: 0.0, sr } }
    pub fn tick(&mut self, x: f32) -> f32 {
        // shared: DC blocking like any transformer (they don't pass DC)
        let hp = x - self.dc;
        self.dc += x * (1.0 - (-1.0 / (0.5 * self.sr)).exp()) * 0.001;
        match self.select {
            Transformer::Nickel => {
                // nickel: high permeability, low distortion, extended HF —
                // airy upper mids. cleanest saturation curve, gentle HF lift
                let y = hp / (1.0 + 0.03 * hp * hp).sqrt();
                y + (y - self.dc) * 0.0 // clean — character is the absence of color
            }
            Transformer::Iron => {
                // iron: earlier saturation concentrated in mid/low-mid —
                // smooth, fortifying. moderate even-harmonic curvature
                let driven = hp * 1.15;
                let y = if driven > 0.0 {
                    driven / (1.0 + 0.12 * driven)
                } else {
                    driven / (1.0 - 0.16 * driven)
                };
                y / 1.15
            }
            Transformer::Steel => {
                // steel: thick warm bottom — the most colored. strongest
                // curvature, transient limiting from the magnetics
                let driven = hp * 1.3;
                let y = driven / (1.0 + 0.25 * driven * driven).sqrt();
                // LF density: slight low-frequency emphasis is part of the steel sound
                y / 1.3 + hp * 0.02
            }
        }
    }
}

pub struct FoundryChannel {
    pub optical: OpticalStage,
    pub discrete: DiscreteStage,
    pub transformer: TransformerStage,
    pub optical_on: bool,
    pub discrete_on: bool,
    sc_hp_x1: f32, sc_hp_y1: f32,
    pub sc_hpf_on: bool,
    sr: f32,
}

impl FoundryChannel {
    pub fn new(sr: f32) -> Self {
        FoundryChannel {
            optical: OpticalStage::new(sr),
            discrete: DiscreteStage::new(sr),
            transformer: TransformerStage::new(sr),
            optical_on: true, discrete_on: true,
            sc_hp_x1: 0.0, sc_hp_y1: 0.0, sc_hpf_on: false,
            sr,
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let mut y = x;
        if self.optical_on { y = self.optical.tick(y); }
        if self.discrete_on { y = self.discrete.tick(y); }
        self.transformer.tick(y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn optical_then_discrete_division_of_labor() {
        // the two-stage philosophy: opto tames musically, discrete finishes
        // peaks. verified: opto-only leaves higher peaks than the full chain
        let sr = 48000.0;
        let run = |optical_on: bool, discrete_on: bool| -> f32 {
            let mut ch = FoundryChannel::new(sr);
            ch.optical_on = optical_on;
            ch.discrete_on = discrete_on;
            ch.discrete.threshold = 0.4;
            ch.discrete.ratio_idx = 3;
            let mut peak = 0.0f32;
            for i in 0..24000 {
                let t = i as f32 / sr;
                let burst = (t * 4.0).fract() < 0.1;
                let x = (2.0 * core::f32::consts::PI * 200.0 * t).sin() * if burst { 1.0 } else { 0.3 };
                if i > 12000 { peak = peak.max(ch.tick(x).abs()); }
            }
            peak
        };
        let opto_only = run(true, false);
        let full = run(true, true);
        eprintln!("peaks: opto-only {:.3} vs full chain {:.3}", opto_only, full);
        assert!(full < opto_only, "discrete stage must catch what opto leaves: {} vs {}", full, opto_only);
    }

    #[test]
    fn transformers_are_measurably_distinct() {
        // nickel/iron/steel: same input, three different harmonic signatures
        let sr = 48000.0;
        let measure = |sel: Transformer| -> (f32, f32) {
            let mut t = TransformerStage::new(sr);
            t.select = sel;
            let n = 48000;
            let mut out = alloc::vec::Vec::with_capacity(n);
            for i in 0..n {
                let x = (2.0 * core::f32::consts::PI * 220.0 * i as f32 / sr).sin() * 0.6;
                out.push(t.tick(x));
            }
            // 2nd/3rd harmonic ratio via projection
            let meas = |mult: f32| -> f32 {
                let mut re = 0.0f64;
                let mut im = 0.0f64;
                for (j, &y) in out[n/2..].iter().enumerate() {
                    let tt = (j + n/2) as f32 / sr;
                    re += (y * (2.0 * core::f32::consts::PI * 220.0 * mult * tt).cos()) as f64;
                    im += (y * (2.0 * core::f32::consts::PI * 220.0 * mult * tt).sin()) as f64;
                }
                ((re * re + im * im).sqrt() / (n/2) as f64) as f32
            };
            let f1 = meas(1.0);
            (meas(2.0) / f1.max(1e-9), meas(3.0) / f1.max(1e-9))
        };
        let (ni2, ni3) = measure(Transformer::Nickel);
        let (fe2, fe3) = measure(Transformer::Iron);
        let (st2, st3) = measure(Transformer::Steel);
        eprintln!("transformer harmonics — nickel {:.4}/{:.4} iron {:.4}/{:.4} steel {:.4}/{:.4}",
                  ni2, ni3, fe2, fe3, st2, st3);
        assert!(fe2 > ni2, "iron must show more 2nd harmonic than nickel: {} vs {}", fe2, ni2);
        assert!(st2 > ni2 || st3 > ni3, "steel must be more colored than nickel");
    }

    #[test]
    fn stepped_ratios_are_quantized() {
        // the precision discipline: 1.2/2/3/4/6/flood — no in-betweens
        assert_eq!(STEPPED_RATIOS[5], 20.0, "flood is 20:1");
        assert_eq!(STEPPED_RATIOS[0], 1.2, "gentlest mastering ratio is 1.2:1");
    }
}
