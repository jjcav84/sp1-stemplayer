//! Crushdepth — the SP-1 machine-shop rack's brutal slow-release compressor.
//! Headless proof-of-life: parameters exposed to the host's generic UI.
use nice_plug::prelude::*;
use sp1_dsp::effects::crushdepth::Crushdepth;
use std::sync::Arc;

pub struct CrushdepthPlugin {
    params: Arc<CrushdepthParams>,
    /// created in activate() when the sample rate is known — one per channel,
    /// stereo-unlinked exactly like the offline chain
    left: Option<Crushdepth>,
    right: Option<Crushdepth>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct CrushdepthParams {
    /// input drive into the crusher, 1x..4x
    #[id = "crush"]
    pub crush: FloatParam,
    /// dry/wet — the offline chain runs drums at 0.6
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for CrushdepthParams {
    fn default() -> Self {
        Self {
            crush: FloatParam::new("Crush", 1.5, FloatRange::Linear { min: 1.0, max: 4.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" x")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            mix: FloatParam::new("Mix", 0.6, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for CrushdepthPlugin {
    fn default() -> Self {
        Self { params: Arc::new(CrushdepthParams::default()), left: None, right: None, sr: None }
    }
}

impl Plugin for CrushdepthPlugin {
    const NAME: &'static str = "SP-1 Crushdepth";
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
        let crush = self.params.crush.value();
        let mix = self.params.mix.value();
        self.left = Some(Crushdepth::with_sr(sr, crush, mix));
        self.right = Some(Crushdepth::with_sr(sr, crush, mix));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let (Some(sr), Some(crush), Some(mix)) = (self.sr, Some(self.params.crush.value()), Some(self.params.mix.value())) {
            self.left = Some(Crushdepth::with_sr(sr, crush, mix));
            self.right = Some(Crushdepth::with_sr(sr, crush, mix));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let crush = self.params.crush.smoothed.next();
            let mix = self.params.mix.smoothed.next();
            let gain = self.params.output.smoothed.next();
            left.crush = crush; right.crush = crush;
            left.mix = mix; right.mix = mix;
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

impl ClapPlugin for CrushdepthPlugin {
    const CLAP_ID: &'static str = "com.sp1.crushdepth";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Brutal slow-release compressor and grind — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Compressor];
}

impl Vst3Plugin for CrushdepthPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1crushdepth001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(CrushdepthPlugin);
nice_export_vst3!(CrushdepthPlugin);
