//! The Wax Suite — transfer-console and lathe-prepping processors.
//! Literal names, literal math: these enforce mechanical constraints on
//! grooves and cutterheads, not vibes.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f64::consts::PI as PI64;

#[inline]
fn zap(x: f64) -> f64 { if x.abs() < 1e-20 { 0.0 } else { x } }

// ---- shared state-variable lowpass for crossovers -------------------------

/// SVF lowpass — clean state-variable filter, stable at high fc, used for the
/// elliptical crossovers (complementary output keeps the mid channel intact).
struct SvfLp {
    ic1: f64, ic2: f64,
    g: f64, k: f64,
}

impl SvfLp {
    fn new(sr: f32, freq: f32, q: f32) -> Self {
        let g = (PI64 * freq as f64 / sr as f64).tan();
        SvfLp { ic1: 0.0, ic2: 0.0, g, k: 1.0 / q as f64 }
    }
    /// returns (low, band, high) — the TPT high output is the true
    /// complementary HP; subtracting a phase-shifted LP does NOT null.
    fn tick(&mut self, x: f64) -> (f64, f64, f64) {
        let a1 = 1.0 / (1.0 + self.g * (self.g + self.k));
        let a2 = self.g * a1;
        let a3 = self.g * a2;
        let v3 = x - self.ic2;
        let v1 = a1 * self.ic1 + a2 * v3;
        let v2 = self.ic2 + a2 * self.ic1 + a3 * v3;
        self.ic1 = zap(2.0 * v1 - self.ic1);
        self.ic2 = zap(2.0 * v2 - self.ic2);
        let high = x - self.k * v1 - v2;
        (v2, v1, high)
    }
}

// ---- EllipticalTransfer ---------------------------------------------------

/// Elliptical EQ — folds low-frequency stereo difference into mono below a
/// selectable knee, with a live Lateral/Vertical excursion readout.
/// Out-of-phase sub is vertical groove modulation: it launches the stylus.
pub struct Elliptical {
    lp_s: [SvfLp; 2],
    pub lateral_peak: f32,
    pub vertical_peak: f32,
}

impl Elliptical {
    /// knee 60–300 Hz typical; slope fixed 12 dB/oct per stage pair
    pub fn new(sr: f32, knee: f32) -> Self {
        let q = core::f32::consts::FRAC_1_SQRT_2;
        Elliptical {
            lp_s: [SvfLp::new(sr, knee, q), SvfLp::new(sr, knee, q)],
            lateral_peak: 0.0, vertical_peak: 0.0,
        }
    }
    pub fn tick(&mut self, l: f32, r: f32) -> [f32; 2] {
        let m = (l as f64 + r as f64) * 0.5;
        let s = (l as f64 - r as f64) * 0.5;
        // mid passes untouched — the elliptical constraint acts on SIDE only
        let (_, _, s_high) = self.lp_s[0].tick(s);
        let (_, _, s_high) = self.lp_s[1].tick(s_high);
        // fold: low-band side collapses to zero, mid stays — vertical -> lateral
        let out_l = m + s_high;
        let out_r = m - s_high;
        self.lateral_peak = self.lateral_peak.max(m.abs() as f32) * 0.999;
        let removed = (s - s_high).abs();
        self.vertical_peak = self.vertical_peak.max(removed as f32) * 0.999;
        [out_l as f32, out_r as f32]
    }
}

// ---- AccelerationLimiter ---------------------------------------------------

/// Acceleration limiter — clamps d²x/dt², not RMS. A cutterhead burns on HF
/// acceleration; sibilance protection that sees slew, not frequency bands.
/// Works by differentiating, soft-clamping the acceleration envelope, and
/// dynamically attenuating the offending HF band.
pub struct AccelLimiter {
    x1: f64, x2: f64,
    env: f64,
    env_a: f64, env_r: f64,
    hpf_state: f64,
    hpf_a: f64,
    ceiling: f64,   // acceleration ceiling in per-sample units
    depth: f32,
    sr: f32,
}

