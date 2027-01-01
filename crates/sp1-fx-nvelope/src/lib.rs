//! SP-1 nvelope — elysia nvelope transient shaper — differential envelope, no threshold
use nice_plug::prelude::*;
use sp1_dsp::machines::nvelope::Nvelope;
use std::sync::Arc;

pub struct NvelopePlugin {
    params: Arc<NvelopeParams>,
    fx: Option<Nvelope>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct NvelopeParams {
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "sustain"]
    pub sustain: FloatParam,
    #[id = "freqa"]
    pub freqa: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for NvelopeParams {
    fn default() -> Self {
        Self {
            attack: FloatParam::new("Attack", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            sustain: FloatParam::new("Sustain", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            freqa: FloatParam::new("Freq A", 100.0, FloatRange::Linear { min: 20.0, max: 1000.0 })
                .with_unit(" Hz")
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

impl Default for NvelopePlugin {
    fn default() -> Self {
        Self { params: Arc::new(NvelopeParams::default()), fx: None, sr: None }
    }
}

impl Plugin for NvelopePlugin {
    const NAME: &'static str = "SP-1 nvelope";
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
        self.fx = Some(Nvelope::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Nvelope::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        fx.l.attack = self.params.attack.value();
        fx.r.attack = self.params.attack.value();
        fx.l.sustain = self.params.sustain.value();
        fx.r.sustain = self.params.sustain.value();
        fx.l.freq_a_hz = self.params.freqa.value();
        fx.r.freq_a_hz = self.params.freqa.value();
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

impl ClapPlugin for NvelopePlugin {
    const CLAP_ID: &'static str = "com.sp1.nvelope";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("elysia nvelope transient shaper — differential envelope, no threshold");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for NvelopePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1nvelope000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(NvelopePlugin);
nice_export_vst3!(NvelopePlugin);
