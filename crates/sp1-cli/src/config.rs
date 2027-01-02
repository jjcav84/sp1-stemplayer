//! config — the mastering chain as an instrument. schema per
//! docs/mastering-chain-instrument.md: roles carry the doctrine, presets
//! version the doctrine, every leaf overridable for the smiths.
//!
//! the serde defaults ARE the detroit doctrine — the chain as cavazos's ears
//! tuned it. an empty config section inherits the doctrine; overrides are
//! phrased sparse. regression against the legacy positional chain is by
//! construction: same stages, same order, same numbers.
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Track {
    pub preset: String,
    pub print: Print,
    pub normalize: Normalize,
    pub sidechain: Sidechain,
    pub sections: Option<Sections>,
    #[serde(rename = "reverb")]
    pub reverbs: BTreeMap<String, Reverb>,
    #[serde(rename = "stem")]
    pub stems: Vec<Stem>,
}

impl Default for Track {
    fn default() -> Self {
        Track {
            preset: "detroit".into(),
            print: Print::default(),
            normalize: Normalize::default(),
            sidechain: Sidechain::default(),
            sections: None,
            reverbs: BTreeMap::new(),
            stems: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Print {
    /// explicit print length; absent = longest stem
    pub length_seconds: Option<f32>,
    /// additive silence ahead of the print — device unmute transients must
    /// fire into silence, never fuse with the first onset
    pub head_pad_seconds: f32,
    /// raised-cosine entrance, post-limiter so nothing reinflates it
    pub fade_in_seconds: f32,
    /// mixdown gain into the limiter
    pub headroom: f32,
    pub limiter_ceiling: f32,
    pub limiter_lookahead_ms: f32,
    /// master tape glue: drive, bias (even harmonics), rolloff hz
    pub master_tape: (f32, f32, f32),
    /// vinyl dust texture level
    pub dust: f32,
    /// mono everything below this on the 2-bus — club/vinyl safety
    pub mono_below_hz: f32,
    /// duplicate opening bars ahead of the print so long-release compressors
    /// bed their gain reduction before hit one — dropped after processing
    pub warmup_preroll: bool,
    /// write each processed stem next to the mixdown
    pub write_stems: bool,
    pub mixdown_path: String,
    pub stem_path_pattern: String,
}

impl Default for Print {
    fn default() -> Self {
        Print {
            length_seconds: None,
            head_pad_seconds: 0.3,
            fade_in_seconds: 1.5,
            headroom: 0.68,
            limiter_ceiling: 0.89,
            limiter_lookahead_ms: 50.0,
            master_tape: (1.35, 0.06, 15000.0),
            dust: 0.004,
            mono_below_hz: 120.0,
            warmup_preroll: true,
            write_stems: true,
            mixdown_path: "/tmp/sp1mix.wav".into(),
            stem_path_pattern: "/tmp/sp1final_stem{name}.wav".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Normalize {
    /// reference window in musical units: the densest section. sparse
    /// sections keep their natural dynamic drop — file-global normalization
    /// inverts the arrangement.
    pub tempo: Option<f32>,
    pub bar_start: Option<f32>,
    pub bar_end: Option<f32>,
    /// explicit seconds override (wins over bars when both present)
    pub reference_start_seconds: Option<f32>,
    pub reference_end_seconds: Option<f32>,
    pub target_peak: f32,
}

impl Default for Normalize {
    fn default() -> Self {
        Normalize {
            tempo: None, bar_start: None, bar_end: None,
            reference_start_seconds: None, reference_end_seconds: None,
            target_peak: 0.8,
        }
    }
}

impl Normalize {
    /// resolve the reference window in seconds. precedence: explicit seconds,
    /// then bars*tempo, then the legacy cavazos window.
    pub fn window_seconds(&self) -> (f32, f32) {
        if let (Some(a), Some(b)) = (self.reference_start_seconds, self.reference_end_seconds) {
            return (a, b);
        }
        if let (Some(t), Some(a), Some(b)) = (self.tempo, self.bar_start, self.bar_end) {
            let spb = 4.0 * 60.0 / t; // 4 beats per bar
            return (a * spb, b * spb);
        }
        (68.57, 102.86) // grooveB at 112bpm — the inherited doctrine
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Sidechain {
    /// name of the stem whose low band keys the ducking
    pub key_stem: String,
    /// lowpass the key so snare/hats don't trigger the pump
    pub key_lowpass_hz: f32,
    pub release_ms: f32,
}

impl Default for Sidechain {
    fn default() -> Self {
        Sidechain { key_stem: "drums".into(), key_lowpass_hz: 100.0, release_ms: 240.0 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Sections {
    /// chunked-input doctrine: bars per section and tempo — the render-side
    /// grid the chunks were cut on
    pub bars: Vec<usize>,
    pub tempo: f32,
}

impl Default for Sections {
    fn default() -> Self {
        Sections { bars: vec![8, 16, 8, 16, 8, 16, 8, 16], tempo: 112.0 }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Reverb {
    pub machine: ReverbMachine,
    /// emtplate: damper position
    pub decay_seconds: f32,
    pub predelay_ms: f32,
    /// spaces: the tank rt60
    pub rt60: f32,
    /// band-shape the send, not just the level — kick body stays out of the
    /// wall when the hp is up
    pub send_highpass_hz: f32,
    pub send_lowpass_hz: f32,
    pub return_level: f32,
}

impl Default for Reverb {
    fn default() -> Self {
        Reverb {
            machine: ReverbMachine::EmtPlate,
            decay_seconds: 1.0, predelay_ms: 36.0, rt60: 2.0,
            send_highpass_hz: 0.0, send_lowpass_hz: 22000.0,
            return_level: 0.1,
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ReverbMachine {
    EmtPlate,
    Spaces,
    Boilerroom,
    Spring,
}

impl Default for ReverbMachine {
    fn default() -> Self { ReverbMachine::EmtPlate }
}

/// a stem as configured: identity + sparse overrides. resolution against the
/// role doctrine happens in `resolve`.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Stem {
    pub name: String,
    pub file: String,
    pub role: String,
    /// inline wet replacement (the legacy doctrine) — distinct from sends:
    /// the machine mix REPLACES stem content rather than feeding a bus
    pub wet: Option<f32>,
    pub eq: Option<Vec<(u8, f32, f32, f32)>>,
    pub warmth: Option<f32>,
    pub machines: Option<Vec<MachineStep>>,
    pub tape: Option<(f32, f32, f32)>,
    pub ms: Option<(f32, f32)>,
    pub compressors: Option<Vec<(f32, f32, f32, f32)>>,
    /// silence-restoration gate on dry stems: gaps are compositional structure
    pub gate: Option<(f32, f32, f32)>,
    /// how hard this stem breathes with the kick — 0 ducks nothing
    pub duck_depth: Option<f32>,
    /// send matrix: reverb bus name -> level. tapped post-chain, pre-mixdown
    pub sends: HashMap<String, f32>,
    /// per-stem output limiter ceiling
    pub stem_limiter_ceiling: Option<f32>,
}

impl Default for Stem {
    fn default() -> Self {
        Stem {
            name: String::new(), file: String::new(), role: String::new(),
            wet: None, eq: None, warmth: None, machines: None, tape: None,
            ms: None, compressors: None, gate: None, duck_depth: None,
            sends: HashMap::new(), stem_limiter_ceiling: None,
        }
    }
}

/// machine rack steps — full parameter exposure for the smiths, doctrine
/// defaults from the roles for everyone else
#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(tag = "machine", rename_all = "lowercase")]
pub enum MachineStep {
    Crushdepth { crush: f32, mix: f32 },
    Caliper {},
    Lathe { basecut: f32, res: f32, depth: f32, lfohz: f32 },
    Shard { semitones: f32, grain_ms: f32, feedback: f32, mix: f32 },
    Turbine { rate: f32, depth: f32, mix: f32 },
    Gearshift { semitones: f32, mix: f32 },
    Anvil { mix: f32, feedback: f32 },
    Pendulum { rate: f32, depth: f32 },
}

/// the resolved stem: doctrine + overrides merged, every field concrete
pub struct ResolvedStem {
    pub name: String,
    pub file: String,
    pub wet: f32,
    pub eq: Vec<(u8, f32, f32, f32)>,
    pub warmth: f32,
    pub machines: Vec<MachineStep>,
    pub tape: (f32, f32, f32),
    pub ms: (f32, f32),
    pub compressors: Vec<(f32, f32, f32, f32)>,
    pub gate: Option<(f32, f32, f32)>,
    pub duck_depth: f32,
    pub sends: HashMap<String, f32>,
    pub stem_limiter_ceiling: f32,
}

/// the detroit doctrine, per role — literally the legacy positional arrays,
/// named. this IS the regression: a stem with a role and no overrides
/// receives exactly what the hardcoded chain gave its positional counterpart.
fn doctrine(role: &str) -> Result<ResolvedStem, String> {
    let d = match role {
        // tight low end, knock body, mud squelch, airy but capped. crushdepth
        // bite + caliper tone. gate: drum gaps are structure.
        "drums" => ResolvedStem {
            name: role.into(), file: String::new(),
            wet: 0.0,
            eq: vec![(1, 30.0, 0.707, 0.0), (1, 30.0, 0.707, 0.0), (2, 100.0, 0.9, 4.0), (2, 400.0, 1.6, -5.0), (0, 16000.0, 0.707, 0.0)],
            warmth: 1.6,
            machines: vec![
                MachineStep::Crushdepth { crush: 1.5, mix: 0.6 },
                MachineStep::Caliper {},
            ],
            tape: (1.8, 0.12, 14000.0),
            ms: (200.0, 0.7),
            compressors: vec![(20.0, 2000.0, -15.0, 1.8), (2.0, 900.0, -11.0, 4.0)],
            gate: Some((-42.0, -54.0, 90.0)),
            duck_depth: 0.0,
            sends: HashMap::new(),
            stem_limiter_ceiling: 0.95,
        },
        // owns lows, honk squelched, dark cap. lathe resonant sweep, hottest
        // tape — the acid growl lives there. mono lows: clubs sum to mono anyway.
        "bass" => ResolvedStem {
            name: role.into(), file: String::new(),
            wet: 0.0,
            eq: vec![(1, 32.0, 0.707, 0.0), (2, 250.0, 1.4, -4.0), (0, 3000.0, 0.707, 0.0), (0, 3000.0, 0.707, 0.0)],
            warmth: 1.5,
            machines: vec![
                MachineStep::Lathe { basecut: 700.0, res: 0.55, depth: 0.5, lfohz: 0.09 },
            ],
            tape: (2.4, 0.18, 11000.0),
            ms: (150.0, 0.5),
            compressors: vec![(10.0, 1800.0, -20.0, 2.0), (2.5, 800.0, -14.0, 4.0)],
            gate: Some((-42.0, -54.0, 90.0)),
            duck_depth: 0.55,
            sends: HashMap::new(),
            stem_limiter_ceiling: 0.95,
        },
        // clear of bass territory, wide, dark. shard crystals into turbine
        // phase drift, drenched wet in the legacy doctrine.
        "pads" => ResolvedStem {
            name: role.into(), file: String::new(),
            wet: 0.17,
            eq: vec![(1, 100.0, 0.707, 0.0), (1, 100.0, 0.707, 0.0), (2, 3200.0, 1.8, -5.5), (0, 7500.0, 0.707, 0.0)],
            warmth: 1.25,
            machines: vec![
                MachineStep::Shard { semitones: 12.0, grain_ms: 85.0, feedback: 0.3, mix: 0.12 },
                MachineStep::Turbine { rate: 0.07, depth: 0.6, mix: 0.45 },
            ],
            tape: (1.3, 0.08, 13000.0),
            ms: (100.0, 1.45),
            compressors: vec![(30.0, 2400.0, -19.0, 1.5), (12.0, 1200.0, -16.0, 2.0)],
            gate: None,
            duck_depth: 0.22,
            sends: HashMap::new(),
            stem_limiter_ceiling: 0.95,
        },
        // thin/eerie, presence lift then harsh squelch. the gearshift multitap
        // was tuned for sparse bells — dense melodic material should override
        // the machine rack, not inherit it.
        "stabs" => ResolvedStem {
            name: role.into(), file: String::new(),
            wet: 0.08,
            eq: vec![(1, 140.0, 0.707, 0.0), (1, 140.0, 0.707, 0.0), (2, 2800.0, 1.6, -6.0), (0, 9000.0, 0.707, 0.0)],
            warmth: 1.35,
            machines: vec![
                MachineStep::Gearshift { semitones: -7.0, mix: 0.15 },
                MachineStep::Anvil { mix: 0.3, feedback: 0.45 },
                MachineStep::Pendulum { rate: 0.11, depth: 0.8 },
            ],
            tape: (1.5, 0.10, 14000.0),
            ms: (140.0, 1.2),
            compressors: vec![(15.0, 2000.0, -19.0, 2.2), (3.0, 1000.0, -15.0, 3.5)],
            gate: None,
            duck_depth: 0.0,
            sends: HashMap::new(),
            stem_limiter_ceiling: 0.95,
        },
        other => return Err(format!(
            "unknown role '{}'. roles with doctrine: drums, bass, pads, stabs. \
             to write a new role, copy a nearby one and override — the doctrine \
             grows by ear, not by guessing.", other)),
    };
    Ok(d)
}

impl Stem {
    /// merge the sparse config over the role doctrine
    pub fn resolve(&self) -> Result<ResolvedStem, String> {
        let mut r = doctrine(&self.role)?;
        r.name = if self.name.is_empty() { self.role.clone() } else { self.name.clone() };
        r.file = self.file.clone();
        if let Some(v) = self.wet { r.wet = v; }
        if let Some(v) = &self.eq { r.eq = v.clone(); }
        if let Some(v) = self.warmth { r.warmth = v; }
        if let Some(v) = &self.machines { r.machines = v.clone(); }
        if let Some(v) = self.tape { r.tape = v; }
        if let Some(v) = self.ms { r.ms = v; }
        if let Some(v) = &self.compressors { r.compressors = v.clone(); }
        if self.gate.is_some() { r.gate = self.gate; }
        if let Some(v) = self.duck_depth { r.duck_depth = v; }
        r.sends = self.sends.clone();
        if let Some(v) = self.stem_limiter_ceiling { r.stem_limiter_ceiling = v; }
        Ok(r)
    }
}

pub fn load(path: &str) -> Result<Track, String> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| format!("read {}: {}", path, e))?;
    toml::from_str(&text).map_err(|e| format!("parse {}: {}", path, e))
}
