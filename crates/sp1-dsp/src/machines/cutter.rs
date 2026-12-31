//! cutter — Dangerous Music CUTTER vinyl mastering transfer console.
//! Chris Muth's transparency discipline: this is a WIRE WITH GAIN —
//! stepped attenuators accurate to 0.01dB, THD < 0.0018%, crosstalk
//! better than 111dB. the processing truth is in the mid/side matrix:
//!   - width control -4..+6dB in 0.5dB steps — THE vinyl tool: collapse
//!     the sides toward mono because out-of-phase LF destroys grooves
//!     (vertical stylus movement is lateral-space eating)
//!   - input/output trims +/-5dB in 0.5dB steps
//!   - dual identical stereo outputs: preview computer + cutting head —
//!     the lathe needs both, phase-identical
//!   - stepped everything: repeatability IS the feature

#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};

/// stepped gain in 0.5dB — the console discipline: 0.01dB tracking accuracy
pub fn stepped_db(db: f32) -> f32 { (db * 2.0).round() / 2.0 }

pub struct Cutter {
    pub input_trim_db: f32,
    pub output_trim_db: f32,
    pub width_db: f32,   // -4..+6, 0.5dB steps
}

impl Cutter {
    pub fn new() -> Self {
        Cutter { input_trim_db: 0.0, output_trim_db: 0.0, width_db: 0.0 }
    }
    pub fn set_width(&mut self, db: f32) {
        self.width_db = stepped_db(db).clamp(-4.0, 6.0);
    }
    pub fn set_input_trim(&mut self, db: f32) {
        self.input_trim_db = stepped_db(db).clamp(-5.0, 5.0);
    }
    pub fn set_output_trim(&mut self, db: f32) {
        self.output_trim_db = stepped_db(db).clamp(-5.0, 5.0);
    }

    /// the matrix: M/S encode, width on the side, decode — all at
    /// reference-grade precision. dual output: (cutting_head, preview)
    pub fn tick(&mut self, l: f32, r: f32) -> ((f32, f32), (f32, f32)) {
        let gin = 10f32.powf(self.input_trim_db / 20.0);
        let gout = 10f32.powf(self.output_trim_db / 20.0);
        let l = l * gin;
        let r = r * gin;
        // chris muth's all-analog mid/side matrix
        let mid = (l + r) * 0.5;
        let side = (l - r) * 0.5;
        let w = 10f32.powf(self.width_db / 20.0);
        let side = side * w;
        let lo = (mid + side) * gout;
        let ro = (mid - side) * gout;
        // the lathe's two identical feeds — cutting head and preview computer
        ((lo, ro), (lo, ro))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transparent_at_zero() {
        // a transfer console is a wire with gain: at unity everything passes
        let mut c = Cutter::new();
        let ((l, r), _) = c.tick(0.4, -0.3);
        assert!((l - 0.4).abs() < 1e-6 && (r + 0.3).abs() < 1e-6,
            "unity must be unity: {} {}", l, r);
    }

    #[test]
    fn width_controls_side_level_exactly() {
        // width -4dB must reduce side content by exactly 4dB — measure with
        // a fully-correlated-left signal where side is maximal
        let mut c = Cutter::new();
        c.set_width(-4.0);
        let ((l, _), _) = c.tick(1.0, 0.0);
        // input 1,0: mid = 0.5 side = 0.5; width -4dB: side *= 0.631
        // l = mid + side' = 0.5 + 0.3155 = 0.8155
        let expect = 0.5 + 0.5 * 10f32.powf(-4.0 / 20.0);
        eprintln!("width -4dB: L = {:.4} expect {:.4}", l, expect);
        assert!((l - expect).abs() < 0.01, "stepped width must be exact: {} vs {}", l, expect);
    }

    #[test]
    fn width_steps_are_quantized() {
        let mut c = Cutter::new();
        c.set_width(3.3); // nearest 0.5 step = 3.5
        assert_eq!(c.width_db, 3.5, "width must quantize to 0.5dB steps");
        c.set_width(9.0); // clamp to +6
        assert_eq!(c.width_db, 6.0, "width must clamp at +6dB");
        c.set_width(-8.0);
        assert_eq!(c.width_db, -4.0, "width must clamp at -4dB");
    }

    #[test]
    fn collapsing_width_monoizes() {
        // the vinyl truth: pulling width down converges L and R — the groove
        // can't carry anti-phase bottom end, the matrix collapses it
        let mut c = Cutter::new();
        c.set_width(-4.0);
        let ((l, r), _) = c.tick(1.0, -1.0); // fully anti-phase: pure side
        eprintln!("anti-phase at width -4dB: L {:.3} R {:.3}", l, r);
        assert!(l.abs() < 0.7, "anti-phase content must attenuate: {}", l);
        assert!((l + r).abs() < 1e-5, "output must stay symmetric: {} {}", l, r);
    }

    #[test]
    fn preview_and_cutting_outputs_identical() {
        // the lathe's defining requirement: two phase-identical feeds
        let mut c = Cutter::new();
        c.set_width(2.0);
        c.set_output_trim(-1.5);
        let ((cl, cr), (pl, pr)) = c.tick(0.7, -0.2);
        assert_eq!(cl, pl);
        assert_eq!(cr, pr);
    }
}
