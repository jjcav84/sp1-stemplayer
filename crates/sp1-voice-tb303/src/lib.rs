//! SP-1 TB-303 — the acid box. Monophonic: last-note priority, overlapping
//! notes go legato (the slide), velocity drives the accent.
use nice_plug::prelude::*;
use sp1_dsp::machines::tb303::Tb303;
use std::sync::Arc;

pub struct Tb303Plugin {
    params: Arc<Tb303Params>,
    voice: Option<Tb303>,
    sr: Option<f32>,
    held: [u8; 16],
    held_count: usize,
    built_slide_ms: f32,
}

#[derive(Params)]
pub struct Tb303Params {
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
    #[id = "envmod"]
    pub env_mod: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "slide"]
    pub slide: FloatParam,
    #[id = "square"]
    pub square: BoolParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for Tb303Params {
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
            slide: FloatParam::new("Slide Time", 60.0, FloatRange::Skewed {
                min: 1.0,
                max: 300.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            square: BoolParam::new("Square Wave", false),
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

impl Default for Tb303Plugin {
    fn default() -> Self {
        Self {
            params: Arc::new(Tb303Params::default()),
            voice: None,
            sr: None,
            held: [0; 16],
            held_count: 0,
            built_slide_ms: 60.0,
        }
    }
}

fn key_freq(key: u8) -> f32 {
    440.0 * 2f32.powf((key as f32 - 69.0) / 12.0)
}

impl Tb303Plugin {
    fn top_held(&self) -> Option<u8> {
        if self.held_count > 0 { Some(self.held[self.held_count - 1]) } else { None }
    }

    fn push_held(&mut self, key: u8) {
        // re-pressing a held key moves it to the top
        self.remove_held(key);
        if self.held_count < self.held.len() {
            self.held[self.held_count] = key;
            self.held_count += 1;
        }
    }

    fn remove_held(&mut self, key: u8) {
        if let Some(pos) = self.held[..self.held_count].iter().position(|&k| k == key) {
            for i in pos..self.held_count - 1 {
                self.held[i] = self.held[i + 1];
            }
            self.held_count -= 1;
        }
    }
}

impl Plugin for Tb303Plugin {
    const NAME: &'static str = "SP-1 TB-303";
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
        self.voice = Some(Tb303::new(sr));
        self.sr = Some(sr);
        self.held_count = 0;
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.voice = Some(Tb303::new(sr));
            self.held_count = 0;
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(voice) = self.voice.as_mut() else {
            return ProcessStatus::Normal;
        };
        voice.use_square = self.params.square.value();
        let slide_ms = self.params.slide.value();
        if (slide_ms - self.built_slide_ms).abs() > 0.5 {
            voice.set_slide(slide_ms);
            self.built_slide_ms = slide_ms;
        }

        // split borrows: the voice and the held-note stack are disjoint fields
        let held = &mut self.held;
        let held_count = &mut self.held_count;
        let push_held = |held: &mut [u8; 16], count: &mut usize, key: u8| {
            if let Some(pos) = held[..*count].iter().position(|&k| k == key) {
                for i in pos..*count - 1 {
                    held[i] = held[i + 1];
                }
                *count -= 1;
            }
            if *count < held.len() {
                held[*count] = key;
                *count += 1;
            }
        };
        let remove_held = |held: &mut [u8; 16], count: &mut usize, key: u8| {
            if let Some(pos) = held[..*count].iter().position(|&k| k == key) {
                for i in pos..*count - 1 {
                    held[i] = held[i + 1];
                }
                *count -= 1;
            }
        };

        let mut next_event = context.next_event();
        for (sample_idx, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > sample_idx as u32 {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { key, velocity, .. } => {
                        if let Some(k) = key.number() {
                            let legato = *held_count > 0;
                            push_held(held, held_count, k);
                            voice.note(key_freq(k), legato, velocity.clamp(0.0, 1.0));
                        }
                    }
                    NoteEvent::NoteOff { key, .. } => {
                        if let Some(k) = key.number() {
                            remove_held(held, held_count, k);
                            if *held_count > 0 {
                                let still = held[*held_count - 1];
                                voice.note(key_freq(still), true, 0.0);
                            } else {
                                voice.release();
                            }
                        }
                    }
                    NoteEvent::Choke { .. } => {
                        *held_count = 0;
                        voice.release();
                    }
                    _ => {}
                }
                next_event = context.next_event();
            }

            let cutoff = self.params.cutoff.smoothed.next();
            let res = self.params.resonance.smoothed.next();
            let emod = self.params.env_mod.smoothed.next();
            let gain = self.params.output.smoothed.next();
            voice.cutoff = cutoff;
            voice.resonance = res;
            voice.env_mod = emod;
            voice.base_decay_ms = self.params.decay.value();

            let y = voice.tick() * gain;
            for ch in samples.iter_mut() {
                *ch = y;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for Tb303Plugin {
    const CLAP_ID: &'static str = "com.sp1.tb303";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("The acid box — diode ladder, slide, accent");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Mono];
}

impl Vst3Plugin for Tb303Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1tb30300000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Mono];
}

nice_export_clap!(Tb303Plugin);
nice_export_vst3!(Tb303Plugin);
