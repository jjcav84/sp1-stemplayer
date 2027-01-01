//! SP-1 System-700 — the big Roland modular (1976): 702 saw into the 703E
//! ladder, 704 exponential VCA driven by the 705 envelope. Envelope times
//! are note-scoped: a fresh 705 is built at each note-on.
use nice_plug::prelude::*;
use sp1_dsp::machines::system700::{Envelope705, Vca704, Vcf703e, Vco702};
use std::sync::Arc;

pub struct System700Plugin {
    params: Arc<System700Params>,
    vco: Option<Vco702>,
    vcf: Option<Vcf703e>,
    vca: Vca704,
    env: Option<Envelope705>,
    freq: f32,
    sr: Option<f32>,
    held: [u8; 16],
    held_count: usize,
}

#[derive(Params)]
pub struct System700Params {
    #[id = "cutoff"]
    pub cutoff: FloatParam,
    #[id = "resonance"]
    pub resonance: FloatParam,
    #[id = "envmod"]
    pub env_mod: FloatParam,
    #[id = "attack"]
    pub attack: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "sustain"]
    pub sustain: FloatParam,
    #[id = "release"]
    pub release: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

fn time_param(name: &str, default: f32, min: f32, max: f32) -> FloatParam {
    FloatParam::new(name, default, FloatRange::Skewed {
        min,
        max,
        factor: FloatRange::skew_factor(-2.0),
    })
        .with_unit(" s")
        .with_value_to_string(formatters::v2s_f32_rounded(2))
}

impl Default for System700Params {
    fn default() -> Self {
        Self {
            cutoff: FloatParam::new("Cutoff", 1200.0, FloatRange::Skewed {
                min: 80.0,
                max: 10000.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            resonance: FloatParam::new("Resonance", 0.3, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            env_mod: FloatParam::new("Env Mod", 0.5, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            attack: time_param("Attack", 0.005, 0.001, 2.0),
            decay: time_param("Decay", 0.3, 0.01, 4.0),
            sustain: FloatParam::new("Sustain", 0.7, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            release: time_param("Release", 0.2, 0.01, 6.0),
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

impl Default for System700Plugin {
    fn default() -> Self {
        Self {
            params: Arc::new(System700Params::default()),
            vco: None, vcf: None, vca: Vca704::new(), env: None,
            freq: 110.0, sr: None,
            held: [0; 16], held_count: 0,
        }
    }
}

fn key_freq(key: u8) -> f32 {
    440.0 * 2f32.powf((key as f32 - 69.0) / 12.0)
}

fn fresh_env(sr: f32, p: &System700Params) -> Envelope705 {
    Envelope705::new(sr, p.attack.value(), p.decay.value(), p.sustain.value(), p.release.value())
}

impl Plugin for System700Plugin {
    const NAME: &'static str = "SP-1 System-700";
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
        self.vco = Some(Vco702::new(sr, 110.0));
        self.vcf = Some(Vcf703e::new(sr, self.params.cutoff.value(), self.params.resonance.value()));
        self.env = None;
        self.sr = Some(sr);
        self.held_count = 0;
        true
    }

    fn reset(&mut self) {
        self.held_count = 0;
        self.env = None;
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(vco), Some(vcf), Some(sr)) = (self.vco.as_mut(), self.vcf.as_mut(), self.sr) else {
            return ProcessStatus::Normal;
        };
        let vca = &self.vca;
        let params = &self.params;
        let env = &mut self.env;
        let freq = &mut self.freq;
        let held = &mut self.held;
        let held_count = &mut self.held_count;

        let mut next_event = context.next_event();
        for (sample_idx, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > sample_idx as u32 {
                    break;
                }
                match event {
                    NoteEvent::NoteOn { key, .. } => {
                        if let Some(k) = key.number() {
                            if let Some(pos) = held[..*held_count].iter().position(|&x| x == k) {
                                for i in pos..*held_count - 1 { held[i] = held[i + 1]; }
                                *held_count -= 1;
                            }
                            if *held_count < held.len() {
                                held[*held_count] = k;
                                *held_count += 1;
                            }
                            *freq = key_freq(k);
                            let mut e = fresh_env(sr, params);
                            e.gate_on();
                            *env = Some(e);
                        }
                    }
                    NoteEvent::NoteOff { key, .. } => {
                        if let Some(k) = key.number() {
                            if let Some(pos) = held[..*held_count].iter().position(|&x| x == k) {
                                for i in pos..*held_count - 1 { held[i] = held[i + 1]; }
                                *held_count -= 1;
                            }
                            if *held_count > 0 {
                                *freq = key_freq(held[*held_count - 1]);
                            } else if let Some(e) = env {
                                e.gate_off();
                            }
                        }
                    }
                    NoteEvent::Choke { .. } => {
                        *held_count = 0;
                        if let Some(e) = env {
                            e.gate_off();
                        }
                    }
                    _ => {}
                }
                next_event = context.next_event();
            }

            let cutoff = params.cutoff.smoothed.next();
            let res = params.resonance.smoothed.next();
            let emod = params.env_mod.smoothed.next();
            let gain = params.output.smoothed.next();

            let e = match env {
                Some(e) => e.tick(),
                None => 0.0,
            };
            vcf.set_cutoff(cutoff * (1.0 + e * emod * 6.0));
            vcf.res = res * 0.85;
            vco.set_freq(*freq);
            let osc = vco.saw();
            let y = vca.tick(vcf.tick(osc), e) * gain;
            for ch in samples.iter_mut() {
                *ch = y;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for System700Plugin {
    const CLAP_ID: &'static str = "com.sp1.system700";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Roland System-700 modular — 702/703E/704/705 voice");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::Synthesizer, ClapFeature::Mono];
}

impl Vst3Plugin for System700Plugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1system7000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth, Vst3SubCategory::Mono];
}

nice_export_clap!(System700Plugin);
nice_export_vst3!(System700Plugin);
