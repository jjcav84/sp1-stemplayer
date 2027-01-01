//! SP-1 DS404 — Drawmer quad noise gate, frequency-conscious key.
use nice_plug::prelude::*;
use sp1_dsp::machines::ds404::Ds404Channel;
use std::sync::Arc;

pub struct Ds404Plugin {
    params: Arc<Ds404Params>,
    left: Option<Ds404Channel>,
    right: Option<Ds404Channel>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct Ds404Params {
    #[id = "thresh"]
    pub thresh: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "hold"]
    pub hold: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "keyhp"]
    pub keyhp: FloatParam,
    #[id = "keylp"]
    pub keylp: FloatParam,
    #[id = "duck"]
    pub duck: BoolParam,
}

impl Default for Ds404Params {
    fn default() -> Self {
        Self {
            thresh: FloatParam::new("Threshold", -20.0, FloatRange::Linear { min: -60.0, max: 0.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            attack: FloatParam::new("Attack", 0.5, FloatRange::Skewed {
                min: 0.01,
                max: 100.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            hold: FloatParam::new("Hold", 50.0, FloatRange::Skewed {
                min: 1.0,
                max: 2000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            release: FloatParam::new("Release", 200.0, FloatRange::Skewed {
                min: 10.0,
                max: 4000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            keyhp: FloatParam::new("Key Highpass", 20.0, FloatRange::Skewed {
                min: 20.0,
                max: 2000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            keylp: FloatParam::new("Key Lowpass", 20000.0, FloatRange::Skewed {
                min: 500.0,
                max: 20000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            duck: BoolParam::new("Duck", false),
        }
    }
}

impl Default for Ds404Plugin {
    fn default() -> Self {
        Self { params: Arc::new(Ds404Params::default()), left: None, right: None, sr: None }
    }
}

impl Plugin for Ds404Plugin {
    const NAME: &'static str = "SP-1 DS404";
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
        self.left = Some(Ds404Channel::new(sr));
        self.right = Some(Ds404Channel::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.left = Some(Ds404Channel::new(sr));
            self.right = Some(Ds404Channel::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(left), Some(right)) = (self.left.as_mut(), self.right.as_mut()) else {
            return ProcessStatus::Normal;
        };
        let duck = self.params.duck.value();
        for mut samples in buffer.iter_samples() {
            let thr = util::db_to_gain(self.params.thresh.smoothed.next());
            let atk = self.params.attack.smoothed.next();
            let hld = self.params.hold.smoothed.next();
            let rel = self.params.release.smoothed.next();
            let hp = self.params.keyhp.smoothed.next();
            let lp = self.params.keylp.smoothed.next();
            {
                let apply = |ch: &mut Ds404Channel| {
                    ch.threshold = thr;
                    ch.attack_ms = atk;
                    ch.hold_ms = hld;
                    ch.release_ms = rel;
                    ch.key_hp_hz = hp;
                    ch.key_lp_hz = lp;
                    ch.duck = duck;
                };
                apply(left);
                apply(right);
            }
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            if let Some(s) = samples.get_mut(0) {
                *s = left.tick(clean(*s));
            }
            if let Some(s) = samples.get_mut(1) {
                *s = right.tick(clean(*s));
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Ds404Plugin {
    const CLAP_ID: &'static str = "com.sp1.ds404";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Frequency-conscious noise gate with key filters and duck mode");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for Ds404Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1ds40400000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(Ds404Plugin);
nice_export_vst3!(Ds404Plugin);
