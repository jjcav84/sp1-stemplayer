//! SP-1 Caliper — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::caliper::CaliperFx;
use std::sync::Arc;

pub struct CaliperPlugin {
    params: Arc<CaliperParams>,
    fx: Option<CaliperFx>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct CaliperParams {
    /// presence bell gain at 900 Hz — offline +2.2 dB
    #[id = "presence"]
    pub presence: FloatParam,
    /// air gain at 10 kHz — offline +1.8 dB
    #[id = "air"]
    pub air: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for CaliperParams {
    fn default() -> Self {
        Self {
            presence: FloatParam::new("Presence", 2.2, FloatRange::Linear { min: -6.0, max: 8.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            air: FloatParam::new("Air", 1.8, FloatRange::Linear { min: -6.0, max: 8.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),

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

impl Default for CaliperPlugin {
    fn default() -> Self {
        Self { params: Arc::new(CaliperParams::default()), fx: None, sr: None }
    }
}

impl Plugin for CaliperPlugin {
    const NAME: &'static str = "SP-1 Caliper";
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
        let p = &self.params;
        self.fx = Some(CaliperFx::with_sr(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            let p = &self.params;
        self.fx = Some(CaliperFx::with_sr(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let pg = self.params.presence.value();
            let ag = self.params.air.value();
            if (pg - fx.presence_gain).abs() > 1e-4 || (ag - fx.air_gain).abs() > 1e-4 {
                fx.presence_gain = pg;
                fx.air_gain = ag;
                fx.update_params();
            }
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

impl ClapPlugin for CaliperPlugin {
    const CLAP_ID: &'static str = "com.sp1.caliper";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Presence and air tone EQ — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for CaliperPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1caliper000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nice_export_clap!(CaliperPlugin);
nice_export_vst3!(CaliperPlugin);
