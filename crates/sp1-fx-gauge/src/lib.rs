//! SP-1 Gauge — elysia alpha compressor: feedback/feedforward topology
//! switching, auto fast attack, integrated M/S matrix, niveau tilt EQ,
//! and the rounding soft clipper. the mastering compressor that is two
//! different machines depending on where the sidechain taps.
use nice_plug::prelude::*;
use sp1_dsp::machines::gauge::{soft_clip, GaugeChannel, NiveauFilter};
use std::sync::Arc;

pub struct GaugePlugin {
    params: Arc<GaugeParams>,
    ch_a: Option<GaugeChannel>,
    ch_b: Option<GaugeChannel>,
    niv_l: Option<NiveauFilter>,
    niv_r: Option<NiveauFilter>,
    sr: Option<f32>,
}

#[derive(Params)]
pub struct GaugeParams {
    /// threshold — linear domain inside, presented in dB
    #[id = "thresh"]
    pub threshold: FloatParam,
    /// ratio — the effective character depends on topology
    #[id = "ratio"]
    pub ratio: FloatParam,
    /// attack time — auto fast shortens it on loud transients
    #[id = "attack"]
    pub attack: FloatParam,
    /// release time
    #[id = "release"]
    pub release: FloatParam,
    /// topology — 0 feedback (smooth, moderate), 1 feedforward (hard, toward limiting)
    #[id = "topology"]
    pub topology: IntParam,
    /// auto fast — attack shortens automatically on fast loud transients
    #[id = "autofast"]
    pub auto_fast: IntParam,
    /// M/S mode — compress mid and side independently
    #[id = "msmode"]
    pub ms_mode: IntParam,
    /// niveau tilt — positive brightens, negative darkens, the whole spectrum pivots
    #[id = "tilt"]
    pub tilt: FloatParam,
    /// niveau center frequency — where the spectrum pivots
    #[id = "tiltcenter"]
    pub tilt_center: FloatParam,
    /// soft clip output — rounding, not brickwalling
    #[id = "softclip"]
    pub soft_clip_on: IntParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for GaugeParams {
    fn default() -> Self {
        Self {
            threshold: FloatParam::new("Threshold", -12.0, FloatRange::Linear { min: -40.0, max: 0.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            ratio: FloatParam::new("Ratio", 2.0, FloatRange::Linear { min: 1.0, max: 10.0 })
                .with_unit(":1")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            attack: FloatParam::new(
                "Attack",
                30.0,
                FloatRange::Skewed { min: 0.1, max: 100.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(1)),
            release: FloatParam::new(
                "Release",
                200.0,
                FloatRange::Skewed { min: 10.0, max: 1000.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" ms")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            topology: IntParam::new("Topology", 0, IntRange::Linear { min: 0, max: 1 }),
            auto_fast: IntParam::new("Auto Fast", 1, IntRange::Linear { min: 0, max: 1 }),
            ms_mode: IntParam::new("M/S Mode", 0, IntRange::Linear { min: 0, max: 1 }),
            tilt: FloatParam::new("Niveau Tilt", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            tilt_center: FloatParam::new(
                "Tilt Center",
                900.0,
                FloatRange::Skewed { min: 200.0, max: 4000.0, factor: FloatRange::skew_factor(-2.0) },
            )
            .with_unit(" Hz")
            .with_value_to_string(formatters::v2s_f32_rounded(0)),
            soft_clip_on: IntParam::new("Soft Clip", 0, IntRange::Linear { min: 0, max: 1 }),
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

impl Default for GaugePlugin {
    fn default() -> Self {
        Self { params: Arc::new(GaugeParams::default()), ch_a: None, ch_b: None, niv_l: None, niv_r: None, sr: None }
    }
}

impl GaugePlugin {
    fn rebuild(&mut self, sr: f32) {
        self.ch_a = Some(GaugeChannel::new(sr));
        self.ch_b = Some(GaugeChannel::new(sr));
        self.niv_l = Some(NiveauFilter::new(sr));
        self.niv_r = Some(NiveauFilter::new(sr));
    }
}

impl Plugin for GaugePlugin {
    const NAME: &'static str = "SP-1 Gauge";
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
        self.sr = Some(buffer_config.sample_rate);
        self.rebuild(buffer_config.sample_rate);
        true
    }

    fn reset(&mut self) {
        if let Some(sr) = self.sr {
            self.rebuild(sr);
        }
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let (Some(cha), Some(chb), Some(nl), Some(nr)) =
            (self.ch_a.as_mut(), self.ch_b.as_mut(), self.niv_l.as_mut(), self.niv_r.as_mut())
        else {
            return ProcessStatus::Normal;
        };
        let p = self.params.as_ref();
        let thr_lin = util::db_to_gain(p.threshold.value());
        for ch in [&mut *cha, &mut *chb] {
            ch.threshold = thr_lin;
            ch.ratio = p.ratio.value();
            ch.attack_ms = p.attack.value();
            ch.release_ms = p.release.value();
            ch.feedforward = p.topology.value() == 1;
            ch.auto_fast = p.auto_fast.value() == 1;
        }
        nl.tilt = p.tilt.value();
        nr.tilt = p.tilt.value();
        nl.center_hz = p.tilt_center.value();
        nr.center_hz = p.tilt_center.value();
        let ms = p.ms_mode.value() == 1;
        let clip = p.soft_clip_on.value() == 1;

        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            // topology pair: in stereo mode the channels are L and R;
            // in M/S they are mid and side, matrixed around the compressors
            let (a_in, b_in) = if ms {
                ((l + r) * 0.5, (l - r) * 0.5)
            } else {
                (l, r)
            };
            let a_out = cha.tick(a_in);
            let b_out = chb.tick(b_in);
            let (mut cl, mut cr) = if ms {
                (a_out + b_out, a_out - b_out)
            } else {
                (a_out, b_out)
            };
            cl = nl.tick(cl);
            cr = nr.tick(cr);
            if clip {
                cl = soft_clip(cl);
                cr = soft_clip(cr);
            }
            if let Some(s) = samples.get_mut(0) { *s = cl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = cr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for GaugePlugin {
    const CLAP_ID: &'static str = "com.sp1.gauge";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("elysia alpha mastering compressor — topology switching, M/S, niveau tilt");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Compressor];
}

impl Vst3Plugin for GaugePlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1gauge00000001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Dynamics];
}

nice_export_clap!(GaugePlugin);
nice_export_vst3!(GaugePlugin);
