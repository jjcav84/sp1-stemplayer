//! SP-1 Chorus — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::chorus::BbdChorus;
use std::sync::Arc;

pub struct ChorusPlugin {
    params: Arc<ChorusParams>,
    left: Option<BbdChorus>,
    right: Option<BbdChorus>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct ChorusParams {
    /// LFO rate — CE-1 territory sits under 1Hz, dimension-style higher
    #[id = "rate"]
    pub rate: FloatParam,
    /// peak delay deviation
    #[id = "depth"]
    pub depth: FloatParam,
    /// center delay — CE-1 sits ~5-8ms
    #[id = "base"]
    pub base: FloatParam,
    /// BBD companding soft-clip amount
    #[id = "saturation"]
    pub saturation: FloatParam,
    /// BBD clock bleed — audible on real units when dimmed
    #[id = "noise"]
    pub noise: FloatParam,
    /// dry/wet
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for ChorusParams {
    fn default() -> Self {
        Self {
            rate: FloatParam::new("Rate", 0.6, FloatRange::Linear { min: 0.05, max: 8.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            depth: FloatParam::new("Depth", 2.0, FloatRange::Linear { min: 0.0, max: 6.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            base: FloatParam::new("Base Delay", 6.0, FloatRange::Linear { min: 1.0, max: 15.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            saturation: FloatParam::new("Saturation", 0.3, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            noise: FloatParam::new("Clock Noise", 0.0003, FloatRange::Linear { min: 0.0, max: 0.005 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(4)),
            mix: FloatParam::new("Mix", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for ChorusPlugin {
    fn default() -> Self {
        Self { params: Arc::new(ChorusParams::default()), left: None, right: None, sr: None }
    }
}

impl ChorusPlugin {
    fn build(sr: f32) -> BbdChorus {
        BbdChorus::new(sr)
    }
}

impl Plugin for ChorusPlugin {
    const NAME: &'static str = "SP-1 Chorus";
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
        self.left = Some(Self::build(sr));
        self.right = Some(Self::build(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.left = Some(Self::build(sr));
            self.right = Some(Self::build(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let rate = self.params.rate.smoothed.next();
            let depth = self.params.depth.smoothed.next();
            let base = self.params.base.smoothed.next();
            let saturation = self.params.saturation.smoothed.next();
            let noise = self.params.noise.smoothed.next();
            let mix = self.params.mix.smoothed.next();
            let gain = self.params.output.smoothed.next();
            for ch in [&mut *left, &mut *right] {
                ch.set_rate(rate);
                ch.depth_ms = depth;
                ch.base_ms = base;
                ch.saturation = saturation;
                ch.noise_level = noise;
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

impl ClapPlugin for ChorusPlugin {
    const CLAP_ID: &'static str = "com.sp1.chorus";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Bucket-brigade chorus — companding, clock bleed, and all");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Chorus];
}

impl Vst3Plugin for ChorusPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1chorus0000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

nice_export_clap!(ChorusPlugin);
nice_export_vst3!(ChorusPlugin);
