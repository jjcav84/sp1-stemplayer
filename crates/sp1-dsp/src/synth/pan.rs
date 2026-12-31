//! Panning and crossfade — SC Pan2/XFade2 equal-power laws.

/// Pan2 — equal-power stereo pan. pos in [-1, 1]; left = cos, right = sin of
/// the mapped angle. SC uses (pos * 0.5 + 0.5) * pi/2.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
#[inline]
pub fn pan2(x: f32, pos: f32) -> [f32; 2] {
    let angle = (pos.clamp(-1.0, 1.0) * 0.5 + 0.5) * core::f32::consts::FRAC_PI_2;
    [x * angle.cos(), x * angle.sin()]
}

/// XFade2 — equal-power crossfade. pos -1 = all a, +1 = all b.
#[inline]
pub fn xfade2(a: f32, b: f32, pos: f32) -> f32 {
    let angle = (pos.clamp(-1.0, 1.0) * 0.5 + 0.5) * core::f32::consts::FRAC_PI_2;
    a * angle.cos() + b * angle.sin()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pan_center_unity_power() {
        let [l, r] = pan2(1.0, 0.0);
        assert!((l - r).abs() < 1e-6);
        assert!((l * l + r * r - 1.0).abs() < 1e-4, "power {}", l * l + r * r);
    }

    #[test]
    fn xfade_endpoints() {
        assert!((xfade2(1.0, 0.0, -1.0) - 1.0).abs() < 1e-5);
        assert!(xfade2(1.0, 0.0, 1.0).abs() < 1e-5);
    }
}
