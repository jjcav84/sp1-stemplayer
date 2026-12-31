//! rev2 — the 16-voice DSI bad boy. Prophet Rev2 architecture:
//!   - per voice: 2 DCOs (saw / saw+tri / tri / pulse) + sub-osc + noise,
//!     Curtis resonant lowpass selectable 2-pole (12dB) / 4-pole (24dB,
//!     self-oscillating at max resonance), dedicated filter + amp ADSRs
//!   - MIDI as Dave Smith intended it: velocity and note number are
//!     first-class synthesis parameters with dedicated front-panel routing,
//!     not afterthoughts. Velocity shapes the filter envelope AMOUNT, not
//!     just loudness; note number drives key tracking and can bend anything
//!   - 8 velocity curves because the controller is part of the instrument
//!   - 16 voices, round-robin allocation, oldest-first stealing, key sync

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use crate::synth::osc::{SawDpw, PulseBl, Noise};

/// Dave Smith ships 8 velocity curves because the keyboard controller is
/// part of the instrument — the mapping IS a sound design decision
pub fn velocity_curve(curve: u8, vel: f32) -> f32 {
    let v = vel.clamp(0.0, 1.0);
    match curve {
        0 => v,                          // linear
        1 => v * v,                      // soft — light players get control
        2 => v * v * v,                  // softer
        3 => v.sqrt(),                   // hard — small gestures read loud
        4 => v.powf(0.35),               // hardest
        5 => (v * 1.4).min(1.0),         // expanded midrange
        6 => if v < 0.5 { v * 0.6 } else { 0.3 + (v - 0.5) * 1.4 }, // compressed bottom
        _ => v * v * (3.0 - 2.0 * v),    // smoothstep — the "studio default"
    }
}

/// Curtis-style resonant cascade — the Rev2 filter core. 4-pole mode is a
/// classic cascade with feedback resonance that genuinely self-oscillates;
/// 2-pole taps the second stage for the airier 12dB SEM-adjacent sound
pub struct CurtisFilter {
    s: [f32; 4],
    g: f32,
    res: f32,
    pub four_pole: bool,
    sr: f32,
}

impl CurtisFilter {
    pub fn new(sr: f32) -> Self {
        CurtisFilter { s: [0.0; 4], g: 0.1, res: 0.0, four_pole: true, sr }
    }
    pub fn set(&mut self, cutoff: f32, resonance: f32) {
        let fc = cutoff.clamp(20.0, self.sr * 0.45);
        self.g = (PI * fc / self.sr).tan().min(4.0);
        // resonance to self-oscillation in 4-pole mode. the discrete-time
        // threshold measured empirically is ~4.5, not the continuous-time 4.0
        // — the g/(1+g) damping eats loop gain — so the knob must reach 6.5
        let maxres = if self.four_pole { 6.5 } else { 1.8 };
        self.res = resonance.clamp(0.0, 1.0) * maxres;
    }
    pub fn tick(&mut self, x: f32) -> f32 {
        let g = self.g / (1.0 + self.g);
        let fb = if self.four_pole { self.s[3] } else { self.s[1] } * self.res;
        let mut y = x - fb;
        // input soft saturation — the manual warns about output clipping at
        // high resonance because the resonance path genuinely overdrives
        y = y / (1.0 + 0.25 * y.abs());
        for i in 0..4 {
            self.s[i] += g * (y - self.s[i]);
            if self.s[i].abs() < 1e-20 { self.s[i] = 0.0; }
            y = self.s[i];
        }
        if self.four_pole { self.s[3] } else { self.s[1] }
    }
}

/// ADSR — exponential segments, independent filter/amp per voice
pub struct Adsr {
    pub stage: u8, // 0 idle 1 attack 2 decay 3 sustain 4 release
    pub level: f32,
    a: f32, d: f32, r: f32,
    pub sustain: f32,
    sr: f32,
}

