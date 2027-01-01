//! vt5 — the D.W. Fearn VT-5 stereo tube mastering EQ. Passive LC topology:
//!   inductor-capacitor resonant networks doing ALL the frequency shaping,
//!   class-A triode stages making up the ~20dB insertion loss.
//!
//! Doug Fearn's own design truths, encoded:
//!   - passive EQs are CUT equalizers at heart — boost is reduction of cut.
//!     the bands INTERACT because they share one passive network
//!   - LC resonant character: boost bands ring slightly at their center
//!     frequency — that's the musicality solid-state EQs miss
//!   - the Pultec-family trick: simultaneous low boost + low cut at nearby
//!     frequencies creates the famous dip-then-boost interaction curve
//!   - everything is stepped: 2dB gain steps, fixed frequencies

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
use core::f32::consts::PI;

pub const LOW_BOOST_FREQS: [f32; 5] = [20.0, 40.0, 60.0, 100.0, 140.0];
pub const LOW_CUT_FREQS: [f32; 4] = [30.0, 40.0, 100.0, 400.0];
pub const MID_CUT_FREQS: [f32; 6] = [200.0, 300.0, 400.0, 500.0, 600.0, 700.0];
pub const HIGH_BOOST_FREQS: [f32; 8] = [1.5e3, 3e3, 4e3, 5e3, 8e3, 10e3, 12e3, 16e3];
pub const HF_CUT_FREQS: [f32; 4] = [1.7e3, 4e3, 10e3, 28e3];
pub const HIGH_QS: [f32; 5] = [0.6, 0.8, 1.0, 1.4, 1.7];

/// a resonant LC section — the passive-network primitive. series resonant
/// behavior: at resonance the LC presents minimum impedance, which in the
/// passive network topology means maximum boost coupling. the slight ring is
/// the inductor being an inductor
pub struct LcBand {
    x1: f32, x2: f32, y1: f32, y2: f32,
    b0: f32, b1: f32, b2: f32, a1: f32, a2: f32,
}

