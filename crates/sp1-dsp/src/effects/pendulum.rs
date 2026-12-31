//! Pendulum: sine-law auto-panner.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

pub fn pendulum(frames: &mut [[f32; 2]], rate: f32, depth: f32) {
    let mut phase = 0.0f32;
    for f in frames.iter_mut() {
        phase += rate / SR as f32;
        if phase > 1.0 { phase -= 1.0; }
        let pos = (phase * 2.0 * core::f32::consts::PI).sin() * depth;  // -1..1
        let angle = (pos * 0.5 + 0.5) * core::f32::consts::FRAC_PI_2;
        let gl = angle.cos(); let gr = angle.sin();
        let mid = (f[0] + f[1]) * 0.5;
        f[0] = mid * gl * 1.4;
        f[1] = mid * gr * 1.4;
    }
}



// stateful streaming form — identical arithmetic
pub struct PendulumFx {
    phase: f32, sr: f32,
    pub rate: f32, pub depth: f32,
}

impl PendulumFx {
    pub fn with_sr(sr: f32, rate: f32, depth: f32) -> Self {
        PendulumFx { phase: 0.0, sr, rate, depth }
    }
    pub fn tick(&mut self, inl: f32, inr: f32) -> [f32; 2] {
        self.phase += self.rate / self.sr;
        if self.phase > 1.0 { self.phase -= 1.0; }
        let pos = (self.phase * 2.0 * core::f32::consts::PI).sin() * self.depth;
        let angle = (pos * 0.5 + 0.5) * core::f32::consts::FRAC_PI_2;
        let gl = angle.cos(); let gr = angle.sin();
        let mid = (inl + inr) * 0.5;
        [mid * gl * 1.4, mid * gr * 1.4]
    }
}
