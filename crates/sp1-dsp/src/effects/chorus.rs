//! chorus — bucket-brigade ensemble. CE-1 / Dimension-D topology inspired:
//! the sound is NOT a generic modulated delay — it's a companded, bandwidth-
//! limited, gently saturated delay line where the BBD clock noise and the
//! pre/de-emphasis filtering are half the character.
//! Plain physics: delay in ms, depth as pitch deviation, noise floor in dB.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use alloc::vec::Vec;

/// one-pole pair for the pre/de-emphasis: input is brightened before the
/// delay line and darkened after — classic noise-management trick in BBD units
struct OnePoleLp { a: f32, z: f32 }
impl OnePoleLp {
    fn new(sr: f32, fc: f32) -> Self { Self { a: (-2.0 * PI * fc / sr).exp(), z: 0.0 } }
    fn tick(&mut self, x: f32) -> f32 {
        self.z = x + self.a * (self.z - x);
        if self.z.abs() < 1e-20 { self.z = 0.0; }
        self.z
    }
}

pub struct BbdChorus {
    buf: Vec<f32>,
    wpos: usize,
    lfo_phase: f64,
    lfo_inc: f64,
    pub rate_hz: f32,
    pub depth_ms: f32,     // peak delay deviation
    pub base_ms: f32,      // center delay — CE-1 sits ~5-8ms, Dimension D shorter
    pub mix: f32,
    pre_emph: OnePoleLp,   // anti-alias into the "bucket brigade"
    de_emph: OnePoleLp,    // clock-noise + reconstruction lowpass after
    noise_seed: u32,
    pub noise_level: f32,  // BBD clock bleed — audible on real units when dimmed
    pub saturation: f32,   // companding soft-clip amount
    sr: f32,
}

impl BbdChorus {
    pub fn new(sr: f32) -> Self {
        let mut c = BbdChorus {
            buf: alloc::vec![0.0; (sr * 0.05) as usize], // 50ms max
            wpos: 0,
            lfo_phase: 0.0, lfo_inc: 0.0,
            rate_hz: 0.6, depth_ms: 2.0, base_ms: 6.0, mix: 0.5,
            pre_emph: OnePoleLp::new(sr, 7500.0),
            de_emph: OnePoleLp::new(sr, 8500.0),
            noise_seed: 0x2f6e2b1,
            noise_level: 0.0003,
            saturation: 0.3,
            sr,
        };
        c.set_rate(0.6);
        c
    }
    pub fn set_rate(&mut self, hz: f32) {
        self.rate_hz = hz;
        self.lfo_inc = hz as f64 / self.sr as f64;
    }

    fn noise(&mut self) -> f32 {
        self.noise_seed ^= self.noise_seed << 13;
        self.noise_seed ^= self.noise_seed >> 17;
        self.noise_seed ^= self.noise_seed << 5;
        (self.noise_seed as f32 / u32::MAX as f32 - 0.5) * 2.0
    }

    /// companding soft clip — BBD units compress on the way in and expand
    /// on the way out; net effect is a gentle asymmetric warmth at extremes
    fn compand(&self, x: f32) -> f32 {
        x / (1.0 + self.saturation * x.abs())
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        self.lfo_phase += self.lfo_inc;
        if self.lfo_phase >= 1.0 { self.lfo_phase -= 1.0; }
        let lfo = (self.lfo_phase * 2.0 * PI as f64).sin() as f32;
        let delay_samps = (self.base_ms + lfo * self.depth_ms) * 0.001 * self.sr;
        let len = self.buf.len();
        // write companded + bandlimited input
        let driven = self.pre_emph.tick(self.compand(x));
        self.buf[self.wpos] = driven + self.noise() * self.noise_level * driven.abs().max(0.01);
        // read with linear interpolation
        let rd = self.wpos as f32 + len as f32 - delay_samps;
        let i0 = (rd as usize) % len;
        let i1 = (i0 + 1) % len;
        let frac = rd - rd.floor();
        let wet_raw = self.buf[i0] + (self.buf[i1] - self.buf[i0]) * frac;
        let wet = self.de_emph.tick(wet_raw);
        self.wpos = (self.wpos + 1) % len;
        x * (1.0 - self.mix) + wet * self.mix * 1.4 // wet makeup — chorus convention
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_time_variant() {
        // a chorus on static input must wobble — the LFO is the whole point
        let sr = 48000.0;
        let mut c = BbdChorus::new(sr);
        c.mix = 1.0;
        let mut frames = alloc::vec::Vec::new();
        for i in 0..48000 {
            frames.push(c.tick((2.0 * PI * 440.0 * i as f32 / sr).sin() * 0.7));
        }
        // correlate two 1s windows — decorrelation proves modulation
        let corr = |a: &[f32], b: &[f32]| {
            let mut dot = 0.0f64; let mut ea = 0.0f64; let mut eb = 0.0f64;
            for i in 0..a.len().min(b.len()) {
                dot += (a[i] * b[i]) as f64;
                ea += (a[i] * a[i]) as f64;
                eb += (b[i] * b[i]) as f64;
            }
            dot / (ea.sqrt() * eb.sqrt()).max(1e-12)
        };
        let w1 = &frames[4800..9600];
        let w2 = &frames[24000..28800];
        let r = corr(w1, w2);
        eprintln!("chorus window correlation: {:.3}", r);
        assert!(r < 0.95, "BBD chorus must decorrelate over time: {}", r);
    }

    #[test]
    fn depth_zero_is_transparent_comb() {
        let sr = 48000.0;
        let mut c = BbdChorus::new(sr);
        c.depth_ms = 0.0; c.noise_level = 0.0;
        let mut max_out = 0.0f32;
        for i in 0..24000 {
            let y = c.tick((2.0 * PI * 440.0 * i as f32 / sr).sin() * 0.5);
            if i > 12000 { max_out = max_out.max(y.abs()); }
        }
        assert!(max_out.is_finite() && max_out < 2.0, "stable at zero depth: {}", max_out);
    }

    #[test]
    fn bandwidth_is_limited() {
        // BBD bandwidth: nothing like a digital chorus — top end must sag
        let sr = 48000.0;
        let mut lo_pass = 0.0f32; let mut hi_pass = 0.0f32;
        let mut c1 = BbdChorus::new(sr);
        c1.mix = 1.0; c1.depth_ms = 0.0; c1.noise_level = 0.0;
        for i in 0..24000 {
            let y = c1.tick((2.0 * PI * 500.0 * i as f32 / sr).sin() * 0.5);
            if i > 12000 { lo_pass = lo_pass.max(y.abs()); }
        }
        let mut c2 = BbdChorus::new(sr);
        c2.mix = 1.0; c2.depth_ms = 0.0; c2.noise_level = 0.0;
        for i in 0..24000 {
            let y = c2.tick((2.0 * PI * 15000.0 * i as f32 / sr).sin() * 0.5);
            if i > 12000 { hi_pass = hi_pass.max(y.abs()); }
        }
        eprintln!("bbd bandwidth: 500Hz {:.3} vs 15kHz {:.3}", lo_pass, hi_pass);
        assert!(hi_pass < lo_pass * 0.5, "BBD bandwidth must roll the top: {} vs {}", hi_pass, lo_pass);
    }
}