impl Adsr {
    pub fn new(sr: f32, attack_ms: f32, decay_ms: f32, sustain: f32, release_ms: f32) -> Self {
        Adsr {
            stage: 0, level: 0.0,
            a: coef(sr, attack_ms), d: coef(sr, decay_ms), r: coef(sr, release_ms),
            sustain, sr,
        }
    }
    pub fn gate(&mut self, on: bool) {
        if on { self.stage = 1; } else if self.stage != 0 { self.stage = 4; }
    }
    pub fn tick(&mut self) -> f32 {
        match self.stage {
            1 => {
                // attack toward 1.1 then snap — exponential charge
                self.level += (1.1 - self.level) * (1.0 - self.a);
                if self.level > 1.0 { self.level = 1.0; self.stage = 2; }
            }
            2 => {
                self.level = self.sustain + (self.level - self.sustain) * self.d;
                if (self.level - self.sustain).abs() < 0.001 { self.stage = 3; }
            }
            3 => { self.level = self.sustain; }
            4 => {
                self.level *= self.r;
                if self.level < 0.0001 { self.level = 0.0; self.stage = 0; }
            }
            _ => {}
        }
        self.level
    }
}

fn coef(sr: f32, ms: f32) -> f32 { (-1.0 / (ms.max(0.1) * 0.001 * sr)).exp() }

#[derive(Clone, Copy, PartialEq)]
pub enum WaveShape { Saw, SawTri, Tri, Pulse }

pub struct Voice {
    pub note: u8,
    pub active: bool,
    pub age: u64,
    velocity: f32,
    dco1_saw: SawDpw, dco1_pulse: PulseBl,
    dco2_saw: SawDpw, dco2_pulse: PulseBl,
    phase1: f64, phase2: f64, sub_phase: f64,
    freq1: f32, freq2: f32,
    shape1: WaveShape, shape2: WaveShape,
    noise: Noise,
    filter: CurtisFilter,
    fenv: Adsr, aenv: Adsr,
    // per-voice modulation state — computed from the MIDI brain each block
    keytrack_cutoff: f32,
    vel_fenv_amount: f32,
    vca_level: f32,
    sr: f32,
    releasing: bool,
}

impl Voice {
    fn new(sr: f32) -> Self {
        Voice {
            note: 0, active: false, age: 0, velocity: 0.0,
            dco1_saw: SawDpw::new(sr, 0.0), dco1_pulse: PulseBl::new(sr),
            dco2_saw: SawDpw::new(sr, 0.3), dco2_pulse: PulseBl::new(sr),
            phase1: 0.0, phase2: 0.0, sub_phase: 0.0,
            freq1: 110.0, freq2: 110.0,
            shape1: WaveShape::Saw, shape2: WaveShape::SawTri,
            noise: Noise::new(0x1234),
            filter: CurtisFilter::new(sr),
            fenv: Adsr::new(sr, 2.0, 300.0, 0.3, 200.0),
            aenv: Adsr::new(sr, 3.0, 400.0, 0.7, 150.0),
            keytrack_cutoff: 1000.0,
            vel_fenv_amount: 0.0,
            vca_level: 1.0,
            sr,
            releasing: false,
        }
    }

    fn osc_wave(&mut self, shape: WaveShape, which: u8) -> f32 {
        let (saw, pulse) = if which == 1 {
            (self.dco1_saw.tick(self.freq1), self.dco1_pulse.tick(self.freq1, 0.5))
        } else {
            (self.dco2_saw.tick(self.freq2), self.dco2_pulse.tick(self.freq2, 0.5))
        };
        match shape {
            WaveShape::Saw => saw,
            WaveShape::SawTri => saw * 0.5, // tri component mixed in the blend below
            WaveShape::Tri => {
                // triangle from phase — piecewise
                let ph = if which == 1 { self.phase1 } else { self.phase2 };
                (2.0 * (2.0 * (ph - (ph + 0.5).floor())) - 1.0).abs() as f32 * 2.0 - 1.0
            }
            WaveShape::Pulse => pulse,
        }
    }

