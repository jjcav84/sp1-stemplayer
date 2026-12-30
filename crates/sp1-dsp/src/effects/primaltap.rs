//! PrimalTap: tempo-synced multitap feedback delay.
use crate::SR;
use crate::utility::*;

pub fn primaltap(frames: &mut [[f32; 2]], mix: f32, feedback: f32) {
    let beat = SR as f32 * 60.0 / 112.0;  // samples per beat
    let d1 = (beat * 0.75) as usize;      // dotted 8th
    let d2 = (beat * 1.5) as usize;       // dotted quarter
    let len = d2 + 64;
    let mut bufl = vec![0.0f32; len];
    let mut bufr = vec![0.0f32; len];
    let mut idx = 0usize;
    for f in frames.iter_mut() {
        let rl = bufl[(idx + len - d1) % len] * 0.6 + bufl[(idx + len - d2) % len] * 0.4;
        let rr = bufr[(idx + len - d2) % len] * 0.6 + bufr[(idx + len - d1) % len] * 0.4;  // ping-pong-ish
        bufl[idx] = f[0] + rr * feedback;
        bufr[idx] = f[1] + rl * feedback;
        f[0] = f[0] * (1.0 - mix) + rl * mix;
        f[1] = f[1] * (1.0 - mix) + rr * mix;
        idx = (idx + 1) % len;
    }
}

// ---- PanMan: slow LFO auto-pan with sine law ----

