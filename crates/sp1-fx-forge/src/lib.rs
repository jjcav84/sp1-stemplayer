//! SP-1 Forge — Distressor-topology compressor: fast VCA envelope,
//! ratios to brickwall "nuke", high-pass detector, and the signature
//! harmonic generation modes (Dist2 even-order / Dist3 odd-order).
use nice_plug::prelude::*;
use sp1_dsp::effects::forge::{Forge, HarmonicMode};
use std::sync::Arc;

pub struct ForgePlugin {
    params: Arc<ForgeParams>,
    fl: Option<Forge>,
    fr: Option<Forge>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct ForgeParams {
    /// input drive into the detector and harmonic path
    #[id = "input"]
    pub input: FloatParam,
    /// threshold — where compression begins
    #[id = "thresh"]
    pub threshold: FloatParam,
    /// ratio — 1:1 up to 20:1; nuke overrides everything
    #[id = "ratio"]
    pub ratio: FloatParam,
    /// attack time — the Distressor goes FAST
    #[id = "attack"]
    pub attack: FloatParam,
    /// release time
    #[id = "release"]
    pub release: FloatParam,
    /// knee width — 0 is hard
    #[id = "knee"]
    pub knee: FloatParam,
    /// nuke — brickwall mode, all buttons in
    #[id = "nuke"]
    pub nuke: IntParam,
    /// harmonic mode — 0 clean, 1 Dist2 even-order, 2 Dist3 odd-order
    #[id = "harmonic"]
    pub harmonic: IntParam,
    /// harmonic drive — how hard the generation curve is pushed
    #[id = "harmdrive"]
    pub harm_drive: FloatParam,
    /// detector high-pass — kick drums stop pumping the compression
    #[id = "dethpf"]
    pub det_hpf: IntParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for ForgeParams {
    fn default() -> Self {
        Self {
            input: FloatParam::new(
                "Input",
                util::db_to_gain(0.0),
                FloatRange::Skewed {
                    min: util::db_to_gain(-12.0),
                    max: util::db_to_gain(24.0),
                    factor: FloatRange::gain_skew_factor(-12.0, 24.0),
                },
            )
            .with_smoother(SmoothingStyle::Logarithmic(30.0))
            .with_unit(" dB")
            .with_value_to_string(formatters::v2s_f32_gain_to_db(2))
            .with_string_to_value(formatters::s2v_f32_gain_to_db()),
            threshold: FloatParam::new("Threshold", -20.0, FloatRange::Linear { min: -50.0, max: 0.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            ratio: FloatParam::new("Ratio", 4.0, FloatRange::Linear { min: 1.0, max: 20.0 })
                .with_unit(":1")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            attack: FloatParam::new(
                "Attack",
                0.05,
                FloatRange::Skewed { min: 0.05, max: 50.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(2)),
            release: FloatParam::new(
                "Release",
                200.0,
                FloatRange::Skewed { min: 20.0, max: 2000.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            knee: FloatParam::new("Knee", 6.0, FloatRange::Linear { min: 0.0, max: 12.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            nuke: IntParam::new("Nuke", 0, IntRange::Linear { min: 0, max: 1 }),
            harmonic: IntParam::new("Harmonics", 0, IntRange::Linear { min: 0, max: 2 }),
            harm_drive: FloatParam::new("Harmonic Drive", 1.0, FloatRange::Linear { min: 0.5, max: 4.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            det_hpf: IntParam::new("Detector HPF", 0, IntRange::Linear { min: 0, max: 1 }),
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

impl Default for ForgePlugin {
    fn default() -> Self {
        Self { params: Arc::new(ForgeParams::default()), fl: None, fr: None, sr: None }
    }
}

impl ForgePlugin {
    fn rebuild(&mut self, sr: f32) {
        self.fl = Some(Forge::new(sr));
        self.fr = Some(Forge::new(sr));
    }

    fn apply(fx: &mut Forge, p: &ForgeParams) {
        fx.threshold_db = p.threshold.value();
        fx.ratio = p.ratio.value();
        fx.knee_db = p.knee.value();
        fx.nuke = p.nuke.value() == 1;
        fx.harmonic = match p.harmonic.value() {
            1 => HarmonicMode::Even,
            2 => HarmonicMode::Odd,
            _ => HarmonicMode::Clean,
        };
        fx.drive = p.harm_drive.value();
        fx.det_hpf_on = p.det_hpf.value() == 1;
        fx.set_attack_ms(p.attack.value());
        fx.set_release_ms(p.release.value());
    }
}

impl Plugin for ForgePlugin {
    const NAME: &'static str = "SP-1 Forge";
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
            let inp = self.params.input.smoothed.next();
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let outl = fl.tick(l * inp);
            let outr = fr.tick(r * inp);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for ForgePlugin {
    const CLAP_ID: &'static str = "com.sp1.forge";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Distressor-topology harmonic crush compressor");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Compressor];
}

impl Vst3Plugin for ForgePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1forge00000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(ForgePlugin);
nice_export_vst3!(ForgePlugin);
