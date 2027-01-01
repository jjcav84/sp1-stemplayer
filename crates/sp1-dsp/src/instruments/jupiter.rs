//! jupiter — the Roland Jupiter voice. Where the juno is ONE osc per voice
//! wrapped in chorus, the JP is a dual-VCO stack with big unison width and a
//! brighter, smoother 4-pole lowpass (IR3109 OTA cascade — no per-stage
//! saturation in the feedback loop, which is why Roland resonance sings
//! "clean" where the Moog ladder gets juicy). Signature: the width comes
//! from detuned VCO pairs spread across stereo, not a chorus effect.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::filter::Rlpf;
use crate::synth::osc::{Noise, PulseBl, SawDpw};
use crate::synth::pan::pan2;

pub struct Jupiter {
    env: EnvGen, fenv: EnvGen,
    // six detuned saw voices spread over stereo — the unison stack
    saws_l: [SawDpw; 3],
    saws_r: [SawDpw; 3],
    sub_l: PulseBl, sub_r: PulseBl,
    lpf_l: Rlpf, lpf_r: Rlpf,
    noise: Noise,
    freq: f32, spread: f32, cutoff: f32, res: f32, fenvamt: f32, width: f32,
    sr: f32,
    pub done: bool,
}

impl Jupiter {
    /// spread: 0..0.02 detune range across the unison voices (JP-8 unison)
    /// width: stereo spread of the two osc groups, 0..1
    #[allow(clippy::too_many_arguments)]
    pub fn new(sr: f32, freq: f32, sustain: f32, attack: f32, release: f32,
               cutoff: f32, res: f32, fenvamt: f32, fenvdec: f32,
               spread: f32, width: f32) -> Self {
        let mk = || [SawDpw::new(sr, 0.0), SawDpw::new(sr, 0.33), SawDpw::new(sr, 0.66)];
        Jupiter {
            env: EnvGen::linen(sr, attack, sustain, release),
            fenv: EnvGen::perc(sr, attack.max(0.001), fenvdec, -4.0),
            saws_l: mk(), saws_r: mk(),
            sub_l: PulseBl::new(sr), sub_r: PulseBl::new(sr),
            lpf_l: Rlpf::new(sr, cutoff, res),
            lpf_r: Rlpf::new(sr, cutoff, res),
            noise: Noise::new(0xbeef),
            freq, spread, cutoff, res, fenvamt, width,
            sr,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let f = self.freq;
        let s = self.spread;
        // unison detune ladder: -s, 0, +s per group, mirrored between L/R groups
        // and slightly offset — that's the width without any chorus
        let det_l = [-s, 0.0, s];
        let det_r = [-s * 1.31, s * 0.27, s * 0.93]; // irrational-ish offsets
        let mut ol = 0.0; let mut orr = 0.0;
        for i in 0..3 {
            ol += self.saws_l[i].tick(f * (1.0 + det_l[i])) / 3.0;
            orr += self.saws_r[i].tick(f * (1.0 + det_r[i])) / 3.0;
        }
        // VCO-2 group: pulse at octave-down for body
        ol += self.sub_l.tick(f * 0.5, 0.5) * 0.35;
        orr += self.sub_r.tick(f * 0.5, 0.5) * 0.35;
        // Roland filter env: fast-open then settle — the JP "bloom"
        let fenv = self.fenv.tick();
        let fc = (self.cutoff + fenv * self.fenvamt).clamp(80.0, 14_000.0_f32.min(self.sr * 0.45));
        self.lpf_l.set(fc, self.res);
        self.lpf_r.set(fc, self.res);
        let l = self.lpf_l.tick(ol);
        let r = self.lpf_r.tick(orr);
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        // width: blend the two groups toward/away from mono
        let mono = (l + r) * 0.5;
        let wl = mono + (l - mono) * (0.5 + self.width);
        let wr = mono + (r - mono) * (0.5 + self.width);
        [wl * env * 0.4, wr * env * 0.4]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The JP signature: stereo width WITHOUT a chorus — the detuned unison
    /// stack itself decorrelates. If width comes only from an FX, this fails.
    #[test]
    fn unison_width_without_chorus() {
        let sr = 48000.0;
        let mut j = Jupiter::new(sr, 110.0, 1.0, 0.01, 0.4, 4000.0, 0.3, 0.0, 0.3, 0.004, 1.0);
        for _ in 0..24_000 { j.tick(); }
        let mut diff = 0.0f64; let mut energy = 0.0f64;
        for _ in 0..48_000 {
            let [l, r] = j.tick();
            diff += ((l - r) as f64).powi(2);
            energy += (l as f64).powi(2);
            assert!(l.is_finite() && r.is_finite());
        }
        assert!(diff / energy.max(1e-9) > 0.05, "jupiter not wide: {}", diff / energy);
    }

    #[test]
    fn mono_at_zero_width() {
        let sr = 48000.0;
        let mut j = Jupiter::new(sr, 110.0, 0.5, 0.01, 0.3, 4000.0, 0.3, 0.0, 0.3, 0.0, 0.0);
        for _ in 0..24_000 { j.tick(); }
        // width 0 + spread 0: L and R groups are identical -> out is mono
        let mut maxdiff = 0.0f32;
        for _ in 0..12_000 {
            let [l, r] = j.tick();
            maxdiff = maxdiff.max((l - r).abs());
        }
        assert!(maxdiff < 0.02, "should be near-mono: {}", maxdiff);
    }
}
