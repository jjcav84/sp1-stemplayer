//! xhat — six-pulse metallic cluster, band-limited into hat territory.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::envelope::EnvGen;
use crate::synth::filter::{Bpf, Hpf};
use crate::synth::osc::{Noise, PulseBl};
use crate::synth::pan::pan2;

/// sc: base = 8000*fq; six Pulses at base*0.7*(i+1)*1.02 min 18000, duty 0.5
///     sig = BPF(sig, min(base,19000), 0.4)*2 + HPF(sig, 4000)*0.5
///        + BPF(white, 9000, 0.8)*(1-metal)*0.5; Pan2 with env*0.7
pub struct XHat {
    env: EnvGen,
    pulses: [PulseBl; 6],
    bpf_sig: Bpf, hpf_sig: Hpf, bpf_noise: Bpf,
    noise: Noise,
    base: f32, metal: f32, pan: f32,
    pub done: bool,
}

impl XHat {
    pub fn new(sr: f32, fq: f32, amp: f32, sustain: f32, metal: f32, pan: f32) -> Self {
        let mut env = EnvGen::perc(sr, 0.0005, sustain, -4.0);
        env.scale = amp * 0.7;
        let base = 8000.0 * fq;
        XHat {
            env,
            pulses: [
                PulseBl::new(sr), PulseBl::new(sr), PulseBl::new(sr),
                PulseBl::new(sr), PulseBl::new(sr), PulseBl::new(sr),
            ],
            bpf_sig: Bpf::new(sr, base.min(19_000.0), 0.4),
            hpf_sig: Hpf::new(sr, 4000.0),
            bpf_noise: Bpf::new(sr, 9000.0, 0.8),
            noise: Noise::new(0xcafe ^ (fq * 1000.0) as u32),
            base, metal, pan,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let mut sig = 0.0;
        for (i, p) in self.pulses.iter_mut().enumerate() {
            let f = (self.base * 0.7 * (i as f32 + 1.0) * 1.02).min(18_000.0);
            sig += p.tick(f, 0.5);
        }
        sig /= 6.0;
        sig = self.bpf_sig.tick(sig) * 2.0 + self.hpf_sig.tick(sig) * 0.5;
        sig += self.bpf_noise.tick(self.noise.tick()) * (1.0 - self.metal) * 0.5;
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        let [l, r] = pan2(sig, self.pan);
        [l * env, r * env]
    }
}
