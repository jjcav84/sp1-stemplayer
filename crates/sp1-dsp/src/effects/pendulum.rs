//! Pendulum: sine-law auto-panner.
use crate::SR;
use crate::utility::*;

pub fn pendulum(frames: &mut [[f32; 2]], rate: f32, depth: f32) {
    let mut phase = 0.0f32;
    for f in frames.iter_mut() {
        phase += rate / SR as f32;
        if phase > 1.0 { phase -= 1.0; }
        let pos = (phase * 2.0 * std::f32::consts::PI).sin() * depth;  // -1..1
        let angle = (pos * 0.5 + 0.5) * std::f32::consts::FRAC_PI_2;
        let gl = angle.cos(); let gr = angle.sin();
        let mid = (f[0] + f[1]) * 0.5;
        f[0] = mid * gl * 1.4;
        f[1] = mid * gr * 1.4;
    }
}

// ---- Gearshift: dual modulated-delay pitch shifter, semitone offset, mixed double ----

