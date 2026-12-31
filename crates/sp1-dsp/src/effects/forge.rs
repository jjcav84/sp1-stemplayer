//! forge — multi-mode harmonic crush compressor. Distressor-topology inspired:
//! fast VCA envelope, soft/hard knee ratios up to brickwall "nuke", high-pass
//! detector option, and the signature move — harmonic generation modes in the
//! audio path (even-order "Dist2" / odd-order "Dist3" flavors).
//! Plain physics: every control is in dB, ms, or a named harmonic curve.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

#[derive(Clone, Copy, PartialEq)]
pub enum HarmonicMode { Clean, Even, Odd }

pub struct Forge {
    // detector
    attack_coef: f32,
    release_coef: f32,
    env: f32,
    det_hp_x1: f32, det_hp_y1: f32, det_hp_coef: f32,
    pub det_hpf_on: bool,
    // gain computer
    pub threshold_db: f32,
    pub ratio: f32,          // 1..20; >= 20 treated as nuke brickwall
    pub knee_db: f32,        // 0 = hard knee
    pub nuke: bool,
    // harmonic mode
    pub harmonic: HarmonicMode,
    pub drive: f32,
    // program-dependent release
    pub program_dependent: bool,
    peak_hold: f32,
    sr: f32,
}

impl Forge {
    pub fn new(sr: f32) -> Self {
        let mut f = Forge {
            attack_coef: 0.0, release_coef: 0.0,
            env: 0.0,
            det_hp_x1: 0.0, det_hp_y1: 0.0, det_hp_coef: 0.0,
            det_hpf_on: false,
            threshold_db: -20.0, ratio: 4.0, knee_db: 6.0, nuke: false,
            harmonic: HarmonicMode::Clean, drive: 1.0,
            program_dependent: false,
            peak_hold: 0.0,
            sr,
        };
        f.set_attack_ms(0.05);
        f.set_release_ms(200.0);
        f.set_detector_hpf(80.0);
        f
    }
    pub fn set_attack_ms(&mut self, ms: f32) {
        // 63% rise time convention
        self.attack_coef = (-1.0 / ((ms.max(0.01) * 0.001) * self.sr)).exp();
    }
    pub fn set_release_ms(&mut self, ms: f32) {
        self.release_coef = (-1.0 / ((ms.max(1.0) * 0.001) * self.sr)).exp();
    }
    pub fn set_detector_hpf(&mut self, freq: f32) {
        // one-pole HP in the sidechain — kick drums stop pumping the mix
        let rc = 1.0 / (2.0 * core::f32::consts::PI * freq);
        let dt = 1.0 / self.sr;
        self.det_hp_coef = rc / (rc + dt);
    }

    fn detector(&mut self, x: f32) -> f32 {
        let mut s = x;
        if self.det_hpf_on {
            let y = self.det_hp_coef * (self.det_hp_y1 + s - self.det_hp_x1);
            self.det_hp_x1 = s;
            self.det_hp_y1 = y;
            s = y;
        }
        let a = s.abs();
        // fast attack / slower release envelope in the VCA tradition
        let coef = if a > self.env { self.attack_coef } else { self.current_release() };
        self.env = a + coef * (self.env - a);
        if self.env.abs() < 1e-20 { self.env = 0.0; }
        self.env
    }

    /// program-dependent release: sustained loudness shortens the release,
    /// transient material keeps it long — the "opto-ish" behavior
    fn current_release(&mut self) -> f32 {
        if !self.program_dependent { return self.release_coef; }
        self.peak_hold = self.peak_hold.max(self.env) * 0.9995;
        let sustain = (self.env / self.peak_hold.max(1e-9)).min(1.0);
        // highly sustained material -> faster effective release coefficient
        let blend = 1.0 - sustain * 0.6;
        1.0 - (1.0 - self.release_coef) * blend
    }

    /// static gain computer in dB — soft knee interpolation, nuke override
    fn gain_db(&self, level_db: f32) -> f32 {
        if self.nuke {
            return if level_db > self.threshold_db { self.threshold_db - level_db } else { 0.0 };
        }
        let over = level_db - self.threshold_db;
        let knee = self.knee_db.max(0.01);
        if self.knee_db > 0.01 && over.abs() <= knee / 2.0 {
            // inside the knee: quadratic interpolation
            let t = (over + knee / 2.0) / knee;
            -(1.0 - 1.0 / self.ratio) * t * t * knee / 2.0 * -1.0 * -1.0
        } else if over > 0.0 {
            -over * (1.0 - 1.0 / self.ratio)
        } else {
            0.0
        }
    }

