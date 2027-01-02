//! Vinyl dust: fixed-seed xorshift — fully deterministic.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::SR;
use crate::utility::*;

/// streaming core — hiss floor + sparse decaying pops. The batch `dust()`
/// is a thin loop over this; the struct is what the plugin wraps.
pub struct Dust {
    st: u32,
    pop_l: f32,
    pop_r: f32,
    pub level: f32,
}

impl Dust {
    pub fn new(level: f32) -> Self {
        Dust { st: 0x2f6e2b1, pop_l: 0.0, pop_r: 0.0, level }
    }

    #[inline]
    fn rnd(&mut self) -> f32 {
        self.st ^= self.st << 13;
        self.st ^= self.st >> 17;
        self.st ^= self.st << 5;
        (self.st as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    /// returns the noise contribution for one frame — additive texture,
    /// the caller sums it onto the program material
    #[inline]
    pub fn tick(&mut self) -> [f32; 2] {
        let level = self.level;
        let hiss = 0.10 * level;
        // poisson-ish pops: mean interval ~90ms, random amplitude
        if self.rnd() > 0.99976 {
            let a = (0.3 + 0.7 * self.rnd().abs()) * level * if self.rnd() > 0.0 { 1.0 } else { -1.0 };
            self.pop_l = a;
        }
        if self.rnd() > 0.99976 {
            let a = (0.3 + 0.7 * self.rnd().abs()) * level * if self.rnd() > 0.0 { 1.0 } else { -1.0 };
            self.pop_r = a;
        }
        self.pop_l *= 0.9985;
        self.pop_r *= 0.9985;
        let dl = self.pop_l * self.rnd() + hiss * self.rnd();
        let dr = self.pop_r * self.rnd() + hiss * self.rnd();
        [dl, dr]
    }
}

pub fn dust(frames: &mut [[f32; 2]], level: f32) {
    let mut core = Dust::new(level);
    for f in frames.iter_mut() {
        let [dl, dr] = core.tick();
        f[0] += dl;
        f[1] += dr;
    }
}
