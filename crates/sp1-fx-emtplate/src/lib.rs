//! SP-1 EMT Plate — EMT 140/250 plate reverb — born diffuse, remote damper decay
use nice_plug::prelude::*;
use sp1_dsp::machines::emtplate::EmtPlate;
use std::sync::Arc;

pub struct EmtPlatePlugin {
    params: Arc<EmtPlateParams>,
    fx: Option<EmtPlate>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct EmtPlateParams {
    #[id = "decay"]
    pub decay: FloatParam,
    #[id = "predelay"]
    pub predelay: FloatParam,
    #[id = "wetmix"]
    pub wetmix: FloatParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for EmtPlateParams {
    fn default() -> Self {
        Self {
            decay: FloatParam::new("Decay", 2.4, FloatRange::Linear { min: 0.5, max: 5.0 })
                .with_unit(" s")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            predelay: FloatParam::new("Pre-Delay", 20.0, FloatRange::Linear { min: 0.0, max: 100.0 })
                .with_unit(" ms")
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            wetmix: FloatParam::new("Wet Mix", 0.35, FloatRange::Linear { min: 0.0, max: 1.0 })
                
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

impl Default for EmtPlatePlugin {
    fn default() -> Self {
        Self { params: Arc::new(EmtPlateParams::default()), fx: None, sr: None }
    }
}

impl Plugin for EmtPlatePlugin {
    const NAME: &'static str = "SP-1 EMT Plate";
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
        self.fx = Some(EmtPlate::new(sr));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.fx = Some(EmtPlate::new(sr));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        fx.set_decay(self.params.decay.value());
        fx.pre_delay_ms = self.params.predelay.value();
        let wet = self.params.wetmix.value();
        let dry = 1.0 - wet;
        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let (wl, wr) = fx.tick((l + r) * 0.5);
            let outl = l * dry + wl * wet;
            let outr = r * dry + wr * wet;
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for EmtPlatePlugin {
    const CLAP_ID: &'static str = "com.sp1.emtplate";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("EMT 140/250 plate reverb — born diffuse, remote damper decay");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for EmtPlatePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1emtplate00001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Reverb];
}

nice_export_clap!(EmtPlatePlugin);
nice_export_vst3!(EmtPlatePlugin);
