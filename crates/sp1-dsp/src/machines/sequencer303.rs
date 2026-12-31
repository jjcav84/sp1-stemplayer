//! sequencer303 — the TB-303's pattern memory. the acid truth: the machine
//! is nothing without its sequencer, because the sequencer's per-step
//! performance data IS the composition language:
//!   - slide is a per-step TIE: no new envelope trigger, the pitch slews
//!     with the fixed time constant — the legato is the note articulation
//!   - accent is a per-step performance accent wired to three jobs in the
//!     voice (VCA boost + env depth + longer decay)
//!   - rest steps let the decay-only envelope fall — silence is written,
//!     not performed
//!   - the 303 has no velocity, no note length, no mercy — 16 steps of
//!     pitch/accent/slide/rest and nothing else

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::machines::tb303::Tb303;

#[derive(Clone, Copy, Default)]
pub struct Step {
    pub note: u8,      // midi note number — the 303's one-octave-up/down is just +12/-12
    pub accent: bool,
    pub slide: bool,   // tie into the NEXT step — legato, no retrigger
    pub rest: bool,
}

pub struct Sequencer303 {
    pub steps: alloc::vec::Vec<Step>,
    pos: usize,
    sample_pos: u64,
    samples_per_step: u64,
    gate_open: bool,
    sr: f32,
}

impl Sequencer303 {
    pub fn new(sr: f32, bpm: f32) -> Self {
        // 16th notes: 4 per beat
        let sps = (sr * 60.0 / bpm / 4.0) as u64;
        Sequencer303 {
            steps: alloc::vec![Step::default(); 16],
            pos: 0,
            sample_pos: 0,
            samples_per_step: sps,
            gate_open: false,
            sr,
        }
    }

    pub fn set_steps(&mut self, steps: alloc::vec::Vec<Step>) {
        self.steps = steps;
    }

    /// advance one sample, driving the voice. the sequencing truth:
    ///   - a step with slide=true CONTINUES the previous envelope — no
    ///     retrigger, just the pitch target changes (freq slew happens in
    ///     the voice)
    ///   - a rest means no new note; the voice's decay-only envelope falls
    ///   - the gate LENGTH is fixed — the 303 has no note-length control;
    ///     non-slide steps retrigger the envelope at the step boundary
    pub fn tick(&mut self, voice: &mut Tb303) -> f32 {
        // step boundary?
        if self.sample_pos % self.samples_per_step == 0 {
            let step = self.steps[self.pos % self.steps.len()];
            if step.rest {
                // written silence — close the gate: the 303's VCA is a gate,
                // and un-tied notes END at the step boundary
                voice.release();
                self.gate_open = false;
            } else {
                let freq = 440.0 * 2f32.powf((step.note as f32 - 69.0) / 12.0);
                // legato when the PREVIOUS step had slide set — the tie
                // binds backward: slide on step N means step N+1 doesn't retrigger
                let prev_idx = if self.pos == 0 { self.steps.len() - 1 } else { self.pos - 1 };
                let legato = self.steps[prev_idx % self.steps.len()].slide && self.gate_open;
                voice.note(freq, legato, if step.accent { 1.0 } else { 0.0 });
                self.gate_open = true;
            }
            self.pos = (self.pos + 1) % self.steps.len();
        }
        self.sample_pos += 1;
        voice.tick()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn run_pattern(seq: &mut Sequencer303, voice: &mut Tb303, n: usize) -> alloc::vec::Vec<f32> {
        (0..n).map(|_| seq.tick(voice)).collect()
    }

    #[test]
    fn sixteen_steps_wrap() {
        let sr = 48000.0;
        let mut seq = Sequencer303::new(sr, 120.0);
        let mut v = Tb303::new(sr);
        // distinct pitches per step, no slides — verify 16 unique triggers then wrap
        for i in 0..16 {
            seq.steps[i] = Step { note: 36 + i as u8, accent: false, slide: false, rest: false };
        }
        // run exactly one bar: 16 steps * samples_per_step
        let sps = seq.samples_per_step as usize;
        let out = run_pattern(&mut seq, &mut v, sps * 16);
        assert_eq!(seq.pos, 0, "16 steps must wrap to position 0");
        // audio exists — notes were triggered
        let energy: f64 = out.iter().map(|x| (*x * *x) as f64).sum();
        assert!(energy > 0.1, "the pattern must sound");
    }

    #[test]
    fn slide_glides_non_slide_retriggers() {
        // the core articulation test: a slide-tied pair must glide (no fresh
        // envelope attack — continuous output), a non-slide pair must
        // retrigger (measurable attack transient — the note onset edge)
        let sr = 48000.0;
        let attack_transient = |slide: bool| -> f32 {
            let mut seq = Sequencer303::new(sr, 120.0);
            let mut v = Tb303::new(sr);
            seq.steps[0] = Step { note: 48, accent: false, slide, rest: false };
            seq.steps[1] = Step { note: 60, accent: false, slide: false, rest: false };
            for i in 2..16 {
                seq.steps[i] = Step { note: 48, accent: false, slide: false, rest: true };
            }
            let sps = seq.samples_per_step as usize;
            // measure the onset edge at the second step boundary: max sample-
            // to-sample jump in a window after the boundary. a retriggered
            // envelope attacks fast — a big edge. a slide glides — small edges
            let out = run_pattern(&mut seq, &mut v, sps * 2 + 400);
            let window = &out[sps..sps + 300];
            window.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0.0f32, f32::max)
        };
        let legato_edge = attack_transient(true);
        let triggered_edge = attack_transient(false);
        eprintln!("onset edge: slide {:.4} vs retrigger {:.4}", legato_edge, triggered_edge);
        assert!(triggered_edge > legato_edge * 1.3,
            "retrigger must attack harder than slide: {} vs {}", triggered_edge, legato_edge);
    }

