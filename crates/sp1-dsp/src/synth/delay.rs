//! Delays: DelayC and CombC with SC's 4-point 3rd-order Hermite interpolation.

/// 4-point, 3rd-order Hermite (x-form) — exact SC cubicinterp.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
#[inline]
pub fn cubicinterp(x: f32, y0: f32, y1: f32, y2: f32, y3: f32) -> f32 {
    let c0 = y1;
    let c1 = 0.5 * (y2 - y0);
    let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
    let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
    ((c3 * x + c2) * x + c1) * x + c0
}

/// sc_CalcFeedback — exact: copysign(exp(log001 * delay/|decay|), decay).
#[inline]
pub fn calc_feedback(delaytime: f32, decaytime: f32) -> f32 {
    if delaytime == 0.0 || decaytime == 0.0 {
        return 0.0;
    }
    let log001 = 0.001f32.ln();
    let absret = (log001 * delaytime / decaytime.abs()).exp();
    absret.copysign(decaytime)
}

/// DelayC — cubic-interpolated delay line, fixed delay time at construction.
pub struct DelayC {
    buf: Vec<f32>,
    mask: usize,
    wr: usize,
    delay_samps: f32,
}

impl DelayC {
    pub fn new(sr: f32, max_delay: f32, delay: f32) -> Self {
        let cap = (max_delay * sr) as usize + 4;
        let size = cap.next_power_of_two();
        DelayC {
            buf: vec![0.0; size],
            mask: size - 1,
            wr: 0,
            delay_samps: delay * sr,
        }
    }
    /// runtime delay-time change (modulated chorus). sc constrains delay
    /// within (0, maxdelay]; the buffer is preallocated at construction.
    pub fn set_delay(&mut self, delay_secs: f32, sr: f32) {
        self.delay_samps = delay_secs.max(0.0001) * sr;
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let rd = self.wr as f32 - self.delay_samps;
        let i = rd.floor() as i64;
        let frac = rd - i as f32;
        let m = self.mask as i64;
        let d0 = self.buf[((i - 1) & m) as usize];
        let d1 = self.buf[(i & m) as usize];
        let d2 = self.buf[((i + 1) & m) as usize];
        let d3 = self.buf[((i + 2) & m) as usize];
        let out = cubicinterp(frac, d0, d1, d2, d3);
        self.buf[self.wr] = x;
        self.wr = (self.wr + 1) & self.mask;
        out
    }
}

/// CombC — cubic-interpolated comb with sc feedback coefficient.
pub struct CombC {
    buf: Vec<f32>,
    mask: usize,
    wr: usize,
    delay_samps: f32,
    feedback: f32,
}

impl CombC {
    pub fn new(sr: f32, max_delay: f32, delay: f32, decaytime: f32) -> Self {
        let cap = (max_delay * sr) as usize + 4;
        let size = cap.next_power_of_two();
        CombC {
            buf: vec![0.0; size],
            mask: size - 1,
            wr: 0,
            delay_samps: delay * sr,
            feedback: calc_feedback(delay, decaytime),
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let rd = self.wr as f32 - self.delay_samps;
        let i = rd.floor() as i64;
        let frac = rd - i as f32;
        let m = self.mask as i64;
        let d0 = self.buf[((i - 1) & m) as usize];
        let d1 = self.buf[(i & m) as usize];
        let d2 = self.buf[((i + 1) & m) as usize];
        let d3 = self.buf[((i + 2) & m) as usize];
        let delayed = cubicinterp(frac, d0, d1, d2, d3);
        let store = x + delayed * self.feedback;
        let store = if store.abs() < 1e-20 { 0.0 } else { store };
        self.buf[self.wr] = store;
        self.wr = (self.wr + 1) & self.mask;
        delayed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delay_delays() {
        let mut d = DelayC::new(48000.0, 0.1, 0.001);
        assert_eq!(d.tick(1.0), 0.0);
        let mut out = 0.0;
        // impulse written at wr=0 resurfaces when rd hits 0: at the 48th subsequent tick
        for _ in 0..48 { out = d.tick(0.0); }
        assert!((out - 1.0).abs() < 0.02, "delayed impulse {}", out);
    }

    #[test]
    fn comb_feedback_formula() {
        // exp(log001 * 0.321/1.2) = e^(-6.9078*0.2675) ≈ 0.1574
        let f = calc_feedback(0.321, 1.2);
        assert!((f - 0.1574).abs() < 0.001, "feedback {}", f);
        assert_eq!(calc_feedback(0.0, 1.0), 0.0);
    }
}
