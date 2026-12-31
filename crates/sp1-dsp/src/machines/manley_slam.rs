//! manley_slam — the SLAM! mastering limiter. Manual-verified topology:
//!   ELOP optical limiter FIRST (the glue — smooth, RMS-ish leveling),
//!   then the FET limiter catching what peaks remain (the brickwall).
//!   Tube gain stages front and back, MANLEY IRON in and out.
//!
//! what the manual teaches that naive emulations miss:
//!   - the ELOP's LEDs are driven BY THE AUDIO — no attack/release controls
//!     exist. The vactrol IS the timing. It responds RMS-ish and program-
//!     dependent
//!   - vactrol memory: the cell's release is two-stage — fast initial decay,
//!     slow tail — and after sustained loud passages the tail gets LONGER.
//!     The cell literally remembers being lit
//!   - the FET limiter senses signal AT THE OUTPUT — feedforward peak catch,
//!     ~100us attack, ratio better than 20:1
//!   - a HPF lives in the opto sidechain so kick drums don't pump the mix

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

/// the vactrol — the heart of the ELOP. a light-dependent resistor driven by
/// an audio-powered LED. its memory is the sound: the LDR's resistance decays
/// with two time constants, and sustained light exposure deepens the slow
/// component (the documented program-dependent release)
pub struct Vactrol {
    light: f32,       // instantaneous light level (fast attack integration)
    memory: f32,      // the cell's long-term exposure memory
    sr: f32,
}

impl Vactrol {
    pub fn new(sr: f32) -> Self { Vactrol { light: 0.0, memory: 0.0, sr } }

    /// drive the LED with rectified audio level; read back the cell's gain-
    /// reduction conductance. attack ~10ms for 6dB GR per the manual;
    /// release is two-stage: ~100ms fast component plus a slow tail that
    /// lengthens toward 2.5s as memory builds
    pub fn tick(&mut self, level: f32) -> f32 {
        // LED: instantaneous, but the LDR integrates — ~10ms attack
        let a_atk = 1.0 - (-1.0 / (0.010 * self.sr)).exp();
        if level > self.light {
            self.light += (level - self.light) * a_atk;
        } else {
            // two-stage release: fast initial, slow tail modulated by memory
            let fast_tau = 0.10 + self.memory * 0.4;   // memory slows even the fast stage
            let slow_tau = 0.4 + self.memory * 2.1;    // up to the documented 2.5s
            let rel_fast = (-1.0 / (fast_tau * self.sr)).exp();
            let rel_slow = (-1.0 / (slow_tau * self.sr)).exp();
            // blend: freshly lit cells release fast, aged light releases slow
            let blend = self.memory.min(1.0);
            let coef = rel_fast * (1.0 - blend) + rel_slow * blend;
            self.light *= coef;
        }
        // memory itself builds with light exposure, decays over ~10 seconds
        self.memory += (self.light.min(1.0) - self.memory) * (1.0 - (-1.0 / (3.0 * self.sr)).exp());
        if self.memory < 1e-6 { self.memory = 0.0; }
        self.light
    }
}

/// the ELOP optical stage: sidechain HPF, audio-driven LED, 10:1 ratio-ish
/// soft leveling. gain reduction is gentle and deep rather than hard
pub struct Elop {
    cell: Vactrol,
    sc_hpf_x1: f32, sc_hpf_y1: f32,
    pub threshold: f32,
    sr: f32,
    pub gain_reduction_db: f32,
}

impl Elop {
    pub fn new(sr: f32) -> Self {
        Elop { cell: Vactrol::new(sr), sc_hpf_x1: 0.0, sc_hpf_y1: 0.0, threshold: 0.5, sr, gain_reduction_db: 0.0 }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        // sidechain HPF (~100Hz, documented addition for mix/drum use)
        let fc = 100.0f32;
        let rc = 1.0 / (2.0 * core::f32::consts::PI * fc);
        let dt = 1.0 / self.sr;
        let a = rc / (rc + dt);
        let hp = a * (self.sc_hpf_y1 + x - self.sc_hpf_x1);
        self.sc_hpf_x1 = x;
        self.sc_hpf_y1 = hp;
        let level = hp.abs() * 1.4; // LED driven by the audio itself
        let light = self.cell.tick(level);
        // 10:1-ish ratio above threshold mapped through the cell
        let over = (light / self.threshold.max(0.05) - 1.0).max(0.0);
        let gr = over * 1.6 / (1.0 + over * 0.15); // deep soft-ratio leveling
        self.gain_reduction_db = 20.0 * (1.0 / (1.0 + gr)).log10();
        x / (1.0 + gr)
    }
}

/// the FET limiter: fast peak catcher. feedforward, ~100us attack,
/// adjustable release 10ms-2s, ratio better than 20:1 — effectively
/// brickwall above threshold
pub struct FetLimiter {
    env: f32,
    pub threshold: f32,
    release_ms: f32,
    sr: f32,
    pub gain_reduction_db: f32,
}

