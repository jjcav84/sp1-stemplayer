//! SP-1 Boilerroom — darkened freeverb with L/R tuning spread.
use nice_plug::prelude::*;
use sp1_dsp::effects::boilerroom::Boilerroom;
use std::sync::Arc;

pub struct BoilerroomPlugin {
    params: Arc<BoilerroomParams>,
    left: Option<Boilerroom>,
    right: Option<Boilerroom>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct BoilerroomParams {
    /// room size — drives comb feedback (0.84 + room*0.12); offline chain 0.85
    #[id = "room"]
    pub room: FloatParam,
    #[id = "wet"]
    pub wet: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for BoilerroomParams {
    fn default() -> Self {
        Self {
            room: FloatParam::new("Room", 0.85, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(50.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            wet: FloatParam::new("Wet", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for BoilerroomPlugin {
    fn default() -> Self {
        Self { params: Arc::new(BoilerroomParams::default()), left: None, right: None, sr: None }
    }
}

impl BoilerroomPlugin {
    fn build(&mut self, sr: f32) {
        let room = self.params.room.value();
        let wet = self.params.wet.value();
        // L/R tuning spread 0/23 samples — the stereo image lives in the detuned combs
        self.left = Some(Boilerroom::new(sr, wet, room, 0));
        self.right = Some(Boilerroom::new(sr, wet, room, 23));
    }
}

impl Plugin for BoilerroomPlugin {
    const NAME: &'static str = "SP-1 Boilerroom";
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
        self.build(sr);
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.build(sr);
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let wet = self.params.wet.smoothed.next();
            let gain = self.params.output.smoothed.next();
            left.wet = wet;
            right.wet = wet;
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

impl ClapPlugin for BoilerroomPlugin {
    const CLAP_ID: &'static str = "com.sp1.boilerroom";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Darkened freeverb — 8 damped combs, series allpasses, 4k doctrine");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Reverb];
}

impl Vst3Plugin for BoilerroomPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1boilerroom000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nice_export_clap!(BoilerroomPlugin);
nice_export_vst3!(BoilerroomPlugin);
