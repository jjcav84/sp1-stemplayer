//! Tape-style biased saturation with HF rolloff.
use crate::SR;
use crate::utility::*;

pub fn tape_sat(frames: &mut [[f32; 2]], drive: f32, bias: f32, rolloff: f32) {
    let lp_a = 1.0 - (-2.0 * std::f32::consts::PI * rolloff / SR as f32).exp();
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

