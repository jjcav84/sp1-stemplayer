//! SP-1 Dust — vinyl texture: hiss floor + sparse decaying pops.
use nice_plug::prelude::*;
use sp1_dsp::effects::dust::Dust;
use std::sync::Arc;

pub struct DustPlugin {
    params: Arc<DustParams>,
    fx: Option<Dust>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct DustParams {
    /// texture level — offline chain runs 0.004 on the mix, quiet but
    /// audible in the gaps
    #[id = "level"]
    pub level: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for DustParams {
    fn default() -> Self {
        Self {
            level: FloatParam::new("Level", 0.004, FloatRange::Skewed {
                min: 0.0,
                max: 0.05,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(4)),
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

impl Default for DustPlugin {
    fn default() -> Self {
        Self { params: Arc::new(DustParams::default()), fx: None, sr: None }
    }
}

impl Plugin for DustPlugin {
    const NAME: &'static str = "SP-1 Dust";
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
        self.fx = Some(Dust::new(self.params.level.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if self.sr.is_some() {
            self.fx = Some(Dust::new(self.params.level.value()));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            fx.level = self.params.level.smoothed.next();
            let gain = self.params.output.smoothed.next();
            let [dl, dr] = fx.tick();
            if let Some(s) = samples.get_mut(0) { *s = (*s + dl) * gain; }
            if let Some(s) = samples.get_mut(1) { *s = (*s + dr) * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for DustPlugin {
    const CLAP_ID: &'static str = "com.sp1.dust";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vinyl dust texture — hiss floor and sparse decaying pops");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for DustPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1dust000000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx];
}

nice_export_clap!(DustPlugin);
nice_export_vst3!(DustPlugin);
