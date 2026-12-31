//! Oscillators: SawDPW, bandlimited pulse, sine, noise.

/// SawDPW — differentiated parabolic waveform sawtooth.
/// Exact port of the sc3-plugins MCLDOscUGens SawDPW audio-rate loop:
/// phase in [-1,1) advancing by 2f/sr; val = phase^2; output is the
/// difference of successive vals scaled by sr/(8f(1-f/sr)).
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
pub struct SawDpw {
    phase: f64,
    val: f32,
    scalefac: f32,
    prevfreq: f32,
    sr: f32,
}

impl SawDpw {
    pub fn new(sr: f32, init_phase: f64) -> Self {
        SawDpw { phase: init_phase, val: 0.0, scalefac: 0.0, prevfreq: 0.0, sr }
    }
    pub fn tick(&mut self, freq: f32) -> f32 {
        // mFreqMul = 2/sr; phase increments by freq*freqmul
        self.phase += (freq * 2.0 / self.sr) as f64;
        if self.phase >= 1.0 { self.phase -= 2.0; }
        if self.phase < -1.0 { self.phase += 2.0; }
        let oldval = self.val;
        self.val = (self.phase * self.phase) as f32;
        if freq != self.prevfreq {
            self.prevfreq = freq;
            self.scalefac = self.sr / (8.0 * freq * (1.0 - freq / self.sr));
        }
        (self.val - oldval) * self.scalefac
    }
}

/// Bandlimited pulse via the Dirichlet-kernel method — the same mathematical
/// family as SC's Pulse (which realizes it through sine/cosecant tables).
/// N = floor(sr/(2f)) harmonic partials, pulse = kernel(x) - kernel(x - duty).
/// Amplitude normalized so duty=0.5 output swings approximately +-1.
pub struct PulseBl {
    phase: f64,
    sr: f32,
}

impl PulseBl {
    pub fn new(sr: f32) -> Self {
        PulseBl { phase: 0.0, sr }
    }
    #[inline]
    fn dirichlet(x: f64, n2_1: f64) -> f64 {
        // sin(pi*(2N+1)*x) / ((2N+1) sin(pi*x)); removable singularity at integers
        let denom = (core::f64::consts::PI * x).sin();
        if denom.abs() < 1e-9 {
            return 1.0;
        }
        ((core::f64::consts::PI * n2_1 * x).sin()) / (n2_1 * denom)
    }
    pub fn tick(&mut self, freq: f32, duty: f32) -> f32 {
        self.phase += (freq / self.sr) as f64;
        if self.phase >= 1.0 { self.phase -= 1.0; }
        if self.phase < 0.0 { self.phase += 1.0; }
        let n = ((self.sr * 0.5) / freq.max(1.0)) as usize;
        let n2_1 = (2 * n + 1) as f64;
        let duty = duty.clamp(0.02, 0.98) as f64;
        let mut x2 = self.phase - duty;
        if x2 < 0.0 { x2 += 1.0; }
        let a = Self::dirichlet(self.phase, n2_1);
        let b = Self::dirichlet(x2, n2_1);
        // difference of two kernels; scale to roughly +-1 at duty 0.5
        ((a - b) * 0.5) as f32
    }
}

/// Naive sine — matches SinOsc.ar character for musical purposes.
pub struct SinOsc {
    phase: f64,
    sr: f32,
}

impl SinOsc {
    pub fn new(sr: f32) -> Self {
        SinOsc { phase: 0.0, sr }
    }
    pub fn tick(&mut self, freq: f32) -> f32 {
        let out = (self.phase * 2.0 * core::f64::consts::PI).sin() as f32;
        self.phase += (freq / self.sr) as f64;
        if self.phase >= 1.0 { self.phase -= 1.0; }
        out
    }
}

/// Deterministic xorshift noise — same generator family as sp1-dsp's vinyl
/// texture. WhiteNoise.ar character (uniform, full-band).
pub struct Noise {
    state: u32,
}

impl Noise {
    pub fn new(seed: u32) -> Self {
        Noise { state: seed.max(1) }
    }
    /// uniform in [-1, 1)
    pub fn tick(&mut self) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        (self.state as f32 / 2147483648.0) - 1.0
    }
}

/// drift — analog-oscillator pitch wander as a mean-reverting random walk
/// (Ornstein-Uhlenbeck process): hardware oscillators never sit exactly on
/// pitch, they wander a few cents on a ~1 second timescale, and no two voices
/// wander together. Deterministic per seed — the composition stays reproducible.
pub struct Drift {
    noise: Noise,
    value: f32,
    amount: f32,
}

impl Drift {
    /// amount = max deviation as a frequency fraction (0.0023 ~= 4 cents)
    pub fn new(seed: u32, amount: f32) -> Self {
        Drift { noise: Noise::new(seed), value: 0.0, amount }
    }
    /// frequency multiplier wandering in 1.0 +- amount.
    /// OU constants: reversion 2e-5/sample ~= 1s time constant at 48k;
    /// step scaled so the stationary std lands near amount/2.
    pub fn tick(&mut self) -> f32 {
        let step = self.noise.tick() * self.amount * 3.16e-3;
        self.value += step - self.value * 2.0e-5;
        if self.value > self.amount { self.value = self.amount; }
        if self.value < -self.amount { self.value = -self.amount; }
        1.0 + self.value
    }
}

/// SC .softclip — exactly the UGen: perfectly linear region from -0.5 to +0.5,
/// then the rational curve (|x| - 0.25) / x, asymptoting to +-1.
#[inline]
pub fn softclip(x: f32) -> f32 {
    let a = x.abs();
    if a <= 0.5 {
        x
    } else {
        (a - 0.25) / x
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sawdpw_bounded_and_dc_free() {
        let mut s = SawDpw::new(48000.0, 0.0);
        let mut max = 0.0f32;
        let mut sum = 0.0f64;
        for _ in 0..48000 {
            let y = s.tick(220.0);
            assert!(y.is_finite());
            max = max.max(y.abs());
            sum += y as f64;
        }
        assert!(max < 2.5, "saw peak {} out of range", max);
        assert!((sum / 48000.0).abs() < 0.05, "saw dc offset {}", sum / 48000.0);
    }

    #[test]
    fn pulse_bounded() {
        let mut p = PulseBl::new(48000.0);
        for _ in 0..48000 {
            let y = p.tick(110.0, 0.5);
            assert!(y.is_finite() && y.abs() < 1.6, "pulse out {}", y);
        }
    }

    #[test]
    fn softclip_sc_shape() {
        assert_eq!(softclip(0.0), 0.0);
        assert!((softclip(0.5) - 0.5).abs() < 1e-6); // linear region edge
        assert!((softclip(1.0) - 0.75).abs() < 1e-6); // (1 - 0.25)/1
        assert!(softclip(10.0) > 0.97 && softclip(10.0) < 1.0); // asymptote
        assert!(softclip(-0.5) == -0.5);
    }
}