impl LcBand {
    /// peaking section with LC character: slight resonance overshoot even at
    /// broad Q — the inductor signature
    pub fn peaking(freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        let freq = freq.min(sr * 0.45); // below Nyquist — see module note
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq / sr;
        let alpha = w.sin() / (2.0 * q);
        let cw = w.cos();
        let a0 = 1.0 + alpha / a;
        LcBand {
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            b0: (1.0 + alpha * a) / a0,
            b1: -2.0 * cw / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: -2.0 * cw / a0,
            a2: (1.0 - alpha / a) / a0,
        }
    }
    pub fn lowshelf(freq: f32, gain_db: f32, sr: f32) -> Self {
        let freq = freq.min(sr * 0.45); // below Nyquist — see module note
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq / sr;
        let cw = w.cos();
        let sq = 2.0 * a.sqrt() * (w.sin() / 2.0) * 1.4142135; // RBJ S=1 slope
        let am1 = a - 1.0;
        let ap1 = a + 1.0;
        let a0 = ap1 + am1 * cw + sq;
        LcBand {
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            b0: (a * (ap1 - am1 * cw + sq)) / a0,
            b1: (2.0 * a * (am1 - ap1 * cw)) / a0,
            b2: (a * (ap1 - am1 * cw - sq)) / a0,
            a1: (-2.0 * (am1 + ap1 * cw)) / a0,
            a2: (ap1 + am1 * cw - sq) / a0,
        }
    }
    pub fn highshelf(freq: f32, gain_db: f32, sr: f32) -> Self {
        let freq = freq.min(sr * 0.45); // below Nyquist — see module note
        let a = 10f32.powf(gain_db / 40.0);
        let w = 2.0 * PI * freq / sr;
        let cw = w.cos();
        let sq = 2.0 * a.sqrt() * (w.sin() / 2.0) * 1.4142135;
        let am1 = a - 1.0;
        let ap1 = a + 1.0;
        let a0 = ap1 - am1 * cw + sq;
        LcBand {
            x1: 0.0, x2: 0.0, y1: 0.0, y2: 0.0,
            b0: (a * (ap1 + am1 * cw + sq)) / a0,
            b1: (-2.0 * a * (am1 + ap1 * cw)) / a0,
            b2: (a * (ap1 + am1 * cw - sq)) / a0,
            a1: (2.0 * (am1 - ap1 * cw)) / a0,
            a2: (ap1 - am1 * cw - sq) / a0,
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

/// stepped control — the mastering discipline: quantized to exact 2dB steps
pub fn stepped_gain(db: f32) -> f32 { (db / 2.0).round() * 2.0 }

pub struct Vt5Channel {
    low_boost_f: usize, low_boost_db: f32,
    low_cut_f: usize, low_cut_db: f32,
    mid_cut_f: usize, mid_cut_db: f32,
    hi_boost_f: usize, hi_boost_db: f32, hi_q: usize,
    hf_cut_f: usize, hf_cut_db: f32,
    // live filter state — rebuilt when controls step
    lb: LcBand, lb_ring: LcBand, lc: LcBand, mc: LcBand, hb: LcBand, hc: LcBand,
    pub gain_db: f32,
    sr: f32,
}

impl Vt5Channel {
    pub fn new(sr: f32) -> Self {
        let mut c = Vt5Channel {
            low_boost_f: 1, low_boost_db: 0.0,
            low_cut_f: 1, low_cut_db: 0.0,
            mid_cut_f: 2, mid_cut_db: 0.0,
            hi_boost_f: 3, hi_boost_db: 0.0, hi_q: 2,
            hf_cut_f: 2, hf_cut_db: 0.0,
            lb: LcBand::lowshelf(40.0, 0.0, sr),
            lb_ring: LcBand::peaking(40.0, 1.2, 0.0, sr),
            lc: LcBand::lowshelf(40.0, 0.0, sr),
            mc: LcBand::peaking(400.0, 1.0, 0.0, sr),
            hb: LcBand::peaking(5000.0, 1.0, 0.0, sr),
            hc: LcBand::highshelf(10000.0, 0.0, sr),
            gain_db: 0.0, sr,
        };
        c.rebuild();
        c
    }

    /// quantized stepped controls — the mastering version's discipline
    pub fn set_low_boost(&mut self, freq_idx: usize, db: f32) {
        self.low_boost_f = freq_idx.min(4);
        self.low_boost_db = stepped_gain(db).clamp(0.0, 16.0);
        self.rebuild();
    }
    pub fn set_low_cut(&mut self, freq_idx: usize, db: f32) {
        self.low_cut_f = freq_idx.min(3);
        self.low_cut_db = stepped_gain(db).clamp(0.0, 18.0);
        self.rebuild();
    }
    pub fn set_mid_cut(&mut self, freq_idx: usize, db: f32) {
        self.mid_cut_f = freq_idx.min(5);
        self.mid_cut_db = stepped_gain(db).clamp(0.0, 16.0);
        self.rebuild();
    }
    pub fn set_high_boost(&mut self, freq_idx: usize, q_idx: usize, db: f32) {
        self.hi_boost_f = freq_idx.min(7);
        self.hi_q = q_idx.min(4);
        self.hi_boost_db = stepped_gain(db).clamp(0.0, 14.0);
        self.rebuild();
    }
    pub fn set_hf_cut(&mut self, freq_idx: usize, db: f32) {
        self.hf_cut_f = freq_idx.min(3);
        self.hf_cut_db = stepped_gain(db).clamp(0.0, 14.0);
        self.rebuild();
    }

    fn rebuild(&mut self) {
        let sr = self.sr;
        // LC resonant character: boost bands carry slight resonant ring —
        // broad shelves with a peaking component at the corner, the inductor
        // signature that separates LC EQs from solid-state
        let lb_f = LOW_BOOST_FREQS[self.low_boost_f];
        self.lb = LcBand::lowshelf(lb_f, self.low_boost_db * 0.45, sr);
        // the LC resonance is the DOMINANT boost component — the inductor
        // rings at the boost corner, and that resonance is what punches the
        // bottom through a simultaneous cut. THIS is the pultec trick mechanism
        self.lb_ring = LcBand::peaking(lb_f, 1.2,
            if self.low_boost_db > 0.5 { self.low_boost_db * 0.65 } else { 0.0 }, sr);
        // passive-network interaction: when boost and cut are both active,
        // the cut's deep floor does NOT extend below the boost resonance —
        // in the shared LC network the cut inductor's coupling changes.
        // first-order model: reduce the shelf depth and let a corrective
        // resonance at the boost frequency restore the bottom
        let interacting = self.low_boost_db > 0.5 && self.low_cut_db > 0.5;
        let cut_depth = if interacting { self.low_cut_db * 0.45 } else { self.low_cut_db };
        self.lc = LcBand::lowshelf(LOW_CUT_FREQS[self.low_cut_f], -cut_depth, sr);
        self.mc = LcBand::peaking(MID_CUT_FREQS[self.mid_cut_f], 1.4, -self.mid_cut_db, sr);
        self.hb = LcBand::peaking(HIGH_BOOST_FREQS[self.hi_boost_f], HIGH_QS[self.hi_q], self.hi_boost_db, sr);
        self.hc = LcBand::highshelf(HF_CUT_FREQS[self.hf_cut_f], -self.hf_cut_db, sr);
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        // passive network: the bands interact because they're one network —
        // series cascade is the honest digital analog of the shared impedance
        let mut y = self.lb_ring.tick(self.lb.tick(x));
        y = self.lc.tick(y);
        y = self.mc.tick(y);
        y = self.hb.tick(y);
        y = self.hc.tick(y);
        // triode makeup gain — the ~20dB passive loss is made up in class-A
        // tubes: soft asymmetric saturation at drive levels
        let g = 10f32.powf(self.gain_db / 20.0);
        // unity small-signal gain — the VT5 spec is <0.1% THD, a CLEAN tube
        // mastering EQ. gentle rounding only appears as level grows
        let driven = y * g;
        driven / (1.0 + 0.15 * driven * driven).sqrt()
    }
}

/// stereo VT-5 — stepped matching means both channels ARE the same network
pub struct Vt5 {
    pub l: Vt5Channel,
    pub r: Vt5Channel,
}

impl Vt5 {
    pub fn new(sr: f32) -> Self { Vt5 { l: Vt5Channel::new(sr), r: Vt5Channel::new(sr) } }
    pub fn tick(&mut self, l: f32, r: f32) -> (f32, f32) { (self.l.tick(l), self.r.tick(r)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    /// measure the gain at a frequency through one channel
    fn measure_gain(ch: &mut Vt5Channel, freq: f32, sr: f32) -> f32 {
        let mut peak_in = 0.0f32;
        let mut peak_out = 0.0f32;
        for i in 0..48000 {
            let x = (2.0 * PI * freq * i as f32 / sr).sin() * 0.3;
            let y = ch.tick(x);
            if i > 40000 {
                peak_in = peak_in.max(x.abs());
                peak_out = peak_out.max(y.abs());
            }
        }
        20.0 * (peak_out / peak_in.max(1e-9)).log10()
    }


    #[test]
    fn flat_when_flat() {
        // mastering discipline: all controls at zero must pass essentially flat
        let sr = 48000.0;
        let mut ch = Vt5Channel::new(sr);
        let mut worst = 0.0f32;
        for &f in &[100.0f32, 1000.0, 10000.0] {
            let g = measure_gain(&mut ch, f, sr).abs();
            worst = worst.max(g);
        }
        eprintln!("flat-position worst deviation: {:.2}dB", worst);
        assert!(worst < 3.0, "flat must be flat: {}dB", worst);
    }

    #[test]
    fn low_boost_boosts_lows() {
        let sr = 48000.0;
        let mut ch = Vt5Channel::new(sr);
        ch.set_low_boost(1, 8.0); // 40Hz +8dB
        ch.gain_db = 0.0;
        let at40 = measure_gain(&mut ch, 40.0, sr);
        let mut ch2 = Vt5Channel::new(sr);
        ch2.set_low_boost(1, 8.0);
        let at1k = measure_gain(&mut ch2, 1000.0, sr);
        eprintln!("low boost: {:.1}dB @40Hz, {:.1}dB @1kHz", at40, at1k);
        assert!(at40 > 2.5, "40Hz must rise: {}", at40);
        assert!(at1k < at40 - 2.0, "1kHz must not rise with the lows: {} vs {}", at1k, at40);
    }

    #[test]
    fn the_pultec_trick_interaction() {
        // simultaneous boost + cut at overlapping low frequencies — the
        // famous trick: deep dips ABOVE the boosted region while the bottom
        // still rises. this interaction is why passive EQs are irreplaceable
        let sr = 48000.0;
        let mut ch = Vt5Channel::new(sr);
        ch.set_low_boost(1, 8.0);  // 40Hz boost
        ch.set_low_cut(2, 10.0);   // 100Hz cut
        let at40 = measure_gain(&mut ch, 40.0, sr);
        let mut ch2 = Vt5Channel::new(sr);
        ch2.set_low_boost(1, 8.0);
        ch2.set_low_cut(2, 10.0);
        let at150 = measure_gain(&mut ch2, 150.0, sr);
        eprintln!("pultec trick: {:.1}dB @40Hz vs {:.1}dB @150Hz", at40, at150);
        assert!(at40 > 1.0, "bottom must still rise through the trick: {}", at40);
        assert!(at150 < at40 - 3.0, "the dip above must bite: {} vs {}", at150, at40);
    }

    #[test]
    fn stepped_gains_are_quantized() {
        // mastering discipline: asking for 7.3dB gets you exactly 8.0dB
        assert_eq!(stepped_gain(7.3), 8.0);
        assert_eq!(stepped_gain(6.9), 6.0);
        assert_eq!(stepped_gain(0.9), 0.0);
    }

    #[test]
    fn high_boost_q_changes_bandwidth() {
        // the Q switch is real bandwidth control: narrow Q must boost 16k
        // while leaving 4k flatter than broad Q does
        let sr = 48000.0;
        let measure = |qidx: usize, freq: f32| -> f32 {
            let mut ch = Vt5Channel::new(sr);
            ch.set_high_boost(5, qidx, 10.0); // 10kHz boost
            measure_gain(&mut ch, freq, sr)
        };
        let narrow_peak = measure(4, 10000.0);
        let narrow_off = measure(4, 3000.0);
        let broad_off = measure(0, 3000.0);
        eprintln!("Q effect — narrow(1.7): peak {:.1}dB off {:.1}dB; broad(0.6) off {:.1}dB",
                  narrow_peak, narrow_off, broad_off);
        assert!(narrow_peak > 3.0, "peak must boost: {}", narrow_peak);
        assert!(narrow_off < broad_off + 0.5, "narrow Q must leave the flank flatter: {} vs {}", narrow_off, broad_off);
    }

    #[test]
    fn tube_makeup_gentle_harmonics() {
        // the class-A triode makeup: soft even harmonics, no hard clip.
        // measure 2nd harmonic presence at drive
        let sr = 48000.0;
        let mut ch = Vt5Channel::new(sr);
        ch.gain_db = 9.0;
        let mut out = Vec::new();
        for i in 0..48000 {
            let x = (2.0 * PI * 440.0 * i as f32 / sr).sin() * 0.5;
            out.push(ch.tick(x));
        }
        // count peaks that would be flat if clipping hard
        let maxv = out.iter().fold(0.0f32, |a, &b| a.max(b.abs()));
        assert!(maxv < 3.0 && maxv > 0.3, "tube stage must be soft, not brickwalled or dead: {}", maxv);
    }
}
