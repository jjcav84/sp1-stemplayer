//! PhaseMistress: 6-stage allpass phaser.
use crate::SR;
use crate::utility::*;

pub fn phasemistress(frames: &mut [[f32; 2]], rate: f32, depth: f32, mix: f32) {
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
        let lfo = (phase * 2.0 * std::f32::consts::PI).sin() * 0.5 + 0.5;
        for s in 0..6 {
            let freq = base[s] * (1.0 - depth * 0.5 + depth * lfo);
            // first-order allpass coef
            let k = (std::f32::consts::PI * freq / SR as f32).tan();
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

// ---- PrimalTap: multitap feedback delay, sync to 112bpm ----

