//! SP-1 SP-1200 — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::sp1200::Sp1200;
use std::sync::Arc;

pub struct Sp1200Plugin {
    params: Arc<Sp1200Params>,
    fx: Option<Sp1200>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct Sp1200Params {
    /// input drive into the 12-bit ADC — hot input clips the converter
    /// asymmetrically; the quantization IS the crunch
    #[id = "drive"]
    pub drive: FloatParam,
    /// output SSM2044 filter cutoff — the machine's stages sit near 16kHz
    /// but the chip was sweepable
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for Sp1200Params {
    fn default() -> Self {
        Self {
            drive: FloatParam::new("Drive", 1.0, FloatRange::Linear { min: 0.5, max: 8.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            cutoff: FloatParam::new("SSM Cutoff", 16000.0, FloatRange::Skewed {
                min: 200.0,
                max: 18000.0,
                factor: FloatRange::skew_factor(-2.5),
            })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            resonance: FloatParam::new("Resonance", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            mix: FloatParam::new("Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(1))
                .with_string_to_value(formatters::s2v_f32_percentage()),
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

impl Default for Sp1200Plugin {
    fn default() -> Self {
        Self { params: Arc::new(Sp1200Params::default()), fx: None, sr: None }
    }
}

impl Plugin for Sp1200Plugin {
    const NAME: &'static str = "SP-1 SP-1200";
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
        self.fx = Some(Sp1200::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Sp1200::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            fx.set_drive(self.params.drive.smoothed.next());
            fx.set_ssm(self.params.cutoff.smoothed.next(), self.params.resonance.smoothed.next());
            fx.set_mix(self.params.mix.smoothed.next());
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

impl ClapPlugin for Sp1200Plugin {
    const CLAP_ID: &'static str = "com.sp1.sp1200";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("12-bit 26.04kHz sampler channel — quantization crunch and SSM2044");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for Sp1200Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1sp12000000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Sampler];
}

nice_export_clap!(Sp1200Plugin);
nice_export_vst3!(Sp1200Plugin);
