//! SP-1 Turbine — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::turbine::TurbineFx;
use std::sync::Arc;

pub struct TurbinePlugin {
    params: Arc<TurbineParams>,
    fx: Option<TurbineFx>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct TurbineParams {
    /// sweep rate — offline 0.07 Hz
    #[id = "rate"]
    pub rate: FloatParam,
    /// sweep depth — offline 0.6
    #[id = "depth"]
    pub depth: FloatParam,
    /// dry/wet — offline 0.45
    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for TurbineParams {
    fn default() -> Self {
        Self {
            rate: FloatParam::new("Rate", 0.07, FloatRange::Skewed { min: 0.01, max: 2.0, factor: FloatRange::skew_factor(-1.5) })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            depth: FloatParam::new("Depth", 0.6, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            mix: FloatParam::new("Mix", 0.45, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for TurbinePlugin {
    fn default() -> Self {
        Self { params: Arc::new(TurbineParams::default()), fx: None, sr: None }
    }
}

impl Plugin for TurbinePlugin {
    const NAME: &'static str = "SP-1 Turbine";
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
        self.fx = Some(TurbineFx::with_sr(sr, p.rate.value(), p.depth.value(), p.mix.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            let p = &self.params;
        self.fx = Some(TurbineFx::with_sr(sr, p.rate.value(), p.depth.value(), p.mix.value()));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            fx.rate = self.params.rate.smoothed.next();
            fx.depth = self.params.depth.smoothed.next();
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

impl ClapPlugin for TurbinePlugin {
    const CLAP_ID: &'static str = "com.sp1.turbine";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Six-stage allpass phaser — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for TurbinePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1turbine000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Modulation];
}

nice_export_clap!(TurbinePlugin);
nice_export_vst3!(TurbinePlugin);
