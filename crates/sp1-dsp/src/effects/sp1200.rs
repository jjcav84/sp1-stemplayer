//! Punchpress — the SP-1200 output stage as a processor.
//!
//! The E-mu SP-1200's sound is not a "bitcrusher": it is a specific signal
//! path — steep analog anti-alias filtering on the way in, 12-bit linear
//! quantization at a fixed 26.04 kHz, drop-sample (zero-order-hold) resampling
//! back to the program rate with all aliasing images preserved, then the
//! SSM2044 lowpass on the output stage. Omar-S runs whole mixes through this
//! chain; that is what this models.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f64::consts::PI as PI64;

/// The machine's internal sample rate.
pub const SP_RATE: f64 = 26_040.0;
/// The machine's bit depth (linear, unsigned domain — quantization is the grit).
pub const SP_BITS: u32 = 12;

/// Steep input anti-alias filter: cascade of two SC-form biquad lowpasses.
/// The hardware input section rolls sharply above ~10 kHz before the ADC —
/// modeled as a 4th-order resonant-free lowpass tuned at 10.5 kHz.
struct BiquadLp {
    x1: f64, x2: f64, y1: f64, y2: f64,
    b0: f64, b1: f64, b2: f64, a1: f64, a2: f64,
}

impl BiquadLp {
    fn butter(sr: f64, freq: f64, q: f64) -> Self {
        // clamp below nyquist — past pi the trig flips coefficient signs and
        // the filter goes exponentially unstable (validator: 12345hz + 10500hz AA)
        let freq = freq.min(sr * 0.45);
        let w = 2.0 * PI64 * freq / sr;
        let cw = w.cos();
        let alpha = w.sin() / (2.0 * q);
        let a0 = 1.0 + alpha;
        BiquadLp {
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            b0: ((1.0 - cw) * 0.5) / a0,
            b1: (1.0 - cw) / a0,
            b2: ((1.0 - cw) * 0.5) / a0,
            a1: (-2.0 * cw) / a0,
            a2: (1.0 - alpha) / a0,
        }
    }
    fn tick(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2
            - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = if y.abs() < 1e-20 { 0.0 } else { y };
        y
    }
}

/// SSM2044 — the 24 dB/oct OTA cascade on the SP-1200's outputs.
/// Four one-pole sections in cascade inside a feedback loop; the resonance
/// path in the chip is fed back from the last stage through a nonlinearity —
/// modeled with the chip's characteristic gentle saturation in the feedback
/// path (the "juice" people hear when resonance is up).
pub struct Ssm2044 {
    s1: f64, s2: f64, s3: f64, s4: f64,
    freq: f32, sr: f32,
    g: f64,
    dirty: bool,
}

impl Ssm2044 {
    pub fn new(sr: f32, freq: f32) -> Self {
        let mut f = Ssm2044 { s1: 0.0, s2: 0.0, s3: 0.0, s4: 0.0, freq, sr, g: 0.0, dirty: true };
        f.update();
        f
    }
    fn update(&mut self) {
        // one-pole coefficient: g = tan(pi f / sr), clamped below instability
        let g = (PI64 * self.freq.clamp(20.0, self.sr * 0.45) as f64 / self.sr as f64).tan();
        self.g = g / (1.0 + g);
        self.dirty = false;
    }
    pub fn set_freq(&mut self, freq: f32) {
        if freq != self.freq { self.freq = freq; self.dirty = true; }
    }
    /// res in 0..~1.05 — past ~1.0 the real chip self-oscillates
    pub fn tick(&mut self, x: f32, res: f32) -> f32 {
        if self.dirty { self.update(); }
        let g = self.g;
        // feedback through the chip's soft nonlinearity — mild tanh keeps the
        // resonance musical instead of exploding like a pure linear loop
        let fb = res.clamp(0.0, 1.3) as f64 * 4.0;
        let input = x as f64 - fb * (self.s4 * 0.5).tanh() * 2.0;
        let in_sat = (input * 0.9).tanh() / 0.9;
        let mut u = in_sat;
        let mut s = [self.s1, self.s2, self.s3, self.s4];
        for stage in s.iter_mut() {
            let v = g * (u - *stage);
            u = v + *stage;
            *stage = u + v; // trapezoidal integration — stable, analog-flavored
        }
        self.s1 = if s[0].abs() < 1e-20 { 0.0 } else { s[0] };
        self.s2 = if s[1].abs() < 1e-20 { 0.0 } else { s[1] };
        self.s3 = if s[2].abs() < 1e-20 { 0.0 } else { s[2] };
        self.s4 = if s[3].abs() < 1e-20 { 0.0 } else { s[3] };
        u as f32
    }
}

/// The complete SP-1200 through-chain, per channel.
pub struct Sp1200Channel {
    aa1: BiquadLp, aa2: BiquadLp,
    ssm: Ssm2044,
    hold: f64,
    phase: f64,
    sr: f64,
    step: f64,
}

