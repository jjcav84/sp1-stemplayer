//! SP-1 Transfer — vinyl cutting-safety chain: elliptical constraint + acceleration limiter.
use nice_plug::prelude::*;
use sp1_dsp::effects::transfer::{AccelLimiter, Elliptical};
use std::sync::Arc;

pub struct TransferPlugin {
    params: Arc<TransferParams>,
    elliptical: Option<Elliptical>,
    accel_l: Option<AccelLimiter>,
    accel_r: Option<AccelLimiter>,
    sr: Option<f32>,
    built_knee: f32,
    built_ceiling: f32,
    built_depth: f32,
}

#[derive(Params)]
pub struct TransferParams {
    /// elliptical knee — low-band side collapses below this; 60-300Hz typical
    #[id = "knee"]
    pub knee: FloatParam,
    /// acceleration ceiling in per-sample units — cutterhead slew limit;
    /// a full-scale 10kHz sine accelerates ~0.017 at 48k, so the operative
    /// zone is 0.005-0.05
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    /// how hard the limiter attenuates offending HF
    #[id = "depth"]
    pub depth: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for TransferParams {
    fn default() -> Self {
        Self {
            knee: FloatParam::new("Elliptical Knee", 120.0, FloatRange::Linear { min: 60.0, max: 300.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            ceiling: FloatParam::new("Accel Ceiling", 0.02, FloatRange::Skewed {
                min: 0.002,
                max: 0.1,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Logarithmic(30.0))
                .with_value_to_string(formatters::v2s_f32_rounded(4)),
            depth: FloatParam::new("Limit Depth", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for TransferPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(TransferParams::default()),
            elliptical: None,
            accel_l: None,
            accel_r: None,
            sr: None,
            built_knee: 120.0,
            built_ceiling: 0.02,
            built_depth: 0.5,
        }
    }
}

impl TransferPlugin {
    fn build(&mut self, sr: f32) {
        self.built_knee = self.params.knee.value();
        self.built_ceiling = self.params.ceiling.value();
        self.built_depth = self.params.depth.value();
        self.elliptical = Some(Elliptical::new(sr, self.params.knee.value()));
        self.accel_l = Some(AccelLimiter::new(sr, self.params.ceiling.value(), self.params.depth.value()));
        self.accel_r = Some(AccelLimiter::new(sr, self.params.ceiling.value(), self.params.depth.value()));
    }
}

impl Plugin for TransferPlugin {
    const NAME: &'static str = "SP-1 Transfer";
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
        // constructor-baked coefficients — rebuild on material param change.
        // checked once per block, not per sample: coefficient rebuilds allocate.
        let knee = self.params.knee.value();
        let ceil = self.params.ceiling.value();
        let dep = self.params.depth.value();
        let sr = self.sr.unwrap_or(48000.0);
        if (knee - self.built_knee).abs() > 1.0 {
            self.built_knee = knee;
            if let Some(e) = self.elliptical.as_mut() { *e = Elliptical::new(sr, knee); }
        }
        if (ceil - self.built_ceiling).abs() > 0.0005 || (dep - self.built_depth).abs() > 0.01 {
            self.built_ceiling = ceil;
            self.built_depth = dep;
            if let Some(a) = self.accel_l.as_mut() { *a = AccelLimiter::new(sr, ceil, dep); }
            if let Some(a) = self.accel_r.as_mut() { *a = AccelLimiter::new(sr, ceil, dep); }
        }
        let (Some(ell), Some(al), Some(ar)) = (self.elliptical.as_mut(), self.accel_l.as_mut(), self.accel_r.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let [el, er] = ell.tick(l, r);
            let outl = al.tick(el);
            let outr = ar.tick(er);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for TransferPlugin {
    const CLAP_ID: &'static str = "com.sp1.transfer";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vinyl cutting-safety — elliptical constraint and acceleration limiting");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for TransferPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1transfer00000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Mastering];
}

nice_export_clap!(TransferPlugin);
nice_export_vst3!(TransferPlugin);