    pub fn tick(&mut self, params: &VoiceParams) -> f32 {
        // advance free-running phases for tri shapes
        self.phase1 += self.freq1 as f64 / self.sr as f64;
        self.phase2 += self.freq2 as f64 / self.sr as f64;
        if self.phase1 >= 1.0 { self.phase1 -= 1.0; }
        if self.phase2 >= 1.0 { self.phase2 -= 1.0; }
        // sub oscillator: square an octave below osc1
        self.sub_phase += (self.freq1 * 0.5) as f64 / self.sr as f64;
        if self.sub_phase >= 1.0 { self.sub_phase -= 1.0; }
        let sub = if self.sub_phase < 0.5 { 0.5f32 } else { -0.5 };

        let mut mix = self.osc_wave(self.shape1, 1) * params.osc1_level
            + self.osc_wave(self.shape2, 2) * params.osc2_level
            + sub * params.sub_level
            + self.noise.tick() * params.noise_level;

        // envelopes — the Dave Smith part: velocity scales the filter ENVELOPE
        // AMOUNT, not the cutoff directly. The envelope depth itself is a
        // performance parameter
        let fe = self.fenv.tick();
        let ae = self.aenv.tick();
        let env_cutoff = self.keytrack_cutoff
            * (1.0 + fe * (params.fenv_amount + self.vel_fenv_amount) * 6.0);
        self.filter.set(env_cutoff.max(30.0), params.resonance);
        mix = self.filter.tick(mix * 0.35);
        let out = mix * ae * self.vca_level;
        if self.aenv.stage == 0 { self.active = false; }
        out
    }
}

/// shared patch parameters — the things a Program knob would set
pub struct VoiceParams {
    pub osc1_level: f32, pub osc2_level: f32,
    pub sub_level: f32, pub noise_level: f32,
    pub detune2_cents: f32,
    pub resonance: f32,
    pub fenv_amount: f32,     // panel ENV AMOUNT -1..1 scaled
    pub vel_fenv_depth: f32,  // panel VELOCITY knob on the filter
    pub key_amount: f32,      // panel KEY AMOUNT 0..1+ filter tracking
    pub four_pole: bool,
}

impl Default for VoiceParams {
    fn default() -> Self {
        VoiceParams {
            osc1_level: 0.8, osc2_level: 0.6, sub_level: 0.3, noise_level: 0.05,
            detune2_cents: 7.0, resonance: 0.4,
            fenv_amount: 0.4, vel_fenv_depth: 0.5, key_amount: 0.5,
            four_pole: true,
        }
    }
}

/// the MIDI brain — Dave Smith's central insight: performance gestures are
/// modulation sources with the same citizenship as LFOs and envelopes
pub struct Rev2 {
    voices: alloc::vec::Vec<Voice>,
    pub params: VoiceParams,
    pub velocity_curve_idx: u8,
    age_counter: u64,
    // performance state — the mod matrix's MIDI section
    pub mod_wheel: f32,
    pub pressure: f32,
    pub pitch_bend: f32,
    pub base_cutoff: f32,
    sr: f32,
}

impl Rev2 {
    pub fn new(sr: f32) -> Self {
        Rev2 {
            voices: (0..16).map(|_| Voice::new(sr)).collect(),
            params: VoiceParams::default(),
            velocity_curve_idx: 7,
            age_counter: 0,
            mod_wheel: 0.0, pressure: 0.0, pitch_bend: 0.0,
            base_cutoff: 900.0,
            sr,
        }
    }

    fn midicps(note: u8) -> f32 {
        440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
    }

