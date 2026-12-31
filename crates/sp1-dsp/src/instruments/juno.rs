//! juno — Juno-60: DCO pair + sub through a resonant lowpass, then THE chorus.
//! Used on both the pads bus and the lead bus.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::synth::delay::DelayC;
use crate::synth::envelope::EnvGen;
use crate::synth::filter::Rlpf;
use crate::synth::osc::{Drift, Noise, PulseBl, SawDpw, SinOsc};
use crate::synth::pan::xfade2;

/// sc: osc = SawDPW(freq) + SawDPW(freq*(1+detune))*0.7
///   sub = Pulse(freq*0.5, 0.5) * 0.4
///   fc = (cutoff + fenv*fenvamt) * lfo — lfo = sin(lforate) ranged 1+-lfoamt
///   sig = RLPF(osc+sub, fc.clip(80,12000), 1 - resonance*0.7)
///   chorus: DelayC modulated 8..16ms at 0.5 Hz, opposite phases, XFade2
pub struct Juno {
    env: EnvGen,
    fenv: EnvGen,
    saw1: SawDpw, saw2: SawDpw,
    sub: PulseBl,
    rlpf_l: Rlpf,
    lfo_phase: f64,
    ch_lfo_phase_l: f64, ch_lfo_phase_r: f64,
    dlc: DelayC, drc: DelayC,
    freq: f32, detune: f32, resonance: f32, cutoff: f32,
    fenvamt: f32, lfoamt: f32, lforate: f32, chorusmix: f32,
    sr: f32,
    drift: Drift,
    attack: f32, sustain: f32, release: f32,
    /// amp*voice levelScale — set by the renderer per-event
    pub level: f32,
    pub done: bool,
}

