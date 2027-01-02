//! SP-1 Press — lookahead brickwall limiter with smoothed gain trajectory.
use nice_plug::prelude::*;
use sp1_dsp::effects::press::Press;
use std::sync::Arc;

pub struct PressPlugin {
    params: Arc<PressParams>,
    fx: Option<Press>,
    sr: Option<f32>,
    built_release: f32,
}

#[derive(Params)]
pub struct PressParams {
    /// release — arrangement-safe long times are the sp1 doctrine
    #[id = "release"]
    pub release: FloatParam,
    /// brickwall ceiling — offline chain runs 0.89 on the mix
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for PressParams {
    fn default() -> Self {
        Self {
            release: FloatParam::new("Release", 80.0, FloatRange::Skewed {
                min: 5.0,
                max: 500.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(50.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            ceiling: FloatParam::new("Ceiling", 0.89, FloatRange::Linear { min: 0.1, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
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

impl Default for PressPlugin {
    fn default() -> Self {
        Self { params: Arc::new(PressParams::default()), fx: None, sr: None, built_release: 80.0 }
    }
}

impl PressPlugin {
    fn build(sr: f32, p: &PressParams) -> Press {
        Press::with_sr(sr, p.release.value(), 1.0)
    }
}

impl Plugin for PressPlugin {
    const NAME: &'static str = "SP-1 Press";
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
        self.fx = Some(Press::with_sr(sr, self.params.release.value(), self.params.ceiling.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Press::with_sr(sr, self.params.release.value(), self.params.ceiling.value()));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        // release coefficient is constructor-baked — rebuild when it moves
        let rel = self.params.release.value();
        if (rel - self.built_release).abs() > 0.5 {
            self.built_release = rel;
            if let Some(sr) = self.sr {
                self.fx = Some(Press::with_sr(sr, rel, self.params.ceiling.value()));
            }
        }
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let ceil = self.params.ceiling.smoothed.next();
            fx.set_ceiling(ceil);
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

impl ClapPlugin for PressPlugin {
    const CLAP_ID: &'static str = "com.sp1.press";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Lookahead brickwall limiter — anticipatory gain, no in-cycle distortion");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for PressPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1press00000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Mastering];
}

nice_export_clap!(PressPlugin);
nice_export_vst3!(PressPlugin);