    #[test]
    fn accent_is_louder_and_longer() {
        // accent's three jobs — measurably more energy AND longer ring
        let sr = 48000.0;
        let measure = |accent: bool| -> (f64, f32) {
            let mut seq = Sequencer303::new(sr, 120.0);
            let mut v = Tb303::new(sr);
            seq.steps[0] = Step { note: 48, accent, slide: false, rest: false };
            for i in 1..16 {
                seq.steps[i] = Step { note: 48, accent: false, slide: false, rest: true };
            }
            let sps = seq.samples_per_step as usize;
            let out = run_pattern(&mut seq, &mut v, sps * 2);
            let energy: f64 = out[..sps].iter().map(|x| (*x * *x) as f64).sum();
            // ring: energy in the second step (after the hit, during written rest)
            let ring: f64 = out[sps..].iter().map(|x| (*x * *x) as f64).sum();
            (energy, ring as f32)
        };
        let (e_plain, r_plain) = measure(false);
        let (e_acc, r_acc) = measure(true);
        eprintln!("accent: energy {:.2} vs {:.2}, ring {:.3} vs {:.3}", e_plain, e_acc, r_plain, r_acc);
        assert!(e_acc > e_plain * 1.3, "accent must be louder: {} vs {}", e_acc, e_plain);
        assert!(r_acc > r_plain * 1.3, "accent must ring longer: {} vs {}", r_acc, r_plain);
    }

    #[test]
    fn rest_writes_silence() {
        let sr = 48000.0;
        let mut seq = Sequencer303::new(sr, 120.0);
        let mut v = Tb303::new(sr);
        seq.steps[0] = Step { note: 48, accent: false, slide: false, rest: false };
        for i in 1..16 {
            seq.steps[i] = Step { note: 48, accent: false, slide: false, rest: true };
        }
        let sps = seq.samples_per_step as usize;
        // deep into the rest region the output must decay toward silence
        let out = run_pattern(&mut seq, &mut v, sps * 6);
        let late: f32 = out[sps * 5..].iter().map(|x| x.abs()).fold(0.0f32, f32::max);
        eprintln!("deep-rest amplitude: {:.4}", late);
        assert!(late < 0.01, "rests must approach silence: {}", late);
    }

    #[test]
    fn timing_is_exact_16ths() {
        let sr = 48000.0;
        let bpm = 123.0;
        let seq = Sequencer303::new(sr, bpm);
        // 16th at 123bpm: beat = 60/123 s, 16th = /4
        let expect = sr * 60.0 / bpm / 4.0;
        let diff = (seq.samples_per_step as f32 - expect).abs() / expect;
        assert!(diff < 0.001, "step timing must track bpm: {} vs {}", seq.samples_per_step, expect);
    }
}
