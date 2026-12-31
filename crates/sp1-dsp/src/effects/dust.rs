//! Vinyl dust: fixed-seed xorshift — fully deterministic.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

pub fn dust(frames: &mut [[f32; 2]], level: f32) {
    let mut st: u32 = 0x2f6e2b1;
    let mut rnd = move || { st ^= st << 13; st ^= st >> 17; st ^= st << 5; (st as f32 / u32::MAX as f32) * 2.0 - 1.0 };
    let mut pop_l = 0.0f32; let mut pop_r = 0.0f32;
    let hiss = 0.10 * level;
    for f in frames.iter_mut() {
        // poisson-ish pops: mean interval ~90ms, random amplitude
        if rnd() > 0.99976 { pop_l = (0.3 + 0.7 * rnd().abs()) * level * if rnd() > 0.0 { 1.0 } else { -1.0 }; }
        if rnd() > 0.99976 { pop_r = (0.3 + 0.7 * rnd().abs()) * level * if rnd() > 0.0 { 1.0 } else { -1.0 }; }
        pop_l *= 0.9985; pop_r *= 0.9985;
        // pops are bandpassed-ish clicks: add a noise snap scaled by pop envelope
        f[0] += pop_l * rnd() + hiss * rnd();
        f[1] += pop_r * rnd() + hiss * rnd();
    }
}

// downward gate with hysteresis — restores compositional silence that compressor
// gain-recovery would otherwise fill with amplified tails. peak-follower, per frame.

