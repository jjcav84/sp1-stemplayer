//! Tape-style biased saturation with HF rolloff.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

/// streaming core — per-sample tape saturation with biased tanh and one-pole
/// HF rolloff per channel. The batch `oxide()` is a thin loop over this;
/// the struct is what the plugin wraps.
pub struct Oxide {
    lp_a: f32,
    yl: f32,
    yr: f32,
    pub drive: f32,
    pub bias: f32,
    bias_corr: f32,
}

impl Oxide {
    pub fn new(sr: f32, drive: f32, bias: f32, rolloff: f32) -> Self {
        let lp_a = 1.0 - (-2.0 * core::f32::consts::PI * rolloff / sr).exp();
        Oxide {
            lp_a,
            yl: 0.0,
            yr: 0.0,
            drive,
            bias,
            bias_corr: (bias * 1.0).tanh(),
        }
    }

    pub fn set_bias(&mut self, bias: f32) {
        self.bias = bias;
        self.bias_corr = (bias * 1.0).tanh();
    }

    #[inline]
    pub fn tick(&mut self, l: f32, r: f32) -> [f32; 2] {
        let mut out = [l, r];
        for ch in 0..2 {
            let x = out[ch] * self.drive + self.bias;
            out[ch] = (x.tanh() - self.bias_corr) / self.drive;
        }
        self.yl += self.lp_a * (out[0] - self.yl);
        out[0] = self.yl;
        self.yr += self.lp_a * (out[1] - self.yr);
        out[1] = self.yr;
        out
    }
}

pub fn oxide(frames: &mut [[f32; 2]], drive: f32, bias: f32, rolloff: f32) {
    let mut core = Oxide::new(SR as f32, drive, bias, rolloff);
    for f in frames.iter_mut() {
        let [l, r] = core.tick(f[0], f[1]);
        f[0] = l;
        f[1] = r;
    }
}
