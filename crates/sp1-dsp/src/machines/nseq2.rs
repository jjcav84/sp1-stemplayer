//! nseq2 — Millennia NSEQ-2 stereo parametric EQ with TWIN TOPOLOGY:
//! one input, one EQ circuit, but the signal path is switchable between
//!   Class A J-FET solid state — the Millennia clean-wire sound
//!   Class A triode tube — the same circuit amplified in glass
//! the lesson this box teaches: identical frequency response, different
//! harmonic texture. topology is tone — not EQ curves.

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;
use crate::machines::vt5::LcBand;

#[derive(Clone, Copy, PartialEq)]
pub enum Topology { Jfet, Triode }

pub struct Nseq2Band {
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

pub struct Nseq2Channel {
    bands: [LcBand; 4],
    pub params: [Nseq2Band; 4],
    pub topology: Topology,
    sr: f32,
}

impl Nseq2Channel {
    pub fn new(sr: f32) -> Self {
        // 4-band parametric: LF / LMF / HMF / HF overlapping ranges per the
        // NSEQ-2 layout — bands span wide frequency overlap, all peaking
        let params = [
            Nseq2Band { freq: 100.0, gain_db: 0.0, q: 1.0 },
            Nseq2Band { freq: 500.0, gain_db: 0.0, q: 1.0 },
            Nseq2Band { freq: 2000.0, gain_db: 0.0, q: 1.0 },
            Nseq2Band { freq: 8000.0, gain_db: 0.0, q: 1.0 },
        ];
        Nseq2Channel {
            bands: [
                LcBand::peaking(100.0, 1.0, 0.0, sr),
                LcBand::peaking(500.0, 1.0, 0.0, sr),
                LcBand::peaking(2000.0, 1.0, 0.0, sr),
                LcBand::peaking(8000.0, 1.0, 0.0, sr),
            ],
            params,
            topology: Topology::Jfet,
            sr,
        }
    }

    pub fn set_band(&mut self, idx: usize, freq: f32, gain_db: f32, q: f32) {
        if idx < 4 {
            self.params[idx] = Nseq2Band { freq, gain_db, q };
            self.bands[idx] = LcBand::peaking(freq, q, gain_db, self.sr);
        }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let mut y = x;
        for b in self.bands.iter_mut() {
            y = b.tick(y);
        }
        // twin topology — the whole point of the box. SAME frequency
        // response, different gain-stage physics
        match self.topology {
            Topology::Jfet => {
                // class A JFET: soft-clip very gentle, mostly clean — the
                // millennia wire-with-gain. symmetric, odd harmonics tiny
                y / (1.0 + 0.02 * y * y).sqrt()
            }
            Topology::Triode => {
                // class A triode: asymmetric curvature — even harmonics,
                // the tube texture. asymmetric because a triode's transfer
                // curve is not symmetric about its bias point
                let driven = y * 1.2;
                let pos = if driven > 0.0 { driven / (1.0 + 0.18 * driven) } else { driven / (1.0 - 0.28 * driven) };
                pos / 1.2
            }
        }
    }
}

pub struct Nseq2 {
    pub l: Nseq2Channel,
    pub r: Nseq2Channel,
}

impl Nseq2 {
    pub fn new(sr: f32) -> Self { Nseq2 { l: Nseq2Channel::new(sr), r: Nseq2Channel::new(sr) } }
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) { (self.l.tick(l), self.r.tick(r)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn measure_gain(ch: &mut Nseq2Channel, freq: f32, sr: f32) -> f32 {
        let mut pi = 0.0f32;
        let mut po = 0.0f32;
        for i in 0..48000 {
            let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.2;
            let y = ch.tick(x);
            if i > 40000 { pi = pi.max(x.abs()); po = po.max(y.abs()); }
        }
        20.0 * (po / pi.max(1e-9)).log10()
    }

    /// measure 2nd and 3rd harmonic amplitude relative to fundamental via
    /// Goertzel-like projection
    fn harmonics(ch: &mut Nseq2Channel, freq: f32, sr: f32) -> (f32, f32) {
        let n = 48000;
        let mut out = Vec::with_capacity(n);
        for i in 0..n {
            let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.5;
            out.push(ch.tick(x));
        }
        let window = &out[n/2..];
        let measure_at = |mult: f32| -> f32 {
            let mut re = 0.0f64;
            let mut im = 0.0f64;
            for (j, &y) in window.iter().enumerate() {
                let t = (j + n/2) as f32 / sr;
                re += (y * (2.0 * PI * freq * mult * t).cos()) as f64;
                im += (y * (2.0 * PI * freq * mult * t).sin()) as f64;
            }
            ((re * re + im * im).sqrt() / window.len() as f64) as f32
        };
        let f1 = measure_at(1.0);
        (measure_at(2.0) / f1.max(1e-9), measure_at(3.0) / f1.max(1e-9))
    }

    #[test]
    fn parametric_boost_cut_verified() {
        let sr = 48000.0;
        let mut ch = Nseq2Channel::new(sr);
        ch.set_band(2, 2000.0, 9.0, 1.2);
        let at2k = measure_gain(&mut ch, 2000.0, sr);
        let mut ch2 = Nseq2Channel::new(sr);
        ch2.set_band(2, 2000.0, 9.0, 1.2);
        let at200 = measure_gain(&mut ch2, 200.0, sr);
        eprintln!("nseq2 boost: {:.1}dB @2k vs {:.1}dB @200Hz", at2k, at200);
        assert!(at2k > 5.0, "center frequency must boost: {}", at2k);
        assert!(at200 < 2.5, "off-center must stay flat-ish: {}", at200);
    }

    #[test]
    fn twin_topology_same_frequency_response() {
        // the box's thesis: frequency response is IDENTICAL between paths —
        // only the texture changes
        let sr = 48000.0;
        let mut jf = Nseq2Channel::new(sr);
        jf.set_band(1, 500.0, 6.0, 1.0);
        jf.topology = Topology::Jfet;
        let mut tr = Nseq2Channel::new(sr);
        tr.set_band(1, 500.0, 6.0, 1.0);
        tr.topology = Topology::Triode;
        let g_jf = measure_gain(&mut jf, 500.0, sr);
        let g_tr = measure_gain(&mut tr, 500.0, sr);
        let diff = (g_jf - g_tr).abs();
        eprintln!("topology frequency response: jfet {:.2}dB vs triode {:.2}dB (diff {:.2}dB)", g_jf, g_tr, diff);
        assert!(diff < 2.0, "same EQ must mean same response: {} vs {}", g_jf, g_tr);
    }

    #[test]
    fn twin_topology_different_texture() {
        // the flip side: harmonic texture MUST differ — triode generates
        // even harmonics the JFET doesn't
        let sr = 48000.0;
        let mut jf = Nseq2Channel::new(sr);
        jf.topology = Topology::Jfet;
        let (jf2, jf3) = harmonics(&mut jf, 440.0, sr);
        let mut tr = Nseq2Channel::new(sr);
        tr.topology = Topology::Triode;
        let (tr2, tr3) = harmonics(&mut tr, 440.0, sr);
        eprintln!("harmonics — jfet 2nd {:.4} 3rd {:.4} | triode 2nd {:.4} 3rd {:.4}", jf2, jf3, tr2, tr3);
        assert!(tr2 > jf2 * 1.5, "triode must show more even harmonic: {} vs {}", tr2, jf2);
    }
}
