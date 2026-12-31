//! apxperc — metallic ping texture: Ringz'd noise + enveloped sine at fq.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::filter::Ringz;
use crate::synth::osc::{Noise, SinOsc};
use crate::synth::pan::pan2;

/// sc: Ringz.ar(WhiteNoise.ar, fq.min(18000), 0.02) * 2
///   + SinOsc.ar(fq.min(18000)) * EnvGen.kr(Env.perc(0.001, sustain*0.5)) * 0.5
/// master env: perc(0.001, sustain), Pan2.
pub struct ApxPerc {
    env: EnvGen,
    ringz: Ringz,
    noise: Noise,
    sine: SinOsc,
    sine_env: EnvGen,
    fq: f32, pan: f32,
    pub done: bool,
}

impl ApxPerc {
    pub fn new(sr: f32, fq: f32, sustain: f32, pan: f32, noise_seed: u32) -> Self {
        let fq = fq.min(18000.0);
        ApxPerc {
            env: EnvGen::perc(sr, 0.001, sustain, -4.0),
            ringz: Ringz::new(sr, fq, 0.02),
            noise: Noise::new(noise_seed),
            sine: SinOsc::new(sr),
            sine_env: EnvGen::perc(sr, 0.001, sustain * 0.5, -4.0),
            fq, pan,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done {
            return [0.0, 0.0];
        }
        let sig = self.ringz.tick(self.noise.tick()) * 2.0
            + self.sine.tick(self.fq) * self.sine_env.tick() * 0.5;
        let env = self.env.tick();
        if self.env.done {
            self.done = true;
        }
        pan2(sig, self.pan).map(|x| x * env)
    }
}
