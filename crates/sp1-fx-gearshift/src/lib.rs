//! SP-1 Gearshift — machine-shop rack.
use nice_plug::prelude::*;
use sp1_dsp::effects::gearshift::PitchShift;
use std::sync::Arc;

pub struct GearshiftPlugin {
    params: Arc<GearshiftParams>,
    fx_l: Option<PitchShift>,
    fx_r: Option<PitchShift>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct GearshiftParams {
    /// shift amount — the offline chain runs stabs at -7 st
    #[id = "pitch"]
    pub semitones: FloatParam,
    /// dry/wet — offline 0.35
    #[id = "mix"]
    pub mix: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for GearshiftParams {
    fn default() -> Self {
        Self {
            semitones: FloatParam::new("Pitch", -7.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(80.0))
                .with_unit(" st")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            mix: FloatParam::new("Mix", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(30.0))
                .with_unit(" %")
                .with_value_to_string(formatters::v2s_f32_percentage(1))
                .with_string_to_value(formatters::s2v_f32_percentage()),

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

impl Default for GearshiftPlugin {
    fn default() -> Self {
        Self { params: Arc::new(GearshiftParams::default()), fx_l: None, fx_r: None, sr: None }
    }
}

impl Plugin for GearshiftPlugin {
    const NAME: &'static str = "SP-1 Gearshift";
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
        let p = &self.params;
        self.fx_l = Some(PitchShift::with_sr(sr, p.semitones.value()));
        self.fx_r = Some(PitchShift::with_sr(sr, p.semitones.value()));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            let p = &self.params;
        self.fx_l = Some(PitchShift::with_sr(sr, p.semitones.value()));
        self.fx_r = Some(PitchShift::with_sr(sr, p.semitones.value()));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(fl), Some(fr)) = (self.fx_l.as_mut(), self.fx_r.as_mut()) else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            fl.set_semitones(self.params.semitones.smoothed.next());
            fr.set_semitones(fl.semitones);
            let mix = self.params.mix.smoothed.next();
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            if let Some(s) = samples.get_mut(0) {
                let dry = clean(*s);
                *s = (dry * (1.0 - mix) + fl.tick(dry, 0.0) * mix) * gain;
            }
            if let Some(s) = samples.get_mut(1) {
                let dry = clean(*s);
                *s = (dry * (1.0 - mix) + fr.tick(dry, 0.13) * mix) * gain;
            }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for GearshiftPlugin {
    const CLAP_ID: &'static str = "com.sp1.gearshift";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Dual-tap pitch shifter — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for GearshiftPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1gearshift0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::PitchShift];
}

nice_export_clap!(GearshiftPlugin);
nice_export_vst3!(GearshiftPlugin);
