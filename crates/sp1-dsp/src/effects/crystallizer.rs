//! Crystallizer: granular reverse pitch-shifted echo.
use crate::SR;
use crate::utility::*;

pub fn crystallizer(frames: &mut [[f32; 2]], semitones: f32, grain_ms: f32, feedback: f32, mix: f32) {
    let ratio = 2f32.powf(semitones / 12.0);
    let grain = (grain_ms * 0.001 * SR as f32) as usize;
    let len = grain * 3;
    let mut bufl = vec![0.0f32; len];
    let mut bufr = vec![0.0f32; len];
    let mut widx = 0usize;
    // two taps per channel, half-grain apart, each with crossfade phase
    let mut phase = [0.0f32, 0.5];
    for f in frames.iter_mut() {
        let inl = f[0]; let inr = f[1];
        bufl[widx] = inl; bufr[widx] = inr;
        let mut gl = 0.0f32; let mut gr = 0.0f32;
        for t in 0..2 {
            // reverse read: position steps backwards at rate `ratio`, wrapping in the grain
            phase[t] += ratio / grain as f32;
            if phase[t] >= 1.0 { phase[t] -= 1.0; }
            let back = phase[t] * grain as f32;  // 0..grain — fractional reverse offset
            let rpos = (widx as f32 - back).rem_euclid(len as f32);
            let i0 = (rpos as usize).min(len - 1);
            let frac = rpos - i0 as f32;
            let fade = (phase[t] * std::f32::consts::PI).sin().powi(2);  // smooth grain edges
            gl += (bufl[i0] + frac * (bufl[(i0 + 1) % len] - bufl[i0])) * fade;
            gr += (bufr[i0] + frac * (bufr[(i0 + 1) % len] - bufr[i0])) * fade;
        }
        // feedback: reinject crystals into the grain buffer ahead of write head
        let fbpos = (widx + grain) % len;
        bufl[fbpos] += gl * feedback * 0.5;
        bufr[fbpos] += gr * feedback * 0.5;
        f[0] = inl * (1.0 - mix) + gl * mix;
        f[1] = inr * (1.0 - mix) + gr * mix;
        widx = (widx + 1) % len;
    }
}

