//! FilterFreak: SVF resonant sweep.
use crate::SR;
use crate::utility::*;

pub struct Svf {
    low: f32, band: f32, basecut: f32, depth: f32, lforate: f32, phase: f32, res: f32,
}

impl Svf {
    pub fn new(basecut: f32, res: f32, depth: f32, lfohz: f32) -> Self {
        Svf { low: 0.0, band: 0.0, basecut, depth, lforate: lfohz, phase: 0.0, res }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        self.phase += self.lforate / SR as f32;
        if self.phase > 1.0 { self.phase -= 1.0; }
        let lfo = (self.phase * 2.0 * std::f32::consts::PI).sin() * 0.5 + 0.5;  // 0..1
        let cut = self.basecut * (1.0 + self.depth * (lfo * 2.0 - 1.0));
        let f = (2.0 * std::f32::consts::PI * cut.max(40.0).min(18000.0) / SR as f32).min(0.99);
        let q = 1.0 - self.res * 0.85;
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        self.low
    }
}

pub fn filterfreak(frames: &mut [[f32; 2]], basecut: f32, res: f32, depth: f32, lfohz: f32) {
    let mut fl = Svf::new(basecut, res, depth, lfohz);
    let mut fr = Svf::new(basecut, res, depth, lfohz);
    fr.phase = 0.0;  // linked sweep
    for f in frames.iter_mut() {
        f[0] = fl.tick(f[0]);
        f[1] = fr.tick(f[1]);
    }
}

// ---- PhaseMistress: 6-stage allpass phaser, slow LFO ----

