//! SP-1 Brk — the amen slice player. The eight canonical cuts embedded as
//! PCM, keys 36-43 fire slices through the breakbeat engine: rate is pitch,
//! decay chokes. The groove is in the timing — this is the sound of jungle.
use nice_plug::prelude::*;
use sp1_dsp::instruments::brk::Brk;
use std::sync::Arc;

fn decode_pcm(raw: &[u8]) -> Vec<f32> {
    raw.chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0)
        .collect()
}

fn amen(idx: usize) -> &'static [f32] {
    // decoded once per process — embedded audio content, intentional leak
    use std::sync::OnceLock;
    static CACHE: OnceLock<[&'static [f32]; 8]> = OnceLock::new();
    let all = CACHE.get_or_init(|| {
        const RAW: [&[u8]; 8] = [
            include_bytes!("data/amen0.pcm"),
            include_bytes!("data/amen1.pcm"),
            include_bytes!("data/amen2.pcm"),
            include_bytes!("data/amen3.pcm"),
            include_bytes!("data/amen4.pcm"),
            include_bytes!("data/amen5.pcm"),
            include_bytes!("data/amen6.pcm"),
            include_bytes!("data/amen7.pcm"),
        ];
        RAW.map(|r| Box::leak(decode_pcm(r).into_boxed_slice()) as &'static [f32])
    });
    all[idx]
}

const SLOTS: usize = 16;

pub struct BrkPlugin {
    params: Arc<BrkParams>,
    slots: Vec<Option<Brk<'static>>>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct BrkParams {
    /// playback rate — jungle pitch. 1.0 is the cut as-recorded
    #[id = "rate"]
    pub rate: FloatParam,
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for BrkParams {
    fn default() -> Self {
        Self {
            rate: FloatParam::new("Rate", 1.0, FloatRange::Skewed {
                min: 0.5,
                max: 2.0,
                factor: FloatRange::skew_factor(-1.0),
            })
                .with_value_to_string(formatters::v2s_f32_rounded(3)),
            decay: FloatParam::new("Decay", 0.5, FloatRange::Skewed {
                min: 0.02,
                max: 4.0,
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

impl Default for BrkPlugin {
    fn default() -> Self {
        Self {
            params: Arc::new(BrkParams::default()),
            slots: (0..SLOTS).map(|_| None).collect(),
            sr: None,
        }
    }
}

fn trigger(slots: &mut [Option<Brk<'static>>], sr: f32, p: &BrkParams, key: u8, vel: f32) {
    let idx = match key {
        36..=43 => (key - 36) as usize,
        // also on the white keys of the middle octave for piano-roll convenience
        60..=67 => (key - 60) as usize,
        _ => return,
    };
    let v = 0.3 + vel * 0.7;
    let voice = Brk::new(sr, amen(idx), p.rate.value(), v, 0.0, p.decay.value(), 44100.0);
    let slot = slots.iter().position(|s| s.is_none())
        .or_else(|| slots.iter().position(|s| s.as_ref().map_or(false, |x| x.done)))
        .unwrap_or(0);
    slots[slot] = Some(voice);
}

impl Plugin for BrkPlugin {
    const NAME: &'static str = "SP-1 Brk";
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
        for i in 0..8 {
            let _ = amen(i);
        }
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

impl ClapPlugin for BrkPlugin {
    const CLAP_ID: &'static str = "com.sp1.brk";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Amen slice player — the eight cuts, keys 36-43 or 60-67");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::Instrument, ClapFeature::DrumMachine, ClapFeature::Stereo];
}

impl Vst3Plugin for BrkPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1brk0000000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Instrument, Vst3SubCategory::Drum];
}

nice_export_clap!(BrkPlugin);
nice_export_vst3!(BrkPlugin);
