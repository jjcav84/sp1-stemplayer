//! SP-1 Pendulum — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::pendulum::PendulumFx;
use std::sync::Arc;

pub struct PendulumPlugin {
    params: Arc<PendulumParams>,
    fx: Option<PendulumFx>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct PendulumParams {
    /// swing rate — offline 0.11 Hz
    #[id = "rate"]
    pub rate: FloatParam,
    /// swing width — offline 0.8
    #[id = "depth"]
    pub depth: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for PendulumParams {
    fn default() -> Self {
        Self {
            rate: FloatParam::new("Rate", 0.11, FloatRange::Skewed { min: 0.02, max: 4.0, factor: FloatRange::skew_factor(-1.5) })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            depth: FloatParam::new("Depth", 0.8, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for PendulumPlugin {
    fn default() -> Self {
        Self { params: Arc::new(PendulumParams::default()), fx: None, sr: None }
    }
}

impl Plugin for PendulumPlugin {
    const NAME: &'static str = "SP-1 Pendulum";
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
        self.fx = Some(PendulumFx::with_sr(sr, p.rate.value(), p.depth.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            let p = &self.params;
        self.fx = Some(PendulumFx::with_sr(sr, p.rate.value(), p.depth.value()));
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

impl ClapPlugin for PendulumPlugin {
    const CLAP_ID: &'static str = "com.sp1.pendulum";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Sine-law auto-panner — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for PendulumPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1pendulum00001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Spatial];
}

nice_export_clap!(PendulumPlugin);
nice_export_vst3!(PendulumPlugin);