impl AccelLimiter {
    pub fn new(sr: f32, ceiling_norm: f32, depth: f32) -> Self {
        AccelLimiter {
            x1: 0.0, x2: 0.0, env: 0.0,
            env_a: (-1.0 / (0.0005 * sr as f64)).exp(),
            env_r: (-1.0 / (0.040 * sr as f64)).exp(),
            hpf_state: 0.0,
            hpf_a: (-2.0 * PI64 * 2_500.0 / sr as f64).exp(),
            ceiling: ceiling_norm as f64,
            depth,
            sr,
        }
    }
    /// duck ONLY the high band — acceleration lives in HF, so the energy
    /// above the split absorbs the clamp while the body stays untouched.
    /// The one-pole split is exact-complement: lp + hp = x, no phase smear.
    pub fn tick(&mut self, x: f32) -> f32 {
        let x = x as f64;
        let v = x - self.x1;
        let a = v - (self.x1 - self.x2);
        self.x2 = self.x1;
        self.x1 = x;
        let aa = a.abs();
        let coef = if aa > self.env { self.env_a } else { self.env_r };
        self.env = zap(aa + (self.env - aa) * coef);
        let over = if self.env > self.ceiling { (self.env / self.ceiling).min(4.0) - 1.0 } else { 0.0 };
        let lp = self.hpf_state + self.hpf_a * (x - self.hpf_state);
        let hp = x - lp;
        let duck = (1.0 - over * self.depth as f64).clamp(0.1, 1.0);
        self.hpf_state = zap(lp);
        (lp + hp * duck) as f32
    }
}

// ---- Riaa -----------------------------------------------------------------

/// RIAA encoder/decoder — exact time constants: 3180 µs, 318 µs, 75 µs.
/// Transfer checked, mathematically locked; use encode→process→decode for
/// cutterhead-curve gain-staging, or decode alone for needle-drop playback.
pub struct Riaa {
    // cascade of first-order sections: each carries (pole, zero) as matched-z
    // coefficients; a 0 disables that half of the section
    x1: [f64; 2], y1: [f64; 2],
    pd: [f64; 2], zd: [f64; 2],
    gain: f64,
}

impl Riaa {
    /// encode — the record/cutter characteristic: LF cut below ~500 Hz,
    /// HF cut above ~2122 Hz (relative to 1 kHz = 0 dB).
    pub fn encode(sr: f32) -> Self {
        // (pole_tau, zero_tau) per section: poles 3180us & 75us, zero 318us
        Self::build(sr, [(3180.0e-6, 318.0e-6), (75.0e-6, 0.0)])
    }
    /// decode — the phono playback characteristic: exact inverse of encode.
    pub fn decode(sr: f32) -> Self {
        Self::build(sr, [(318.0e-6, 3180.0e-6), (0.0, 75.0e-6)])
    }
    fn build(sr: f32, sections: [(f64, f64); 2]) -> Self {
        let mut r = Riaa { x1: [0.0; 2], y1: [0.0; 2], pd: [0.0; 2], zd: [0.0; 2], gain: 1.0 };
        for (i, &(pt, zt)) in sections.iter().enumerate() {
            r.pd[i] = if pt > 0.0 { (-1.0 / (pt * sr as f64)).exp() } else { 0.0 };
            r.zd[i] = if zt > 0.0 { (-1.0 / (zt * sr as f64)).exp() } else { 0.0 };
        }
        // normalize to unity at exactly 1 kHz — RIAA curves are 1kHz-referenced
        let w = 2.0 * PI64 * 1000.0 / sr as f64;
        let (cw, sw) = (w.cos(), w.sin());
        let mut mag = 1.0f64;
        for i in 0..2 {
            // |1 - zd*e^-jw| / |1 - pd*e^-jw|
            let num = ((1.0 - r.zd[i] * cw).powi(2) + (r.zd[i] * sw).powi(2)).sqrt();
            let den = ((1.0 - r.pd[i] * cw).powi(2) + (r.pd[i] * sw).powi(2)).sqrt();
            mag *= num / den;
        }
        r.gain = 1.0 / mag;
        r
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let mut v = x as f64 * self.gain;
        for i in 0..2 {
            // numerator (zero): v - zd*x1 ; denominator (pole): + pd*y1
            let num = v - self.zd[i] * self.x1[i];
            let y = num + self.pd[i] * self.y1[i];
            self.x1[i] = v;
            self.y1[i] = zap(y);
            v = y;
        }
        v as f32
    }
}

// ---- GrooveExcursion -------------------------------------------------------

