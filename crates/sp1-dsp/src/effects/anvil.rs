//! Anvil: tempo-synced multitap feedback delay.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;
use crate::utility::*;

pub fn anvil(frames: &mut [[f32; 2]], mix: f32, feedback: f32) {
    let beat = SR as f32 * 60.0 / 112.0;  // samples per beat
    let d1 = (beat * 0.75) as usize;      // dotted 8th
    let d2 = (beat * 1.5) as usize;       // dotted quarter
    let len = d2 + 64;
    let mut bufl = vec![0.0f32; len];
    let mut bufr = vec![0.0f32; len];
    let mut idx = 0usize;
    for f in frames.iter_mut() {
        let rl = bufl[(idx + len - d1) % len] * 0.6 + bufl[(idx + len - d2) % len] * 0.4;
        let rr = bufr[(idx + len - d2) % len] * 0.6 + bufr[(idx + len - d1) % len] * 0.4;  // ping-pong-ish
        bufl[idx] = f[0] + rr * feedback;
        bufr[idx] = f[1] + rl * feedback;
        f[0] = f[0] * (1.0 - mix) + rl * mix;
        f[1] = f[1] * (1.0 - mix) + rr * mix;
        idx = (idx + 1) % len;
    }
}



// stateful streaming form — tempo fixed at construction, buffers preallocated.
// identical arithmetic at 112 bpm / 48 kHz.
pub struct AnvilFx {
    bufl: Vec<f32>, bufr: Vec<f32>, idx: usize,
    d1: usize, d2: usize, len: usize, sr: f32,
    pub mix: f32, pub feedback: f32,
}

impl AnvilFx {
    // buffers sized for the slowest supported tempo (60 bpm) — runtime tempo
    // changes only recompute tap positions inside the same allocation
    pub fn with_sr(sr: f32, bpm: f32, mix: f32, feedback: f32) -> Self {
        let maxbeat = sr * 60.0 / 60.0;
        let maxlen = (maxbeat * 1.5) as usize + 64;
        let mut fx = AnvilFx {
            bufl: vec![0.0f32; maxlen], bufr: vec![0.0f32; maxlen], idx: 0,
            d1: 0, d2: 0, len: maxlen, mix, feedback, sr,
        };
        fx.set_tempo(bpm);
        fx
    }
    pub fn set_tempo(&mut self, bpm: f32) {
        let beat = self.sr * 60.0 / bpm.clamp(60.0, 200.0);
        self.d1 = (beat * 0.75) as usize;
        self.d2 = (beat * 1.5) as usize;
        self.len = self.d2 + 64;
        if self.idx >= self.len { self.idx = 0; }
    }
    pub fn tick(&mut self, inl: f32, inr: f32) -> [f32; 2] {
        let len = self.len;
        let rl = self.bufl[(self.idx + len - self.d1) % len] * 0.6 + self.bufl[(self.idx + len - self.d2) % len] * 0.4;
        let rr = self.bufr[(self.idx + len - self.d2) % len] * 0.6 + self.bufr[(self.idx + len - self.d1) % len] * 0.4;
        self.bufl[self.idx] = inl + rr * self.feedback;
        self.bufr[self.idx] = inr + rl * self.feedback;
        let outl = inl * (1.0 - self.mix) + rl * self.mix;
        let outr = inr * (1.0 - self.mix) + rr * self.mix;
        self.idx = (self.idx + 1) % len;
        [outl, outr]
    }
}
