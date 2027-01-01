//! SP-1 Rev2 — 16-voice DSI Prophet architecture: dual DCOs + sub, Curtis
//! filter, velocity doing Dave Smith's two jobs.
use nice_plug::prelude::*;
use sp1_dsp::machines::rev2::Rev2;
use std::sync::Arc;

pub struct Rev2Plugin {
    params: Arc<Rev2Params>,
    synth: Option<Rev2>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct Rev2Params {
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
    #[id = "fenvamt"]
    pub fenv_amount: FloatParam,
    #[id = "detune"]
    pub detune: FloatParam,
    #[id = "keyamt"]
    pub key_amount: FloatParam,
    #[id = "veldepth"]
    pub vel_depth: FloatParam,
    #[id = "osc1"]
    pub osc1: FloatParam,
    #[id = "osc2"]
    pub osc2: FloatParam,
    #[id = "sub"]
    pub sub: FloatParam,
    #[id = "noise"]
    pub noise: FloatParam,
    #[id = "fourpole"]
    pub four_pole: BoolParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for Rev2Params {
    fn default() -> Self {
        Self {
            cutoff: FloatParam::new("Cutoff", 900.0, FloatRange::Skewed {
                min: 80.0,
                max: 12000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            resonance: FloatParam::new("Resonance", 0.4, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            fenv_amount: FloatParam::new("Filter Env Amount", 0.4, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            detune: FloatParam::new("Osc2 Detune", 7.0, FloatRange::Linear { min: 0.0, max: 50.0 })
                .with_unit(" cents")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            key_amount: FloatParam::new("Key Tracking", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            vel_depth: FloatParam::new("Velocity Depth", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            osc1: FloatParam::new("Osc 1", 0.8, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            osc2: FloatParam::new("Osc 2", 0.6, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            sub: FloatParam::new("Sub Osc", 0.3, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            noise: FloatParam::new("Noise", 0.05, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            four_pole: BoolParam::new("4-Pole Filter", true),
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

impl Default for Rev2Plugin {
    fn default() -> Self {
        Self { params: Arc::new(Rev2Params::default()), synth: None, sr: None }
    }
}

impl Plugin for Rev2Plugin {
    const NAME: &'static str = "SP-1 Rev2";
    const VENDOR: &'static str = "sp1";
    const URL: &'static str = "https://github.com/jjcav84/sp1-stemplayer";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;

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
        self.synth = Some(Rev2::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.synth = Some(Rev2::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(synth) = self.synth.as_mut() else {
            return ProcessStatus::Normal;
        };
        // panel params — the voice copies VoiceParams per tick, so these are
        // continuous-safe without smoothing
        synth.params.osc1_level = self.params.osc1.value();
        synth.params.osc2_level = self.params.osc2.value();
        synth.params.sub_level = self.params.sub.value();
        synth.params.noise_level = self.params.noise.value();
        synth.params.detune2_cents = self.params.detune.value();
        synth.params.resonance = self.params.resonance.value();
        synth.params.fenv_amount = self.params.fenv_amount.value();
        synth.params.vel_fenv_depth = self.params.vel_depth.value();
        synth.params.key_amount = self.params.key_amount.value();
        synth.params.four_pole = self.params.four_pole.value();
        synth.base_cutoff = self.params.cutoff.value();

        let mut next_event = context.next_event();
        for (sample_idx, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > sample_idx as u32 {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { key, velocity, .. } => {
                        if let Some(k) = key.number() {
                            synth.note_on(k, velocity.clamp(0.0, 1.0));
                        }
                    }
                    NoteEvent::NoteOff { key, .. } => {
                        if let Some(k) = key.number() {
                            synth.note_off(k);
                        }
                    }
                    _ => {}
                }
                next_event = context.next_event();
            }

            let gain = self.params.output.smoothed.next();
            let y = synth.tick() * gain;
            for ch in samples.iter_mut() {
                *ch = y;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Rev2Plugin {
    const CLAP_ID: &'static str = "com.sp1.rev2";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("16-voice Prophet — dual DCO, Curtis filter, velocity-scaled envelopes");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Stereo];
}

impl Vst3Plugin for Rev2Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1rev2000000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nice_export_clap!(Rev2Plugin);
nice_export_vst3!(Rev2Plugin);
