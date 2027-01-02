//! Lookahead brickwall limiter with smoothed gain trajectory.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;
use crate::utility::*;

pub struct Press {
    release: f32, attack: f32, ceiling: f32, env: f32, gain_smooth: f32,
    delay: Vec<[f32; 2]>, di: usize,
}

impl Press {
    pub fn new(release_ms: f32, ceiling: f32) -> Self {
        Self::with_sr(SR as f32, release_ms, ceiling)
    }

    pub fn with_sr(sr: f32, release_ms: f32, ceiling: f32) -> Self {
        let la = 64;  // lookahead samples ~1.33ms
        Press {
            release: (-1.0f32 / (release_ms * 0.001 * sr)).exp(),
            attack: (-1.0f32 / (0.4 * sr)).exp(),  // gain smoothing ~0.4ms
            ceiling, env: 0.0, gain_smooth: 1.0,
            delay: vec![[0.0, 0.0]; la], di: 0,
        }
    }

    pub fn set_ceiling(&mut self, ceiling: f32) {
        self.ceiling = ceiling;
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> [f32; 2] {
        let la = self.delay.len();
        let inp = [l, r];
        let peak = inp[0].abs().max(inp[1].abs());
        // envelope tracks input ahead of the delayed signal
        self.env = if peak > self.env { peak } else { self.release * self.env + (1.0 - self.release) * peak };
        let g_target = if self.env > self.ceiling { self.ceiling / self.env } else { 1.0 };
        // smooth the gain trajectory — fast down, slow up — but never instantaneous
        self.gain_smooth = if g_target < self.gain_smooth {
            g_target + self.attack * (self.gain_smooth - g_target)
        } else {
            g_target + self.release * (self.gain_smooth - g_target)
        };
        // output the delayed signal with the anticipatory gain
        let outd = self.delay[self.di];
        self.delay[self.di] = inp;
        self.di = (self.di + 1) % la;
        [outd[0] * self.gain_smooth, outd[1] * self.gain_smooth]
    }

    pub fn process(&mut self, frames: &mut [[f32; 2]]) {
        for f in frames.iter_mut() {
            let [l, r] = self.tick(f[0], f[1]);
            f[0] = l;
            f[1] = r;
        }
    }
}

// M/S matrix processing: monoize side below hpf (club-safety low end), width via side gain.

