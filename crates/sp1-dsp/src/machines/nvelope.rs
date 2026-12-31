//! nvelope — elysia transient shaper, Ruben Tilgner's differential envelope
//! principle straight from his own account:
//!   two parallel envelope followers with DIFFERENT time constants feed a
//!   differential amplifier — the DIFFERENCE is the transient. soft signals
//!   make both envelopes equal (no difference, no processing); fast signals
//!   diverge them. NO THRESHOLD — that's the whole invention: level-
//!   independent transient detection
//!   - attack CV: same release, different attack times
//!   - sustain CV: same attack, different release times
//!   - CV is bipolar — the VCA can amplify OR attenuate, so attack and
//!     sustain can each be boosted OR cut with one knob
//!   - dual band mode: Freq A = start frequency for attack processing,
//!     Freq S = end frequency for sustain processing

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

/// envelope follower with independent attack/release coefficients
pub struct Follower {
    env: f32,
    atk: f32,
    rel: f32,
}

impl Follower {
    pub fn new(sr: f32, attack_ms: f32, release_ms: f32) -> Self {
        Follower {
            env: 0.0,
            atk: 1.0 - (-1.0 / (attack_ms.max(0.01) * 0.001 * sr)).exp(),
            rel: 1.0 - (-1.0 / (release_ms.max(0.1) * 0.001 * sr)).exp(),
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let a = x.abs();
        if a > self.env {
            self.env += (a - self.env) * self.atk;
        } else {
            self.env -= self.env * self.rel;
        }
        self.env
    }
}

/// one channel of the nvelope in full-range mode
pub struct NvelopeChannel {
    fast: Follower,   // fast attack for the difference pair
    slow: Follower,   // slow attack — the difference fast-minus-slow IS the transient
    quick_rel: Follower,  // same attack, quick release — for sustain difference
    slow_rel: Follower,   // same attack, slow release
    pub attack: f32,  // -1..1 — negative cuts attack, positive boosts
    pub sustain: f32, // -1..1 — negative tightens, positive extends
    // freq A in full-range: HPF on the attack detector reduces bass influence
    det_hp_x1: f32, det_hp_y1: f32,
    pub freq_a_hz: f32,
    sr: f32,
}

impl NvelopeChannel {
    pub fn new(sr: f32) -> Self {
        NvelopeChannel {
            fast: Follower::new(sr, 0.5, 80.0),
            slow: Follower::new(sr, 8.0, 80.0),
            quick_rel: Follower::new(sr, 0.5, 40.0),
            slow_rel: Follower::new(sr, 0.5, 300.0),
            attack: 0.0, sustain: 0.0,
            det_hp_x1: 0.0, det_hp_y1: 0.0,
            freq_a_hz: 100.0,
            sr,
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        // freq A: bass influence on attack detection — higher freq setting
        // means less bass influence on the attack processing
        let rc = 1.0 / (2.0 * core::f32::consts::PI * self.freq_a_hz.max(20.0));
        let dt = 1.0 / self.sr;
        let a = rc / (rc + dt);
        let det = a * (self.det_hp_y1 + x - self.det_hp_x1);
        self.det_hp_x1 = x;
        self.det_hp_y1 = det;

        // THE differential amplifier: fast attack envelope minus slow attack
        // envelope — positive during transients, ~zero in steady state
        let e_fast = self.fast.tick(det);
        let e_slow = self.slow.tick(det);
        let attack_cv = (e_fast - e_slow).max(0.0);

        // sustain pair: same attack, different release — the slow-release
        // envelope sits ABOVE the quick one during decay; their difference
        // is the sustain content
        let e_qr = self.quick_rel.tick(det);
        let e_sr = self.slow_rel.tick(det);
        let sustain_cv = (e_sr - e_qr).max(0.0);

        // bipolar VCA: gain rides the differences, scaled by the knobs —
        // no threshold anywhere in the chain
        let norm = e_sr.max(1e-5);
        let atk_g = 1.0 + self.attack * 2.5 * (attack_cv / norm).min(1.5);
        let sus_g = 1.0 + self.sustain * 1.8 * (sustain_cv / norm).min(1.5);
        // attack gain applies to the transient instant, sustain gain rides
        // always — multiply; keep the extremes sane
        x * atk_g.max(0.1).min(3.0) * sus_g.max(0.2).min(2.5)
    }
}

pub struct Nvelope {
    pub l: NvelopeChannel,
    pub r: NvelopeChannel,
}

impl Nvelope {
    pub fn new(sr: f32) -> Self { Nvelope { l: NvelopeChannel::new(sr), r: NvelopeChannel::new(sr) } }
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) { (self.l.tick(l), self.r.tick(r)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a percussive test signal: burst + decaying tail
    fn burst_signal(sr: f32, n: usize, amp: f32) -> alloc::vec::Vec<f32> {
        (0..n).map(|i| {
            let t = i as f32 / sr;
            let env = (-t * 18.0).exp();
            (2.0 * core::f32::consts::PI * 300.0 * t).sin() * env * amp
        }).collect()
    }

    #[test]
    fn no_threshold_level_independence() {
        // THE invention: identical relative shaping at wildly different
        // input levels — a compressor can't do this, the difference can
        let sr = 48000.0;
        let shape_ratio = |amp: f32| -> f32 {
            let mut ch = NvelopeChannel::new(sr);
            ch.attack = 1.0;
            let sig = burst_signal(sr, 4800, amp);
            let mut peak_ratio = 0.0f32;
            for (i, &x) in sig.iter().enumerate() {
                let y = ch.tick(x);
                // compare shaped vs input at the same instant
                if x.abs() > 0.01 && i < 600 {
                    peak_ratio = peak_ratio.max((y / x).abs());
                }
            }
            peak_ratio
        };
        let loud = shape_ratio(0.9);
        let quiet = shape_ratio(0.05);
        let rel_diff = (loud - quiet).abs() / loud.max(1e-9);
        eprintln!("attack boost ratio: loud {:.2} quiet {:.2} (diff {:.0}%)", loud, quiet, rel_diff * 100.0);
        assert!(loud > 1.15, "attack boost must amplify transients: {}", loud);
        assert!(rel_diff < 0.35, "shaping must be level-independent: {} vs {}", loud, quiet);
    }

    #[test]
    fn attack_boost_and_cut_are_bipolar() {
        let sr = 48000.0;
        let measure = |attack: f32| -> f32 {
            let mut ch = NvelopeChannel::new(sr);
            ch.attack = attack;
            let sig = burst_signal(sr, 4800, 0.8);
            let mut best = 1.0f32;
            for (i, &x) in sig.iter().enumerate() {
                let y = ch.tick(x);
                if x.abs() > 0.02 && i < 600 {
                    best = (y / x).abs();
                }
            }
            best
        };
        let boosted = measure(1.0);
        let cut = measure(-1.0);
        eprintln!("bipolar attack: boost {:.2} cut {:.2}", boosted, cut);
        assert!(boosted > 1.1, "positive attack amplifies: {}", boosted);
        assert!(cut < 1.0, "negative attack attenuates: {}", cut);
    }

    #[test]
    fn sustain_extends_tail_energy() {
        let sr = 48000.0;
        let tail_energy = |sustain: f32| -> f64 {
            let mut ch = NvelopeChannel::new(sr);
            ch.sustain = sustain;
            ch.attack = 0.0;
            let sig = burst_signal(sr, 9600, 0.8);
            let mut e = 0.0f64;
            for (i, &x) in sig.iter().enumerate() {
                let y = ch.tick(x);
                if i > 2400 && i < 7200 { e += (y * y) as f64; } // the tail window
            }
            e
        };
        let tight = tail_energy(-1.0);
        let neutral = tail_energy(0.0);
        let deep = tail_energy(1.0);
        eprintln!("tail energy: cut {:.3} neutral {:.3} boost {:.3}", tight, neutral, deep);
        assert!(deep > neutral * 1.15, "sustain boost must extend the tail: {} vs {}", deep, neutral);
        assert!(tight < neutral * 0.9, "sustain cut must tighten the tail: {} vs {}", tight, neutral);
    }
}
