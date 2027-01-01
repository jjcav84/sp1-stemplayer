//! SP-1 Harmonizer — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::harmonizer::Harmonizer;
use std::sync::Arc;

pub struct HarmonizerPlugin {
    params: Arc<HarmonizerParams>,
    left: Option<Harmonizer>,
    right: Option<Harmonizer>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct HarmonizerParams {
    /// symmetric spread: +/- this many cents
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "leftdelay"]
    pub left_delay: FloatParam,
    #[id = "rightdelay"]
    pub right_delay: FloatParam,
    /// H910-style regeneration — turn up for the granular cascades
    #[id = "feedback"]
    pub feedback: FloatParam,
    /// 0 = mono, 1 = hard split
    #[id = "width"]
    pub width: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for HarmonizerParams {
    fn default() -> Self {
        Self {
            detune: FloatParam::new("Detune", 12.0, FloatRange::Linear { min: 0.0, max: 50.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" cents")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            left_delay: FloatParam::new("Left Delay", 12.0, FloatRange::Linear { min: 0.0, max: 60.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            right_delay: FloatParam::new("Right Delay", 19.0, FloatRange::Linear { min: 0.0, max: 60.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            feedback: FloatParam::new("Feedback", 0.0, FloatRange::Linear { min: 0.0, max: 0.9 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            width: FloatParam::new("Width", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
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

impl Default for HarmonizerPlugin {
    fn default() -> Self {
        Self { params: Arc::new(HarmonizerParams::default()), left: None, right: None, sr: None }
    }
}

impl Plugin for HarmonizerPlugin {
    const NAME: &'static str = "SP-1 Harmonizer";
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
        self.left = Some(Harmonizer::new(sr));
        self.right = Some(Harmonizer::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.left = Some(Harmonizer::new(sr));
            self.right = Some(Harmonizer::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let detune = self.params.detune.smoothed.next();
            let ld = self.params.left_delay.smoothed.next();
            let rd = self.params.right_delay.smoothed.next();
            let fb = self.params.feedback.smoothed.next();
            let width = self.params.width.smoothed.next();
            let mix = self.params.mix.smoothed.next();
            let gain = self.params.output.smoothed.next();
            for ch in [&mut *left, &mut *right] {
                ch.set_detune(detune);
                ch.left_delay_ms = ld;
                ch.right_delay_ms = rd;
                ch.feedback = fb;
                ch.width = width;
                ch.mix = mix;
            }
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let in_l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let in_r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let [hl, _] = left.tick(in_l);
            let [_, hr] = right.tick(in_r);
            if let Some(s) = samples.get_mut(0) { *s = hl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = hr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for HarmonizerPlugin {
    const CLAP_ID: &'static str = "com.sp1.harmonizer";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("H910-style dual detune delay — spread, regeneration, cascades");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::PitchShifter];
}

impl Vst3Plugin for HarmonizerPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1harmonizer000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(HarmonizerPlugin);
nice_export_vst3!(HarmonizerPlugin);
