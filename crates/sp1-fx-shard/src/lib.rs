//! Shard — granular reverse echo. Stereo-linked (the grain engine is inherently stereo).
use nice_plug::prelude::*;
use sp1_dsp::effects::shard::ShardFx;
use std::sync::Arc;

pub struct ShardPlugin {
    params: Arc<ShardParams>,
    fx: Option<ShardFx>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct ShardParams {
    /// pitch of the crystals in semitones — the offline chain runs pads at +12
    #[id = "pitch"]
    pub semitones: FloatParam,
    /// crystal regeneration — the offline chain runs 0.4
    #[id = "feedback"]
    pub feedback: FloatParam,
    /// grain length in milliseconds — fixed grain buffer, runtime-adjustable within the preallocated max
    #[id = "grain"]
    pub grain_ms: FloatParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for ShardParams {
    fn default() -> Self {
        Self {
            semitones: FloatParam::new("Pitch", 12.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_smoother(SmoothingStyle::Linear(80.0))
                .with_unit(" st")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            feedback: FloatParam::new("Feedback", 0.4, FloatRange::Linear { min: 0.0, max: 0.9 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(1))
                .with_string_to_value(formatters::s2v_f32_percentage()),
            grain_ms: FloatParam::new("Grain", 85.0, FloatRange::Skewed { min: 10.0, max: 250.0, factor: FloatRange::skew_factor(-1.0) })
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            mix: FloatParam::new("Mix", 0.4, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for ShardPlugin {
    fn default() -> Self {
        Self { params: Arc::new(ShardParams::default()), fx: None, sr: None }
    }
}

impl Plugin for ShardPlugin {
    const NAME: &'static str = "SP-1 Shard";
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
        // grain buffer preallocated for the maximum grain — runtime grain changes stay within it
        self.fx = Some(ShardFx::with_sr(
            sr,
            self.params.semitones.value(),
            self.params.grain_ms.value().min(250.0),
            self.params.feedback.value(),
            self.params.mix.value(),
        ));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(ShardFx::with_sr(
                sr,
                self.params.semitones.value(),
                self.params.grain_ms.value().min(250.0),
                self.params.feedback.value(),
                self.params.mix.value(),
            ));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else { return ProcessStatus::Normal; };
        for mut samples in buffer.iter_samples() {
            fx.set_semitones(self.params.semitones.smoothed.next());
            fx.feedback = self.params.feedback.smoothed.next();
            fx.mix = self.params.mix.smoothed.next();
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

impl ClapPlugin for ShardPlugin {
    const CLAP_ID: &'static str = "com.sp1.shard";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Granular reverse pitch-shifted echo — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::PitchShifter];
}

impl Vst3Plugin for ShardPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1shard00000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(ShardPlugin);
nice_export_vst3!(ShardPlugin);
