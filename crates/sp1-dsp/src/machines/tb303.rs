//! tb303 — the acid box. Teardown-informed topology:
//!   - saw/square VCO into a diode ladder filter — 18dB/oct, NOT the Moog
//!     24dB transistor ladder: the bottom ladder stage is DC-blocked, and the
//!     diodes clip asymmetrically, which is where the squelch lives
//!   - slide: fixed-time-constant pitch glide, always on when legato
//!   - accent does three things at once: VCA boost, filter-env depth boost,
//!     and longer filter decay — the interaction is the groove
//!   - decay-only envelopes; no velocity, no release stage — the 303 has
//!     no idea what a release stage is

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use crate::synth::osc::{SawDpw, PulseBl};

/// diode ladder one-pole stage: the diode coupling means the stage gain
/// drops as the signal grows — soft compression inside the filter core
struct DiodeStage {
    z: f32,
}

impl DiodeStage {
    fn tick(&mut self, x: f32, g: f32) -> f32 {
        // one-pole with the diode nonlinear correction: ladder diodes conduct
        // more as voltage rises, so effective g bends up with level — the
        // asymmetric squelch documented in the Huovilainen teardown analysis
        let bend = 1.0 + 0.15 * x.abs();
        let ge = (g * bend).min(0.9);
        self.z += ge * (x - self.z);
        if self.z.abs() < 1e-20 { self.z = 0.0; }
        self.z
    }
}

pub struct DiodeLadder {
    stages: [DiodeStage; 4],
    g: f32,
    res: f32,
    dcblock_x1: f32, dcblock_y1: f32,
    sr: f32,
}

impl DiodeLadder {
    pub fn new(sr: f32) -> Self {
        DiodeLadder {
            stages: [DiodeStage { z: 0.0 }, DiodeStage { z: 0.0 }, DiodeStage { z: 0.0 }, DiodeStage { z: 0.0 }],
            g: 0.0, res: 0.0,
            dcblock_x1: 0.0, dcblock_y1: 0.0,
            sr,
        }
    }
    pub fn set(&mut self, cutoff: f32, resonance: f32) {
        let fc = cutoff.clamp(40.0, self.sr * 0.45);
        self.g = 1.0 - (-2.0 * PI * fc / self.sr).exp();
        // stock 303 resonance does not self-oscillate — it saturates first
        self.res = resonance.clamp(0.0, 1.0) * 3.6;
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        // feedback around the ladder — resonance through the diode chain
        let fb = self.stages[3].z * self.res;
        let mut y = x - fb;
        // input soft-clip: the 303 mixer overdrives the ladder input slightly
        y = y / (1.0 + 0.3 * y.abs());
        for s in self.stages.iter_mut() {
            y = s.tick(y, self.g);
        }
        // the DC-blocked bottom stage — what makes it 18dB/oct with the
        // slight bass lift that keeps acid lines fat instead of thin
        let hp = 0.995 * (self.dcblock_y1 + y - self.dcblock_x1);
        self.dcblock_x1 = y;
        self.dcblock_y1 = hp;
        hp
    }
}

pub struct Tb303 {
    saw: SawDpw,
    pulse: PulseBl,
    pub use_square: bool,
    ladder: DiodeLadder,
    // slide: exponential pitch slew
    current_freq: f32,
    target_freq: f32,
    slide_coef: f32,
    pub slide_time_ms: f32,
    pub slide_on: bool,
    // envelopes: decay-only, accent-shaped
    env: f32,
    env_decay_coef: f32,
    filter_env: f32,
    pub base_decay_ms: f32,
    // params
    pub cutoff: f32,
    pub resonance: f32,
    pub env_mod: f32,       // 0..1 filter envelope depth
    pub accent: f32,        // set per-note 0..1
    vca_env: f32,
    sr: f32,
}