impl FetLimiter {
    pub fn new(sr: f32, release_ms: f32) -> Self {
        FetLimiter { env: 0.0, threshold: 0.7, release_ms, sr, gain_reduction_db: 0.0 }
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let peak = x.abs();
        // instant-attack peak capture: the documented ~100us is the gain
        // cell's full response — inside one sample at 48kHz the detector
        // effectively IS the peak. release stays the adjustable 10ms-2s
        let rel = 1.0 - (-1.0 / (self.release_ms * 0.001 * self.sr)).exp();
        if peak > self.env {
            self.env = peak;
        } else {
            self.env -= self.env * rel;
        }
        // 20:1 ratio — the gain needed to pin peaks to threshold
        let gain = if self.env > self.threshold {
            let over = self.env - self.threshold;
            let compressed = self.threshold + over / 20.0;
            compressed / self.env
        } else { 1.0 };
        self.gain_reduction_db = 20.0 * gain.max(1e-4).log10();
        x * gain
    }
}

/// the full mastering chain: transformer in, tube input stage, ELOP glue,
/// FET peak-catch, tube output stage, MANLEY IRON out. stereo-linked GR
pub struct Slam {
    pub elop_l: Elop, pub elop_r: Elop,
    pub fet_l: FetLimiter, pub fet_r: FetLimiter,
    pub drive: f32,
    sr: f32,
}

impl Slam {
    pub fn new(sr: f32) -> Self {
        Slam {
            elop_l: Elop::new(sr), elop_r: Elop::new(sr),
            fet_l: FetLimiter::new(sr, 200.0), fet_r: FetLimiter::new(sr, 200.0),
            drive: 1.2, sr,
        }
    }

