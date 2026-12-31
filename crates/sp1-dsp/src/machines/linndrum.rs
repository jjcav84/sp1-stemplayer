//! linndrum — LinnDrum playback engine. The machine reads 8-bit companded
//! sample memory through a non-linear DAC around a ~28 kHz internal rate.
//! The character is NOT a bitcrusher: companding keeps quiet material
//! relatively clean while hot transients take the grit — that asymmetry is
//! the punch everyone chases. Dirt-Samples ships kicklinn + linnhats;
//! this engine plays any linn-family slice through the faithful path.

/// µ-law-ish companded quantization — the Linn's nonlinear 8-bit DAC.
/// encode: sign(x) * log(1 + mu|x|) / log(1+mu), mu=255; quantize to 8 bits;
/// decode back — asymmetric error concentration on hot signal = the crunch.
#[allow(unused_imports)]
use crate::math::{F32Ext, F64Ext};
#[inline]
fn compand_quantize(x: f32) -> f32 {
    const MU: f32 = 255.0;
    let sign = x.signum();
    let xa = x.abs().min(1.0);
    let comp = (1.0 + MU * xa).ln() / (1.0 + MU).ln();
    let q = (comp * 128.0).round() / 128.0; // 8-bit magnitude domain
    sign * ((MU.powf(q) - 1.0) / MU)
}

/// The Linn's internal data rate — kick/snare/clap voices ran ~28 kHz.
pub const LINN_RATE: f64 = 28_000.0;

pub struct Linndrum<'a> {
    sample: &'a [f32],
    pos: f64,
    // internal-rate stepping: sample_sr normalized to LINN_RATE, then the
    // ZOH-staircased output ticks at the host rate
    step_internal: f64,
    hold_phase: f64,
    held: f32,
    host_step: f64,
    level: f32, pan: f32, drive: f32,
    pub done: bool,
}

impl<'a> Linndrum<'a> {
    /// `sample` is mono; `rate` is pitch multiplier (1.0 = nominal).
    /// `drive` pushes into the compander — hot input = the Linn crunch.
    pub fn new(sr: f32, sample: &'a [f32], rate: f32, level: f32, pan: f32, drive: f32, sample_sr: f32) -> Self {
        Linndrum {
            sample,
            pos: 0.0,
            step_internal: (rate * sample_sr / LINN_RATE as f32) as f64,
            hold_phase: 0.0,
            held: 0.0,
            host_step: LINN_RATE / sr as f64,
            level, pan, drive: drive.clamp(0.25, 4.0),
            done: false,
        }
    }
    pub fn tick(&mut self) -> [f32; 2] {
        if self.done { return [0.0, 0.0]; }
        // advance the internal-rate reader, holding each quantized word for
        // the duration of an internal clock tick (zero-order-hold staircase)
        self.hold_phase += self.host_step;
        if self.hold_phase >= 1.0 {
            self.hold_phase -= 1.0;
            let i = self.pos as usize;
            if i < self.sample.len() {
                // nearest-sample read at the internal rate — the DAC doesn't
                // interpolate
                self.held = compand_quantize(self.sample[i] * self.drive);
            }
            self.pos += self.step_internal;
        }
        if self.pos as usize >= self.sample.len() {
            self.done = true;
        }
        let out = self.held * self.level;
        let angle = (self.pan.clamp(-1.0, 1.0) * 0.5 + 0.5) * core::f32::consts::FRAC_PI_2;
        [out * angle.cos(), out * angle.sin()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn companding_is_asymmetric_grit() {
        // quiet material relatively clean, hot material gritty — the
        // quantization error RATIO must shrink with level
        let quiet_err = (compand_quantize(0.05) - 0.05).abs();
        let hot_err = (compand_quantize(0.95) - 0.95).abs();
        assert!(quiet_err < 0.02, "quiet error {}", quiet_err);
        assert!(hot_err > quiet_err, "companding not asymmetric: {} vs {}", hot_err, quiet_err);
    }

    #[test]
    fn plays_to_end() {
        let sample = vec![0.8f32; 4800];
        let mut l = Linndrum::new(48000.0, &sample, 1.0, 1.0, 0.0, 1.0, 48000.0);
        let mut n = 0;
        while !l.done && n < 100_000 { l.tick(); n += 1; }
        assert!(l.done);
        assert!(n < 30_000, "took {} samples for 4800-sample file", n);
    }
}