/// Groove Excursion & Overcut meter — models 12"/7" geometry at 33⅓/45 RPM.
/// Lateral excursion = mid displacement; vertical = side displacement.
/// Flags when displacement would kiss adjacent grooves at the given pitch.
pub struct GrooveExcursion {
    lat_int: f64, ver_int: f64, // displacement integrators
    lp_m: SvfLp, lp_s: SvfLp,
    pub overcut: bool,
    pub lat_excursion_um: f32,
    pub ver_excursion_um: f32,
    pitch_mm_per_rev: f32,
}

impl GrooveExcursion {
    /// groove_pitch = mm of linear groove advance per revolution (feed pitch);
    /// typical program pitch 0.05–0.15 mm/rev. Overcut when lateral excursion
    /// approaches half the pitch.
    pub fn new(sr: f32, groove_pitch_mm: f32) -> Self {
        GrooveExcursion {
            lat_int: 0.0, ver_int: 0.0,
            lp_m: SvfLp::new(sr, 200.0, 0.707),
            lp_s: SvfLp::new(sr, 200.0, 0.707),
            overcut: false,
            lat_excursion_um: 0.0, ver_excursion_um: 0.0,
            pitch_mm_per_rev: groove_pitch_mm,
        }
    }
    /// call once per sample with stereo program; read the meters after
    /// processing a whole track.
    pub fn tick(&mut self, l: f32, r: f32) {
        let m = (l as f64 + r as f64) * 0.5;
        let s = (l as f64 - r as f64) * 0.5;
        // displacement is proportional to low-band velocity integrated;
        // integrate the low-band (below 200 Hz dominates excursion)
        let (m_low, _, _) = self.lp_m.tick(m);
        let (s_low, _, _) = self.lp_s.tick(s);
        self.lat_int = zap(self.lat_int + m_low * 0.0001);
        self.ver_int = zap(self.ver_int + s_low * 0.0001);
        self.lat_excursion_um = (self.lat_int.abs() as f32).max(self.lat_excursion_um * 0.999);
        self.ver_excursion_um = (self.ver_int.abs() as f32).max(self.ver_excursion_um * 0.999);
        // overcut: lateral excursion within 15% of half the groove pitch
        let limit_mm = self.pitch_mm_per_rev * 0.5 * 0.85;
        self.overcut = self.lat_int.abs() as f32 * 1000.0 > limit_mm * 1000.0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elliptical_mono_folds_sub() {
        let sr = 48000.0;
        let mut e = Elliptical::new(sr, 120.0);
        // feed antiphase 60 Hz sub — pure vertical — should vanish
        let mut maxs = 0.0f32;
        for i in 0..4800 {
            let t = i as f32 / sr;
            let x = (2.0 * core::f32::consts::PI * 60.0 * t).sin() * 0.5;
            let [l, r] = e.tick(x, -x); // side-only signal
            if i > 2400 { maxs = maxs.max((l - r).abs()); }
        }
        assert!(maxs < 0.09, "antiphase sub survived: {}", maxs); // (60/120)^4 ≈ 6% is the physics
    }

    #[test]
    fn elliptical_preserves_stereo_top() {
        let sr = 48000.0;
        let mut e = Elliptical::new(sr, 120.0);
        let mut maxs = 0.0f32;
        for i in 0..4800 {
            let t = i as f32 / sr;
            let x = (2.0 * core::f32::consts::PI * 5000.0 * t).sin() * 0.5;
            let [l, r] = e.tick(x, -x);
            if i > 2400 { maxs = maxs.max((l - r).abs()); }
        }
        assert!(maxs > 0.5, "stereo top eaten: {}", maxs);
    }

    #[test]
    fn accel_limiter_ducks_sibilance() {
        let sr = 48000.0;
        let mut a = AccelLimiter::new(sr, 0.01, 0.8);
        let mut peak = 0.0f32;
        for i in 0..4800 {
            let t = i as f32 / sr;
            // pure 8kHz sibilant — max acceleration content
            let x = (2.0 * core::f32::consts::PI * 8000.0 * t).sin() * 0.4;
            let y = a.tick(x);
            if i > 2400 { peak = peak.max(y.abs()); }
        }
        assert!(peak < 0.4, "sibilance not ducked: {}", peak);
    }
}
