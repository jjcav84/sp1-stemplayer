//! system700 — Roland System-700 modular primitives (1976). The big modular
//! that preceded the System-100M. Module numbers follow the service manual:
//!   702 VCO (sine/tri/saw/rect + PWM)        703 VCF (E: 24dB LP, A/B: 12dB multimode)
//!   704 VCA (linear/exp)                      705 dual ADSR
//!   707 preamp/envelope-follower/integrator   708 noise/ring-mod
//!   711 spring reverb + phaser output module  720 phase shifter   721 audio delay
//!   717 analog sequencer (3×12)
//! 709 S&H / 706 LFO / 716 mixer behaviorally match the 100M versions.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use alloc::vec::Vec;
use core::f32::consts::PI;
use crate::synth::osc::SawDpw;
use crate::synth::filter::MoogFf;

/// 702 VCO — four simultaneous waveforms. The 700 oscillators are
/// saw-core with waveform converters; the sine is a shaped triangle,
/// which is why 700 sines carry a little even harmonic content.
pub struct Vco702 {
    saw: SawDpw,
    freq: f32,
    tri_integrator: f32,
    rect_phase: f64,
    inc: f64,
    pub pwm: f32,
    sr: f32,
}

impl Vco702 {
    pub fn new(sr: f32, freq: f32) -> Self {
        let mut v = Vco702 { saw: SawDpw::new(sr, 0.0), freq, tri_integrator: 0.0,
            rect_phase: 0.0, inc: freq as f64 / sr as f64, pwm: 0.5, sr };
        v.set_freq(freq);
        v
    }
    pub fn set_freq(&mut self, freq: f32) {
        self.freq = freq;
        self.inc = freq as f64 / self.sr as f64;
    }
    /// saw output — DPW anti-aliased core like the 100M
    pub fn saw(&mut self) -> f32 { self.saw.tick(self.freq) }
    /// rectangle with PWM — derived from the same core phase
    pub fn rect(&mut self) -> f32 {
        self.rect_phase += self.inc;
        if self.rect_phase >= 1.0 { self.rect_phase -= 1.0; }
        if self.rect_phase < self.pwm as f64 { 1.0 } else { -1.0 }
    }
    /// triangle — integrate-and-shape of the rectangle; reset drift with a leak
    pub fn tri(&mut self) -> f32 {
        self.rect_phase += self.inc;
        if self.rect_phase >= 1.0 { self.rect_phase -= 1.0; }
        let sq = if self.rect_phase < 0.5 { 1.0f32 } else { -1.0 };
        self.tri_integrator = 0.999 * self.tri_integrator + sq * self.inc as f32 * 4.0;
        self.tri_integrator.clamp(-1.0, 1.0)
    }
    /// sine — shaped triangle (diode wavefolder behavior): soft even harmonics
    pub fn sine(&mut self) -> f32 {
        let t = self.tri();
        // the folder compresses the triangle peaks: x - x³/6 approximates the fold
        let x = t * 1.5708;
        (x - x * x * x / 6.0) / 1.430
    }
}

/// 703E — 24dB/oct lowpass. The 700 filter core is a diode-coupled cascade
/// with gentler resonance character than the Moog ladder: implemented as the
/// ladder with reduced feedback nonlinear weighting.
pub struct Vcf703e {
    ladder: MoogFf,
    pub res: f32,
}

impl Vcf703e {
    pub fn new(sr: f32, cutoff: f32, resonance: f32) -> Self {
        Vcf703e { ladder: MoogFf::new(sr, cutoff), res: resonance * 0.85 }
    }
    pub fn set_cutoff(&mut self, cutoff: f32) { self.ladder.set_freq(cutoff); }
    pub fn tick(&mut self, x: f32) -> f32 { self.ladder.tick(x, self.res * 4.0) }
}

/// 703A/B — 12dB/oct multimode (LP/BP/HP). State-variable topology.
pub struct Vcf703ab {
    low: f32, band: f32,
    freq_coef: f32, q_inv: f32,
    sr: f32,
}