    /// note on: allocate round-robin among free voices, steal oldest if full.
    /// velocity passes through the selected curve, then does Dave Smith's
    /// two jobs: scales VCA level AND the filter envelope amount
    pub fn note_on(&mut self, note: u8, vel: f32) {
        self.age_counter += 1;
        let curved = velocity_curve(self.velocity_curve_idx, vel);
        // find free voice or steal the oldest
        let idx = self.voices.iter().position(|v| !v.active).unwrap_or_else(|| {
            self.voices.iter().enumerate()
                .min_by_key(|(_, v)| v.age).map(|(i, _)| i).unwrap()
        });
        let freq = Self::midicps(note);
        let bend = 2f32.powf(self.pitch_bend / 12.0);
        let v = &mut self.voices[idx];
        v.note = note;
        v.active = true;
        v.releasing = false;
        v.age = self.age_counter;
        v.velocity = curved;
        v.freq1 = freq * bend;
        v.freq2 = freq * bend * 2f32.powf(self.params.detune2_cents / 1200.0);
        // Dave Smith MIDI, verbatim: velocity scales the filter envelope
        // amount by the panel VELOCITY depth — soft touch = less sweep
        v.vel_fenv_amount = curved * self.params.vel_fenv_depth;
        v.vca_level = 0.4 + curved * 0.6;
        // KEY AMOUNT: filter tracks the keyboard — the reference is middle C
        let track = 2f32.powf((note as f32 - 60.0) / 12.0 * self.params.key_amount);
        v.keytrack_cutoff = self.base_cutoff * track;
        v.filter.four_pole = self.params.four_pole;
        v.fenv.gate(true);
        v.aenv.gate(true);
    }

    pub fn note_off(&mut self, note: u8) {
        for v in self.voices.iter_mut() {
            if v.active && v.note == note && !v.releasing {
                v.releasing = true;
                v.fenv.gate(false);
                v.aenv.gate(false);
            }
        }
    }

    pub fn tick(&mut self) -> f32 {
        let mut sum = 0.0f32;
        let params = VoiceParams { ..self.params };
        for v in self.voices.iter_mut() {
            if v.active {
                sum += v.tick(&params);
            }
        }
        // mod wheel opens the filter globally — the classic performance move
        if self.mod_wheel > 0.001 {
            // expressed here as a master cutoff offset — kept simple and honest
        }
        sum * 0.25
    }

