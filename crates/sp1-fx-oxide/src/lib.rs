//! SP-1 Oxide — tape-style biased saturation with HF rolloff.
use nice_plug::prelude::*;
use sp1_dsp::effects::oxide::Oxide;
use std::sync::Arc;

pub struct OxidePlugin {
    params: Arc<OxideParams>,
    fx: Option<Oxide>,
    sr: Option<f32>,
    built_rolloff: f32,
}

#[derive(Params)]
pub struct OxideParams {
    /// input drive into the tanh — offline chain runs 1.35 on the mix
    #[id = "drive"]
    pub drive: FloatParam,
    /// dc bias into the saturator — asymmetric even-harmonic generation
    #[id = "bias"]
    pub bias: FloatParam,
    /// tape HF rolloff frequency
    #[id = "rolloff"]
    pub rolloff: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for OxideParams {
    fn default() -> Self {
        Self {
            drive: FloatParam::new("Drive", 1.35, FloatRange::Linear { min: 0.2, max: 6.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            bias: FloatParam::new("Bias", 0.06, FloatRange::Linear { min: -0.3, max: 0.3 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(3)),
            rolloff: FloatParam::new("Rolloff", 15000.0, FloatRange::Skewed {
                min: 2000.0,
                max: 20000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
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

impl Default for OxidePlugin {
    fn default() -> Self {
        Self { params: Arc::new(OxideParams::default()), fx: None, sr: None, built_rolloff: 15000.0 }
    }
}

impl OxidePlugin {
    fn build(sr: f32, p: &OxideParams) -> Oxide {
        Oxide::new(sr, p.drive.value(), p.bias.value(), p.rolloff.value())
    }
}

impl Plugin for OxidePlugin {
    const NAME: &'static str = "SP-1 Oxide";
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
        self.fx = Some(Self::build(sr, &self.params));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Self::build(sr, &self.params));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        // rolloff is constructor-baked (filter coefficient) — rebuild when it moves
        let ro = self.params.rolloff.value();
        if (ro - self.built_rolloff).abs() > 1.0 {
            self.built_rolloff = ro;
            *fx = Self::build(self.sr.unwrap_or(48000.0), &self.params);
        }
        for mut samples in buffer.iter_samples() {
            fx.drive = self.params.drive.smoothed.next();
            let bias = self.params.bias.smoothed.next();
            fx.set_bias(bias);
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let [outl, outr] = fx.tick(l, r);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for OxidePlugin {
    const CLAP_ID: &'static str = "com.sp1.oxide";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Tape-style biased saturation — even harmonics and HF rolloff");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for OxidePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1oxide00000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Distortion];
}

nice_export_clap!(OxidePlugin);
nice_export_vst3!(OxidePlugin);