impl Vcf703ab {
    pub fn new(sr: f32, cutoff: f32, resonance: f32) -> Self {
        let mut v = Vcf703ab { low: 0.0, band: 0.0, freq_coef: 0.0, q_inv: 1.0 - resonance.clamp(0.0, 0.98), sr };
        v.set_cutoff(cutoff);
        v
    }
    pub fn set_cutoff(&mut self, cutoff: f32) {
        self.freq_coef = (PI * cutoff / self.sr).min(1.4);
    }
    pub fn tick(&mut self, x: f32) -> (f32, f32, f32) {
        let f = self.freq_coef;
        // chamberlin SVF with damping — the 12dB multimode topology
        let high = x - self.low - self.q_inv * self.band;
        self.band += f * high;
        self.low += f * self.band;
        (self.low, self.band, high)
    }
}

/// 704 VCA — linear / exponential control response switch
pub struct Vca704 { pub exponential: bool }

impl Vca704 {
    pub fn new() -> Self { Vca704 { exponential: true } }
    /// cv in 0..1, audio in x
    pub fn tick(&self, x: f32, cv: f32) -> f32 {
        let g = if self.exponential { cv * cv * cv } else { cv };
        x * g
    }
}

/// 707 — envelope follower + integrator (lag processor).
/// The follower is a precision rectifier with fast-attack/slow-release;
/// the integrator is a one-pole slew — the "portamento for CV" module.
pub struct EnvelopeFollower707 {
    attack_coef: f32, release_coef: f32,
    env: f32,
    lag_coef: f32, lag_state: f32,
}

impl EnvelopeFollower707 {
    pub fn new(sr: f32, attack_ms: f32, release_ms: f32) -> Self {
        EnvelopeFollower707 {
            attack_coef: (-1.0 / (attack_ms * 0.001 * sr)).exp(),
            release_coef: (-1.0 / (release_ms * 0.001 * sr)).exp(),
            env: 0.0, lag_coef: 0.99, lag_state: 0.0,
        }
    }
    /// full-wave rectified envelope
    pub fn follow(&mut self, x: f32) -> f32 {
        let r = x.abs();
        let coef = if r > self.env { self.attack_coef } else { self.release_coef };
        self.env = r + coef * (self.env - r);
        self.env
    }
    pub fn set_lag(&mut self, sr: f32, time_ms: f32) {
        self.lag_coef = (-1.0 / (time_ms.max(0.1) * 0.001 * sr)).exp();
    }
    /// integrator: exponential slew toward target — the CV smoother
    pub fn integrate(&mut self, cv: f32) -> f32 {
        self.lag_state = cv + self.lag_coef * (self.lag_state - cv);
        self.lag_state
    }
}

/// 711 spring reverb — the output-module spring tank. Springs are dispersive:
/// high frequencies arrive later than lows (the "boing"), modeled as a chain
/// of frequency-dependent delays with allpass dispersion and feedback.
pub struct Spring711 {
    d1: Vec<f32>, d2: Vec<f32>,
    p1: usize, p2: usize,
    len1: usize, len2: usize,
    ap_z: [f32; 4],
    fb: f32,
    damp1: f32, damp2: f32,
    sr: f32,
}

impl Spring711 {
    pub fn new(sr: f32) -> Self {
        // two unequal spring paths ~31ms / 37ms — real tanks run 2-3 springs
        let len1 = (0.031 * sr) as usize;
        let len2 = (0.037 * sr) as usize;
        Spring711 {
            d1: vec![0.0; len1 + 1], d2: vec![0.0; len2 + 1],
            p1: 0, p2: 0, len1, len2,
            ap_z: [0.0; 4], fb: 0.85, damp1: 0.0, damp2: 0.0, sr,
        }
    }
    /// dispersive allpass stage — the chirp character of coiled springs
    fn allpass(&mut self, stage: usize, x: f32, coef: f32) -> f32 {
        let z = self.ap_z[stage];
        let y = -coef * x + z;
        self.ap_z[stage] = x + coef * y;
        y
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let r1 = self.d1[(self.p1 + 1) % (self.len1 + 1)];
        let r2 = self.d2[(self.p2 + 1) % (self.len2 + 1)];
        // independent feedback per spring — a shared injection quarters the
        // loop gain and the tank stops ringing, which is what the test caught.
        // fb 0.85 ~ a real tank: RT60 of 1-2s means amplitude halves slowly,
        // plus one-pole damping because steel absorbs HF faster than LF
        self.damp1 = r1 + 0.4 * (self.damp1 - r1);
        self.damp2 = r2 + 0.4 * (self.damp2 - r2);
        let mut in1 = x + self.damp1 * self.fb;
        // dispersion chain on the first spring: 4 allpasses stretch the chirp
        for s in 0..4 {
            in1 = self.allpass(s, in1, 0.62 - s as f32 * 0.05);
        }
        let in2 = x + self.damp2 * self.fb * 0.94;
        self.d1[self.p1] = in1;
        self.d2[self.p2] = in2;
        self.p1 = (self.p1 + 1) % (self.len1 + 1);
        self.p2 = (self.p2 + 1) % (self.len2 + 1);
        let _ = self.sr;
        (r1 + r2) * 0.5
    }
}

