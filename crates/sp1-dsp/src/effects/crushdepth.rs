//! Crushdepth: brutal slow-release crush.
use crate::SR;
use crate::utility::*;

pub struct Crushdepth {
    pub release: f32, env: f32, pub crush: f32, pub mix: f32,
}

impl Crushdepth {
    pub fn new(crush: f32, mix: f32) -> Self {
        Self::with_sr(SR as f32, crush, mix)
    }
    // sample-rate agnostic constructor — coefficients recomputed, arithmetic identical
    pub fn with_sr(sr: f32, crush: f32, mix: f32) -> Self {
        Crushdepth {
            release: (-1.0f32 / (0.9 * sr)).exp(),  // ~0.9s pumping release
            env: 0.0, crush, mix,
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let inp = x * self.crush;
        let peak = inp.abs();
        // instant grab, slow release — level-loc pump
        self.env = if peak > self.env { peak } else { self.release * self.env + (1.0 - self.release) * peak };
        let g = if self.env > 0.3 { 0.3 / self.env } else { 1.0 };  // hard ceiling at -10dBFS-ish
        let compressed = inp * g * 3.3;  // massive makeup — the loc sound
        let crushed = (compressed * 2.0).tanh() * 0.8;  // grind
        x * (1.0 - self.mix) + crushed * self.mix
    }
}

pub fn crushdepth(frames: &mut [[f32; 2]], crush: f32, mix: f32) {
    let mut dl = Crushdepth::new(crush, mix);
    let mut dr = Crushdepth::new(crush, mix);
    for f in frames.iter_mut() {
        f[0] = dl.tick(f[0]);
        f[1] = dr.tick(f[1]);
    }
}

// ---- Lathe: state-variable resonant lowpass with slow LFO sweep ----

