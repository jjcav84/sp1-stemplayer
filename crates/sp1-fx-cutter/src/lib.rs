//! SP-1 Cutter — vinyl mastering transfer console: stepped trims + mid/side width.
use nice_plug::prelude::*;
use sp1_dsp::machines::cutter::Cutter;
use std::sync::Arc;

pub struct CutterPlugin {
    params: Arc<CutterParams>,
    fx: Option<Cutter>,
}

#[derive(Params)]
pub struct CutterParams {
    #[id = "input"]
    pub input: FloatParam,
    #[id = "width"]
    pub width: FloatParam,
    #[id = "outtrim"]
    pub outtrim: FloatParam,
}

impl Default for CutterParams {
    fn default() -> Self {
        // the real console's stepped attenuators quantize to 0.5dB — the machine does it internally
        Self {
            input: FloatParam::new("Input Trim", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            width: FloatParam::new("Width", 0.0, FloatRange::Linear { min: -4.0, max: 6.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            outtrim: FloatParam::new("Output Trim", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
        }
    }
}

impl Default for CutterPlugin {
    fn default() -> Self {
        Self { params: Arc::new(CutterParams::default()), fx: None }
    }
}

impl Plugin for CutterPlugin {
    const NAME: &'static str = "SP-1 Cutter";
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
        _buffer_config: &BufferConfig,
        _context: &mut impl ActivateContext<Self>,
    ) -> bool {
        self.fx = Some(Cutter::new());
        true
    }

    fn reset(&mut self) {
        self.fx = Some(Cutter::new());
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(fx) = self.fx.as_mut() else {
            return ProcessStatus::Normal;
        };
        for mut samples in buffer.iter_samples() {
            let inp = self.params.input.smoothed.next();
            let width = self.params.width.smoothed.next();
            let outt = self.params.outtrim.smoothed.next();
            fx.set_input_trim(inp);
            fx.set_width(width);
            fx.set_output_trim(outt);
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let ((_pl, _pr), (cl, cr)) = fx.tick(l, r);
            if let Some(s) = samples.get_mut(0) { *s = cl; }
            if let Some(s) = samples.get_mut(1) { *s = cr; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for CutterPlugin {
    const CLAP_ID: &'static str = "com.sp1.cutter";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Vinyl mastering transfer console — stepped trims, mid/side width");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo];
}

impl Vst3Plugin for CutterPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1cutter0000000";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Mastering];
}

nice_export_clap!(CutterPlugin);
nice_export_vst3!(CutterPlugin);