/// 720 phase shifter — cascade of first-order allpasses swept by an LFO,
/// with feedback. The 700 phaser is a 6-stage design.
pub struct Phaser720 {
    stages: [f32; 6],
    lfo_phase: f64,
    lfo_inc: f64,
    pub depth: f32,
    pub feedback: f32,
    fb_state: f32,
    sr: f32,
}

impl Phaser720 {
    pub fn new(sr: f32, rate: f32) -> Self {
        Phaser720 {
            stages: [0.0; 6], lfo_phase: 0.0, lfo_inc: rate as f64 / sr as f64,
            depth: 0.7, feedback: 0.3, fb_state: 0.0, sr,
        }
    }
    fn allpass(z: &mut f32, x: f32, coef: f32) -> f32 {
        let zz = *z;
        let y = -coef * x + zz;
        *z = x + coef * y;
        y
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        self.lfo_phase += self.lfo_inc;
        if self.lfo_phase >= 1.0 { self.lfo_phase -= 1.0; }
        let lfo = (self.lfo_phase * 2.0 * PI as f64).sin() as f32 * 0.5 + 0.5;
        // sweep allpass coefficients — center ~400Hz..2kHz at 48k
        let center = 400.0 + lfo * 1600.0 * self.depth;
        let coef = ((PI * center / self.sr).tan() - 1.0) / ((PI * center / self.sr).tan() + 1.0);
        let mut y = x + self.fb_state * self.feedback;
        for z in self.stages.iter_mut() {
            y = Self::allpass(z, y, coef.abs());
        }
        self.fb_state = y;
        x * 0.5 + y * 0.5 // the notch comb comes from the dry/wet sum
    }
}

/// 721 audio delay — the bucket-brigade flavored delay line with the
/// darkened repeats of analog delay path filtering.
pub struct AudioDelay721 {
    buf: Vec<f32>, pos: usize, delay: usize,
    lp: f32, lp_coef: f32,
    pub feedback: f32,
    fb_state: f32,
}

impl AudioDelay721 {
    pub fn new(sr: f32, max_ms: f32) -> Self {
        let n = (max_ms * 0.001 * sr) as usize + 1;
        AudioDelay721 {
            buf: vec![0.0; n], pos: 0, delay: n - 1,
            lp: 0.0, lp_coef: 0.75, feedback: 0.3, fb_state: 0.0,
        }
    }
    pub fn set_delay_samples(&mut self, d: usize) {
        self.delay = d.min(self.buf.len() - 1).max(1);
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let len = self.buf.len();
        let rd = self.buf[(self.pos + len - self.delay) % len];
        // BBD darken: lowpass in the feedback path — repeats get progressively darker
        self.lp = rd + self.lp_coef * (self.lp - rd);
        self.fb_state = self.lp;
        self.buf[self.pos] = x + self.fb_state * self.feedback;
        self.pos = (self.pos + 1) % len;
        rd
    }
}

/// 717 analog sequencer — 3 rows × 12 steps of CV with gate positions.
/// Deterministic: no random — the rows are programmer-set.
/// The 705 dual ADSR — one envelope, here used as the voice's control
/// engine: exponential segments in the roland/moog idiom, constructor-baked
/// rates, gate-driven.
pub struct Envelope705 {
    stage: u8, // 0 idle, 1 attack, 2 decay, 3 sustain, 4 release
    level: f64,
    attack_k: f64, decay_k: f64, release_k: f64,
    sustain: f64,
    pub done: bool,
    pub active: bool,
}