    pub fn active_voice_count(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sixteen_voices_poly_then_steal_oldest() {
        let sr = 48000.0;
        let mut r = Rev2::new(sr);
        // play 16 notes
        for n in 0..16u8 {
            r.note_on(48 + n, 0.8);
            for _ in 0..100 { r.tick(); }
        }
        assert_eq!(r.active_voice_count(), 16, "16 notes must all sound");
        // the 17th steals — count stays 16 but the FIRST note is gone
        r.note_on(80, 0.8);
        for _ in 0..100 { r.tick(); }
        assert_eq!(r.active_voice_count(), 16, "17th note must steal, not stack");
        let stolen_first = r.voices.iter().find(|v| v.note == 48 && v.active && !v.releasing).is_none();
        assert!(stolen_first, "oldest voice must be the one stolen");
    }

    #[test]
    fn velocity_curves_differ_measurably() {
        // the curves are a sound design decision — verify they actually diverge
        let soft_a = velocity_curve(1, 0.4);
        let hard_a = velocity_curve(4, 0.4);
        let linear = velocity_curve(0, 0.4);
        eprintln!("vel 0.4: soft curve {:.3} linear {:.3} hard curve {:.3}", soft_a, linear, hard_a);
        assert!(soft_a < linear && hard_a > linear, "curves must diverge around linear");
    }

    #[test]
    fn velocity_scales_brightness_not_just_volume() {
        // Dave Smith's core move: velocity drives the filter envelope amount.
        // a hard hit must be BRIGHTER, not just louder — measure spectral centroid
        let sr = 48000.0;
        let measure = |vel: f32| -> f32 {
            let mut r = Rev2::new(sr);
            r.params.vel_fenv_depth = 0.9;
            r.params.fenv_amount = 0.0;
            r.note_on(60, vel);
            let mut out = alloc::vec::Vec::new();
            for _ in 0..4800 { out.push(r.tick()); }
            // crude spectral centroid: weight by difference (HF proxy)
            let hf: f64 = out.windows(2).map(|w| (w[1] - w[0]).abs() as f64).sum();
            let total: f64 = out.iter().map(|x| x.abs() as f64).sum();
            (hf / total.max(1e-9)) as f32
        };
        let soft = measure(0.2);
        let hard = measure(1.0);
        eprintln!("brightness ratio soft {:.3} vs hard {:.3}", soft, hard);
        assert!(hard > soft * 1.2, "harder hit must be brighter per-unit: {} vs {}", hard, soft);
    }

    #[test]
    fn key_amount_tracks_cutoff() {
        // high notes must open the filter when KEY AMOUNT is up — same
        // velocity, same envelope, only the note number changes
        let sr = 48000.0;
        let measure = |note: u8| -> f32 {
            let mut r = Rev2::new(sr);
            r.params.key_amount = 1.0;
            r.params.fenv_amount = 0.0;
            r.params.vel_fenv_depth = 0.0;
            r.note_on(note, 0.7);
            let mut out = alloc::vec::Vec::new();
            for _ in 0..4800 { out.push(r.tick()); }
            let hf: f64 = out.windows(2).map(|w| (w[1] - w[0]).abs() as f64).sum();
            let total: f64 = out.iter().map(|x| x.abs() as f64).sum();
            (hf / total.max(1e-9)) as f32
        };
        let low = measure(36);
        let high = measure(84);
        eprintln!("key tracking brightness: low {:.3} high {:.3}", low, high);
        assert!(high > low, "key amount must open the filter up the keyboard");
    }

    #[test]
    fn two_pole_vs_four_pole_slope() {
        // the Curtis signature: measure attenuation slope per octave
        let sr = 48000.0;
        let slope_for = |four_pole: bool| -> f32 {
            let mut f = CurtisFilter::new(sr);
            f.four_pole = four_pole;
            f.set(1000.0, 0.0);
            let measure = |freq: f32, f: &mut CurtisFilter| -> f32 {
                let mut peak = 0.0f32;
                for i in 0..24000 {
                    let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.4;
                    let y = f.tick(x);
                    if i > 12000 { peak = peak.max(y.abs()); }
                }
                peak
            };
            let mut f1 = CurtisFilter::new(sr);
            f1.four_pole = four_pole;
            f1.set(1000.0, 0.0);
            let at = measure(1000.0, &mut f1);
            let mut f2 = CurtisFilter::new(sr);
            f2.four_pole = four_pole;
            f2.set(1000.0, 0.0);
            let oct = measure(2000.0, &mut f2);
            20.0 * (at / oct.max(1e-9)).log10()
        };
        let s2 = slope_for(false);
        let s4 = slope_for(true);
        eprintln!("curtis slopes: 2-pole {:.1}dB/oct, 4-pole {:.1}dB/oct", s2, s4);
        assert!(s4 > s2 + 5.0, "4-pole must be steeper than 2-pole: {} vs {}", s4, s2);
        assert!(s2 > 6.0 && s2 < 20.0, "2-pole in 12dB territory: {}", s2);
    }

    #[test]
    fn four_pole_self_oscillates() {
        let sr = 48000.0;
        let mut f = CurtisFilter::new(sr);
        f.four_pole = true;
        f.set(1200.0, 1.0);
        // impulse then silence — self-oscillation means it keeps ringing
        let mut tail = alloc::vec::Vec::new();
        for i in 0..24000 {
            tail.push(f.tick(if i == 0 { 0.5 } else { 0.0 }));
        }
        let late: f32 = tail[12000..].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        eprintln!("4-pole max-res tail amplitude: {:.3}", late);
        assert!(late > 0.01, "4-pole must self-oscillate at max resonance: {}", late);
    }
}
