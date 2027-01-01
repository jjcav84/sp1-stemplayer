//! SP-1 Foundry — Shadow Hills Mastering Compressor: optical stage into
//! discrete VCA stage into the switchable transformer matrix
//! (nickel / iron / steel). two compressors in series, then the output
//! gain stage becomes a choice of vintage console transformers.
use nice_plug::prelude::*;
use sp1_dsp::machines::foundry::{FoundryChannel, Transformer};
use std::sync::Arc;

pub struct FoundryPlugin {
    params: Arc<FoundryParams>,
    fl: Option<FoundryChannel>,
    fr: Option<FoundryChannel>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct FoundryParams {
    /// optical amount — the single knob: deeper = lower threshold + higher ratio together
    #[id = "optical"]
    pub optical: FloatParam,
    /// optical stage bypass
    #[id = "opton"]
    pub optical_on: IntParam,
    /// discrete VCA threshold
    #[id = "thresh"]
    pub threshold: FloatParam,
    /// ratio step — 0: 1.2, 1: 2, 2: 3, 3: 4, 4: 6, 5: Flood(20)
    #[id = "ratiostep"]
    pub ratio_step: IntParam,
    /// discrete attack time
    #[id = "attack"]
    pub attack: FloatParam,
    /// discrete recover time
    #[id = "recover"]
    pub recover: FloatParam,
    /// dual-stage release — program-dependent recovery like the hardware switch
    #[id = "dualrel"]
    pub dual_release: IntParam,
    /// discrete stage bypass
    #[id = "discreteon"]
    pub discrete_on: IntParam,
    /// output transformer — 0 nickel (airy), 1 iron (smooth), 2 steel (thick)
    #[id = "xfmr"]
    pub transformer: IntParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for FoundryParams {
    fn default() -> Self {
        Self {
            optical: FloatParam::new("Optical Amount", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            optical_on: IntParam::new("Optical Stage", 1, IntRange::Linear { min: 0, max: 1 }),
            threshold: FloatParam::new("Discrete Threshold", -6.0, FloatRange::Linear { min: -30.0, max: 0.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            ratio_step: IntParam::new("Ratio", 1, IntRange::Linear { min: 0, max: 5 }),
            attack: FloatParam::new(
                "Attack",
                1.0,
                FloatRange::Skewed { min: 0.1, max: 50.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),
            recover: FloatParam::new(
                "Recover",
                400.0,
                FloatRange::Skewed { min: 20.0, max: 2000.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            dual_release: IntParam::new("Dual-Stage Release", 0, IntRange::Linear { min: 0, max: 1 }),
            discrete_on: IntParam::new("Discrete Stage", 1, IntRange::Linear { min: 0, max: 1 }),
            transformer: IntParam::new("Transformer", 2, IntRange::Linear { min: 0, max: 2 }),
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

impl Default for FoundryPlugin {
    fn default() -> Self {
        Self { params: Arc::new(FoundryParams::default()), fl: None, fr: None, sr: None }
    }
}

impl FoundryPlugin {
    fn rebuild(&mut self, sr: f32) {
        self.fl = Some(FoundryChannel::new(sr));
        self.fr = Some(FoundryChannel::new(sr));
    }

    fn apply(fx: &mut FoundryChannel, p: &FoundryParams) {
        fx.optical.amount = p.optical.value();
        fx.optical_on = p.optical_on.value() == 1;
        fx.discrete.threshold = util::db_to_gain(p.threshold.value());
        fx.discrete.ratio_idx = p.ratio_step.value() as usize;
        fx.discrete.attack_ms = p.attack.value();
        fx.discrete.recover_ms = p.recover.value();
        fx.discrete.dual_stage_release = p.dual_release.value() == 1;
        fx.discrete_on = p.discrete_on.value() == 1;
        fx.transformer.select = match p.transformer.value() {
            0 => Transformer::Nickel,
            1 => Transformer::Iron,
            _ => Transformer::Steel,
        };
    }
}

impl Plugin for FoundryPlugin {
    const NAME: &'static str = "SP-1 Foundry";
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
        self.sr = Some(buffer_config.sample_rate);
        self.rebuild(buffer_config.sample_rate);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.rebuild(sr);
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(fl), Some(fr)) = (self.fl.as_mut(), self.fr.as_mut()) else {
            return ProcessStatus::Normal;
        };
        let p = self.params.as_ref();
        Self::apply(fl, p);
        Self::apply(fr, p);
        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let outl = fl.tick(l);
            let outr = fr.tick(r);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for FoundryPlugin {
    const CLAP_ID: &'static str = "com.sp1.foundry";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Shadow Hills mastering compressor — optical, discrete VCA, transformer matrix");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Compressor];
}

impl Vst3Plugin for FoundryPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1foundry000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(FoundryPlugin);
nice_export_vst3!(FoundryPlugin);
