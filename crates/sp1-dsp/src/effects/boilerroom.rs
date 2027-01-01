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

/// streaming core — one channel of the freeverb topology: 8 parallel
/// damped combs -> 4 series allpasses -> 4k darkening one-pole -> dry/wet mix.
/// spread tunes the comb lengths apart per channel (0/23 for L/R).
pub struct Boilerroom {
    combs: Vec<Comb>,
    aps: Vec<Allpass>,
    lp_a: f32,
    lp_y: f32,
    pub wet: f32,
    pub room: f32,
}

impl Boilerroom {
    pub fn new(sr: f32, wet: f32, room: f32, spread: usize) -> Self {
        let scale = sr / 44100.0;
        let combtun: Vec<usize> = [1116, 1188, 1277, 1356, 1422, 1491, 1557, 1617]
            .iter().map(|&t| (t as f32 * scale) as usize + spread).collect();
        let aptun: Vec<usize> = [556, 441, 341, 225]
            .iter().map(|&t| (t as f32 * scale) as usize).collect();
        let fb = 0.84 + room * 0.12;
        Boilerroom {
            combs: combtun.iter().map(|&t| Comb::new(t, fb, 0.3)).collect(),
            aps: aptun.iter().map(|&t| Allpass::new(t)).collect(),
            lp_a: 1.0 - (-2.0 * core::f32::consts::PI * 4000.0 / sr).exp(),
            lp_y: 0.0,
            wet,
            room,
        }
    }

    #[inline]
    pub fn tick(&mut self, x: f32) -> f32 {
        let ncombs = self.combs.len() as f32;
        let mut acc = 0.0;
        for c in self.combs.iter_mut() { acc += c.tick(x); }
        let mut w = acc / ncombs;
        for a in self.aps.iter_mut() { w = a.tick(w); }
        self.lp_y += self.lp_a * (w - self.lp_y);
        let wetf = self.lp_y;
        x * (1.0 - self.wet) + wetf * self.wet * 1.3
    }
}

pub fn boilerroom_spread(mono: &[f32], wet: f32, room: f32, spread: usize) -> Vec<f32> {
    let mut core = Boilerroom::new(SR as f32, wet, room, spread);
    mono.iter().map(|&s| core.tick(s)).collect()
}

pub fn boilerroom_stereo(d: &[[f32; 2]], wet: f32) -> Vec<[f32; 2]> {
    let l: Vec<f32> = d.iter().map(|f| f[0]).collect();
    let r: Vec<f32> = d.iter().map(|f| f[1]).collect();
    let room = 0.85;
    let lv = boilerroom_spread(&l, wet, room, 0);
    let rv = boilerroom_spread(&r, wet, room, 23);
    lv.iter().zip(rv.iter()).map(|(&a, &b)| [a, b]).collect()
}