    /// harmonic generation in the audio path — the modes that make it
    /// more than a clean VCA: even = asymmetric warm, odd = symmetric edge
    fn harmonics(&self, x: f32) -> f32 {
        match self.harmonic {
            HarmonicMode::Clean => x,
            HarmonicMode::Even => {
                let d = x * self.drive;
                let y = d + 0.25 * d * d; // asymmetric — 2nd dominant
                (y - 0.125) / self.drive.max(1.0) + x * 0.5
            }
            HarmonicMode::Odd => {
                let d = x * self.drive;
                (d.tanh() / self.drive.max(1.0).sqrt()) * 0.7 + x * 0.3
            }
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let level = self.detector(x);
        let level_db = 20.0 * level.max(1e-6).log10();
        let gr_db = self.gain_db(level_db);
        let g = 10f32.powf(gr_db / 20.0);
        self.harmonics(x) * g
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(i: usize, freq: f32, sr: f32, amp: f32) -> f32 {
        (2.0 * core::f32::consts::PI * freq * i as f32 / sr).sin() * amp
    }

    #[test]
    fn loud_input_gets_reduced() {
        let sr = 48000.0;
        let mut f = Forge::new(sr);
        f.threshold_db = -24.0; f.ratio = 4.0; f.knee_db = 0.0;
        let mut out_peak = 0.0f32;
        for i in 0..48000 {
            let y = f.tick(sine(i, 440.0, sr, 0.9));
            if i > 24000 { out_peak = out_peak.max(y.abs()); }
        }
        eprintln!("0.9 input -> {:.3} output peak after comp", out_peak);
        assert!(out_peak < 0.7, "compression must reduce: {}", out_peak);
    }

    #[test]
    fn quiet_input_passes() {
        let sr = 48000.0;
        let mut f = Forge::new(sr);
        f.threshold_db = -12.0; f.ratio = 4.0;
        let mut out_peak = 0.0f32;
        for i in 0..24000 {
            let y = f.tick(sine(i, 440.0, sr, 0.1));
            if i > 12000 { out_peak = out_peak.max(y.abs()); }
        }
        assert!((out_peak - 0.1).abs() < 0.02, "below threshold passes unity: {}", out_peak);
    }

    #[test]
    fn nuke_never_overshoots() {
        let sr = 48000.0;
        let mut f = Forge::new(sr);
        f.threshold_db = -20.0; f.nuke = true;
        let ceiling = 10f32.powf(-20.0 / 20.0);
        let mut worst = 0.0f32;
        for i in 0..48000 {
            let y = f.tick(sine(i, 440.0, sr, 1.0));
            if i > 12000 { worst = worst.max(y.abs()); }
        }
        eprintln!("nuke peak {:.4} vs ceiling {:.4}", worst, ceiling);
        assert!(worst <= ceiling * 1.05, "nuke is a brickwall: {} vs {}", worst, ceiling);
    }

    #[test]
    fn detector_hpf_relaxs_bass_pumping() {
        let sr = 48000.0;
        let mut with_hp = Forge::new(sr);
        with_hp.threshold_db = -30.0; with_hp.ratio = 8.0; with_hp.det_hpf_on = true;
        let mut without_hp = Forge::new(sr);
        without_hp.threshold_db = -30.0; without_hp.ratio = 8.0;
        // big 50Hz bass — with HPF the detector should ignore most of it
        let mut env_with = 0.0f32;
        let mut env_without = 0.0f32;
        for i in 0..48000 {
            let x = sine(i, 50.0, sr, 0.9);
            with_hp.tick(x);
            without_hp.tick(x);
            if i == 47000 { env_with = with_hp.env; env_without = without_hp.env; }
        }
        eprintln!("detector env on 50Hz: hpf {:.3} vs flat {:.3}", env_with, env_without);
        assert!(env_with < env_without * 0.6, "hp detector must hear less bass");
    }

    #[test]
    fn harmonic_modes_differ_measurably() {
        let sr = 48000.0;
        let measure = |mode: HarmonicMode| -> (f32, f32) {
            let mut f = Forge::new(sr);
            f.threshold_db = 0.0; // comp off — measuring the harmonic path only
            f.harmonic = mode; f.drive = 2.0;
            let mut out = alloc::vec::Vec::new();
            for i in 0..9600 { out.push(f.tick(sine(i, 1000.0, sr, 0.5))); }
            let proj = |h: usize| {
                let mut re = 0.0f64; let mut im = 0.0f64;
                for (i, &y) in out.iter().enumerate().skip(4800) {
                    let ph = (2.0 * core::f32::consts::PI * 1000.0 * h as f32 * i as f32 / sr) as f64;
                    re += y as f64 * ph.cos();
                    im += y as f64 * ph.sin();
                }
                (re * re + im * im).sqrt() as f32
            };
            (proj(2), proj(3))
        };
        let (even2, even3) = measure(HarmonicMode::Even);
        let (odd2, odd3) = measure(HarmonicMode::Odd);
        eprintln!("even mode: h2 {:.1} h3 {:.1} | odd mode: h2 {:.1} h3 {:.1}", even2, even3, odd2, odd3);
        assert!(even2 > even3, "even mode favors 2nd harmonic");
        assert!(odd3 > odd2 * 2.0, "odd mode favors 3rd harmonic");
    }
}
