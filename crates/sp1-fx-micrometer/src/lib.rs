//! SP-1 Micrometer — ATC monitoring discipline as a plugin. the crossover
//! is phase-coherent Linkwitz-Riley — the bands sum back to the input,
//! which is what separates a real monitor from a filter bank. the
//! controller tools are truth tools: mono verifies compatibility, dim
//! is the conversation lever, band audition is the magnifying glass.
use nice_plug::prelude::*;
use sp1_dsp::machines::micrometer::Micrometer;
use std::sync::Arc;

pub struct MicrometerPlugin {
    params: Arc<MicrometerParams>,
    fl: Option<Micrometer>,
    fr: Option<Micrometer>,
    sr: Option<f32>,
    built_low: f32,
    built_high: f32,
}

#[derive(Params)]
pub struct MicrometerParams {
    /// mono — the mix compatibility verifier
    #[id = "mono"]
    pub mono: IntParam,
    /// dim — level drop for the conversation, in dB down
    #[id = "dim"]
    pub dim: FloatParam,
    /// cut — full mute
    #[id = "cut"]
    pub cut: IntParam,
    /// audition — 0 full range, 1 low band, 2 mid band, 3 high band solo
    #[id = "audition"]
    pub audition: IntParam,
    /// low/mid crossover frequency
    #[id = "xlow"]
    pub x_low: FloatParam,
    /// mid/high crossover frequency
    #[id = "xhigh"]
    pub x_high: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for MicrometerParams {
    fn default() -> Self {
        Self {
            mono: IntParam::new("Mono", 0, IntRange::Linear { min: 0, max: 1 }),
            dim: FloatParam::new("Dim", 0.0, FloatRange::Linear { min: -30.0, max: 0.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            cut: IntParam::new("Cut", 0, IntRange::Linear { min: 0, max: 1 }),
            audition: IntParam::new("Audition", 0, IntRange::Linear { min: 0, max: 3 }),
            x_low: FloatParam::new("Low Xover", 380.0, FloatRange::Linear { min: 100.0, max: 1000.0 })
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            x_high: FloatParam::new("High Xover", 3500.0, FloatRange::Linear { min: 1500.0, max: 8000.0 })
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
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

impl Default for MicrometerPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(MicrometerParams::default()),
            fl: None, fr: None, sr: None,
            built_low: 0.0, built_high: 0.0,
        }
    }
}

impl MicrometerPlugin {
    fn rebuild(&mut self, sr: f32, low: f32, high: f32) {
        self.fl = Some(Micrometer::new(sr, low, high));
        self.fr = Some(Micrometer::new(sr, low, high));
        self.built_low = low;
        self.built_high = high;
    }
}

impl Plugin for MicrometerPlugin {
    const NAME: &'static str = "SP-1 Micrometer";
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
        self.rebuild(buffer_config.sample_rate, 380.0, 3500.0);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            let low = self.params.x_low.value().min(self.params.x_high.value() * 0.5);
            let high = self.params.x_high.value().max(low * 2.0);
            self.rebuild(sr, low, high);
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        // crossover frequencies are structural — rebuild when they move.
        // constrained so low stays an octave+ below high, like real drivers
        let want_low = self.params.x_low.value().min(self.params.x_high.value() * 0.5);
        let want_high = self.params.x_high.value().max(want_low * 2.0);
        if (want_low - self.built_low).abs() > 1.0 || (want_high - self.built_high).abs() > 1.0 {
            if let Some(sr) = self.sr {
                self.rebuild(sr, want_low, want_high);
            }
        }
        let (Some(fl), Some(fr)) = (self.fl.as_mut(), self.fr.as_mut()) else {
            return ProcessStatus::Normal;
        };
        let mono = self.params.mono.value() == 1;
        let cut = self.params.cut.value() == 1;
        let dim_gain = util::db_to_gain(self.params.dim.value());
        let audition = self.params.audition.value();

        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let mut l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let mut r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            if mono {
                let m = (l + r) * 0.5;
                l = m;
                r = m;
            }
            let (lo_l, mid_l, hi_l) = fl.split(l);
            let (lo_r, mid_r, hi_r) = fr.split(r);
            // full range sums the coherent bands back — near-perfect
            // reconstruction is the entire point of the LR4 design
            let (mut outl, mut outr) = match audition {
                1 => (lo_l, lo_r),
                2 => (mid_l, mid_r),
                3 => (hi_l, hi_r),
                _ => (lo_l + mid_l + hi_l, lo_r + mid_r + hi_r),
            };
            outl *= dim_gain;
            outr *= dim_gain;
            if cut {
                outl = 0.0;
                outr = 0.0;
            }
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for MicrometerPlugin {
    const CLAP_ID: &'static str = "com.sp1.micrometer";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("ATC monitoring DSP — phase-coherent crossover, mono/dim/cut truth tools");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for MicrometerPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1micrometer001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Tools];
}

nice_export_clap!(MicrometerPlugin);
nice_export_vst3!(MicrometerPlugin);
