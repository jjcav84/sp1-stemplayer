//! xbasekick — the jomox-style synth kick. The octave-up "knock" partials
//! crushed through tanh are what makes the sub audible on small speakers —
//! and because the body is a clean sine at `freq`, the kick can be played
//! melodically like a bass synth.
//!
//! sc: env = perc(0.001, decay, -2) * amp
//!     penv = perc(0.0005, 0.016, -6) * snap * 5
//!     pitch = freq * (1 + penv)
//!     body = SinOsc(pitch)
//!     knock = (SinOsc(pitch*2)*0.95 + SinOsc(pitch*3)*0.42) * kenv
//!     kenv = perc(0.001, decay*0.5, -3)
//!     clk = HPF(noise, 3000) * perc(0.0005, 0.004) * click
//!     sig = body*1.2 + tanh(knock*3)*1.15 + clk*0.5

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::synth::envelope::EnvGen;
use crate::synth::filter::Hpf;
use crate::synth::osc::{Noise, SinOsc};

pub struct XBaseKick {
    env: EnvGen,
    penv: EnvGen,
    kenv: EnvGen,
    cenv: EnvGen,
    s_body: SinOsc, s_k2: SinOsc, s_k3: SinOsc,
    hpf: Hpf, noise: Noise,
    freq: f32, snap: f32, click: f32,
    pub done: bool,
}

impl XBaseKick {
    pub fn new(sr: f32, freq: f32, amp: f32, decay: f32, click: f32, snap: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.001, decay, -2.0);
        env.scale = amp;
        XBaseKick {
            env,
            penv: EnvGen::perc(sr, 0.0005, 0.016, -6.0),
            kenv: EnvGen::perc(sr, 0.001, decay * 0.5, -3.0),
            cenv: EnvGen::perc(sr, 0.0005, 0.004, -4.0),
            s_body: SinOsc::new(sr),
            s_k2: SinOsc::new(sr),
            s_k3: SinOsc::new(sr),
            hpf: Hpf::new(sr, 3000.0),
            noise: Noise::new(0x9e3779b9 ^ (freq * 100.0) as u32),
            freq, snap, click,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let penv = self.penv.tick() * self.snap * 5.0;
        let pitch = self.freq * (1.0 + penv);
        let body = self.s_body.tick(pitch);
        let kenv = self.kenv.tick();
        let knock = (self.s_k2.tick(pitch * 2.0) * 0.95 + self.s_k3.tick(pitch * 3.0) * 0.42) * kenv;
        let clk = self.hpf.tick(self.noise.tick()) * self.cenv.tick() * self.click;
        let sig = body * 1.2 + (knock * 3.0).tanh() * 1.15 + clk * 0.5;
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let out = sig * env;
        [out, out]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// THE signature test: after the 16ms pitch snap, the tail must be a
    /// stable sine at `freq` — this is what makes the kick playable as bass.
    #[test]
    fn kick_is_melodic() {
        let sr = 48000.0;
        let freq = 52.0;
        // long decay keeps the envelope nearly flat over the autocorrelation
        // window — the envelope decay itself caps measurable corr at e^(-T/tau)
        let mut k = XBaseKick::new(sr, freq, 0.9, 1.8, 0.22, 0.5);
        for _ in 0..(0.15 * sr) as usize { k.tick(); }
        // autocorrelate the tail at the expected period: sr/52 ≈ 923 samples
        let period = (sr / freq) as usize;
        let n = period * 4;
        let mut buf = Vec::with_capacity(n + period);
        for _ in 0..(n + period) { buf.push(k.tick()[0]); }
        let mut num = 0.0f64;
        let mut den = 0.0f64;
        for i in 0..n {
            num += buf[i] as f64 * buf[i + period] as f64;
            den += buf[i] as f64 * buf[i] as f64;
        }
        let corr = num / den.max(1e-9);
        assert!(corr > 0.95, "kick tail not periodic at {}Hz: corr {}", freq, corr);
    }

    #[test]
    fn different_freqs_different_periods() {
        let sr = 48000.0;
        for freq in [40.0f32, 65.0] {
            let mut k = XBaseKick::new(sr, freq, 0.9, 1.8, 0.2, 0.3);
            for _ in 0..(0.2 * sr) as usize { k.tick(); }
            let period = (sr / freq) as usize;
            let n = period * 3;
            let mut buf = Vec::with_capacity(n + period);
            for _ in 0..(n + period) { buf.push(k.tick()[0]); }
            let mut num = 0.0f64; let mut den = 0.0f64;
            for i in 0..n {
                num += buf[i] as f64 * buf[i + period] as f64;
                den += buf[i] as f64 * buf[i] as f64;
            }
            assert!(num / den > 0.9, "{}Hz tail not periodic", freq);
        }
    }
}
