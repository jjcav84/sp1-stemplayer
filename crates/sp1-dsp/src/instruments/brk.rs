//! brk/brkrev — the sample-playback drum engine. The entire drum bus runs on
//! these: rate-shifted mono samples through HPF 40, a linen(-6) envelope,
//! and a parallel softclip crunch stage.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::filter::Hpf;
use crate::synth::osc::{softclip, Noise};
use crate::synth::pan::pan2;

/// brk — forward sample player.
/// sc: PlayBuf rate, env = linen(0.001, 0, decay, curve -6), HPF 40,
/// sig + softclip(sig*3)*0.15, Pan2.
pub struct Brk<'a> {
    sample: &'a [f32],
    pos: f64,
    step: f64,
    env: EnvGen,
    hpf: Hpf,
    amp: f32, pan: f32,
    pub done: bool,
}

impl<'a> Brk<'a> {
    /// rate scales both pitch and speed; sample_rate_ratio = file_sr / engine_sr
    pub fn new(sr: f32, sample: &'a [f32], rate: f32, amp: f32, pan: f32, decay: f32, sample_sr: f32) -> Self {
        let mut env = EnvGen::linen_curve(sr, 0.001, 0.0, decay, -6.0);
        env.scale = 1.0;
        Brk {
            sample,
            pos: 0.0,
            step: (rate * sample_sr / sr) as f64,
            env,
            hpf: Hpf::new(sr, 40.0),
            amp, pan,
            done: false,
        }
    }
    /// colorize — per-hit performance variance: real hits never repeat exactly.
    /// rate (pitch+speed) +/-0.4%, amp +/-4%, decay +/-4%, pan micro-jitter.
    /// Deterministic per seed — reproducible humanization.
    pub fn colorize(&mut self, seed: u32, sr: f32, decay: f32) {
        self.colorize_impl(seed, sr, decay, true);
    }
    /// machine one-shot variance: amp/decay/pan only — rate variance detunes
    /// overlapping kick rings against each other and the beat frequency flaps
    /// like a flip-flop sandal. drum machines don't drift pitch per hit.
    pub fn colorize_machine(&mut self, seed: u32, sr: f32, decay: f32) {
        self.colorize_impl(seed, sr, decay, false);
    }
    fn colorize_impl(&mut self, seed: u32, sr: f32, decay: f32, rate_var: bool) {
        let mut n = Noise::new(seed.max(1));
        let r_rate = n.tick();
        let r_amp = n.tick();
        let r_dec = n.tick();
        let r_pan = n.tick();
        if rate_var {
            self.step *= (1.0 + r_rate * 0.004) as f64;
        }
        self.amp *= 1.0 + r_amp * 0.04;
        self.pan = (self.pan + r_pan * 0.02).clamp(-1.0, 1.0);
        let d = decay * (1.0 + r_dec * 0.04);
        self.env = EnvGen::linen_curve(sr, 0.001, 0.0, d, -6.0);
        self.env.scale = 1.0;
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done {
            return [0.0, 0.0];
        }
        // linear interpolation playback (PlayBuf uses linear for rate-shifts)
        let i = self.pos as usize;
        let frac = (self.pos - i as f64) as f32;
        let sig = if i + 1 < self.sample.len() {
            self.sample[i] + (self.sample[i + 1] - self.sample[i]) * frac
        } else if i < self.sample.len() {
            self.sample[i]
        } else {
            0.0
        };
        self.pos += self.step;
        if self.pos as usize >= self.sample.len() || self.env.done {
            self.done = true;
        }
        let env = self.env.tick();
        let mut sig = self.hpf.tick(sig) * env;
        // parallel crunch — NOT enveloped in sc? check: sig = sig + (sig*3).softclip*0.15
        // — the addition happens after env multiplication in the ugen chain order:
        // sig = sig * env first, then the softclip line uses THAT sig
        sig = sig + softclip(sig * 3.0) * 0.15;
        let [l, r] = pan2(sig * self.amp, self.pan);
        [l, r]
    }
}

/// brkrev — reverse player: starts at the last frame, steps backwards. No
/// envelope beyond doneAction at the start of the buffer.
pub struct BrkRev<'a> {
    sample: &'a [f32],
    pos: f64,
    step: f64,
    hpf: Hpf,
    amp: f32, pan: f32,
    pub done: bool,
}

impl<'a> BrkRev<'a> {
    pub fn new(sr: f32, sample: &'a [f32], rate: f32, amp: f32, pan: f32, sample_sr: f32) -> Self {
        BrkRev {
            sample,
            pos: (sample.len() - 1) as f64,
            step: (rate * sample_sr / sr) as f64,
            hpf: Hpf::new(sr, 40.0),
            amp, pan,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done {
            return [0.0, 0.0];
        }
        let i = self.pos.max(0.0) as usize;
        let frac = (self.pos - self.pos.floor()) as f32;
        let sig = if i < self.sample.len() && i > 0 {
            // reverse playback interpolates toward the previous frame
            self.sample[i] + (self.sample[i - 1] - self.sample[i]) * (1.0 - frac)
        } else if i < self.sample.len() {
            self.sample[i]
        } else {
            0.0
        };
        self.pos -= self.step;
        if self.pos < 0.0 {
            self.done = true;
        }
        let sig = self.hpf.tick(sig);
        let [l, r] = pan2(sig * self.amp, self.pan);
        [l, r]
    }
}
