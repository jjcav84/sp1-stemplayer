//! Lathe: SVF resonant sweep.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

pub struct Svf {
    low: f32, band: f32, pub basecut: f32, pub depth: f32, pub lforate: f32, phase: f32, pub res: f32,
    sr: f32,
}

impl Svf {
    pub fn new(basecut: f32, res: f32, depth: f32, lfohz: f32) -> Self {
        Self::with_sr(SR as f32, basecut, res, depth, lfohz)
    }
    pub fn with_sr(sr: f32, basecut: f32, res: f32, depth: f32, lfohz: f32) -> Self {
        Svf { low: 0.0, band: 0.0, basecut, depth, lforate: lfohz, phase: 0.0, res, sr }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        self.phase += self.lforate / self.sr;
        if self.phase > 1.0 { self.phase -= 1.0; }
        let lfo = (self.phase * 2.0 * core::f32::consts::PI).sin() * 0.5 + 0.5;  // 0..1
        let cut = self.basecut * (1.0 + self.depth * (lfo * 2.0 - 1.0));
        // chamberlin svf is unstable at high normalized frequency — 0.99 was
        // within NaN reach under validator fuzzing. 0.45 keeps the whole
        // musical range (offline chain peaks at f≈0.137) while guaranteeing stability
        let f = (2.0 * core::f32::consts::PI * cut.max(40.0).min(18000.0) / self.sr).min(0.45);
        let q = 1.0 - self.res * 0.85;
        self.low += f * self.band;
        let high = x - self.low - q * self.band;
        self.band += f * high;
        // flush denormals in feedback state — hosts and validators expect
        // dead zero, not a subnormal tail
        if self.low.abs() < 1e-20 { self.low = 0.0; }
        if self.band.abs() < 1e-20 { self.band = 0.0; }
        if self.low.abs() < 1e-20 { 0.0 } else { self.low }
    }
}

pub fn lathe(frames: &mut [[f32; 2]], basecut: f32, res: f32, depth: f32, lfohz: f32) {
    let mut fl = Svf::new(basecut, res, depth, lfohz);
    let mut fr = Svf::new(basecut, res, depth, lfohz);
    fr.phase = 0.0;  // linked sweep
    for f in frames.iter_mut() {
        f[0] = fl.tick(f[0]);
        f[1] = fr.tick(f[1]);
    }
}