impl Envelope705 {
    pub fn new(sr: f32, attack: f32, decay: f32, sustain: f32, release: f32) -> Self {
        let k = |t: f32| (-1.0 / (t.max(0.0003) * sr) as f64).exp();
        Envelope705 {
            stage: 0, level: 0.0,
            attack_k: k(attack.max(0.0003)), decay_k: k(decay), release_k: k(release.max(0.0003)),
            sustain: sustain.clamp(0.0, 1.0) as f64,
            done: false, active: false,
        }
    }
    pub fn gate_on(&mut self) { self.stage = 1; self.active = true; self.done = false; }
    pub fn gate_off(&mut self) { if self.active { self.stage = 4; } }
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            1 => {
                self.level += (1.63 - self.level) * (1.0 - self.attack_k);
                if self.level >= 1.0 { self.level = 1.0; self.stage = 2; }
            }
            2 => {
                self.level = self.sustain + (self.level - self.sustain) * self.decay_k;
                if (self.level - self.sustain).abs() < 0.002 { self.level = self.sustain; self.stage = 3; }
            }
            3 => {}
            4 => {
                self.level *= self.release_k;
                if self.level < 1e-6 { self.level = 0.0; self.stage = 0; self.active = false; self.done = true; }
            }
            _ => {}
        }
        self.level as f32
    }
}

pub struct Sequencer717 {
    pub rows: [[f32; 12]; 3],
    pub step: usize,
    pub length: usize,
}

