//! SP-1 Comp — stereo-linked compressor, arrangement-safe doctrine.
use nice_plug::prelude::*;
use sp1_dsp::effects::comp::Comp;
use std::sync::Arc;

pub struct CompPlugin {
    params: Arc<CompParams>,
    fx: Option<Comp>,
    sr: Option<f32>,
    built_ar: (f32, f32),
}

#[derive(Params)]
pub struct CompParams {
    #[id = "attack"]
    pub attack: FloatParam,
    /// arrangement-safe long releases are the sp1 doctrine
    #[id = "release"]
    pub release: FloatParam,
    #[id = "thresh"]
    pub thresh: FloatParam,
    #[id = "ratio"]
    pub ratio: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for CompParams {
    fn default() -> Self {
        Self {
            attack: FloatParam::new("Attack", 10.0, FloatRange::Skewed {
                min: 0.1,
                max: 100.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            release: FloatParam::new("Release", 200.0, FloatRange::Skewed {
                min: 20.0,
                max: 2000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(50.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            thresh: FloatParam::new("Threshold", -18.0, FloatRange::Linear { min: -60.0, max: 0.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            ratio: FloatParam::new("Ratio", 3.0, FloatRange::Linear { min: 1.0, max: 20.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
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

impl Default for CompPlugin {
    fn default() -> Self {
        Self { params: Arc::new(CompParams::default()), fx: None, sr: None, built_ar: (10.0, 200.0) }
    }
}

impl CompPlugin {
    fn build(sr: f32, p: &CompParams) -> Comp {
        Comp::with_sr(sr, p.attack.value(), p.release.value(), p.thresh.value(), p.ratio.value())
    }
}

impl Plugin for CompPlugin {
    const NAME: &'static str = "SP-1 Comp";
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
        self.fx = Some(Self::build(sr, &self.params));
        self.built_ar = (self.params.attack.value(), self.params.release.value());
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Self::build(sr, &self.params));
            self.built_ar = (self.params.attack.value(), self.params.release.value());
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        // attack/release coefficients are constructor-baked — rebuild when they move
        let ar = (self.params.attack.value(), self.params.release.value());
        if (ar.0 - self.built_ar.0).abs() > 0.05 || (ar.1 - self.built_ar.1).abs() > 1.0 {
            self.built_ar = ar;
            if let Some(sr) = self.sr {
                self.fx = Some(Comp::with_sr(sr, ar.0, ar.1, self.params.thresh.value(), self.params.ratio.value()));
            }
        }
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let thresh = self.params.thresh.smoothed.next();
            let ratio = self.params.ratio.smoothed.next();
            let gain = self.params.output.smoothed.next();
            fx.set_thresh_ratio(thresh, ratio);
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let peak = l.abs().max(r.abs());
            let g = fx.gain(peak);
            if let Some(s) = samples.get_mut(0) { *s = l * g * gain; }
            if let Some(s) = samples.get_mut(1) { *s = r * g * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for CompPlugin {
    const CLAP_ID: &'static str = "com.sp1.comp";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Stereo-linked compressor — arrangement-safe long-release doctrine");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for CompPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1comp000000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(CompPlugin);
nice_export_vst3!(CompPlugin);
