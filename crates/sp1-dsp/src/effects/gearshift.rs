//! Gearshift: dual modulated-delay pitch shifter.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use crate::SR;
use crate::utility::*;

pub struct PitchShift {
    buf: Vec<f32>, idx: usize, phase: f32, sweep_rate: f32, window: f32, sr: f32,
    pub semitones: f32,
}

impl PitchShift {
    pub fn new(semitones: f32) -> Self {
        Self::with_sr(SR as f32, semitones)
    }
    pub fn with_sr(sr: f32, semitones: f32) -> Self {
        let ratio = 2f32.powf(semitones / 12.0);
        let scale = sr / 48000.0;
        let buflen = (4096.0 * scale).ceil() as usize;
        PitchShift {
            buf: vec![0.0; buflen], idx: 0, phase: 0.0,
            sweep_rate: (1.0 - ratio) * sr,  // samples/sec drift
            window: 1400.0 * scale, sr, semitones,
        }
    }
    pub fn set_semitones(&mut self, st: f32) {
        self.semitones = st;
        let ratio = 2f32.powf(st / 12.0);
        self.sweep_rate = (1.0 - ratio) * self.sr;
    }
    pub fn tick(&mut self, x: f32, phaseoff: f32) -> f32 {
        self.buf[self.idx] = x;
        self.phase += self.sweep_rate / self.sr;
        let window = self.window;
        let mut acc = 0.0f32;
        for tap in 0..2 {
            let ph = (self.phase + phaseoff + tap as f32 * 0.5) % 1.0;
            let delay = ph * window + 8.0;
            let gain = (ph * core::f32::consts::PI).sin();  // triangle-ish crossfade
            let rd = (self.idx as f32 - delay).rem_euclid(self.buf.len() as f32);
            let i0 = rd as usize;
            let frac = rd - i0 as f32;
            let a = self.buf[i0];
            let b = self.buf[(i0 + 1) % self.buf.len()];
            acc += (a + frac * (b - a)) * gain;
        }
        self.idx = (self.idx + 1) % self.buf.len();
        acc
    }
}

pub fn gearshift(frames: &mut [[f32; 2]], semitones: f32, mix: f32) {
    let mut pl = PitchShift::new(semitones);
    let mut pr = PitchShift::new(semitones);
    for f in frames.iter_mut() {
        let sl = pl.tick(f[0], 0.0);
        let sr = pr.tick(f[1], 0.13);  // slight phase offset = width
        f[0] = f[0] * (1.0 - mix) + sl * mix;
        f[1] = f[1] * (1.0 - mix) + sr * mix;
    }
}


