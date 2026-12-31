//! mbase — deep sub kick: sine body with a big pitch-drop envelope, reinforced
//! by a half-frequency sub sine, driven through tanh.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::osc::SinOsc;

/// sc: env = perc(0.001, decay) * amp; penv = perc(0.001, 0.09) * attackv
///     body = sin(freq*(1+penv*8)) + sin(freq*0.5*(1+penv*4))*0.35
///     sig = tanh(body*1.9)
pub struct MBase {
    env: EnvGen, penv: EnvGen,
    s1: SinOsc, s2: SinOsc,
    freq: f32, attackv: f32,
    pub done: bool,
}

impl MBase {
    pub fn new(sr: f32, freq: f32, amp: f32, decay: f32, attackv: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.001, decay, -4.0);
        env.scale = amp;
        MBase {
            env,
            penv: EnvGen::perc(sr, 0.001, 0.09, -4.0),
            s1: SinOsc::new(sr), s2: SinOsc::new(sr),
            freq, attackv,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let penv = self.penv.tick() * self.attackv;
        let body = self.s1.tick(self.freq * (1.0 + penv * 8.0))
            + self.s2.tick(self.freq * 0.5 * (1.0 + penv * 4.0)) * 0.35;
        let sig = (body * 1.9).tanh();
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let out = sig * env;
        [out, out]
    }
}
