//! math — float portability layer. On host (std), inherent f32/f64 methods
//! win resolution and this trait is never used. On no_std targets (ESP32-S3)
//! the same call sites resolve here through libm. Semantics differ at the
//! last ulp between the two — acceptable given the deterministic-noise
//! divergence already documented in the port.

#![allow(dead_code)]

pub trait F32Ext {
    fn sin(self) -> f32;
    fn cos(self) -> f32;
    fn tan(self) -> f32;
    fn exp(self) -> f32;
    fn ln(self) -> f32;
    fn sqrt(self) -> f32;
    fn abs(self) -> f32;
    fn floor(self) -> f32;
    fn ceil(self) -> f32;
    fn powf(self, n: f32) -> f32;
    fn powi(self, n: i32) -> f32;
    fn tanh(self) -> f32;
    fn signum(self) -> f32;
    fn max(self, o: f32) -> f32;
    fn min(self, o: f32) -> f32;
    fn clamp(self, lo: f32, hi: f32) -> f32;
    fn log10(self) -> f32;
    fn rem_euclid(self, rhs: f32) -> f32;
    fn round(self) -> f32;
}

#[cfg(not(feature = "std"))]
impl F32Ext for f32 {
    #[inline] fn sin(self) -> f32 { libm::sinf(self) }
    #[inline] fn cos(self) -> f32 { libm::cosf(self) }
    #[inline] fn tan(self) -> f32 { libm::tanf(self) }
    #[inline] fn exp(self) -> f32 { libm::expf(self) }
    #[inline] fn ln(self) -> f32 { libm::logf(self) }
    #[inline] fn sqrt(self) -> f32 { libm::sqrtf(self) }
    #[inline] fn abs(self) -> f32 { libm::fabsf(self) }
    #[inline] fn floor(self) -> f32 { libm::floorf(self) }
    #[inline] fn ceil(self) -> f32 { libm::ceilf(self) }
    #[inline] fn powf(self, n: f32) -> f32 { libm::powf(self, n) }
    #[inline] fn powi(self, n: i32) -> f32 {
        let mut r = 1.0f32;
        let mut b = self;
        let mut e = n.unsigned_abs();
        while e > 0 {
            if e & 1 == 1 { r *= b; }
            b *= b;
            e >>= 1;
        }
        if n < 0 { 1.0 / r } else { r }
    }
    #[inline] fn tanh(self) -> f32 { libm::tanhf(self) }
    #[inline] fn signum(self) -> f32 { if self > 0.0 { 1.0 } else if self < 0.0 { -1.0 } else { 0.0 } }
    #[inline] fn max(self, o: f32) -> f32 { if self > o { self } else { o } }
    #[inline] fn min(self, o: f32) -> f32 { if self < o { self } else { o } }
    #[inline] fn clamp(self, lo: f32, hi: f32) -> f32 { self.max(lo).min(hi) }
    #[inline] fn log10(self) -> f32 { libm::log10f(self) }
    #[inline] fn rem_euclid(self, rhs: f32) -> f32 {
        let r = self % rhs;
        if r < 0.0 { r + rhs } else { r }
    }
    #[inline] fn round(self) -> f32 { libm::roundf(self) }
}

pub trait F64Ext {
    fn sin(self) -> f64;
    fn cos(self) -> f64;
    fn tan(self) -> f64;
    fn exp(self) -> f64;
    fn ln(self) -> f64;
    fn sqrt(self) -> f64;
    fn abs(self) -> f64;
    fn floor(self) -> f64;
    fn powf(self, n: f64) -> f64;
    fn powi(self, n: i32) -> f64;
    fn tanh(self) -> f64;
    fn round(self) -> f64;
}

#[cfg(not(feature = "std"))]
impl F64Ext for f64 {
    #[inline] fn sin(self) -> f64 { libm::sin(self) }
    #[inline] fn cos(self) -> f64 { libm::cos(self) }
    #[inline] fn tan(self) -> f64 { libm::tan(self) }
    #[inline] fn exp(self) -> f64 { libm::exp(self) }
    #[inline] fn ln(self) -> f64 { libm::log(self) }
    #[inline] fn sqrt(self) -> f64 { libm::sqrt(self) }
    #[inline] fn abs(self) -> f64 { libm::fabs(self) }
    #[inline] fn floor(self) -> f64 { libm::floor(self) }
    #[inline] fn powf(self, n: f64) -> f64 { libm::pow(self, n) }
    #[inline] fn powi(self, n: i32) -> f64 {
        let mut r = 1.0f64;
        let mut b = self;
        let mut e = n.unsigned_abs();
        while e > 0 {
            if e & 1 == 1 { r *= b; }
            b *= b;
            e >>= 1;
        }
        if n < 0 { 1.0 / r } else { r }
    }
    #[inline] fn tanh(self) -> f64 { libm::tanh(self) }
    #[inline] fn round(self) -> f64 { libm::round(self) }
}
