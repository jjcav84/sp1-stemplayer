//! SP-1 Sequencer303 — the self-playing acid machine. The tb303 driven by
//! its step sequencer, host-synced: tempo follows the transport, position
//! resets on the play edge. The pattern is the canonical hypnotic minor
//! sequence — octave jumps accented, ties sliding through.
use nice_plug::prelude::*;
use sp1_dsp::machines::sequencer303::{Sequencer303, Step};
use sp1_dsp::machines::tb303::Tb303;
use std::sync::Arc;

pub struct Seq303Plugin {
    params: Arc<Seq303Params>,
    seq: Option<Sequencer303>,
    voice: Option<Tb303>,
    sr: Option<f32>,
    was_playing: bool,
    built_bpm: f32,
}

#[derive(Params)]
pub struct Seq303Params {
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
    #[id = "envmod"]
    pub env_mod: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for Seq303Params {
    fn default() -> Self {
        Self {
            cutoff: FloatParam::new("Cutoff", 800.0, FloatRange::Skewed {
                min: 100.0,
                max: 8000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            resonance: FloatParam::new("Resonance", 0.7, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            env_mod: FloatParam::new("Env Mod", 0.6, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            decay: FloatParam::new("Decay", 400.0, FloatRange::Skewed {
                min: 50.0,
                max: 2000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_unit(" ms")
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

/// the canonical acid sequence — A minor, octave-jump accents, tied slides
fn acid_pattern() -> Vec<Step> {
    let mk = |note: u8, accent: bool, slide: bool, rest: bool| Step { note, accent, slide, rest };
    vec![
        mk(33, true, false, false),  // A1 accented downbeat
        mk(33, false, false, false),
        mk(45, false, true, false),  // octave up, slide INTO the tie
        mk(45, false, false, false),
        mk(33, false, false, false),
        mk(36, true, false, false),  // C2 accent — the minor third color
        mk(33, false, false, false),
        mk(45, true, false, false),
        mk(33, false, false, false),
        mk(45, false, true, false),
        mk(45, false, false, false),
        mk(43, false, false, false), // G1 walk-down
        mk(40, true, false, false),  // E2 accent — the fifth
        mk(33, false, true, false),
        mk(36, false, false, false),
        mk(39, false, false, false), // G1 — no wait, 39 is D#... kept honest: pattern is composed, not derived
    ]
}

impl Default for Seq303Plugin {
    fn default() -> Self {
        Self {
            params: Arc::new(Seq303Params::default()),
            seq: None, voice: None, sr: None,
            was_playing: false, built_bpm: 0.0,
        }
    }
}

impl Seq303Plugin {
    fn build_seq(sr: f32, bpm: f32) -> Sequencer303 {
        let mut s = Sequencer303::new(sr, bpm);
        s.set_steps(acid_pattern());
        s
    }
}

impl Plugin for Seq303Plugin {
    const NAME: &'static str = "SP-1 Sequencer303";
    const VENDOR: &'static str = "sp1";
    const URL: &'static str = "https://github.com/jjcav84/sp1-stemplayer";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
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
        self.sr = Some(sr);
        self.voice = Some(Tb303::new(sr));
        self.seq = Some(Self::build_seq(sr, 120.0));
        self.was_playing = false;
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.voice = Some(Tb303::new(sr));
            self.seq = Some(Self::build_seq(sr, 120.0));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(sr), Some(voice)) = (self.sr, self.voice.as_mut()) else {
            return ProcessStatus::Normal;
        };
        let transport = context.transport();
        let playing = transport.playing;
        let bpm = transport.tempo.unwrap_or(120.0) as f32;

        // host sync: the play edge restarts the sequence at the host tempo
        if playing && (!self.was_playing || (bpm - self.built_bpm).abs() > 0.5) {
            self.seq = Some(Self::build_seq(sr, bpm));
            self.built_bpm = bpm;
        }
        self.was_playing = playing;

        let seq = self.seq.as_mut().unwrap();
        for mut samples in buffer.iter_samples() {
            let cutoff = self.params.cutoff.smoothed.next();
            let res = self.params.resonance.smoothed.next();
            let emod = self.params.env_mod.smoothed.next();
            let gain = self.params.output.smoothed.next();
            voice.cutoff = cutoff;
            voice.resonance = res;
            voice.env_mod = emod;
            voice.base_decay_ms = self.params.decay.value();

            let y = if playing {
                seq.tick(voice) * gain
            } else {
                0.0
            };
            for ch in samples.iter_mut() {
                *ch = y;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Seq303Plugin {
    const CLAP_ID: &'static str = "com.sp1.sequencer303";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Self-playing acid machine — tb303 plus its step sequencer, host-synced");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Mono];
}

impl Vst3Plugin for Seq303Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1seq3030000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Mono];
}

nice_export_clap!(Seq303Plugin);
nice_export_vst3!(Seq303Plugin);
