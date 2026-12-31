//! Tape-style biased saturation with HF rolloff.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

pub fn oxide(frames: &mut [[f32; 2]], drive: f32, bias: f32, rolloff: f32) {
    let lp_a = 1.0 - (-2.0 * core::f32::consts::PI * rolloff / SR as f32).exp();
    let mut yl = 0.0f32; let mut yr = 0.0f32;
    let bias_corr = (bias * 1.0).tanh();
    for f in frames.iter_mut() {
        for ch in 0..2 {
            let x = f[ch] * drive + bias;
            f[ch] = (x.tanh() - bias_corr) / drive;
        }
        // tape HF rolloff — one-pole, per-channel state
        yl += lp_a * (f[0] - yl); f[0] = yl;
        yr += lp_a * (f[1] - yr); f[1] = yr;
    }
}

// vinyl texture: hiss floor + sparse decaying pops. Moodymann dust.