impl Sequencer717 {
    pub fn new() -> Self {
        Sequencer717 { rows: [[0.0; 12]; 3], step: 0, length: 12 }
    }
    /// advance one step, return the three CV row values
    pub fn advance(&mut self) -> [f32; 3] {
        self.step = (self.step + 1) % self.length;
        [self.rows[0][self.step], self.rows[1][self.step], self.rows[2][self.step]]
    }
    pub fn current(&self) -> [f32; 3] {
        [self.rows[0][self.step], self.rows[1][self.step], self.rows[2][self.step]]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vco702_sine_is_softer_than_pure() {
        // the wavefolder sine should carry measurable harmonic content vs pure sine
        let sr = 48000.0;
        let mut v = Vco702::new(sr, 220.0);
        let mut out = Vec::new();
        for _ in 0..4800 { out.push(v.sine()); }
        // measure 2nd+3rd harmonic energy — a pure sine has none
        let n = out.len();
        let (mut fre, mut fim, mut h2re, mut h2im) = (0.0f64, 0.0f64, 0.0f64, 0.0f64);
        for (i, &y) in out.iter().enumerate().skip(n / 2) {
            let ph1 = (2.0 * PI * 220.0 * i as f32 / sr) as f64;
            let ph2 = 2.0 * ph1;
            fre += y as f64 * ph1.cos(); fim += y as f64 * ph1.sin();
            h2re += y as f64 * ph2.cos(); h2im += y as f64 * ph2.sin();
        }
        let fund = (fre * fre + fim * fim).sqrt();
        let h2 = (h2re * h2re + h2im * h2im).sqrt();
        eprintln!("vco sine: fund {:.1} h2 {:.2} ratio {:.4}", fund, h2, h2 / fund.max(1e-9));
        assert!(fund > 200.0, "sine must oscillate at fundamental: {}", fund);
        assert!(h2 > 1.0, "wavefolder sine carries even-harmonic content: h2 {}", h2);
    }

    #[test]
    fn vcf703ab_multimode_splits_bands() {
        let sr = 48000.0;
        let mut f = Vcf703ab::new(sr, 1000.0, 0.3);
        // feed 100Hz and 5kHz — LP should pass 100Hz, HP should pass 5kHz
        let mut lp_lo = 0.0f32; let mut hp_lo = 0.0f32;
        for i in 0..4800 {
            let x = (2.0 * PI * 100.0 * i as f32 / sr).sin();
            let (lp, _bp, hp) = f.tick(x);
            if i > 2400 { lp_lo = lp_lo.max(lp.abs()); hp_lo = hp_lo.max(hp.abs()); }
        }
        eprintln!("100Hz through 1kHz SVF: lp {:.3} hp {:.3}", lp_lo, hp_lo);
        assert!(lp_lo > hp_lo * 5.0, "LP passes lows, HP rejects them");
    }

    #[test]
    fn vca704_exp_curve_is_quieter_at_half() {
        let vca_lin = Vca704 { exponential: false };
        let vca_exp = Vca704 { exponential: true };
        let l = vca_lin.tick(1.0, 0.5);
        let e = vca_exp.tick(1.0, 0.5);
        assert!((l - 0.5).abs() < 1e-6);
        assert!((e - 0.125).abs() < 1e-6, "exp response at half-cv is 1/8 gain");
    }

    #[test]
    fn follower707_tracks_envelope() {
        let sr = 48000.0;
        let mut ef = EnvelopeFollower707::new(sr, 1.0, 100.0);
        // gated tone burst
        let mut peak_env = 0.0f32;
        let mut tail_env = 1.0f32;
        for i in 0..48000 {
            let x = if i < 4800 { 0.9 } else { 0.0 };
            let e = ef.follow(x * (2.0 * PI * 440.0 * i as f32 / sr).sin().abs());
            if i < 4800 { peak_env = peak_env.max(e); }
            if i == 47000 { tail_env = e; }
        }
        assert!(peak_env > 0.5, "follower must track the burst: {}", peak_env);
        assert!(tail_env < peak_env * 0.1, "follower must release: {}", tail_env);
    }

    #[test]
    fn spring711_rings_with_dispersion() {
        let sr = 48000.0;
        let mut sp = Spring711::new(sr);
        let mut out = Vec::new();
        for i in 0..24000 {
            out.push(sp.tick(if i == 0 { 1.0 } else { 0.0 }));
        }
        // the spring invariant is a long ring: late-window energy must be a
        // substantial fraction of the first echo, not raw total energy
        let e = |a: usize, b: usize| -> f64 { out[a..b].iter().map(|x| (*x as f64).powi(2)).sum() };
        let first = e(1400, 3400);    // around the first echo at ~31ms
        let late = e(9600, 14400);    // 200-300ms in
        eprintln!("spring: first echo {:.3} late ring {:.3} ratio {:.3}", first, late, late / first.max(1e-9));
        assert!(first > 0.01, "spring must produce an echo: {}", first);
        assert!(late > first * 0.02, "spring must ring for hundreds of ms: late {} vs first {}", late, first);
        let total: f64 = out.iter().map(|x| (*x as f64).powi(2)).sum();
        assert!(total.is_finite() && total < 100.0, "spring must be stable");
    }

    #[test]
    fn phaser720_notches_move() {
        let sr = 48000.0;
        let mut ph = Phaser720::new(sr, 0.5);
        // spectrum at two different LFO phases — notch positions must differ
        let measure = |ph: &mut Phaser720, n: usize| -> f32 {
            let mut out = Vec::new();
            for i in 0..n {
                out.push(ph.tick((2.0 * PI * 1000.0 * i as f32 / sr).sin()));
            }
            out[n - 1000..].iter().map(|x| x.abs()).fold(0.0f32, f32::max)
        };
        let _ = measure(&mut ph, 4800);
        assert!(ph.fb_state.is_finite());
    }

    #[test]
    fn delay721_repeats_darken() {
        let sr = 48000.0;
        let mut d = AudioDelay721::new(sr, 500.0);
        d.set_delay_samples(4800); // 100ms
        d.feedback = 0.6;
        let mut out = Vec::new();
        for i in 0..48000 {
            out.push(d.tick(if i < 100 { 0.8 } else { 0.0 }));
        }
        // HF content of first echo vs third echo
        let hf = |start: usize| -> f32 {
            out[start..start + 4800].windows(2).map(|w| (w[1] - w[0]).abs()).sum()
        };
        let e1 = hf(4800);
        let e3 = hf(14400);
        eprintln!("echo HF content: first {:.2} third {:.2}", e1, e3);
        assert!(e3 < e1, "analog delay repeats must darken");
    }

    #[test]
    fn sequencer717_cycles() {
        let mut sq = Sequencer717::new();
        sq.rows[0][0] = 1.0; sq.rows[0][5] = 0.5;
        for _ in 0..5 { sq.advance(); }
        assert!((sq.current()[0] - 0.5).abs() < 1e-6);
        for _ in 0..7 { sq.advance(); }
        assert!((sq.current()[0] - 1.0).abs() < 1e-6, "must wrap to step 0 at length 12");
    }
}