/// Stereo processor. Drive hits the ADC headroom — in the machine, hot input
/// clips the 12-bit converter asymmetrically; quantization IS the crunch.
pub struct Sp1200 {
    ch: [Sp1200Channel; 2],
    drive: f32,
    mix: f32,
    cutoff: f32,
    res: f32,
}

impl Sp1200 {
    pub fn new(sr: f32) -> Self {
        let mk = || Sp1200Channel {
            aa1: BiquadLp::butter(sr as f64, 10_500.0, 0.707),
            aa2: BiquadLp::butter(sr as f64, 10_500.0, 0.707),
            ssm: Ssm2044::new(sr, 16_000.0),
            hold: 0.0,
            phase: 0.0,
            sr: sr as f64,
            step: SP_RATE / sr as f64,
        };
        Sp1200 {
            ch: [mk(), mk()],
            drive: 1.0,
            mix: 1.0,
            cutoff: 16_000.0,
            res: 0.0,
        }
    }
    pub fn set_drive(&mut self, d: f32) { self.drive = d.clamp(0.5, 8.0); }
    pub fn set_mix(&mut self, m: f32) { self.mix = m.clamp(0.0, 1.0); }
    /// Output SSM filter — the machine's stages sit near 16 kHz but the chip
    /// was sweepable; expose it.
    pub fn set_ssm(&mut self, cutoff: f32, res: f32) {
        self.cutoff = cutoff;
        self.res = res;
        for c in &mut self.ch { c.ssm.set_freq(cutoff); }
    }

    /// 12-bit quantization: asymmetric headroom — the ADC rails hard, and the
    /// residual quantization noise rides on the signal rather than dithering.
    #[inline]
    fn quantize(x: f64) -> f64 {
        let levels = (1u32 << (SP_BITS - 1)) as f64;
        (x * levels).round() / levels
    }

    pub fn tick(&mut self, l: f32, r: f32) -> [f32; 2] {
        let mut out = [0.0f32; 2];
        for (i, &x_in) in [l, r].iter().enumerate() {
            let c = &mut self.ch[i];
            // 1. steep analog anti-alias on input
            let mut x = c.aa1.tick(x_in as f64 * self.drive as f64);
            x = c.aa2.tick(x);
            // 2. zero-order-hold decimation to 26.04 kHz — the machine writes
            // one 12-bit word per internal tick; between ticks, nothing moves.
            c.phase += c.step;
            if c.phase >= 1.0 {
                c.phase -= 1.0;
                c.hold = Self::quantize(x.clamp(-1.0, 0.999_999));
            }
            // 3. the held value IS the output sample — all images preserved.
            // 4. SSM2044 output stage.
            let wet = c.ssm.tick(c.hold as f32, self.res);
            out[i] = x_in + (wet - x_in) * self.mix;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantizes_to_12_bit() {
        let q = Sp1200::quantize(0.1234567);
        // must land exactly on a 1/2048 grid point
        let grid = (q * 2048.0).round();
        assert!((q * 2048.0 - grid).abs() < 1e-9, "not on 12-bit grid: {}", q);
        assert!((q - 0.1235).abs() < 0.001, "value wrong: {}", q);
    }

    #[test]
    fn aliasing_is_preserved() {
        // a 12 kHz sine — partially through the AA filter — aliases to
        // |12000 - 26040| = 14040 Hz inside the machine; the image rides
        // through the open SSM output. A "clean" decimator removes it.
        let sr = 48000.0;
        let mut sp = Sp1200::new(sr);
        sp.set_ssm(20_000.0, 0.0);
        let n = 48000;
        let mut buf = vec![0.0f32; n];
        for (i, s) in buf.iter_mut().enumerate() {
            let t = i as f32 / sr;
            let x = (2.0 * core::f32::consts::PI * 12_000.0 * t).sin() * 0.3;
            *s = sp.tick(x, 0.0)[0];
        }
        // goertzel at 14040 Hz
        let k = (14_040.0 / sr * n as f32).round() as usize;
        let w = 2.0 * PI64 * k as f64 / n as f64;
        let coeff = 2.0 * w.cos();
        let (mut s0, mut s1, mut s2) = (0.0f64, 0.0f64, 0.0f64);
        for &v in &buf {
            s0 = v as f64 + coeff * s1 - s2;
            s2 = s1;
            s1 = s0;
        }
        let power = s1 * s1 + s2 * s2 - coeff * s1 * s2;
        assert!(power > 1e5, "expected 14kHz alias image, got power {}", power);
    }

    #[test]
    fn ssm_stable_at_high_res() {
        let mut f = Ssm2044::new(48000.0, 8_000.0);
        let mut n = crate::synth::osc::Noise::new(7);
        for _ in 0..96_000 {
            let y = f.tick(n.tick() * 0.5, 1.05);
            assert!(y.is_finite(), "SSM2044 diverged");
        }
    }

    #[test]
    fn dry_at_zero_mix() {
        let mut sp = Sp1200::new(48000.0);
        sp.set_mix(0.0);
        let x = 0.5;
        assert!((sp.tick(x, x)[0] - x).abs() < 1e-6);
    }
}
