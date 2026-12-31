//! Turbine: 6-stage allpass phaser.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

pub fn turbine(frames: &mut [[f32; 2]], rate: f32, depth: f32, mix: f32) {
    // allpass stages with LFO-swept coefficients
    let mut lcoef = [0.0f32; 6];
    let mut rcoef = [0.0f32; 6];
    let mut ly = [[0.0f32; 2]; 6];
    let mut ry = [[0.0f32; 2]; 6];
    let mut phase = 0.0f32;
    let base: [f32; 6] = [220.0, 740.0, 1600.0, 3300.0, 5200.0, 7500.0];
    for f in frames.iter_mut() {
        phase += rate / SR as f32;
        if phase > 1.0 { phase -= 1.0; }
        let lfo = (phase * 2.0 * core::f32::consts::PI).sin() * 0.5 + 0.5;
        for s in 0..6 {
            let freq = base[s] * (1.0 - depth * 0.5 + depth * lfo);
            // first-order allpass coef
            let k = (core::f32::consts::PI * freq / SR as f32).tan();
            let coef = (k - 1.0) / (k + 1.0);
            lcoef[s] = coef; rcoef[s] = coef;
        }
        let dl = f[0]; let dr = f[1];
        let mut xl = dl; let mut xr = dr;
        for s in 0..6 {
            let coef = lcoef[s];
            let y = coef * (xl - ly[s][1]) + ly[s][0];
            ly[s] = [xl, y];
            xl = y;
            let coefr = rcoef[s];
            let yr = coefr * (xr - ry[s][1]) + ry[s][0];
            ry[s] = [xr, yr];
            xr = yr;
        }
        f[0] = dl * (1.0 - mix) + (dl + xl) * 0.5 * mix * 2.0;
        f[1] = dr * (1.0 - mix) + (dr + xr) * 0.5 * mix * 2.0;
    }
}



// stateful streaming form — identical arithmetic
pub struct TurbineFx {
    lcoef: [f32; 6], rcoef: [f32; 6],
    ly: [[f32; 2]; 6], ry: [[f32; 2]; 6],
    phase: f32, sr: f32,
    pub rate: f32, pub depth: f32, pub mix: f32,
}

impl TurbineFx {
    pub fn with_sr(sr: f32, rate: f32, depth: f32, mix: f32) -> Self {
        TurbineFx {
            lcoef: [0.0; 6], rcoef: [0.0; 6], ly: [[0.0; 2]; 6], ry: [[0.0; 2]; 6],
            phase: 0.0, sr, rate, depth, mix,
        }
    }
    pub fn tick(&mut self, inl: f32, inr: f32) -> [f32; 2] {
        let base: [f32; 6] = [220.0, 740.0, 1600.0, 3300.0, 5200.0, 7500.0];
        self.phase += self.rate / self.sr;
        if self.phase > 1.0 { self.phase -= 1.0; }
        let lfo = (self.phase * 2.0 * core::f32::consts::PI).sin() * 0.5 + 0.5;
        for s in 0..6 {
            let freq = base[s] * (1.0 - self.depth * 0.5 + self.depth * lfo);
            // stability clamp: tan() explodes as freq approaches sr/2 and NaNs
            // the cascade. at 48 kHz the sweep tops out at 11.25 kHz — this
            // clamp only bites at low sample rates or abuse
            let freq = freq.min(0.42 * self.sr);
            let k = (core::f32::consts::PI * freq / self.sr).tan();
            let coef = (k - 1.0) / (k + 1.0);
            self.lcoef[s] = coef; self.rcoef[s] = coef;
        }
        let dl = inl; let dr = inr;
        let mut xl = dl; let mut xr = dr;
        for s in 0..6 {
            let coef = self.lcoef[s];
            let y = coef * (xl - self.ly[s][1]) + self.ly[s][0];
            self.ly[s] = [xl, y];
            xl = y;
            let coefr = self.rcoef[s];
            let yr = coefr * (xr - self.ry[s][1]) + self.ry[s][0];
            self.ry[s] = [xr, yr];
            xr = yr;
        }
        // flush denormals in allpass feedback state and output
        for s in 0..6 {
            if self.ly[s][1].abs() < 1e-20 { self.ly[s][1] = 0.0; }
            if self.ry[s][1].abs() < 1e-20 { self.ry[s][1] = 0.0; }
        }
        let outl = dl * (1.0 - self.mix) + (dl + xl) * 0.5 * self.mix * 2.0;
        let outr = dr * (1.0 - self.mix) + (dr + xr) * 0.5 * self.mix * 2.0;
        [if outl.abs() < 1e-20 { 0.0 } else { outl },
         if outr.abs() < 1e-20 { 0.0 } else { outr }]
    }
}
