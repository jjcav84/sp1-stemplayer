//! Stereo-linked compressors with arrangement-safe long releases.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;
use crate::utility::*;

pub struct Comp {
    attack: f32, release: f32, thresh_db: f32, ratio: f32,
    env: f32,
}

impl Comp {
    pub fn new(attack_ms: f32, release_ms: f32, thresh_db: f32, ratio: f32) -> Self {
        Self::with_sr(SR as f32, attack_ms, release_ms, thresh_db, ratio)
    }

    pub fn with_sr(sr: f32, attack_ms: f32, release_ms: f32, thresh_db: f32, ratio: f32) -> Self {
        Comp {
            attack: (-1.0f32 / (attack_ms * 0.001 * sr)).exp(),
            release: (-1.0f32 / (release_ms * 0.001 * sr)).exp(),
            thresh_db, ratio, env: 0.0,
        }
    }
    pub fn set_thresh_ratio(&mut self, thresh_db: f32, ratio: f32) {
        self.thresh_db = thresh_db;
        self.ratio = ratio;
    }

    // stereo-linked: call once per frame with max(|l|,|r|), returns gain
    pub fn gain(&mut self, peak: f32) -> f32 {
        let coef = if peak > self.env { self.attack } else { self.release };
        self.env = peak + coef * (self.env - peak);
        let env_db = 20.0 * self.env.max(1e-6).log10();
        if env_db > self.thresh_db {
            let over = env_db - self.thresh_db;
            let gain_db = -over * (1.0 - 1.0 / self.ratio);
            10f32.powf(gain_db / 20.0)
        } else { 1.0 }
    }
}

pub fn compress(frames: &mut [[f32; 2]], attack: f32, release: f32, thresh: f32, ratio: f32) {
    let mut comp = Comp::new(attack, release, thresh, ratio);
    for f in frames.iter_mut() {
        let peak = f[0].abs().max(f[1].abs());
        let g = comp.gain(peak);
        f[0] *= g; f[1] *= g;
    }
}

pub fn compress_chain(frames: &mut [[f32; 2]], stages: &[(f32, f32, f32, f32)]) {
    let mut comps: Vec<Comp> = stages.iter()
        .map(|&(a, r, t, ra)| Comp::new(a, r, t, ra)).collect();
    for f in frames.iter_mut() {
        let mut g_total = 1.0f32;
        let mut x_peak = f[0].abs().max(f[1].abs());
        for comp in comps.iter_mut() {
            let g = comp.gain(x_peak);
            g_total *= g;
            x_peak *= g;  // each stage sees the previous stage's output level
        }
        f[0] *= g_total; f[1] *= g_total;
    }
}

// brickwall limiter: 1.3ms lookahead, smoothed gain trajectory, release tail.
// lookahead means gain reduction is applied BEFORE the peak arrives — no in-cycle distortion.

