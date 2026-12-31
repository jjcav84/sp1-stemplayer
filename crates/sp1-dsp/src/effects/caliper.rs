//! Caliper: passive-style presence/air EQ.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;
use crate::utility::*;

pub fn caliper(frames: &mut [[f32; 2]]) {
    eq_chain(frames, &[
        (2, 900.0, 0.9, 2.2),     // wide musical presence bell
        (2, 10000.0, 0.71, 1.8),  // high shelf-ish air
    ]);
}



// stateful streaming form — gain-adjustable presence/air, same default curve
pub struct CaliperFx {
    l: Vec<Biquad>, r: Vec<Biquad>,
    pub presence_gain: f32, pub air_gain: f32,
    presence_freq: f32, air_freq: f32, sr: f32,
}

impl CaliperFx {
    pub fn with_sr(sr: f32) -> Self {
        let mk = |g1: f32, g2: f32| vec![
            Biquad::new_kind(2, 900.0, 0.9, g1, sr),
            Biquad::new_kind(2, 10000.0, 0.71, g2, sr),
        ];
        CaliperFx {
            l: mk(2.2, 1.8), r: mk(2.2, 1.8),
            presence_gain: 2.2, air_gain: 1.8,
            presence_freq: 900.0, air_freq: 10000.0, sr,
        }
    }
    // rebuild coefficients when gain params move — allocation-free, biquads are POD state
    pub fn update_params(&mut self) {
        let stages = [
            (2u8, self.presence_freq, 0.9f32, self.presence_gain),
            (2u8, self.air_freq, 0.71f32, self.air_gain),
        ];
        for (i, &(k, f, q, g)) in stages.iter().enumerate() {
            let (xl, xr) = (self.l[i].clone_state(), self.r[i].clone_state());
            self.l[i] = Biquad::new_kind(k, f, q, g, self.sr);
            self.r[i] = Biquad::new_kind(k, f, q, g, self.sr);
            self.l[i].restore_state(xl);
            self.r[i].restore_state(xr);
        }
    }
    pub fn tick(&mut self, inl: f32, inr: f32) -> [f32; 2] {
        let mut l = inl; let mut r = inr;
        for b in self.l.iter_mut() { l = b.tick(l); }
        for b in self.r.iter_mut() { r = b.tick(r); }
        [l, r]
    }
}
