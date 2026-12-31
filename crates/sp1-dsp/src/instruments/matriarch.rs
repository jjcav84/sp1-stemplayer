//! matriarch — Moog Matriarch paraphonic voice. The semi-modular subtractive
//! signature is the LADDER: the original draft used a plain RLPF, but the
//! Matriarch's four-osc stack hits a true 4-pole transistor ladder with
//! resonance — that feedback structure is where the squelch lives. Stereo
//! comb delays complete the machine's characteristic ping-pong width.
//!
//! sc draft: 4× SawDPW stack (fund, +detune, octave-down, +2.003), RLPF 1800,
//! CombC 0.321/0.429 stereo delay, linen env.
//! Ported to: same osc stack, MoogFF ladder, stereo CombC delays.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use crate::synth::delay::CombC;
use crate::synth::envelope::EnvGen;
use crate::synth::filter::MoogFf;
use crate::synth::osc::SawDpw;

pub struct Matriarch {
    env: EnvGen,
    saws: [SawDpw; 4],
    moog: MoogFf,
    dl: CombC, dr: CombC,
    freq: f32, detune: f32, resonance: f32, delaymix: f32, cutoff: f32,
    pub done: bool,
}

impl Matriarch {
    #[allow(clippy::too_many_arguments)]
    pub fn new(sr: f32, freq: f32, amp: f32, sustain: f32, resonance: f32,
               attack: f32, release: f32, delaymix: f32, detune: f32, cutoff: f32) -> Self {
        let mut env = EnvGen::linen(sr, attack, sustain, release);
        env.scale = amp;
        Matriarch {
            env,
            saws: [SawDpw::new(sr, 0.0), SawDpw::new(sr, 0.0), SawDpw::new(sr, 0.0), SawDpw::new(sr, 0.0)],
            moog: MoogFf::new(sr, cutoff),
            dl: CombC::new(sr, 0.5, 0.321, 1.2),
            dr: CombC::new(sr, 0.5, 0.429, 1.2),
            freq, detune, resonance, delaymix, cutoff,
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        let f = self.freq;
        let osc = self.saws[0].tick(f)
            + self.saws[1].tick(f * (1.0 + self.detune))
            + self.saws[2].tick(f * 0.5) * 0.6
            + self.saws[3].tick(f * 2.003) * 0.25;
        // ladder: the moog resonance param is 0..4; matriarch res knob maps wide
        self.moog.set_freq(self.cutoff);
        let sig = self.moog.tick(osc / 4.0, self.resonance * 3.8) * 4.0;
        let dl = self.dl.tick(sig);
        let dr = self.dr.tick(sig);
        let env = self.env.tick();
        if self.env.done { self.done = true; }
        [
            (sig * (1.0 - self.delaymix) + dl * self.delaymix) * env * 0.55,
            (sig * (1.0 - self.delaymix) + dr * self.delaymix) * env * 0.55,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ladder_resonates_not_blows_up() {
        // resonance 1.0 -> k=3.8 — deep in the squelch region; the ladder must
        // sing but stay finite over a full note
        let mut m = Matriarch::new(48000.0, 110.0, 0.3, 0.35, 0.95, 0.01, 0.5, 0.25, 0.008, 1800.0);
        let mut peak = 0.0f32;
        for _ in 0..96_000 {
            let [l, r] = m.tick();
            peak = peak.max(l.abs()).max(r.abs());
            assert!(l.is_finite() && r.is_finite(), "matriarch diverged");
        }
        assert!(peak > 0.01 && peak < 8.0, "peak {}", peak);
    }

    #[test]
    fn stereo_delay_decorrelates() {
        let mut m = Matriarch::new(48000.0, 110.0, 0.3, 1.0, 0.35, 0.01, 0.5, 0.5, 0.008, 1800.0);
        for _ in 0..24_000 { m.tick(); } // let the delay lines fill
        let mut diff = 0.0f64;
        let mut energy = 0.0f64;
        for _ in 0..48_000 {
            let [l, r] = m.tick();
            diff += ((l - r) as f64).powi(2);
            energy += (l as f64).powi(2);
        }
        assert!(diff / energy.max(1e-9) > 0.001, "comb delays not decorrelating");
    }
}
