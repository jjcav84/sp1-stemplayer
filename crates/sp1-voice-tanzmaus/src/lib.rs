//! SP-1 Tanzmaus — MFB analog drums. One-shot voices: construction IS the
//! trigger, so panel params always apply to the next hit. GM-ish key map:
//! 36 kick, 38 snare, 41/43/45 toms, 42 closed hat, 46 open hat.
use nice_plug::prelude::*;
use sp1_dsp::machines::tanzmaus::{TanzHat, TanzKick, TanzSnare, TanzTom};
use std::sync::Arc;

enum TanzVoice {
    Kick(TanzKick),
    Snare(TanzSnare),
    Tom(TanzTom),
    Hat(TanzHat),
}

impl TanzVoice {
    fn tick(&mut self) -> [f32; 2] {
        match self {
            TanzVoice::Kick(v) => v.tick(),
            TanzVoice::Snare(v) => v.tick(),
            TanzVoice::Tom(v) => v.tick(),
            TanzVoice::Hat(v) => v.tick(),
        }
    }
    fn done(&self) -> bool {
        match self {
            TanzVoice::Kick(v) => v.done,
            TanzVoice::Snare(v) => v.done,
            TanzVoice::Tom(v) => v.done,
            TanzVoice::Hat(v) => v.done,
        }
    }
}

const SLOTS: usize = 16;

pub struct TanzmausPlugin {
    params: Arc<TanzmausParams>,
    slots: Vec<Option<TanzVoice>>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct TanzmausParams {
    #[id = "kickfreq"]
    pub kick_freq: FloatParam,
    #[id = "kickdecay"]
    pub kick_decay: FloatParam,
    #[id = "click"]
    pub click: FloatParam,
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "snaredecay"]
    pub snare_decay: FloatParam,
    #[id = "snap"]
    pub snap: FloatParam,
    #[id = "hatdecay"]
    pub hat_decay: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for TanzmausParams {
    fn default() -> Self {
        Self {
            kick_freq: FloatParam::new("Kick Freq", 55.0, FloatRange::Skewed {
                min: 35.0,
                max: 120.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_unit(" Hz")
                .with_value_to_string(formatters::v2s_f32_rounded(0)),
            kick_decay: FloatParam::new("Kick Decay", 0.4, FloatRange::Skewed {
                min: 0.1,
                max: 2.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_unit(" s")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            click: FloatParam::new("Kick Click", 0.7, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            drive: FloatParam::new("Kick Drive", 1.8, FloatRange::Linear { min: 1.0, max: 8.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            snare_decay: FloatParam::new("Snare Decay", 0.25, FloatRange::Skewed {
                min: 0.05,
                max: 1.0,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_unit(" s")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            snap: FloatParam::new("Snare Snap", 0.6, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            hat_decay: FloatParam::new("Hat Decay", 0.06, FloatRange::Skewed {
                min: 0.02,
                max: 1.5,
                factor: FloatRange::skew_factor(-2.0),
            })
                .with_unit(" s")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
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

impl Default for TanzmausPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(TanzmausParams::default()),
            slots: (0..SLOTS).map(|_| None).collect(),
            sr: None,
        }
    }
}

fn trigger(slots: &mut [Option<TanzVoice>], sr: f32, p: &TanzmausParams, key: u8, vel: f32) {
    // amp scales with velocity — drums hit harder, not just louder, via the env scale
    let v = 0.3 + vel * 0.7;
    let voice = match key {
        35 | 36 => TanzVoice::Kick(TanzKick::new(
            sr, p.kick_freq.value(), v, p.kick_decay.value(), p.click.value(), p.drive.value(),
        )),
        38 | 40 => TanzVoice::Snare(TanzSnare::new(
            sr, v, p.snare_decay.value(), 180.0, 320.0, p.snap.value(),
        )),
        41 => TanzVoice::Tom(TanzTom::new(sr, 90.0, v, 0.3)),
        43 => TanzVoice::Tom(TanzTom::new(sr, 120.0, v, 0.28)),
        45 | 47 => TanzVoice::Tom(TanzTom::new(sr, 160.0, v, 0.25)),
        42 | 44 => TanzVoice::Hat(TanzHat::new(sr, v, p.hat_decay.value().min(0.15), false, 0.0)),
        46 => TanzVoice::Hat(TanzHat::new(sr, v, p.hat_decay.value().max(0.3), true, 0.0)),
        _ => return,
    };
    // free slot, else steal the first done, else overwrite slot 0
    let slot = slots.iter().position(|s| s.is_none())
        .or_else(|| slots.iter().position(|s| s.as_ref().map_or(false, |v| v.done())))
        .unwrap_or(0);
    slots[slot] = Some(voice);
}

impl Plugin for TanzmausPlugin {
    const NAME: &'static str = "SP-1 Tanzmaus";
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
        self.sr = Some(buffer_config.sample_rate);
        for s in self.slots.iter_mut() {
            *s = None;
        }
        true
    }

    fn reset(&mut self) {
        for s in self.slots.iter_mut() {
            *s = None;
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let slots = &mut self.slots;
        let sr = self.sr.unwrap_or(48000.0);
        let params = &self.params;

        let mut next_event = context.next_event();
        for (sample_idx, mut samples) in buffer.iter_samples().enumerate() {
            while let Some(event) = next_event {
                if event.timing() > sample_idx as u32 {
                    break;
                }
                if let NoteEvent::NoteOn { key, velocity, .. } = event {
                    if let Some(k) = key.number() {
                        trigger(slots, sr, params, k, velocity.clamp(0.0, 1.0));
                    }
                }
                next_event = context.next_event();
            }

            let gain = params.output.smoothed.next();
            let mut mix = [0.0f32; 2];
            let mut any = false;
            for slot in slots.iter_mut() {
                if let Some(v) = slot {
                    let o = v.tick();
                    mix[0] += o[0];
                    mix[1] += o[1];
                    any = true;
                    if v.done() {
                        *slot = None;
                    }
                }
            }
            let _ = any;
            for (ch, s) in samples.iter_mut().enumerate() {
                *s = mix[ch.min(1)] * gain;
            }
        }

        ProcessStatus::Normal
    }
}

impl ClapPlugin for TanzmausPlugin {
    const CLAP_ID: &'static str = "com.sp1.tanzmaus";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("MFB Tanzmaus analog drums — transistor kick/snare/toms");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::DrumMachine, ClapFeature::Stereo];
}

impl Vst3Plugin for TanzmausPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1tanzmaus00000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}

nice_export_clap!(TanzmausPlugin);
nice_export_vst3!(TanzmausPlugin);
