//! Darkened Freeverb-style reverb with L/R tuning spread.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;
use crate::utility::*;

pub struct Comb { buf: Vec<f32>, i: usize, fb: f32, damp: f32, store: f32 }

impl Comb {
    pub fn new(delay: usize, fb: f32, damp: f32) -> Self {
        Comb { buf: vec![0.0; delay], i: 0, fb, damp, store: 0.0 }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let out = self.buf[self.i];
        self.store = out * (1.0 - self.damp) + self.store * self.damp;
        if self.store.abs() < 1e-20 { self.store = 0.0; }  // denormal flush
        self.buf[self.i] = x + self.store * self.fb;
        self.i = (self.i + 1) % self.buf.len();
        out
    }
}

pub struct Allpass { buf: Vec<f32>, i: usize }

impl Allpass {
    pub fn new(delay: usize) -> Self { Allpass { buf: vec![0.0; delay], i: 0 } }
    pub fn tick(&mut self, x: f32) -> f32 {
        let bufout = self.buf[self.i];
        let out = -x + bufout;
        self.buf[self.i] = x + bufout * 0.5;
        self.i = (self.i + 1) % self.buf.len();
        out
    }
}

pub fn boilerroom_spread(mono: &[f32], wet: f32, room: f32, spread: usize) -> Vec<f32> {
    let scale = SR as f32 / 44100.0;
    let combtun: Vec<usize> = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617]
        .iter().map(|&t| (t as f32 * scale) as usize + spread).collect();
    let aptun: Vec<usize> = [556, 441, 341, 225]
        .iter().map(|&t| (t as f32 * scale) as usize).collect();
    let fb = 0.84 + room * 0.12;
    let mut combs: Vec<Comb> = combtun.iter().map(|&t| Comb::new(t, fb, 0.3)).collect();
    let mut aps: Vec<Allpass> = aptun.iter().map(|&t| Allpass::new(t)).collect();
    let ncombs = combs.len() as f32;
    let mut wetsig = Vec::with_capacity(mono.len());
    for &s in mono.iter() {
        let mut acc = 0.0;
        for c in combs.iter_mut() { acc += c.tick(s); }
        let mut w = acc / ncombs;
        for a in aps.iter_mut() { w = a.tick(w); }
        wetsig.push(w);
    }
    let wetsig = lowpass1(&wetsig, 4000.0); // doctrine: darken to 4k
    mono.iter().zip(wetsig.iter())
        .map(|(&d, &w)| d * (1.0 - wet) + w * wet * 1.3)
        .collect()
}

pub fn boilerroom_stereo(d: &[[f32; 2]], wet: f32) -> Vec<[f32; 2]> {
    let l: Vec<f32> = d.iter().map(|f| f[0]).collect();
    let r: Vec<f32> = d.iter().map(|f| f[1]).collect();
    let room = 0.85;
    let lv = boilerroom_spread(&l, wet, room, 0);
    let rv = boilerroom_spread(&r, wet, room, 23);
    lv.iter().zip(rv.iter()).map(|(&a, &b)| [a, b]).collect()
}

