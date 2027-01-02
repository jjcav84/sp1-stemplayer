//! SP-1 VT-5 — DW Fearn VT-5 passive LC tube mastering EQ
use nice_plug::prelude::*;
use sp1_dsp::machines::vt5::Vt5;
use std::sync::Arc;

pub struct Vt5Plugin {
    params: Arc<Vt5Params>,
    fx: Option<Vt5>,
    sr: Option<f32>,
    // the setters rebuild the passive network — zeroing all band state.
    // applying them every block clicks at block boundaries and breaks host
    // automation, so cache and compare
    applied: [f32; 3],
}

#[derive(Params)]
pub struct Vt5Params {
    #[id = "lowboost"]
    pub lowboost: FloatParam,
    #[id = "hiboost"]
    pub hiboost: FloatParam,
    #[id = "lowcut"]
    pub lowcut: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for Vt5Params {
    fn default() -> Self {
        Self {
            lowboost: FloatParam::new("Low Boost 40Hz", 0.0, FloatRange::Linear { min: 0.0, max: 16.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            hiboost: FloatParam::new("High Boost 5kHz", 0.0, FloatRange::Linear { min: 0.0, max: 14.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            lowcut: FloatParam::new("Low Cut 100Hz", 0.0, FloatRange::Linear { min: 0.0, max: 18.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),

            output: FloatParam::new(
                "Output",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-24.0),
                    max: util::db_to_gain(24.0),
                    factor: FloatRange::gain_skew_factor(-24.0, 24.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(50.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(2))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
        }
    }
}

impl Default for Vt5Plugin {
    fn default() -> Self {
        Self { params: Arc::new(Vt5Params::default()), fx: None, sr: None, applied: [f32::NAN; 3] }
    }
}

impl Plugin for Vt5Plugin {
    const NAME: &'static str = "SP-1 VT-5";
    const VENDOR: &'static str = "sp1";
    const URL: &'static str = "https://github.com/jjcav84/sp1-stemplayer";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_input_channels: NonZeroU32::new(2),
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    type Editor = ();
    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn activate(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        let sr = buffer_config.sample_rate;
        self.fx = Some(Vt5::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Vt5::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        let want = [self.params.lowboost.value(), self.params.hiboost.value(), self.params.lowcut.value()];
        if want != self.applied {
            fx.l.set_low_boost(1, want[0]);
            fx.r.set_low_boost(1, want[0]);
            fx.l.set_high_boost(3, 2, want[1]);
            fx.r.set_high_boost(3, 2, want[1]);
            fx.l.set_low_cut(2, want[2]);
            fx.r.set_low_cut(2, want[2]);
            self.applied = want;
        }
        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let (outl, outr) = fx.tick(l, r);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Vt5Plugin {
    const CLAP_ID: &'static str = "com.sp1.vt5";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("DW Fearn VT-5 passive LC tube mastering EQ");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for Vt5Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1vt50000000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nice_export_clap!(Vt5Plugin);
nice_export_vst3!(Vt5Plugin);