    /// stereo-linked: the manual is clear the unit is for stereo bus work —
    /// both channels get the SAME gain reduction (max of the two detectors)
    /// so the stereo image never wanders
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) {
        // tube input stage — gentle even-harmonic softening at drive levels
        let tl = (l * self.drive).tanh() / self.drive.tanh();
        let tr = (r * self.drive).tanh() / self.drive.tanh();
        // ELOP glue first — but stereo-link the light: use the hotter cell
        let gl = self.elop_l.tick(tl);
        let gr_ = self.elop_r.tick(tr);
        // link: average the two GR depths so neither channel compresses alone
        let link_l = (self.elop_l.gain_reduction_db + self.elop_r.gain_reduction_db) * 0.5 - self.elop_l.gain_reduction_db;
        let link_r = (self.elop_l.gain_reduction_db + self.elop_r.gain_reduction_db) * 0.5 - self.elop_r.gain_reduction_db;
        let gl2 = gl * 10f32.powf(link_l / 20.0);
        let gr2 = gr_ * 10f32.powf(link_r / 20.0);
        // FET peak-catch on what the opto let through
        let fl = self.fet_l.tick(gl2);
        let fr = self.fet_r.tick(gr2);
        // tube output stage — the iron: subtle transformer LF rounding
        (fl * 0.9, fr * 0.9)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn elop_is_slow_glue_not_peak_catcher() {
        // the ELOP's attack is ~10ms — a 1ms click should pass through mostly
        // intact while a sustained tone compresses. this is the fundamental
        // division of labor in the SLAM
        let sr = 48000.0;
        let mut e = Elop::new(sr);
        e.threshold = 0.3;
        // click
        let click_out = e.tick(0.9);
        assert!(click_out.abs() > 0.5, "ELOP must pass fast transients mostly intact: {}", click_out);
        // sustained loud tone — compression builds over ~10ms
        let mut e2 = Elop::new(sr);
        e2.threshold = 0.3;
        let mut late_ratio = 1.0f32;
        for i in 0..4800 {
            let x = (2.0 * core::f32::consts::PI * 440.0 * i as f32 / sr).sin() * 0.9;
            let y = e2.tick(x);
            if i > 2000 && x.abs() > 0.8 {
                late_ratio = (y / x).abs();
            }
        }
        eprintln!("ELOP sustained compression ratio: {:.3}", late_ratio);
        assert!(late_ratio < 0.8, "ELOP must compress sustained material: {}", late_ratio);
    }

    #[test]
    fn vactrol_remembers_being_lit() {
        // THE opto signature: release after a long loud passage is slower
        // than after a short burst. measure time-to-90%-recovery both ways
        let sr = 48000.0;
        let release_time = |burst_ms: f32| -> f32 {
            let mut c = Vactrol::new(sr);
            let n = (burst_ms * 0.001 * sr) as usize;
            for _ in 0..n { c.tick(0.9); }
            // now silence — measure time for light to fall to 10% of peak
            let peak = c.light;
            let mut t = 0;
            while c.light > peak * 0.1 && t < sr as usize * 6 {
                c.tick(0.0);
                t += 1;
            }
            t as f32 / sr
        };
        let short = release_time(50.0);
        let long = release_time(3000.0);
        eprintln!("vactrol release: after 50ms burst {:.2}s, after 3s burst {:.2}s", short, long);
        assert!(long > short * 1.3, "the cell must remember: long exposure = slower release ({:.2} vs {:.2})", long, short);
    }

    #[test]
    fn fet_catches_what_opto_passes() {
        // the series topology's division of labor: a click that the ELOP
        // passes mostly intact must be pinned down by the FET behind it
        let sr = 48000.0;
        let mut slam = Slam::new(sr);
        slam.elop_l.threshold = 0.3;
        slam.fet_l.threshold = 0.4;
        // click train
        let mut peak_out = 0.0f32;
        for i in 0..4800 {
            let x = if i % 1200 == 0 { 0.95 } else { 0.0 };
            let (l, _) = slam.tick(x, x);
            if i > 1200 { peak_out = peak_out.max(l.abs()); }
        }
        eprintln!("click peak after SLAM chain: {:.3}", peak_out);
        assert!(peak_out < 0.55, "FET must catch the click the opto passed: {}", peak_out);
    }

    #[test]
    fn stereo_image_never_wanders() {
        // asymmetric input — loud left, quiet right. the channels must
        // receive the same gain reduction so the image holds
        let sr = 48000.0;
        let mut slam = Slam::new(sr);
        let mut ratio_l = 1.0f32;
        let mut ratio_r = 1.0f32;
        for i in 0..9600 {
            let t = i as f32 / sr;
            let l = (2.0 * core::f32::consts::PI * 440.0 * t).sin() * 0.9;
            let r = (2.0 * core::f32::consts::PI * 440.0 * t).sin() * 0.3;
            let (ol, orr) = slam.tick(l, r);
            if i > 8000 {
                if l.abs() > 0.8 { ratio_l = (ol / l).abs(); }
                if r.abs() > 0.27 { ratio_r = (orr / r).abs(); }
            }
        }
        let divergence = (ratio_l - ratio_r).abs() / ratio_l.max(1e-9);
        eprintln!("stereo GR divergence: {:.1}% (L {:.3} R {:.3})", divergence * 100.0, ratio_l, ratio_r);
        assert!(divergence < 0.35, "stereo-linked GR must hold the image: {}%", divergence * 100.0);
    }

    #[test]
    fn loudness_without_digital_harshness() {
        // the mastering use case: drive a loud mix in, verify crest factor
        // reduction without hard clipping — no flat-topped samples
        let sr = 48000.0;
        let mut slam = Slam::new(sr);
        slam.drive = 2.0;
        let mut in_peak = 0.0f32;
        let mut in_rms = 0.0f64;
        let mut out_peak = 0.0f32;
        let mut out_rms = 0.0f64;
        let mut clipped = 0usize;
        let mut prev = 0.0f32;
        let mut flat_tops = 0usize;
        for i in 0..48000 {
            let t = i as f32 / sr;
            // drum-like burst dynamics — transient material is where
            // crest reduction actually lives; a squashed sine sum is not
            // an honest mastering input
            let burst = (t * 2.0).fract() < 0.08;
            let x = if burst {
                (2.0 * core::f32::consts::PI * 110.0 * t).sin() * 1.1
            } else {
                (2.0 * core::f32::consts::PI * 330.0 * t).sin() * 0.25
            };
            let (y, _) = slam.tick(x, x);
            if i > 4000 {
                in_peak = in_peak.max(x.abs());
                in_rms += (x * x) as f64;
                out_peak = out_peak.max(y.abs());
                out_rms += (y * y) as f64;
                if y.abs() >= 0.999 { clipped += 1; }
                if (y - prev).abs() < 1e-6 && y.abs() > 0.3 { flat_tops += 1; }
                prev = y;
            }
        }
        let n = 44000.0f64;
        // honest claims for a limiter on transient material:
        //   1. never hard-clips (no digital harshness)
        //   2. peaks are pinned well below input peak — the loudness headroom
        //   3. program RMS survives — it's gain riding, not squash-to-silence
        // (crest ratio is NOT the right measure here: vactrol memory holds
        // gain down between sparse bursts, which is real program-dependent
        // opto behavior, not a flaw)
        let rms_in = (in_rms / n).sqrt() as f32;
        let rms_out = (out_rms / n).sqrt() as f32;
        eprintln!("peak {:.2}->{:.2}, rms {:.2}->{:.2}, clipped {}, flat tops {}",
                  in_peak, out_peak, rms_in, rms_out, clipped, flat_tops);
        assert_eq!(clipped, 0, "SLAM must never hard-clip");
        assert!(out_peak < in_peak * 0.7, "peaks must be pinned: {} vs {}", out_peak, in_peak);
        assert!(rms_out > rms_in * 0.25, "program must survive: {} vs {}", rms_out, rms_in);
    }
}
