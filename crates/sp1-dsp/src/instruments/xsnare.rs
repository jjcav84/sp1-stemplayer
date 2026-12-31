//! xsnare — sine body + bandpassed noise + metallic Ringz cluster, softclipped.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::filter::{Bpf, Ringz};
use crate::synth::osc::{softclip, Noise, SinOsc};

/// sc: env = perc(0.001, sustain) * amp
///     body = SinOsc(fq) * perc(0.001, 0.12)
///     noise = BPF(white, 1900, 0.6)*0.65 + sum(Ringz(white,[2.1,3.3,4.7]*fq,0.02))*metal*0.4
///     sig = softclip((body+noise)*1.25) * 1.1
pub struct XSnare {
    env: EnvGen, benv: EnvGen,
    body: SinOsc, n1: Noise, n2: Noise,
    bpf: Bpf,
    rz: [Ringz; 3],
    fq: f32, metal: f32,
    pub done: bool,
}

impl XSnare {
    pub fn new(sr: f32, fq: f32, amp: f32, sustain: f32, metal: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.001, sustain, -4.0);
        env.scale = amp;
        XSnare {
            env,
            benv: EnvGen::perc(sr, 0.001, 0.12, -4.0),
            body: SinOsc::new(sr),
            n1: Noise::new(0x51ed ^ (fq as u32)),
            n2: Noise::new(0xdead ^ (fq as u32)),
            bpf: Bpf::new(sr, 1900.0, 0.6),
            rz: [
                Ringz::new(sr, fq * 2.1, 0.02),
                Ringz::new(sr, fq * 3.3, 0.02),
                Ringz::new(sr, fq * 4.7, 0.02),
            ],
            fq, metal,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let body = self.body.tick(self.fq) * self.benv.tick();
        let n1 = self.n1.tick();
        let mut ring = 0.0;
        for rz in self.rz.iter_mut() { ring += rz.tick(n1); }
        let noise = self.bpf.tick(self.n2.tick()) * 0.65 + ring * self.metal * 0.4;
        let sig = softclip((body + noise) * 1.25) * 1.1;
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let out = sig * env;
        [out, out]
    }
}
