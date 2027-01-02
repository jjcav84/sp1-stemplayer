//! SP-1 NSEQ2 — 4-band stereo peaking EQ, LC-filter topology.
use nice_plug::prelude::*;
use sp1_dsp::machines::nseq2::Nseq2;
use std::sync::Arc;

pub struct Nseq2Plugin {
    params: Arc<Nseq2Params>,
    fx: Option<Nseq2>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct Nseq2Params {
    #[id = "freq1"]
    pub freq1: FloatParam,
    #[id = "gain1"]
    pub gain1: FloatParam,
    #[id = "q1"]
    pub q1: FloatParam,
    #[id = "freq2"]
    pub freq2: FloatParam,
    #[id = "gain2"]
    pub gain2: FloatParam,
    #[id = "q2"]
    pub q2: FloatParam,
    #[id = "freq3"]
    pub freq3: FloatParam,
    #[id = "gain3"]
    pub gain3: FloatParam,
    #[id = "q3"]
    pub q3: FloatParam,
    #[id = "freq4"]
    pub freq4: FloatParam,
    #[id = "gain4"]
    pub gain4: FloatParam,
    #[id = "q4"]
    pub q4: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

fn freq_param(name: &str, default: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed {
        min: 30.0,
        max: 18000.0,
        factor: FloatRange::skew_factor(-2.0),
    })
    .with_unit(" Hz")
    .with_value_to_string(formatters::v2s_f32_rounded(0))
}

fn gain_param(name: &str) -> FloatParam {
    FloatParam::new(name, 0.0, FloatRange::Linear { min: -18.0, max: 18.0 })
        .with_unit(" dB")
        .with_value_to_string(formatters::v2s_f32_rounded(1))
}

fn q_param(name: &str) -> FloatParam {
    FloatParam::new(name, 1.0, FloatRange::Linear { min: 0.3, max: 8.0 })
        .with_value_to_string(formatters::v2s_f32_rounded(2))
}

impl Default for Nseq2Params {
    fn default() -> Self {
        Self {
            freq1: freq_param("Freq 1", 100.0),
            gain1: gain_param("Gain 1"),
            q1: q_param("Q 1"),
            freq2: freq_param("Freq 2", 500.0),
            gain2: gain_param("Gain 2"),
            q2: q_param("Q 2"),
            freq3: freq_param("Freq 3", 2000.0),
            gain3: gain_param("Gain 3"),
            q3: q_param("Q 3"),
            freq4: freq_param("Freq 4", 8000.0),
            gain4: gain_param("Gain 4"),
            q4: q_param("Q 4"),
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

impl Default for Nseq2Plugin {
    fn default() -> Self {
        Self { params: Arc::new(Nseq2Params::default()), fx: None, sr: None }
    }
}

impl Plugin for Nseq2Plugin {
    const NAME: &'static str = "SP-1 NSEQ2";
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
        self.fx = Some(Nseq2::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(Nseq2::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        // band coefficients rebuild on change only — LcBand::peaking is a
        // coefficient bake, not a per-sample cost
        for band in 0..4 {
            let (fp, gp, qp) = match band {
                0 => (&self.params.freq1, &self.params.gain1, &self.params.q1),
                1 => (&self.params.freq2, &self.params.gain2, &self.params.q2),
                2 => (&self.params.freq3, &self.params.gain3, &self.params.q3),
                _ => (&self.params.freq4, &self.params.gain4, &self.params.q4),
            };
            let (f, g, q) = (fp.value(), gp.value(), qp.value());
            let cur = &fx.l.params[band];
            if (cur.freq - f).abs() > 0.01 || (cur.gain_db - g).abs() > 0.01 || (cur.q - q).abs() > 0.001 {
                fx.l.set_band(band, f, g, q);
                fx.r.set_band(band, f, g, q);
            }
        }
        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let (yl, yr) = fx.tick(l, r);
            if let Some(s) = samples.get_mut(0) { *s = yl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = yr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Nseq2Plugin {
    const CLAP_ID: &'static str = "com.sp1.nseq2";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("4-band stereo peaking EQ — LC filter topology");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Equalizer];
}

impl Vst3Plugin for Nseq2Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1nseq200000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Eq];
}

nice_export_clap!(Nseq2Plugin);
nice_export_vst3!(Nseq2Plugin);
