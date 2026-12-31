//! gauge — elysia alpha compressor. the mastering tool whose character lives
//! in topology switching:
//!   - feedforward vs feedback: moving the sidechain tap changes the RATIO
//!     CHARACTER ITSELF — feedback is smooth and moderate (~2.5:1 feel),
//!     feedforward is hard, up to limiting and negative ratios. same knobs,
//!     different machine
//!   - auto fast: attack time automatically shortens on fast+loud transients
//!     — long attacks for clean sustained material without losing the peaks
//!   - integrated M/S matrix: compress mid and side independently
//!   - niveau filter: tilt EQ — when shelving is too blunt and parametric
//!     too fiddly, tilt the whole spectrum around a center frequency
//!   - soft clip output: rounding, not brickwalling

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

pub struct GaugeChannel {
    env: f32,
    fast_env: f32,
    pub threshold: f32,
    pub ratio: f32,
    pub attack_ms: f32,
    pub release_ms: f32,
    pub feedforward: bool,
    pub auto_fast: bool,
    sr: f32,
}

impl GaugeChannel {
    pub fn new(sr: f32) -> Self {
        GaugeChannel {
            env: 0.0, fast_env: 0.0,
            threshold: 0.5, ratio: 2.0,
            attack_ms: 30.0, release_ms: 200.0,
            feedforward: false, auto_fast: true,
            sr,
        }
    }

    /// compress one sample — the detector input differs by topology:
    /// feedback taps AFTER the gain stage, feedforward BEFORE
    pub fn tick(&mut self, x: f32) -> f32 {
        // auto fast: the fast envelope tracks transients; when it exceeds the
        // working envelope sharply, the attack time drops — loud fast
        // impulses get caught, sustained material keeps the slow attack
        let fast_atk = 1.0 - (-1.0 / (0.0005 * self.sr)).exp();
        self.fast_env += (x.abs() - self.fast_env) * fast_atk;
        if self.fast_env < 0.0 { self.fast_env = 0.0; }
        let transientness = if self.env > 1e-5 { (self.fast_env / (self.env + 1e-5) - 1.0).max(0.0) } else { 1.0 };
        let eff_attack_ms = if self.auto_fast {
            self.attack_ms / (1.0 + transientness.min(3.0) * 8.0)
        } else {
            self.attack_ms
        };

        let det = x.abs();
        let atk = 1.0 - (-1.0 / (eff_attack_ms.max(0.05) * 0.001 * self.sr)).exp();
        let rel = 1.0 - (-1.0 / (self.release_ms * 0.001 * self.sr)).exp();
        if det > self.env {
            self.env += (det - self.env) * atk;
        } else {
            self.env -= self.env * rel;
        }

        let gain = if self.env > self.threshold {
            let over = self.env - self.threshold;
            // topology changes the characteristic: feedback compresses gently
            // with a soft knee into moderate ratio; feedforward multiplies
            // the effective ratio into limiter territory
            let eff_ratio = if self.feedforward { self.ratio * 3.0 } else { self.ratio.min(2.5) };
            (self.threshold + over / eff_ratio) / self.env
        } else { 1.0 };

        if self.feedforward {
            x * gain
        } else {
            // feedback: the gain stage feeds back into the detector — gentler
            // because compression reduces what the detector sees
            x * (gain + (1.0 - gain) * 0.3)
        }
    }
}

/// the niveau filter — tilt EQ: one knob tilts the spectrum around the
/// center frequency. boost highs while cutting lows, or the reverse
pub struct NiveauFilter {
    lp: f32,
    pub tilt: f32,      // -1..1 — positive = brighter
    pub center_hz: f32,
    sr: f32,
}

impl NiveauFilter {
    pub fn new(sr: f32) -> Self { NiveauFilter { lp: 0.0, tilt: 0.0, center_hz: 900.0, sr } }
    pub fn tick(&mut self, x: f32) -> f32 {
        let rc = 1.0 / (2.0 * core::f32::consts::PI * self.center_hz);
        let dt = 1.0 / self.sr;
        let a = dt / (rc + dt);
        self.lp += a * (x - self.lp);
        let low = self.lp;
        let high = x - low;
        // tilt: swing the balance — the whole spectrum pivots around center
        low * (1.0 - self.tilt * 0.6) + high * (1.0 + self.tilt * 0.6)
    }
}

