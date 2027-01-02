//! SP-1 Spaces — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::spaces::Space;
use std::sync::Arc;

pub struct SpacesPlugin {
    params: Arc<SpacesParams>,
    left: Option<Space>,
    right: Option<Space>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct SpacesParams {
    /// decay time — feedback per line is derived from the RT60 condition
    #[id = "rt60"]
    pub rt60: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for SpacesParams {
    fn default() -> Self {
        Self {
            rt60: FloatParam::new("RT60", 1.8, FloatRange::Skewed {
                min: 0.1,
                max: 12.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(50.0))
                .with_unit(" s")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            mix: FloatParam::new("Mix", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for SpacesPlugin {
    fn default() -> Self {
        Self { params: Arc::new(SpacesParams::default()), left: None, right: None, sr: None }
    }
}

impl SpacesPlugin {
    fn build(sr: f32, rt60: f32) -> Space {
        Space::new(sr, rt60)
    }
}

impl Plugin for SpacesPlugin {
    const NAME: &'static str = "SP-1 Spaces";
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
        self.left = Some(Self::build(sr, self.params.rt60.value()));
        self.right = Some(Self::build(sr, self.params.rt60.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.left = Some(Self::build(sr, self.params.rt60.value()));
            self.right = Some(Self::build(sr, self.params.rt60.value()));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let rt60 = self.params.rt60.smoothed.next();
            let mix = self.params.mix.smoothed.next();
            let gain = self.params.output.smoothed.next();
            for ch in [&mut *left, &mut *right] {
                ch.set_rt60(rt60);
                ch.mix = mix;
            }
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            if let Some(l) = samples.get_mut(0) {
                *l = left.tick(clean(*l)) * gain;
            }
            if let Some(r) = samples.get_mut(1) {
                *r = right.tick(clean(*r)) * gain;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for SpacesPlugin {
    const CLAP_ID: &'static str = "com.sp1.spaces";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Diffused feedback-network reverb — Lexicon-grade input diffusion");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Reverb];
}

impl Vst3Plugin for SpacesPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1spaces0000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nice_export_clap!(SpacesPlugin);
nice_export_vst3!(SpacesPlugin);