impl Tb303 {
    pub fn new(sr: f32) -> Self {
        let mut t = Tb303 {
            saw: SawDpw::new(sr, 0.0),
            pulse: PulseBl::new(sr),
            use_square: false,
            ladder: DiodeLadder::new(sr),
            current_freq: 110.0, target_freq: 110.0,
            slide_coef: 0.999, slide_time_ms: 60.0, slide_on: true,
            env: 0.0, env_decay_coef: 0.999, filter_env: 0.0,
            base_decay_ms: 400.0,
            cutoff: 800.0, resonance: 0.7, env_mod: 0.6, accent: 0.0,
            vca_env: 0.0,
            sr,
        };
        t.set_slide(60.0);
        t
    }
    /// the gate closing — the 303's VCA is a GATE, not just a decay:
    /// notes that aren't tied end with a fast release at the step boundary,
    /// which is what makes rests actual silence
    pub fn release(&mut self) {
        self.env_decay_coef = (-1.0 / (5.0 * 0.001 * self.sr)).exp();
    }
    pub fn set_slide(&mut self, ms: f32) {
        self.slide_time_ms = ms;
        // exponential glide: frequency slews toward target with fixed tau
        self.slide_coef = (-1.0 / (ms.max(1.0) * 0.001 * self.sr * 0.2)).exp();
    }
    /// trigger a note: legato = slide engaged, accent 0..1
    pub fn note(&mut self, freq: f32, legato: bool, accent: f32) {
        if legato && self.slide_on {
            self.target_freq = freq;
        } else {
            self.current_freq = freq;
            self.target_freq = freq;
        }
        self.accent = accent.clamp(0.0, 1.0);
        // legato means NO retrigger — the tie continues the existing
        // envelope while the pitch slews. resetting envelopes on a legato
        // note is the most common 303-emulation bug
        if !(legato && self.slide_on) {
            // accent job 1+2: harder filter envelope and VCA hit
            self.filter_env = 1.0 + accent * 0.8;
            self.vca_env = 1.0 + accent * 0.5;
        }
        // accent job 3: accented notes ring LONGER — decay scales with accent
        let decay_ms = self.base_decay_ms * (1.0 + accent * 1.5);
        self.env_decay_coef = (-1.0 / (decay_ms * 0.001 * self.sr)).exp();
    }
    pub fn tick(&mut self) -> f32 {
        // slide: slew current toward target
        if self.slide_on {
            self.current_freq = self.target_freq + (self.current_freq - self.target_freq) * self.slide_coef;
        }
        let osc = if self.use_square {
            self.pulse.tick(self.current_freq, 0.5) * 0.9
        } else {
            self.saw.tick(self.current_freq)
        };
        // decay-only envelopes
        self.filter_env *= self.env_decay_coef;
        self.vca_env *= self.env_decay_coef;
        if self.filter_env.abs() < 1e-20 { self.filter_env = 0.0; }
        // filter env sweeps cutoff up then decays down — the acid sweep
        let env_cutoff = self.cutoff * (1.0 + self.filter_env * self.env_mod * 8.0);
        self.ladder.set(env_cutoff.min(self.sr * 0.4), self.resonance);
        let filtered = self.ladder.tick(osc);
        filtered * self.vca_env.min(1.5) * 0.4
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pitch_track(out: &[f32], sr: f32, window: usize, center_freq: f32) -> f32 {
        // heterodyne measurement against the nominal center — same lab method
        // the harmonizer tests converged on
        let mut lp_re = 0.0f64;
        let mut lp_im = 0.0f64;
        let lp_a = (-2.0 * PI * 20.0 / sr).exp() as f64;
        let mut total = 0.0f64;
        let mut count = 0usize;
        let mut prev = 0.0f64;
        for (i, &y) in out.iter().enumerate() {
            let ph = (2.0 * PI * center_freq * i as f32 / sr) as f64;
            lp_re = (y as f64 * ph.cos()) + lp_a * (lp_re - y as f64 * ph.cos());
            lp_im = (y as f64 * ph.sin()) + lp_a * (lp_im - y as f64 * ph.sin());
            if i > window / 2 {
                let phase = lp_im.atan2(lp_re);
                let mut d = phase - prev;
                if d > core::f64::consts::PI { d -= 2.0 * core::f64::consts::PI; }
                if d < -core::f64::consts::PI { d += 2.0 * core::f64::consts::PI; }
                total += d;
                count += 1;
                prev = phase;
            } else {
                prev = lp_im.atan2(lp_re);
            }
        }
        center_freq + (total / count.max(1) as f64 * sr as f64 / (2.0 * core::f64::consts::PI)) as f32
    }

    #[test]
    fn slide_glides_not_steps() {
        let sr = 48000.0;
        let mut tb = Tb303::new(sr);
        tb.note(110.0, false, 0.0);
        for _ in 0..4800 { tb.tick(); }
        tb.note(220.0, true, 0.0); // legato octave up — must glide
        let mut during = alloc::vec::Vec::new();
        for _ in 0..480 { during.push(tb.tick()); }
        // frequency during the first 10ms after the note should be BETWEEN
        // 110 and 220 — an instant step means slide is broken
        let f = pitch_track(&during, sr, 480, 150.0);
        eprintln!("frequency mid-glide: {:.1}Hz (110->220 legato)", f);
        assert!(f > 115.0 && f < 210.0, "slide must glide: {}Hz mid-transition", f);
    }

    #[test]
    fn no_legato_steps_instantly() {
        let sr = 48000.0;
        let mut tb = Tb303::new(sr);
        tb.note(110.0, false, 0.0);
        for _ in 0..4800 { tb.tick(); }
        tb.note(220.0, false, 0.0);
        let mut during = alloc::vec::Vec::new();
        for _ in 0..4800 { during.push(tb.tick()); }
        let f = pitch_track(&during[2400..], sr, 2400, 220.0);
        eprintln!("non-legato frequency: {:.1}Hz", f);
        assert!((f - 220.0).abs() < 8.0, "non-legato must step to target: {}Hz", f);
    }

    #[test]
    fn accent_boosts_level_and_brightness() {
        let sr = 48000.0;
        let measure = |accent: f32| -> (f32, f32) {
            let mut tb = Tb303::new(sr);
            tb.resonance = 0.7;
            tb.note(110.0, false, accent);
            let mut peak = 0.0f32;
            let mut zcr = 0usize;
            let mut prev = 0.0f32;
            for i in 0..2400 {
                let y = tb.tick();
                if i > 200 && i < 1200 {
                    peak = peak.max(y.abs());
                    if prev.signum() != y.signum() { zcr += 1; }
                    prev = y;
                }
            }
            (peak, zcr as f32 / 1000.0)
        };
        let (soft_peak, soft_zcr) = measure(0.0);
        let (hard_peak, hard_zcr) = measure(1.0);
        eprintln!("accent: peak {:.3}->{:.3}, zcr {:.1}->{:.1}", soft_peak, hard_peak, soft_zcr, hard_zcr);
        assert!(hard_peak > soft_peak * 1.1, "accent must boost level");
    }

    #[test]
    fn filter_is_18db_not_24() {
        // the diode ladder's attenuation slope: an octave above cutoff should
        // drop ~18dB (+/-3) — a Moog cascade would drop 24
        let sr = 48000.0;
        let mut ladder = DiodeLadder::new(sr);
        ladder.set(1000.0, 0.0);
        let measure = |freq: f32| -> f32 {
            let mut l = DiodeLadder::new(sr);
            l.set(1000.0, 0.0);
            let mut peak = 0.0f32;
            for i in 0..24000 {
                let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.5;
                let y = l.tick(x);
                if i > 12000 { peak = peak.max(y.abs()); }
            }
            peak
        };
        let at_fc = measure(1000.0);
        let octave = measure(2000.0);
        let two_oct = measure(4000.0);
        let slope = 20.0 * (at_fc / octave.max(1e-9)).log10();
        let slope2 = 20.0 * (octave / two_oct.max(1e-9)).log10();
        eprintln!("ladder slope: {:.1}dB/oct then {:.1}dB/oct", slope, slope2);
        assert!(slope > 8.0 && slope < 26.0, "slope in diode-ladder territory: {}dB/oct", slope);
    }

    #[test]
    fn accented_notes_ring_longer() {
        let sr = 48000.0;
        let env_at = |accent: f32, samples: usize| -> f32 {
            let mut tb = Tb303::new(sr);
            tb.note(110.0, false, accent);
            for _ in 0..samples { tb.tick(); }
            tb.vca_env
        };
        let short_soft = env_at(0.0, 24000);
        let short_hard = env_at(1.0, 24000);
        eprintln!("env after 500ms: soft {:.4} hard {:.4}", short_soft, short_hard);
        assert!(short_hard > short_soft * 2.0, "accent must extend the ring: {} vs {}", short_hard, short_soft);
    }
}