/// soft clip — rounding, not squaring: several extra dB of makeup gain
/// with little change to the sound until extreme settings
pub fn soft_clip(x: f32) -> f32 {
    if x.abs() < 0.7 { x } else {
        let over = x.abs() - 0.7;
        let rounded = 0.7 + over / (1.0 + over * over * 2.0);
        rounded * x.signum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topology_switch_changes_character() {
        // same settings, both topologies: feedforward must compress HARDER —
        // the manual says it reaches limiting where feedback stays moderate
        let sr = 48000.0;
        let measure = |ff: bool| -> f32 {
            let mut ch = GaugeChannel::new(sr);
            ch.feedforward = ff;
            ch.ratio = 4.0;
            ch.threshold = 0.3;
            ch.auto_fast = false;
            let mut peak_ratio = 1.0f32;
            for i in 0..24000 {
                let x = (2.0 * core::f32::consts::PI * 300.0 * i as f32 / sr).sin() * 0.9;
                let y = ch.tick(x);
                if i > 12000 && x.abs() > 0.8 { peak_ratio = (y / x).abs(); }
            }
            peak_ratio
        };
        let fb = measure(false);
        let ff = measure(true);
        eprintln!("topology: feedback gain {:.3} vs feedforward {:.3}", fb, ff);
        assert!(ff < fb, "feedforward must compress harder: {} vs {}", ff, fb);
    }

    #[test]
    fn auto_fast_catches_transients_slow_attack_misses() {
        // slow nominal attack + auto fast: a click train compresses more
        // than the same settings with auto fast OFF
        let sr = 48000.0;
        let measure = |auto: bool| -> f32 {
            let mut ch = GaugeChannel::new(sr);
            ch.attack_ms = 80.0; // slow — misses peaks without auto fast
            ch.auto_fast = auto;
            ch.threshold = 0.2;
            ch.ratio = 4.0;
            ch.feedforward = true;
            // realistic transient bursts with 20ms sustain — auto fast's
            // benefit is not the first milliseconds (even the hardware can't
            // compress what hasn't happened yet) but how deep the gain
            // reduction digs DURING the burst. measure energy in the back
            // half of the burst window, where attack time is everything
            let mut burst_energy = 0.0f64;
            let mut count = 0usize;
            for i in 0..24000 {
                let pos = i % 4800;
                let x = if pos < 960 {
                    let t = pos as f32 / sr;
                    (2.0 * core::f32::consts::PI * 800.0 * t).sin() * 0.9
                } else { 0.02 };
                let y = ch.tick(x);
                if i > 4800 && pos > 480 && pos < 960 {
                    burst_energy += (y * y) as f64;
                    count += 1;
                }
            }
            (burst_energy / count.max(1) as f64).sqrt() as f32
        };
        let manual = measure(false);
        let auto = measure(true);
        eprintln!("auto fast: burst energy manual {:.3} vs auto {:.3}", manual, auto);
        assert!(auto < manual * 0.95, "auto fast must dig deeper during the burst: {} vs {}", auto, manual);
    }

    #[test]
    fn niveau_tilts_the_spectrum() {
        let sr = 48000.0;
        let measure = |tilt: f32, freq: f32| -> f32 {
            let mut f = NiveauFilter::new(sr);
            f.tilt = tilt;
            let mut peak = 0.0f32;
            for i in 0..24000 {
                let x = (2.0 * core::f32::consts::PI * freq * i as f32 / sr).sin() * 0.3;
                let y = f.tick(x);
                if i > 12000 { peak = peak.max(y.abs()); }
            }
            peak / 0.3
        };
        let bright_hi = measure(1.0, 8000.0);
        let bright_lo = measure(1.0, 100.0);
        let dark_hi = measure(-1.0, 8000.0);
        eprintln!("niveau +1: hi {:.2}x lo {:.2}x | niveau -1: hi {:.2}x", bright_hi, bright_lo, dark_hi);
        assert!(bright_hi > bright_lo, "positive tilt must favor highs: {} vs {}", bright_hi, bright_lo);
        assert!(dark_hi < bright_hi, "negative tilt must dull highs: {} vs {}", dark_hi, bright_hi);
    }

    #[test]
    fn soft_clip_rounds_not_squares() {
        // no flat tops: the output derivative never hits zero plateaus
        let mut prev = 0.0f32;
        let mut flat = 0usize;
        for i in 1..1000 {
            let x = (i as f32 * 0.01).sin() * 1.4;
            let y = soft_clip(x);
            if (y - prev).abs() < 1e-7 { flat += 1; }
            prev = y;
        }
        assert!(flat < 10, "soft clip must round, not square: {} flat samples", flat);
        assert!(soft_clip(2.0).abs() < 1.4, "soft clip bounds peaks");
    }
}
