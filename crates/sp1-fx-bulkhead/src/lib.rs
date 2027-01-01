//! Bulkhead — the silence gate. Stereo-linked envelope, single gain for both channels:
//! L/R share one gate state exactly as in the offline chain.
use nice_plug::prelude::*;
use sp1_dsp::effects::bulkhead::Bulkhead;
use std::sync::Arc;

pub struct BulkheadPlugin {
    params: Arc<BulkheadParams>,
    gate: Option<Bulkhead>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct BulkheadParams {
    /// level above which the gate opens — the offline chain runs -42 dB
    #[id = "open"]
    pub open_db: FloatParam,
    /// level below which it closes — the offline chain runs -54 dB, 12 dB of hysteresis
    #[id = "close"]
    pub close_db: FloatParam,
    /// envelope release — the offline chain runs 2000 ms so decays survive intact
    #[id = "release"]
    pub release_ms: FloatParam,
    #[id = "output"]
    pub output: FloatParam,
}

impl Default for BulkheadParams {
    fn default() -> Self {
        Self {
            open_db: FloatParam::new("Open", -42.0, FloatRange::Linear { min: -80.0, max: 0.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            close_db: FloatParam::new("Close", -54.0, FloatRange::Linear { min: -90.0, max: -10.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            release_ms: FloatParam::new("Release", 2000.0, FloatRange::Skewed { min: 20.0, max: 5000.0, factor: FloatRange::skew_factor(-1.5) })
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

impl Default for BulkheadPlugin {
    fn default() -> Self {
        Self { params: Arc::new(BulkheadParams::default()), gate: None, sr: None }
    }
}

impl Plugin for BulkheadPlugin {
    const NAME: &'static str = "SP-1 Bulkhead";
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
        self.gate = Some(Bulkhead::with_sr(
            sr,
            self.params.open_db.value(),
            self.params.close_db.value(),
            self.params.release_ms.value(),
        ));
        self.sr = Some(sr);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.gate = Some(Bulkhead::with_sr(
                sr,
                self.params.open_db.value(),
                self.params.close_db.value(),
                self.params.release_ms.value(),
            ));
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(gate) = self.gate.as_mut() else { return ProcessStatus::Normal; };
        let sr = self.sr.unwrap_or(48000.0);
        // envelope coefficients are per-construction; thresholds are live. recompute
        // fade steps from the same constants the batch path uses.
        let fade_up = 1.0f32 / (0.002 * sr);
        let fade_dn = 1.0f32 / (0.020 * sr);
        for mut samples in buffer.iter_samples() {
            gate.open_db = self.params.open_db.value();
            gate.close_db = self.params.close_db.value();
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let [outl, outr] = gate.tick(l, r, fade_up, fade_dn);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for BulkheadPlugin {
    const CLAP_ID: &'static str = "com.sp1.bulkhead";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Hysteresis silence gate with ramped edges — the SP-1 machine-shop rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Gate];
}

impl Vst3Plugin for BulkheadPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1bulkhead00001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(BulkheadPlugin);
nice_export_vst3!(BulkheadPlugin);
