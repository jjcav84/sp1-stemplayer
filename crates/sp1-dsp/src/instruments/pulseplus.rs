//! pulseplus — Waldorf Pulse+ mono bass: 3-osc stack through an aggressive
//! resonant ladder, tanh'd. The bass bus's voice.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::{EnvGen, XLine};
use crate::synth::filter::MoogFf;
use crate::synth::osc::{Drift, Noise, PulseBl, SawDpw};

/// sc: fq = freq * XLine.kr(slideup, 1.0, slidedur)
///   osc = SawDPW(fq) + SawDPW(fq*0.5)*0.8 + Pulse(fq, 0.35)*0.6
///   fenv = perc(attack, sustain*2+0.06) * 0.6
///   sig = MoogFF(osc, 900*(1+fenv*3), resonance*3.8)
///   sig = (sig*1.6).tanh, env = linen(attack, sustain, release)
pub struct PulsePlus {
    env: EnvGen,
    fenv: EnvGen,
    slide: XLine,
    saw1: SawDpw, saw2: SawDpw,
    pulse: PulseBl,
    moog: MoogFf,
    freq: f32, resonance: f32,
    drift: Drift,
    sustain: f32, attack: f32, release: f32,
    sr: f32,
    /// amp*voice — renderer sets per event
    pub level: f32,
    pub done: bool,
}

impl PulsePlus {
    pub fn new(sr: f32, freq: f32, sustain: f32, resonance: f32, attack: f32, release: f32, slideup: f32, slidedur: f32) -> Self {
        PulsePlus {
            env: EnvGen::linen(sr, attack, sustain, release),
            fenv: EnvGen::perc(sr, attack, sustain * 2.0 + 0.06, -4.0),
            slide: XLine::new(sr, slideup, 1.0, slidedur),
            saw1: SawDpw::new(sr, 0.0),
            saw2: SawDpw::new(sr, 0.0),
            pulse: PulseBl::new(sr),
            moog: MoogFf::new(sr, 900.0),
            freq, resonance,
            drift: Drift::new(1, 0.0),
            sustain, attack, release,
            sr,
            level: 1.0,
            done: false,
        }
    }
    /// colorize — hardware coloration layer: oscillator drift plus
    /// component-tolerance variance in resonance and envelope times.
    /// Deterministic per seed.
    pub fn colorize(&mut self, seed: u32) {
        let mut n = Noise::new(seed.max(1));
        let r1 = n.tick();
        let r2 = n.tick();
        self.resonance *= 1.0 + r1 * 0.05;
        self.drift = Drift::new(seed ^ 0x5bd1e995, 0.002);
        let atk = self.attack * (1.0 + r2 * 0.03);
        let rel = self.release * (1.0 + r1 * 0.03);
        self.env = EnvGen::linen(self.sr, atk, self.sustain, rel);
        self.fenv = EnvGen::perc(self.sr, atk, self.sustain * 2.0 + 0.06, -4.0);
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done {
            return [0.0, 0.0];
        }
        let fq = self.freq * self.slide.tick() * self.drift.tick();
        let osc = self.saw1.tick(fq) + self.saw2.tick(fq * 0.5) * 0.8 + self.pulse.tick(fq, 0.35) * 0.6;
        // fenv in sc carries no level scale in the ugen call — perc(attack, sustain*2+0.06) * 0.6
        let fenv = self.fenv.tick() * 0.6;
        let fc = 900.0 * (1.0 + fenv * 3.0);
        self.moog.set_freq(fc);
        let sig = self.moog.tick(osc, self.resonance * 3.8);
        let sig = (sig * 1.6).tanh();
        let env = self.env.tick();
        if self.env.done {
            self.done = true;
        }
        let out = sig * env * 0.5 * self.level;
        [out, out]
    }
}
