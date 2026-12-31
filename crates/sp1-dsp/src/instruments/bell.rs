//! bell — the RDJ music-box voice: sine + partials, long exponential decay.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::osc::SinOsc;
use crate::synth::pan::pan2;

/// sc: perc(0.002, sustain, 1, -6); partials 1.0, 2.01*0.4b, 3.02*0.18b, 4.7*0.07b
pub struct Bell {
    env: EnvGen,
    s1: SinOsc, s2: SinOsc, s3: SinOsc, s4: SinOsc,
    freq: f32, bright: f32, pan: f32,
    /// per-hit performance variance — renderer sets per event, default 1.0
    pub amp_var: f32,
    pub done: bool,
}

impl Bell {
    pub fn new(sr: f32, freq: f32, sustain: f32, pan: f32, bright: f32) -> Self {
        Bell {
            env: EnvGen::perc(sr, 0.002, sustain, -6.0),
            s1: SinOsc::new(sr), s2: SinOsc::new(sr), s3: SinOsc::new(sr), s4: SinOsc::new(sr),
            freq, bright, pan,
            amp_var: 1.0,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done {
            return [0.0, 0.0];
        }
        let sig = (self.s1.tick(self.freq) * 1.0
            + self.s2.tick(self.freq * 2.01) * 0.4 * self.bright
            + self.s3.tick(self.freq * 3.02) * 0.18 * self.bright
            + self.s4.tick(self.freq * 4.7) * 0.07 * self.bright) * 0.5;
        let env = self.env.tick();
        if self.env.done {
            self.done = true;
        }
        let [l, r] = pan2(sig, self.pan);
        [l * env * self.amp_var, r * env * self.amp_var]
    }
}
