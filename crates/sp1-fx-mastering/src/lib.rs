//! SP-1 Mastering Chain — the whole wired rack as one plugin.
//! VT-5 passive EQ → NSEQ-2 parametric → nvelope transients → SLAM! limiting
//! → CUTTER vinyl matrix. the mastering discipline order, in your DAW.
use nice_plug::prelude::*;
use sp1_dsp::mastering::MasteringChain;
use sp1_dsp::machines::nseq2::Topology;
use std::sync::Arc;

pub struct MasteringPlugin {
    params: Arc<MasteringParams>,
    chain: Option<MasteringChain>,
    // vt5 setters rebuild the passive network — zeroing band state. applying
    // them every block clicks at block boundaries and breaks automation
    applied_vt5: f32,
}

#[derive(Params)]
pub struct MasteringParams {
    /// VT-5 low shelf boost at 40Hz — the passive LC bottom end
    #[id = "lowboost"]
    pub low_boost: FloatParam,
    /// nvelope attack — negative softens, positive sharpens transients
    #[id = "attack"]
    pub attack: FloatParam,
    /// nvelope sustain — negative tightens, positive extends tails
    #[id = "sustain"]
    pub sustain: FloatParam,
    /// SLAM drive — how hard the optical+FET stages are pushed
    #[id = "drive"]
    pub drive: FloatParam,
    /// FET limiter ceiling — where peaks get pinned
    #[id = "ceiling"]
    pub ceiling: FloatParam,
    /// CUTTER width — negative collapses sides toward vinyl-safe mono
    #[id = "width"]
    pub width: FloatParam,
    /// NSEQ-2 topology — 0 = JFET clean wire, 1 = triode glass
    #[id = "topology"]
    pub topology: IntParam,

    #[id = "output"]
    pub output: FloatParam,
}

impl Default for MasteringParams {
    fn default() -> Self {
        Self {
            low_boost: FloatParam::new("Low Boost", 0.0, FloatRange::Linear { min: 0.0, max: 16.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            attack: FloatParam::new("Attack", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            sustain: FloatParam::new("Sustain", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            drive: FloatParam::new("SLAM Drive", 1.2, FloatRange::Linear { min: 0.5, max: 4.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            ceiling: FloatParam::new("Ceiling", 0.7, FloatRange::Linear { min: 0.3, max: 1.0 })
                .with_value_to_string(formatters::v2s_f32_rounded(2)),
            width: FloatParam::new("Width", 0.0, FloatRange::Linear { min: -4.0, max: 6.0 })
                .with_unit(" dB")
                .with_value_to_string(formatters::v2s_f32_rounded(1)),
            topology: IntParam::new("Topology", 0, IntRange::Linear { min: 0, max: 1 }),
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

impl Default for MasteringPlugin {
    fn default() -> Self {
        Self { params: Arc::new(MasteringParams::default()), chain: None, applied_vt5: f32::NAN }
    }
}

impl Plugin for MasteringPlugin {
    const NAME: &'static str = "SP-1 Mastering Chain";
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
        self.chain = Some(MasteringChain::new(buffer_config.sample_rate));
        true
    }

    fn reset(&mut self) {
        // chain carries no host-visible state worth resetting mid-stream
    }

    fn process(&mut self, buffer: &mut Buffer, _aux: &mut AuxiliaryBuffers, _context: &mut impl ProcessContext<Self>) -> ProcessStatus {
        let _ftz = sp1_dsp::ftz::ScopedFtzDaz::enter();
        let Some(chain) = self.chain.as_mut() else {
            return ProcessStatus::Normal;
        };
        // apply params — the console remembers where you left it
        let lb = self.params.low_boost.value();
        if lb != self.applied_vt5 {
            chain.vt5.l.set_low_boost(1, lb);
            chain.vt5.r.set_low_boost(1, lb);
            self.applied_vt5 = lb;
        }
        chain.nvelope.l.attack = self.params.attack.value();
        chain.nvelope.r.attack = self.params.attack.value();
        chain.nvelope.l.sustain = self.params.sustain.value();
        chain.nvelope.r.sustain = self.params.sustain.value();
        chain.slam.drive = self.params.drive.value();
        chain.slam.fet_l.threshold = self.params.ceiling.value();
        chain.slam.fet_r.threshold = self.params.ceiling.value();
        chain.cutter.set_width(self.params.width.value());
        let topo = if self.params.topology.value() == 0 { Topology::Jfet } else { Topology::Triode };
        chain.nseq.l.topology = topo;
        chain.nseq.r.topology = topo;

        for mut samples in buffer.iter_samples() {
            let gain = self.params.output.smoothed.next();
            let clean = |x: f32| if x.is_finite() { x } else { 0.0 };
            let l = samples.get_mut(0).map(|s| clean(*s)).unwrap_or(0.0);
            let r = samples.get_mut(1).map(|s| clean(*s)).unwrap_or(0.0);
            let (outl, outr) = chain.tick(l, r);
            if let Some(s) = samples.get_mut(0) { *s = outl * gain; }
            if let Some(s) = samples.get_mut(1) { *s = outr * gain; }
        }
        ProcessStatus::Normal
    }
}

impl ClapPlugin for MasteringPlugin {
    const CLAP_ID: &'static str = "com.sp1.mastering-chain";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("the wired mastering rack");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[ClapFeature::AudioEffect, ClapFeature::Stereo, ClapFeature::Mono];
}

impl Vst3Plugin for MasteringPlugin {
    const VST3_CLASS_ID: [u8; 16] = *b"sp1mastering0001";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[Vst3SubCategory::Fx, Vst3SubCategory::Mastering];
}

nice_export_clap!(MasteringPlugin);
nice_export_vst3!(MasteringPlugin);