impl Juno {
    #[allow(clippy::too_many_arguments)]
    pub fn new(sr: f32, freq: f32, sustain: f32, resonance: f32, attack: f32, release: f32,
               detune: f32, chorusmix: f32, cutoff: f32, fenvamt: f32, fenvdec: f32,
               lfoamt: f32, lforate: f32) -> Self {
        Juno {
            env: EnvGen::linen(sr, attack, sustain, release),
            fenv: EnvGen::perc(sr, 0.002, fenvdec, -4.0),
            saw1: SawDpw::new(sr, 0.0),
            saw2: SawDpw::new(sr, 0.0),
            sub: PulseBl::new(sr),
            rlpf_l: Rlpf::new(sr, cutoff, 1.0 - resonance * 0.7),
            lfo_phase: 0.0,
            // sc: SinOsc.kr(0.5, 0) left, SinOsc.kr(0.5, pi) right
            ch_lfo_phase_l: 0.0,
            ch_lfo_phase_r: 0.5, // pi in radians = half-cycle
            dlc: DelayC::new(sr, 0.03, 0.012),
            drc: DelayC::new(sr, 0.03, 0.012),
            freq, detune, resonance, cutoff, fenvamt, lfoamt, lforate, chorusmix,
            sr,
            drift: Drift::new(1, 0.0),
            attack, sustain, release,
            level: 1.0,
            done: false,
        }
    }
    /// colorize — hardware coloration layer: per-voice oscillator drift plus
    /// component-tolerance variance in filter cutoff, envelope times, detune.
    /// Deterministic per seed; default construction stays mathematically exact
    /// so the verification tests keep their reference behavior.
    pub fn colorize(&mut self, seed: u32) {
        self.colorize_scaled(seed, 1.0);
    }
    /// scaled colorize — amount 0..1 scales drift depth and detune variance.
    /// stabs need pitch precision (cat-meow sourness when chord voices wander
    /// apart); pads can take the full analog treatment.
    pub fn colorize_scaled(&mut self, seed: u32, amount: f32) {
        let mut n = Noise::new(seed.max(1));
        let r1 = n.tick();
        let r2 = n.tick();
        let r3 = n.tick();
        self.cutoff *= 1.0 + r1 * 0.02 * amount;
        self.detune *= 1.0 + r3 * 0.15 * amount;
        self.drift = Drift::new(seed ^ 0x9e3779b9, 0.0023 * amount);
        let atk = self.attack * (1.0 + r2 * 0.03 * amount);
        let rel = self.release * (1.0 + r1 * 0.03 * amount);
        self.env = EnvGen::linen(self.sr, atk, self.sustain, rel);
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done {
            return [0.0, 0.0];
        }
        let df = self.drift.tick();
        let osc = self.saw1.tick(self.freq * df) + self.saw2.tick(self.freq * df * (1.0 + self.detune)) * 0.7
            + self.sub.tick(self.freq * df * 0.5, 0.5) * 0.5;
        let fenv = self.fenv.tick();
        // filter lfo: sin at lforate ranged to 1 +- lfoamt
        let lfov = (self.lfo_phase * 2.0 * core::f64::consts::PI).sin() as f32;
        self.lfo_phase += (self.lforate / self.sr) as f64;
        if self.lfo_phase >= 1.0 { self.lfo_phase -= 1.0; }
        let lfo_mul = 1.0 - self.lfoamt + (lfov * 0.5 + 0.5) * (2.0 * self.lfoamt);
        let fc = ((self.cutoff + fenv * self.fenvamt) * lfo_mul).clamp(80.0, 12000.0);
        let rq = 1.0 - self.resonance * 0.7;
        self.rlpf_l.set(fc, rq);
        // the rlpf is mono in sc — one filter pre-chorus; stereo split happens
        // in the chorus. filter once, feed both delays.
        let sig = self.rlpf_l.tick(osc);
        // chorus delay times: 8..16 ms triangle-swept by sine at 0.5 Hz
        let lf = (self.ch_lfo_phase_l * 2.0 * core::f64::consts::PI).sin() as f32;
        let rf = (self.ch_lfo_phase_r * 2.0 * core::f64::consts::PI).sin() as f32;
        let adv = (0.5 / self.sr) as f64;
        self.ch_lfo_phase_l += adv;
        self.ch_lfo_phase_r += adv;
        if self.ch_lfo_phase_l >= 1.0 { self.ch_lfo_phase_l -= 1.0; }
        if self.ch_lfo_phase_r >= 1.0 { self.ch_lfo_phase_r -= 1.0; }
        let dl_time = 0.008 + (lf * 0.5 + 0.5) * 0.008;
        let dr_time = 0.008 + (rf * 0.5 + 0.5) * 0.008;
        self.dlc.set_delay(dl_time, self.sr);
        self.drc.set_delay(dr_time, self.sr);
        let chl = self.dlc.tick(sig);
        let chr = self.drc.tick(sig);
        let pos = self.chorusmix * 2.0 - 1.0;
        let outl = xfade2(sig, chl, pos);
        let outr = xfade2(sig, chr, pos);
        let env = self.env.tick();
        if self.env.done {
            self.done = true;
        }
        [outl * env * 0.5 * self.level, outr * env * 0.5 * self.level]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn default_juno(sr: f32, chorusmix: f32) -> Juno {
        // the pads-chain parameterization: slow attack pad
        Juno::new(sr, 110.0, 1.0, 0.3, 0.05, 0.4, 0.003, chorusmix, 2400.0, 0.0, 0.2, 0.0, 0.1)
    }

    #[test]
    fn chorus_decorrelates_stereo() {
        let sr = 48000.0;
        let mut j = default_juno(sr, 0.55);
        // render half a second past the attack; measure L/R difference energy
        let mut diff_energy = 0.0f64;
        let mut dry_energy = 0.0f64;
        let n = (0.5 * sr) as usize;
        // skip attack transient into the sustain region
        for _ in 0..(0.2 * sr) as usize { j.tick(); }
        for _ in 0..n {
            let [l, r] = j.tick();
            let d = (l - r) as f64;
            diff_energy += d * d;
            dry_energy += (l as f64) * (l as f64);
            assert!(l.is_finite() && r.is_finite(), "juno output non-finite");
        }
        let ratio = diff_energy / dry_energy.max(1e-9);
        assert!(ratio > 0.001, "chorus not decorrelating: diff/dry ratio {}", ratio);
    }

    #[test]
    fn chorus_delay_is_time_varying() {
        let sr = 48000.0;
        let mut j = default_juno(sr, 0.55);
        // the difference signal must itself vary over time — static decorrelation
        // would mean a fixed offset, not a swept chorus. correlate two half-second
        // windows of the diff signal: a swept chorus decorrelates across the sweep
        for _ in 0..(0.2 * sr) as usize { j.tick(); }
        let mut win1 = Vec::new();
        let mut win2 = Vec::new();
        for _ in 0..(0.5 * sr) as usize {
            let [l, r] = j.tick();
            win1.push((l - r) as f64);
        }
        // chorus lfo is 0.5 Hz — a 0.5s window shift is a quarter period, where
        // the delay sweep direction reverses: windows should NOT be identical
        for _ in 0..(0.5 * sr) as usize {
            let [l, r] = j.tick();
            win2.push((l - r) as f64);
        }
        let same = win1.iter().zip(win2.iter()).filter(|(a, b)| (*a - *b).abs() < 1e-6).count();
        assert!(same < win1.len() / 2, "chorus sweep appears static: {}/{} identical", same, win1.len());
    }

    #[test]
    fn chorus_zero_mix_passes_dry() {
        let sr = 48000.0;
        let mut wet = default_juno(sr, 0.0);
        // chorusmix 0 => pos -1 => xfade2 all-dry: L and R must be IDENTICAL
        // because the only stereo difference source is the chorus
        for _ in 0..(0.3 * sr) as usize { wet.tick(); }
        let mut maxdiff = 0.0f32;
        for _ in 0..(0.2 * sr) as usize {
            let [l, r] = wet.tick();
            maxdiff = maxdiff.max((l - r).abs());
        }
        assert!(maxdiff < 1e-6, "chorusmix 0 should be perfectly correlated: {}", maxdiff);
    }

    #[test]
    fn juno_completes_note() {
        let sr = 48000.0;
        let mut j = default_juno(sr, 0.55);
        let mut rendered = 0;
        while !j.done && rendered < (6.0 * sr) as usize {
            j.tick();
            rendered += 1;
        }
        assert!(j.done, "juno voice never finished");
    }
}
