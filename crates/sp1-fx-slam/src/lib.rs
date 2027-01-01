//! SP-1 SLAM — Manley SLAM! stereo limiter — optical glue then FET brickwall
use nice_plug::prelude::*;
use sp1_dsp::machines::manley_slam::Slam;
use std::sync::Arc;

pub struct SlamPlugin {
    params: Arc<SlamParams>,
    fx: Option<Slam>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct SlamParams {
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    #[id = "opto"]
    pub opto: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for SlamParams {
    fn default() -> Self {
        Self {
            drive: FloatParam::new("SLAM Drive", 1.2, FloatRange::Linear { min: 0.5, max: 4.0 })
                
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            ceiling: FloatParam::new("Ceiling", 0.7, FloatRange::Linear { min: 0.3, max: 1.0 })
                
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            opto: FloatParam::new("Opto Threshold", 0.5, FloatRange::Linear { min: 0.1, max: 1.0 })
                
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

impl Default for SlamPlugin {
    fn default() -> Self {
        Self { params: Arc::new(SlamParams::default()), fx: None, sr: None }
    }
}

impl Plugin for SlamPlugin {
    const NAME: &'static str = "SP-1 SLAM";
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
        self.fx = Some(Slam::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Slam::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        fx.drive = self.params.drive.value();
        fx.fet_l.threshold = self.params.ceiling.value();
        fx.fet_r.threshold = self.params.ceiling.value();
        fx.elop_l.threshold = self.params.opto.value();
        fx.elop_r.threshold = self.params.opto.value();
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

impl ClapPlugin for SlamPlugin {
    const CLAP_ID: &'static str = "com.sp1.slam";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Manley SLAM! stereo limiter — optical glue then FET brickwall");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for SlamPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1slam000000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(SlamPlugin);
nice_export_vst3!(SlamPlugin);
