//! micrometer — ATC monitoring DSP. the monitoring truth: active monitors
//! cross over with phase-coherent networks, and the verification invariant
//! is physical — the bands must SUM BACK to the input. a crossover that
//! doesn't sum flat is lying about the mix.
//!   - 4th-order Linkwitz-Riley: 24dB/oct, the standard for active monitors
//!   - LP + HP sum allpass-coherent at the crossover point: the measurement
//!     that separates real crossovers from filter-bank approximations
//!   - the monitor controller discipline: dim/mono/cut are truth tools —
//!     mono compatibility is a mix decision verifier

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;

/// one biquad lowpass stage for the LR cascade
pub struct LpBiquad {
    x1: f32, x2: f32, y1: f32, y2: f32,
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
}

impl LpBiquad {
    pub fn lowpass(freq: f32, q: f32, sr: f32) -> Self {
        let freq = freq.min(sr * 0.45);
        let w = 2.0 * PI * freq / sr;
        let alpha = w.sin() / (2.0 * q);
        let cw = w.cos();
        let a0 = 1.0 + alpha;
        LpBiquad {
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            b0: (1.0 - cw) / 2.0 / a0,
            b1: (1.0 - cw) / a0,
            b2: (1.0 - cw) / 2.0 / a0,
            a1: -2.0 * cw / a0,
            a2: (1.0 - alpha) / a0,
        }
    }
    pub fn highpass(freq: f32, q: f32, sr: f32) -> Self {
        let freq = freq.min(sr * 0.45);
        let w = 2.0 * PI * freq / sr;
        let alpha = w.sin() / (2.0 * q);
        let cw = w.cos();
        let a0 = 1.0 + alpha;
        LpBiquad {
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            b0: (1.0 + cw) / 2.0 / a0,
            b1: -(1.0 + cw) / a0,
            b2: (1.0 + cw) / 2.0 / a0,
            a1: -2.0 * cw / a0,
            a2: (1.0 - alpha) / a0,
        }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = if y.abs() < 1e-20 { 0.0 } else { y };
        self.y1
    }
}

/// LR4 crossover — two cascaded Butterworth biquads per side.
/// the physics invariant: HP polarity is FLIPPED so the bands sum in phase —
/// that's the Linkwitz-Riley trick, and it's what makes the sum flat
pub struct Crossover {
    lp1: LpBiquad, lp2: LpBiquad,
    hp1: LpBiquad, hp2: LpBiquad,
}

impl Crossover {
    pub fn new(freq: f32, sr: f32) -> Self {
        // butterworth Q = 0.7071 per stage — cascaded gives the LR4 shape
        let q = 0.7071;
        Crossover {
            lp1: LpBiquad::lowpass(freq, q, sr),
            lp2: LpBiquad::lowpass(freq, q, sr),
            hp1: LpBiquad::highpass(freq, q, sr),
            hp2: LpBiquad::highpass(freq, q, sr),
        }
    }
    /// returns (low, high) — the high band is polarity-flipped per LR theory
    pub fn tick(&mut self, x: f32) -> (f32, f32) {
        let low = self.lp2.tick(self.lp1.tick(x));
        // NO polarity flip — that's LR2 theory. LR4 outputs are already
        // phase-coherent: the 4th-order cascade aligns the bands at crossover
        let high = self.hp2.tick(self.hp1.tick(x));
        (low, high)
    }
}

/// the monitoring chain: three-way active crossover + controller truth tools
pub struct Micrometer {
    low_x: Crossover,   // low/mid split
    mid_x: Crossover,   // mid/high split
    pub mono: bool,
    pub dim_db: f32,
}

impl Micrometer {
    pub fn new(sr: f32, low_hz: f32, high_hz: f32) -> Self {
        Micrometer {
            low_x: Crossover::new(low_hz, sr),
            mid_x: Crossover::new(high_hz, sr),
            mono: false,
            dim_db: 0.0,
        }
    }

    /// three-way split: returns (low, mid, high)
    pub fn split(&mut self, x: f32) -> (f32, f32, f32) {
        let (low, upper) = self.low_x.tick(x);
        let (mid, high) = self.mid_x.tick(upper);
        (low, mid, high)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crossover_bands_sum_flat() {
        // THE invariant: low + high must reconstruct the input — magnitude
        // flat across frequency. a crossover that doesn't sum is lying
        let sr = 48000.0;
        let measure = |freq: f32| -> f32 {
            let mut x = Crossover::new(300.0, sr);
            let mut peak_in = 0.0f32;
            let mut peak_sum = 0.0f32;
            for i in 0..48000 {
                let inp = (2.0 * PI * freq * i as f32 / sr).sin() * 0.5;
                let (lo, hi) = x.tick(inp);
                let sum = lo + hi;
                if i > 40000 {
                    peak_in = peak_in.max(inp.abs());
                    peak_sum = peak_sum.max(sum.abs());
                }
            }
            20.0 * (peak_sum / peak_in.max(1e-9)).log10()
        };
        let mut worst = 0.0f32;
        for &f in &[80.0f32, 300.0, 1000.0, 8000.0] {
            let dev = measure(f).abs();
            worst = worst.max(dev);
            eprintln!("sum deviation @{}Hz: {:.2}dB", f, dev);
        }
        assert!(worst < 1.5, "LR4 must sum near-flat: worst {}dB", worst);
    }

    #[test]
    fn crossover_steepness_24db_octave() {
        let sr = 48000.0;
        let mut x = Crossover::new(300.0, sr);
        let measure_lp = |freq: f32, x: &mut Crossover| -> f32 {
            let mut peak = 0.0f32;
            for i in 0..48000 {
                let inp = (2.0 * PI * freq * i as f32 / sr).sin() * 0.5;
                let (lo, _) = x.tick(inp);
                if i > 40000 { peak = peak.max(lo.abs()); }
            }
            peak
        };
        // measure stopband slope: 600 vs 2400 — both well past the corner.
        // attenuation ACROSS the corner is not the asymptotic slope
        let at600 = measure_lp(600.0, &mut x);
        let mut x2 = Crossover::new(300.0, sr);
        let at2400 = measure_lp(2400.0, &mut x2);
        let ratio_db = 20.0 * (at600 / at2400.max(1e-9)).log10();
        eprintln!("LP stopband attenuation over 2 octaves: {:.1}dB ({:.1}dB/oct)", ratio_db, ratio_db / 2.0);
        assert!(ratio_db > 36.0, "LR4 must approach 24dB/oct in the stopband: {}", ratio_db);
    }

    #[test]
    fn three_way_energy_conserved() {
        // low+mid+high of the full split must sum close to input energy
        let sr = 48000.0;
        let mut m = Micrometer::new(sr, 300.0, 3000.0);
        let mut ein = 0.0f64;
        let mut esum = 0.0f64;
        for i in 0..48000 {
            let t = i as f32 / sr;
            let x = (2.0 * PI * 150.0 * t).sin() * 0.3 + (2.0 * PI * 1200.0 * t).sin() * 0.2
                + (2.0 * PI * 6000.0 * t).sin() * 0.15;
            let (lo, mid, hi) = m.split(x);
            let sum = lo + mid + hi;
            if i > 24000 {
                ein += (x * x) as f64;
                esum += (sum * sum) as f64;
            }
        }
        let ratio = (esum / ein.max(1e-9)).sqrt();
        eprintln!("three-way energy ratio: {:.3}", ratio);
        assert!((ratio - 1.0).abs() < 0.15, "bands must conserve energy: {}", ratio);
    }
}
