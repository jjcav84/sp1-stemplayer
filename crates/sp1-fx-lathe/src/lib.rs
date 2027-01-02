//! SP-1 Lathe — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::lathe::Svf;
use std::sync::Arc;

pub struct LathePlugin {
    params: Arc<LatheParams>,
    fx_l: Option<Svf>,
    fx_r: Option<Svf>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct LatheParams {
    /// sweep center — the offline chain runs bass at 700 Hz
    #[id = "cutoff"]
    pub basecut: FloatParam,
    /// resonance — offline 0.55
    #[id = "resonance"]
    pub res: FloatParam,
    /// sweep depth — offline 0.5
    #[id = "depth"]
    pub depth: FloatParam,
    /// sweep rate — offline 0.09 Hz, a many-second cycle
    #[id = "rate"]
    pub lforate: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for LatheParams {
    fn default() -> Self {
        Self {
            basecut: FloatParam::new("Cutoff", 700.0, FloatRange::Skewed { min: 80.0, max: 8000.0, factor: FloatRange::skew_factor(-2.0) })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_value_to_string(formatters::v2s_f32_hz_then_khz(1))
                .with_string_to_value(formatters::s2v_f32_hz_then_khz()),
            res: FloatParam::new("Resonance", 0.55, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            depth: FloatParam::new("Depth", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            lforate: FloatParam::new("Rate", 0.09, FloatRange::Skewed { min: 0.01, max: 4.0, factor: FloatRange::skew_factor(-1.5) })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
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

impl Default for LathePlugin {
    fn default() -> Self {
        Self { params: Arc::new(LatheParams::default()), fx_l: None, fx_r: None, sr: None }
    }
}

impl Plugin for LathePlugin {
    const NAME: &'static str = "SP-1 Lathe";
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
        self.fx_l = Some(Svf::with_sr(sr, p.basecut.value(), p.res.value(), p.depth.value(), p.lforate.value()));
        self.fx_r = Some(Svf::with_sr(sr, p.basecut.value(), p.res.value(), p.depth.value(), p.lforate.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            let p = &self.params;
        self.fx_l = Some(Svf::with_sr(sr, p.basecut.value(), p.res.value(), p.depth.value(), p.lforate.value()));
        self.fx_r = Some(Svf::with_sr(sr, p.basecut.value(), p.res.value(), p.depth.value(), p.lforate.value()));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(fl), Some(fr)) = (self.fx_l.as_mut(), self.fx_r.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            fl.basecut = self.params.basecut.smoothed.next();
            fr.basecut = fl.basecut;
            fl.res = self.params.res.smoothed.next();
            fr.res = fl.res;
            fl.depth = self.params.depth.smoothed.next();
            fr.depth = fl.depth;
            fl.lforate = self.params.lforate.smoothed.next();
            fr.lforate = fl.lforate;
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            if let Some(s) = samples.get_mut(0) { *s = fl.tick(clean(*s)) * gain; }
            if let Some(s) = samples.get_mut(1) { *s = fr.tick(clean(*s)) * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for LathePlugin {
    const CLAP_ID: &'static str = "com.sp1.lathe";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Resonant SVF sweep — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for LathePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1lathe00000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Filter];
}

nice_export_clap!(LathePlugin);
nice_export_vst3!(LathePlugin);
