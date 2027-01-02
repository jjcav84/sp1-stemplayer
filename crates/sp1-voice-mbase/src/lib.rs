//! SP-1 MBase — Deep sub kick — sine body, big pitch-drop, reinforced attack
//! Score-paradigm voice: construction is the trigger and the note length is
//! a panel param — the honest MIDI mapping for a linen-envelope voice.
use nice_plug::prelude::*;
use sp1_dsp::instruments::mbase::MBase;
use std::sync::Arc;

const SLOTS: usize = 16;

pub struct MBasePlugin {
    params: Arc<MBaseParams>,
    slots: Vec<Option<MBase>>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct MBaseParams {
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "attackv"]
    pub attackv: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for MBaseParams {
    fn default() -> Self {
        Self {
            decay: FloatParam::new("Decay", 0.5, FloatRange::Skewed { min: 0.01, max: 6.0, factor: FloatRange::skew_factor(-2.0) })
                .with_unit(" s")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            attackv: FloatParam::new("Attack", 0.7, FloatRange::Linear { min: 0.0, max: 1.0 })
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

impl Default for MBasePlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(MBaseParams::default()),
            slots: (0..SLOTS).map(|_| None).collect(),
            sr: None,
        }
    }
}

fn key_freq(key: u8) -> f32 {
    440.0 * 2f32.powf((key as f32 - 69.0) / 12.0)
}

fn trigger(slots: &mut [Option<MBase>], sr: f32, p: &MBaseParams, key: u8, vel: f32) {
    let v = 0.3 + vel * 0.7;
    let freq = 50.0 * 2f32.powf((key as f32 - 60.0) / 12.0);
    let voice = MBase::new(sr, freq.max(25.0), v, p.decay.value(), p.attackv.value());
    let slot = slots.iter().position(|s| s.is_none())
        .or_else(|| slots.iter().position(|s| s.as_ref().map_or(false, |x| x.done)))
        .unwrap_or(0);
    slots[slot] = Some(voice);
}

impl Plugin for MBasePlugin {
    const NAME: &'static str = "SP-1 MBase";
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
            for slot in slots.iter_mut() {
                if let Some(voice) = slot {
                    let o = voice.tick();
                    mix[0] += o[0];
                    mix[1] += o[1];
                    if voice.done {
                        *slot = None;
                    }
                }
            }
            for (ch, s) in samples.iter_mut().enumerate() {
                *s = mix[ch.min(1)] * gain;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for MBasePlugin {
    const CLAP_ID: &'static str = "com.sp1.mbase";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Deep sub kick — sine body, big pitch-drop, reinforced attack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::DrumMachine, ClapFeature::Stereo];
}

impl Vst3Plugin for MBasePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1mbase00000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}

nice_export_clap!(MBasePlugin);
nice_export_vst3!(MBasePlugin);
