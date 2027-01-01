//! SP-1 Linndrum — the companded 8-bit playback engine. Samples play through
//! the non-linear DAC model at the ~28kHz internal rate: quiet material stays
//! clean, hot transients take the grit. Keys: 36 kick, 39 clap, 42-47 hats.
use nice_plug::prelude::*;
use sp1_dsp::machines::linndrum::Linndrum;
use std::sync::Arc;

fn decode_pcm(raw: &[u8]) -> Vec<f32> {
    raw.chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
        .collect()
}

fn rom() -> &'static [&'static [f32]; 8] {
    use std::sync::OnceLock;
    static CACHE: OnceLock<[&'static [f32]; 8]> = OnceLock::new();
    CACHE.get_or_init(|| {
        const RAW: [&[u8]; 8] = [
            include_bytes!("data/kick.pcm"),
            include_bytes!("data/clap.pcm"),
            include_bytes!("data/hat1.pcm"),
            include_bytes!("data/hat2.pcm"),
            include_bytes!("data/hat3.pcm"),
            include_bytes!("data/hat4.pcm"),
            include_bytes!("data/hat5.pcm"),
            include_bytes!("data/hat6.pcm"),
        ];
        RAW.map(|r| Box::leak(decode_pcm(r).into_boxed_slice()) as &'static [f32])
    })
}

const SLOTS: usize = 16;

pub struct LinndrumPlugin {
    params: Arc<LinndrumParams>,
    slots: Vec<Option<Linndrum<'static>>>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct LinndrumParams {
    #[id = "rate"]
    pub rate: FloatParam,
    /// drive into the companding DAC — the grit knob
    #[id = "drive"]
    pub drive: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for LinndrumParams {
    fn default() -> Self {
        Self {
            rate: FloatParam::new("Rate", 1.0, FloatRange::Skewed {
                min: 0.5,
                max: 2.0,
                factor: FloatRange::skew_factor(-1.0),
            })
                .with_value_to_string(formatters::v2s_f32_rounded(3)),
            drive: FloatParam::new("Drive", 1.0, FloatRange::Linear { min: 0.25, max: 4.0 })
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

impl Default for LinndrumPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(LinndrumParams::default()),
            slots: (0..SLOTS).map(|_| None).collect(),
            sr: None,
        }
    }
}

fn trigger(slots: &mut [Option<Linndrum<'static>>], sr: f32, p: &LinndrumParams, key: u8, vel: f32) {
    let idx = match key {
        35 | 36 => 0,       // kick
        39 => 1,            // clap
        42..=47 => (key - 40) as usize, // hats 1-6 -> rom slots 2..7
        _ => return,
    };
    let v = 0.4 + vel * 0.6;
    let voice = Linndrum::new(sr, rom()[idx], p.rate.value(), v, 0.0, p.drive.value(), 44100.0);
    let slot = slots.iter().position(|s| s.is_none())
        .or_else(|| slots.iter().position(|s| s.as_ref().map_or(false, |x| x.done)))
        .unwrap_or(0);
    slots[slot] = Some(voice);
}

impl Plugin for LinndrumPlugin {
    const NAME: &'static str = "SP-1 Linndrum";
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
        let _ = rom();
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

impl ClapPlugin for LinndrumPlugin {
    const CLAP_ID: &'static str = "com.sp1.linndrum";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Companded 8-bit drum playback — the non-linear DAC at 28kHz");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::DrumMachine, ClapFeature::Stereo];
}

impl Vst3Plugin for LinndrumPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1linndrum00000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}

nice_export_clap!(LinndrumPlugin);
nice_export_vst3!(LinndrumPlugin);
