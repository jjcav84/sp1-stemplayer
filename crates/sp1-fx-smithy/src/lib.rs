//! SP-1 Smithy — the Neve channel: transformer input saturation that hits
//! lows hardest (∝ V/f), the inductor-based mid band that rings where
//! capacitor EQs can't, and class-A even-harmonic curvature throughout.
use nice_plug::prelude::*;
use sp1_dsp::machines::smithy::SmithyChannel;
use std::sync::Arc;

pub struct SmithyPlugin {
    params: Arc<SmithyParams>,
    fl: Option<SmithyChannel>,
    fr: Option<SmithyChannel>,
    sr: Option<f32>,
    // EQ bands rebuild filter state when set — applying them every block
    // would click at block boundaries and kill automation. cache and compare
    applied: [f32; 4],
}

#[derive(Params)]
pub struct SmithyParams {
    /// input drive into the iron — more voltage, deeper saturation
    #[id = "drive"]
    pub drive: FloatParam,
    /// low shelf at 110Hz
    #[id = "low"]
    pub low: FloatParam,
    /// mid frequency — the inductor band
    #[id = "midfreq"]
    pub mid_freq: FloatParam,
    /// mid gain — boost it and hear the inductor ring
    #[id = "midgain"]
    pub mid_gain: FloatParam,
    /// high shelf at 10kHz
    #[id = "high"]
    pub high: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for SmithyParams {
    fn default() -> Self {
        Self {
            drive: FloatParam::new("Drive", 1.4, FloatRange::Linear { min: 0.5, max: 4.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            low: FloatParam::new("Low 110Hz", 0.0, FloatRange::Linear { min: -16.0, max: 16.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            mid_freq: FloatParam::new(
                "Mid Freq",
                1600.0,
                FloatRange::Skewed { min: 360.0, max: 7200.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" Hz")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            mid_gain: FloatParam::new("Mid Gain", 0.0, FloatRange::Linear { min: -18.0, max: 18.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            high: FloatParam::new("High 10kHz", 0.0, FloatRange::Linear { min: -16.0, max: 16.0 })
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

impl Default for SmithyPlugin {
    fn default() -> Self {
        Self { params: Arc::new(SmithyParams::default()), fl: None, fr: None, sr: None, applied: [f32::NAN; 4] }
    }
}

impl SmithyPlugin {
    fn rebuild(&mut self, sr: f32) {
        self.fl = Some(SmithyChannel::new(sr));
        self.fr = Some(SmithyChannel::new(sr));
    }

    /// both stereo channels share identical settings — one cache serves both.
    /// scalar fields are cheap; filter rebuilds are not — they zero state,
    /// which clicks at block boundaries and breaks host automation
    fn apply_both(fl: &mut SmithyChannel, fr: &mut SmithyChannel, p: &SmithyParams, applied: &mut [f32; 4]) {
        fl.drive = p.drive.value();
        fr.drive = p.drive.value();
        let want = [p.low.value(), p.mid_freq.value(), p.mid_gain.value(), p.high.value()];
        if want[0] != applied[0] {
            fl.set_low(want[0]);
            fr.set_low(want[0]);
        }
        if want[1] != applied[1] || want[2] != applied[2] {
            fl.set_mid(want[1], want[2]);
            fr.set_mid(want[1], want[2]);
        }
        if want[3] != applied[3] {
            fl.set_high(want[3]);
            fr.set_high(want[3]);
        }
        *applied = want;
    }
}

impl Plugin for SmithyPlugin {
    const NAME: &'static str = "SP-1 Smithy";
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
        Self::apply_both(fl, fr, p, &mut self.applied);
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

impl ClapPlugin for SmithyPlugin {
    const CLAP_ID: &'static str = "com.sp1.smithy";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Neve channel — transformer iron, inductor mid EQ, class-A gain");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Equalizer];
}

impl Vst3Plugin for SmithyPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1smithy0000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nice_export_clap!(SmithyPlugin);
nice_export_vst3!(SmithyPlugin);
