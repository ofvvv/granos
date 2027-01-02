use nih_plug::prelude::*;
use crate::ui::editor::AspectWindowState;
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

pub const DEFAULT_WIDTH: u32 = 1400;
pub const DEFAULT_HEIGHT: u32 = 1050;

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum EngineMode {
    #[id = "cloud"]
    #[name = "CLOUD"]
    Cloud,
    #[id = "quantic"]
    #[name = "QUANTIC"]
    Quantic,
    #[id = "stretch"]
    #[name = "STRETCH"]
    Stretch,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum GrainEnvPreset {
    #[default]
    #[id = "hann"]
    #[name = "Hann"]
    Hann,
    #[id = "tukey"]
    #[name = "Tukey"]
    Tukey,
    #[id = "triangle"]
    #[name = "Tri"]
    Triangle,
    #[id = "pluck"]
    #[name = "Pluck"]
    Pluck,
    #[id = "swell"]
    #[name = "Swell"]
    Swell,
    #[id = "perc"]
    #[name = "Perc"]
    Perc,
    #[id = "custom"]
    #[name = "Custom"]
    Custom,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum PitchScale {
    #[id = "free"]
    #[name = "Free"]
    Free,
    #[id = "octaves"]
    #[name = "Oct"]
    Octaves,
    #[id = "fifths"]
    #[name = "5ths"]
    Fifths,
    #[id = "major"]
    #[name = "Maj"]
    Major,
    #[id = "minor"]
    #[name = "Min"]
    Minor,
    #[id = "dorian"]
    #[name = "Dor"]
    Dorian,
    #[id = "pentatonic"]
    #[name = "Pent"]
    Pentatonic,
    #[id = "lydian"]
    #[name = "Lyd"]
    Lydian,
    #[id = "chromatic"]
    #[name = "Chrom"]
    Chromatic,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum SyncDiv {
    #[id = "free"]
    #[name = "Free"]
    Free,
    #[id = "1_64"]
    #[name = "1/64"]
    D1_64,
    #[id = "1_32"]
    #[name = "1/32"]
    D1_32,
    #[id = "1_32t"]
    #[name = "1/32T"]
    D1_32T,
    #[id = "1_16"]
    #[name = "1/16"]
    D1_16,
    #[id = "1_16t"]
    #[name = "1/16T"]
    D1_16T,
    #[id = "1_8"]
    #[name = "1/8"]
    D1_8,
    #[id = "1_8t"]
    #[name = "1/8T"]
    D1_8T,
    #[id = "1_4"]
    #[name = "1/4"]
    D1_4,
    #[id = "1_2"]
    #[name = "1/2"]
    D1_2,
    #[id = "1_1"]
    #[name = "1/1"]
    D1_1,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ShaperRate {
    #[id = "1_16"]
    #[name = "1/16"]
    D1_16,
    #[id = "1_8"]
    #[name = "1/8"]
    D1_8,
    #[id = "1_4"]
    #[name = "1/4"]
    D1_4,
    #[id = "1_2"]
    #[name = "1/2"]
    D1_2,
    #[id = "1_bar"]
    #[name = "1 Bar"]
    Bar1,
    #[id = "2_bar"]
    #[name = "2 Bar"]
    Bar2,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ShaperTarget {
    #[id = "volume"]
    #[name = "Vol"]
    Volume,
    #[id = "halftime"]
    #[name = "Half-Time"]
    HalfTime,
    #[id = "time_warp"]
    #[name = "Time Warp"]
    TimeWarp,
    #[id = "reverse"]
    #[name = "Reverse"]
    Reverse,
    #[id = "tape_stop"]
    #[name = "Tape Stop"]
    TapeStop,
    #[id = "filter"]
    #[name = "LP Filt"]
    Filter,
    #[id = "filter_hp"]
    #[name = "HP Filt"]
    FilterHp,
    #[id = "filter_bp"]
    #[name = "BP Filt"]
    FilterBp,
    #[id = "pan"]
    #[name = "Pan"]
    Pan,
    #[id = "width"]
    #[name = "Width"]
    Width,
    #[id = "vol_filter"]
    #[name = "V+F"]
    VolFilter,
}

/// 14 multi-topology distortion / waveshaping & phase-modulation algorithms for the Furnace module.
#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum FurnaceMode {
    #[id = "warm_tube"]
    #[name = "Warm Tube"]
    WarmTube,
    #[id = "analog_tape"]
    #[name = "Analog Tape"]
    AnalogTape,
    #[id = "diode_clip"]
    #[name = "Diode Clip"]
    DiodeClip,
    #[id = "hard_clip"]
    #[name = "Hard Clip"]
    HardClip,
    #[id = "sine_fold"]
    #[name = "Sine Fold"]
    SineFold,
    #[id = "tri_fold"]
    #[name = "Tri Fold"]
    TriFold,
    #[id = "full_rect"]
    #[name = "Full Rect"]
    FullRectify,
    #[id = "half_rect"]
    #[name = "Half Rect"]
    HalfRectify,
    #[id = "bit_crush"]
    #[name = "Bit Crush"]
    BitCrush,
    #[id = "scream_fuzz"]
    #[name = "Scream Fuzz"]
    ScreamFuzz,
    #[id = "slew_grit"]
    #[name = "Slew Grit"]
    SlewGrit,
    #[id = "phase_warp"]
    #[name = "Phase Warp"]
    PhaseWarp,
    #[id = "erosion_sine"]
    #[name = "Erosion Sine"]
    ErosionSine,
    #[id = "erosion_noise"]
    #[name = "Erosion Noise"]
    ErosionNoise,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum FurnaceBand {
    #[id = "full"]
    #[name = "Full"]
    Full,
    #[id = "highs"]
    #[name = "Highs"]
    Highs,
    #[id = "mids"]
    #[name = "Mids"]
    Mids,
    #[id = "lows"]
    #[name = "Lows"]
    Lows,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ModMode {
    #[id = "chorus"]
    #[name = "Chorus"]
    Chorus,
    #[id = "ensemble"]
    #[name = "Ensemble"]
    Ensemble,
    #[id = "flanger"]
    #[name = "Flanger"]
    Flanger,
    #[id = "phaser"]
    #[name = "Phaser"]
    Phaser,
    #[id = "haas_wide"]
    #[name = "Haas Wide"]
    HaasWide,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ResonatorMode {
    #[id = "comb_chord"]
    #[name = "Comb Chord"]
    CombChord,
    #[id = "modal_bank"]
    #[name = "Modal Bank"]
    ModalBank,
    #[id = "disperse_only"]
    #[name = "Disperser"]
    DisperseOnly,
    #[id = "hybrid"]
    #[name = "Comb+Disp"]
    Hybrid,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ResonatorChord {
    #[id = "unison"]
    #[name = "Octave"]
    Unison,
    #[id = "fifth"]
    #[name = "5th"]
    Fifth,
    #[id = "minor"]
    #[name = "Minor"]
    Minor,
    #[id = "major"]
    #[name = "Major"]
    Major,
    #[id = "sus4"]
    #[name = "Sus4"]
    Sus4,
    #[id = "min9"]
    #[name = "Min9"]
    Min9,
    #[id = "inharm"]
    #[name = "Metal"]
    Inharm,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum MorphFilterType {
    #[id = "lp_bp_hp"]
    #[name = "LP→BP→HP"]
    LpBpHp,
    #[id = "lp_notch_hp"]
    #[name = "LP→N→HP"]
    LpNotchHp,
    #[id = "vocal_formant"]
    #[name = "Formant"]
    VocalFormant,
    #[id = "comb_notch"]
    #[name = "Comb"]
    CombNotch,
    #[id = "dual_peak"]
    #[name = "Dual Peak"]
    DualPeak,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum VocoderCarrier {
    #[id = "spectral"]
    #[name = "Spectral"]
    Spectral,
    #[id = "whisper"]
    #[name = "Whisper"]
    Whisper,
    #[id = "self_robot"]
    #[name = "Self-Robot"]
    SelfRobot,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum VocoderOrder {
    #[id = "soft_1x"]
    #[name = "1x Soft"]
    Soft1x,
    #[id = "crisp_2x"]
    #[name = "2x Crisp"]
    Crisp2x,
    #[id = "sharp_3x"]
    #[name = "3x Sharp"]
    Sharp3x,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum VocoderDist {
    #[id = "log"]
    #[name = "Log"]
    Log,
    #[id = "vocal"]
    #[name = "Vocal"]
    Vocal,
    #[id = "linear"]
    #[name = "Linear"]
    Linear,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum VocoderModSrc {
    #[default]
    #[id = "main"]
    #[name = "Main"]
    Main,
    #[id = "aux_1"]
    #[name = "Aux 1"]
    Aux1,
    #[id = "aux_2"]
    #[name = "Aux 2"]
    Aux2,
    #[id = "aux_3"]
    #[name = "Aux 3"]
    Aux3,
    #[id = "aux_4"]
    #[name = "Aux 4"]
    Aux4,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum VocoderCarSrc {
    #[default]
    #[id = "internal"]
    #[name = "Internal"]
    Internal,
    #[id = "main"]
    #[name = "Main"]
    Main,
    #[id = "aux_1"]
    #[name = "Aux 1"]
    Aux1,
    #[id = "aux_2"]
    #[name = "Aux 2"]
    Aux2,
    #[id = "aux_3"]
    #[name = "Aux 3"]
    Aux3,
    #[id = "aux_4"]
    #[name = "Aux 4"]
    Aux4,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum DynamicsMode {
    #[id = "over_top"]
    #[name = "Over-Top"]
    OverTop,
    #[id = "opto"]
    #[name = "Opto"]
    Opto,
    #[id = "clean_3b"]
    #[name = "Clean 3B"]
    Clean3B,
    #[id = "transient"]
    #[name = "Transient"]
    Transient,
    #[id = "glue"]
    #[name = "Glue"]
    Glue,
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Serialize, Deserialize)]
pub enum PitchFreqMode {
    #[id = "transpose"]
    #[name = "Transpose"]
    Transpose,
    #[id = "quantize"]
    #[name = "Hard Tune"]
    Quantize,
    #[id = "robot"]
    #[name = "Robot"]
    Robot,
    #[id = "freq_shift"]
    #[name = "Freq Shift"]
    FreqShift,
    #[id = "ring_mod"]
    #[name = "Ring Mod"]
    RingMod,
    #[id = "hybrid"]
    #[name = "Voice+Freq"]
    Hybrid,
}

fn pct_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| format!("{:.0}%", v * 100.0))
}

fn pct_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        s.trim()
            .trim_end_matches('%')
            .parse::<f32>()
            .ok()
            .map(|v| (v / 100.0).clamp(0.0, 1.0))
    })
}

fn signed_pct_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| format!("{:+.0}%", v * 100.0))
}

fn signed_pct_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        s.trim()
            .trim_end_matches('%')
            .trim()
            .parse::<f32>()
            .ok()
            .map(|v| (v / 100.0).clamp(-1.0, 1.0))
    })
}

fn st_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| format!("{:+.1} st", v))
}

fn st_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let lower = s.trim().to_ascii_lowercase();
        let cleaned = lower
            .trim_end_matches("semitones")
            .trim_end_matches("semi")
            .trim_end_matches("st")
            .trim();
        cleaned.parse::<f32>().ok()
    })
}

fn ms_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| format!("{:.0} ms", v))
}

fn ms_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let lower = s.trim().to_ascii_lowercase();
        let cleaned = lower.trim_end_matches("ms").trim();
        cleaned.parse::<f32>().ok()
    })
}

fn db_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| format!("{:+.1} dB", v))
}

fn db_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let lower = s.trim().to_ascii_lowercase();
        let cleaned = lower.trim_end_matches("db").trim();
        cleaned.parse::<f32>().ok()
    })
}

fn hz_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let lower = s.trim().to_ascii_lowercase();
        if let Some(num) = lower.strip_suffix("khz").or_else(|| lower.strip_suffix('k')) {
            num.trim().parse::<f32>().ok().map(|v| v * 1000.0)
        } else {
            lower.trim_end_matches("hz").trim().parse::<f32>().ok()
        }
    })
}

fn speed_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| {
        if v.abs() < 0.01 {
            "HOLD".to_string()
        } else {
            format!("{:+.2}×", v)
        }
    })
}

fn speed_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let lower = s.trim().to_ascii_lowercase();
        if lower == "hold" {
            return Some(0.0);
        }
        lower
            .trim_end_matches('×')
            .trim_end_matches('x')
            .trim()
            .parse::<f32>()
            .ok()
    })
}

fn stretch_factor_formatter() -> Arc<dyn Fn(f32) -> String + Send + Sync> {
    Arc::new(|v| {
        if v >= 99.5 {
            "∞ MAX".to_string()
        } else {
            format!("{:.1}×", v)
        }
    })
}

fn stretch_factor_parser() -> Arc<dyn Fn(&str) -> Option<f32> + Send + Sync> {
    Arc::new(|s| {
        let lower = s.trim().to_ascii_lowercase();
        if lower.contains("max") || lower.contains('∞') {
            return Some(100.0);
        }
        lower
            .trim_end_matches('×')
            .trim_end_matches('x')
            .trim()
            .parse::<f32>()
            .ok()
            .map(|v| v.clamp(1.0, 100.0))
    })
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum StretchBufLen {
    #[default]
    #[id = "12s"]
    #[name = "12s"]
    S12,
    #[id = "30s"]
    #[name = "30s"]
    S30,
    #[id = "60s"]
    #[name = "60s"]
    S60,
    #[id = "2m"]
    #[name = "2m"]
    M2,
    #[id = "5m"]
    #[name = "5m"]
    M5,
}

impl StretchBufLen {
    pub const ALL: [StretchBufLen; 5] = [
        StretchBufLen::S12,
        StretchBufLen::S30,
        StretchBufLen::S60,
        StretchBufLen::M2,
        StretchBufLen::M5,
    ];

    #[inline]
    pub fn seconds(self) -> usize {
        match self {
            StretchBufLen::S12 => 12,
            StretchBufLen::S30 => 30,
            StretchBufLen::S60 => 60,
            StretchBufLen::M2 => 120,
            StretchBufLen::M5 => 300,
        }
    }

    #[inline]
    pub fn label(self) -> &'static str {
        match self {
            StretchBufLen::S12 => "12s",
            StretchBufLen::S30 => "30s",
            StretchBufLen::S60 => "60s",
            StretchBufLen::M2 => "2m",
            StretchBufLen::M5 => "5m",
        }
    }
}

/// Compute ordered 3-way parallel morph boundaries & weights from `(engine_morph, engine_morph_b)`.
/// Returns `(w_cloud, w_quantic, w_stretch, s1, s2)` where:
/// - `raw_s1 = 1.0 - engine_morph` (0.0 -> 100% Cloud, 1.0 -> 100% Quantic compatibility)
/// - `raw_s2 = engine_morph_b` (1.0 -> 0% Stretch default, 0.0 -> 100% Stretch)
/// - `s1 <= s2`, `w_cloud = s1`, `w_quantic = s2 - s1`, `w_stretch = 1.0 - s2` (always sum to `1.0`).
#[inline]
pub fn compute_3way_morph_weights(engine_morph: f32, engine_morph_b: f32) -> (f32, f32, f32, f32, f32) {
    let raw_s1 = (1.0 - engine_morph).clamp(0.0, 1.0);
    let raw_s2 = engine_morph_b.clamp(0.0, 1.0);
    let s1 = raw_s1.min(raw_s2);
    let s2 = raw_s1.max(raw_s2);
    (s1, (s2 - s1).max(0.0), (1.0 - s2).max(0.0), s1, s2)
}

/// Smooth zero-slope equal-power morph gain curve (`sin(w * PI/2)`).
/// Eliminates the harsh infinite-slope `sqrt(w)` jump near `0%` while preserving
/// exact equal-power balance (`0.7071` at `50%`, `1.0` at `100%`).
#[inline]
pub fn smooth_morph_gain(w: f32) -> f32 {
    (w.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2).sin()
}

#[derive(Enum, PartialEq, Eq, Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub enum OversamplingMode {
    #[default]
    #[id = "1x"]
    #[name = "1x"]
    Off1x,
    #[id = "2x"]
    #[name = "2x"]
    X2,
    #[id = "4x"]
    #[name = "4x"]
    X4,
}

/// Nested DAW-automatable parameter mirror for one dynamic FX rack slot (0..7).
#[derive(Params)]
pub struct FxSlotAutoParams {
    #[id = "on"]
    pub enabled: BoolParam,
    #[id = "mix"]
    pub mix: FloatParam,
    #[id = "p0"]
    pub p0: FloatParam,
    #[id = "p1"]
    pub p1: FloatParam,
    #[id = "p2"]
    pub p2: FloatParam,
    #[id = "p3"]
    pub p3: FloatParam,
    #[id = "p4"]
    pub p4: FloatParam,
    #[id = "p5"]
    pub p5: FloatParam,
    #[id = "p6"]
    pub p6: FloatParam,
    #[id = "p7"]
    pub p7: FloatParam,
}

impl FxSlotAutoParams {
    pub fn new(slot_1based: usize) -> Self {
        let mk = |idx: usize| {
            FloatParam::new(
                &format!("FX {slot_1based} P{idx}"),
                0.5,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_value_to_string(pct_formatter())
            .with_string_to_value(pct_parser())
        };
        Self {
            enabled: BoolParam::new(&format!("FX {slot_1based} On"), true),
            mix: FloatParam::new(
                &format!("FX {slot_1based} Mix"),
                1.0,
                FloatRange::Linear { min: 0.0, max: 1.0 },
            )
            .with_value_to_string(pct_formatter())
            .with_string_to_value(pct_parser()),
            p0: mk(1),
            p1: mk(2),
            p2: mk(3),
            p3: mk(4),
            p4: mk(5),
            p5: mk(6),
            p6: mk(7),
            p7: mk(8),
        }
    }

    #[inline]
    pub fn param_by_idx(&self, k: usize) -> Option<&FloatParam> {
        match k {
            0 => Some(&self.p0),
            1 => Some(&self.p1),
            2 => Some(&self.p2),
            3 => Some(&self.p3),
            4 => Some(&self.p4),
            5 => Some(&self.p5),
            6 => Some(&self.p6),
            7 => Some(&self.p7),
            _ => None,
        }
    }
}

#[derive(Params)]
pub struct OfvGrainParams {
    #[persist = "editor-state"]
    pub editor_state: Arc<AspectWindowState>,

    #[persist = "ui-dark"]
    pub ui_dark: Mutex<bool>,

    #[persist = "preset-idx-cloud"]
    pub preset_idx_cloud: Mutex<usize>,

    #[persist = "preset-idx-quantic"]
    pub preset_idx_quantic: Mutex<usize>,

    #[persist = "preset-idx-stretch"]
    pub preset_idx_stretch: Mutex<usize>,

    #[persist = "preset-name"]
    pub active_preset_name: Mutex<String>,

    /// Persisted JSON for the unlimited dynamic vertical FX card rack.
    #[persist = "fx-rack-json"]
    pub fx_rack_json: Mutex<String>,

    /// Persisted JSON for the universal modulation matrix routes.
    #[persist = "mod-matrix-json"]
    pub mod_matrix_json: Mutex<String>,

    // ===== GLOBAL =====
    #[id = "engine"]
    pub engine: EnumParam<EngineMode>,

    /// 0.0 = 100% CLOUD, 1.0 = 100% QUANTIC (parallel 0-latency 3-way morph divider A)
    #[id = "engine_morph"]
    pub engine_morph: FloatParam,

    /// 1.0 = 0% STRETCH, 0.0 = 100% STRETCH (parallel 0-latency 3-way morph divider B)
    #[id = "engine_morph_b"]
    pub engine_morph_b: FloatParam,

    #[id = "freeze"]
    pub freeze: BoolParam,

    #[id = "quantic_freeze"]
    pub quantic_freeze: BoolParam,

    #[id = "stretch_freeze"]
    pub stretch_freeze: BoolParam,

    #[id = "master_bypass"]
    pub master_bypass: BoolParam,

    #[id = "fx_rack_bypass"]
    pub fx_rack_bypass: BoolParam,

    #[id = "oversampling"]
    pub oversampling: EnumParam<OversamplingMode>,

    #[id = "soft_clip"]
    pub soft_clip: FloatParam,

    #[id = "macro_1"]
    pub macro_1: FloatParam,

    #[id = "macro_2"]
    pub macro_2: FloatParam,

    #[id = "macro_3"]
    pub macro_3: FloatParam,

    #[id = "macro_4"]
    pub macro_4: FloatParam,

    /// Independent Wet/Dry for the granular / stretch engine ONLY
    #[id = "mix"]
    pub grain_mix: FloatParam,

    /// Independent Wet/Dry for the bottom dynamic FX card rack
    #[id = "post_mix"]
    pub post_mix: FloatParam,

    #[id = "output_db"]
    pub output_db: FloatParam,

    // ===== 8 DAW-AUTOMATABLE DYNAMIC FX SLOT MIRRORS =====
    #[nested(id_prefix = "fx1", group = "FX 1")]
    pub fx_s0: FxSlotAutoParams,
    #[nested(id_prefix = "fx2", group = "FX 2")]
    pub fx_s1: FxSlotAutoParams,
    #[nested(id_prefix = "fx3", group = "FX 3")]
    pub fx_s2: FxSlotAutoParams,
    #[nested(id_prefix = "fx4", group = "FX 4")]
    pub fx_s3: FxSlotAutoParams,
    #[nested(id_prefix = "fx5", group = "FX 5")]
    pub fx_s4: FxSlotAutoParams,
    #[nested(id_prefix = "fx6", group = "FX 6")]
    pub fx_s5: FxSlotAutoParams,
    #[nested(id_prefix = "fx7", group = "FX 7")]
    pub fx_s6: FxSlotAutoParams,
    #[nested(id_prefix = "fx8", group = "FX 8")]
    pub fx_s7: FxSlotAutoParams,

    // ===== CLOUD GRAIN ENVELOPE (independent from Quantic) =====
    #[id = "grain_env_preset"]
    pub grain_env_preset: EnumParam<GrainEnvPreset>,

    #[id = "grain_env_attack"]
    pub grain_env_attack: FloatParam,

    #[id = "grain_env_hold"]
    pub grain_env_hold: FloatParam,

    #[id = "grain_env_curve"]
    pub grain_env_curve: FloatParam,

    // ===== QUANTIC GRAIN ENVELOPE (independent from Cloud) =====
    #[id = "quantic_env_preset"]
    pub quantic_env_preset: EnumParam<GrainEnvPreset>,

    #[id = "quantic_env_attack"]
    pub quantic_env_attack: FloatParam,

    #[id = "quantic_env_hold"]
    pub quantic_env_hold: FloatParam,

    #[id = "quantic_env_curve"]
    pub quantic_env_curve: FloatParam,

    // ===== INDEPENDENT PER-ENGINE OUTPUT VOLUMES =====
    #[id = "cloud_gain_db"]
    pub cloud_gain_db: FloatParam,

    #[id = "quantic_gain_db"]
    pub quantic_gain_db: FloatParam,

    #[id = "stretch_gain_db"]
    pub stretch_gain_db: FloatParam,

    // ===== CLOUD ENGINE (0 latency, independent playhead) =====
    #[id = "cloud_max_grains"]
    pub cloud_max_grains: IntParam,

    #[id = "cloud_size_ms"]
    pub cloud_size_ms: FloatParam,

    #[id = "cloud_sync"]
    pub cloud_sync: EnumParam<SyncDiv>,

    #[id = "cloud_density"]
    pub cloud_density: FloatParam,

    #[id = "cloud_position"]
    pub cloud_position: FloatParam,

    #[id = "cloud_spray"]
    pub cloud_spray: FloatParam,

    #[id = "cloud_pitch"]
    pub cloud_pitch: FloatParam,

    #[id = "cloud_scale"]
    pub cloud_scale: EnumParam<PitchScale>,

    #[id = "cloud_pitch_spray"]
    pub cloud_pitch_spray: FloatParam,

    #[id = "cloud_reverse"]
    pub cloud_reverse: FloatParam,

    #[id = "cloud_spread"]
    pub cloud_spread: FloatParam,

    #[id = "cloud_feedback"]
    pub cloud_feedback: FloatParam,

    #[id = "cloud_tone"]
    pub cloud_tone: FloatParam,

    // ===== QUANTIC ENGINE (0 latency — independent static playhead scrubbing) =====
    #[id = "quantic_playhead"]
    pub quantic_playhead: FloatParam,

    #[id = "quantic_speed"]
    pub quantic_speed: FloatParam,

    #[id = "quantic_size_ms"]
    pub quantic_size_ms: FloatParam,

    #[id = "quantic_density"]
    pub quantic_density: FloatParam,

    #[id = "quantic_jitter"]
    pub quantic_jitter: FloatParam,

    #[id = "quantic_pitch"]
    pub quantic_pitch: FloatParam,

    #[id = "quantic_pitch_jitter"]
    pub quantic_pitch_jitter: FloatParam,

    #[id = "quantic_reverse"]
    pub quantic_reverse: FloatParam,

    #[id = "quantic_spread"]
    pub quantic_spread: FloatParam,

    #[id = "quantic_tone"]
    pub quantic_tone: FloatParam,

    // ===== STRETCH ENGINE (Windowed Spectral Stretch, N=16384, HOP=8192) =====
    #[id = "stretch_capture"]
    pub stretch_capture: BoolParam,

    #[id = "stretch_buf_len"]
    pub stretch_buf_len: EnumParam<StretchBufLen>,

    #[id = "stretch_start"]
    pub stretch_start: FloatParam,

    #[id = "stretch_end"]
    pub stretch_end: FloatParam,

    #[id = "stretch_smear"]
    pub stretch_factor: FloatParam,

    #[id = "stretch_pos"]
    pub stretch_position: FloatParam,

    #[id = "stretch_blur"]
    pub stretch_blur: FloatParam,

    #[id = "stretch_shift"]
    pub stretch_shift: FloatParam,

    #[id = "stretch_shimmer"]
    pub stretch_shimmer: FloatParam,

    #[id = "stretch_gate"]
    pub stretch_gate: FloatParam,

    #[id = "stretch_tilt"]
    pub stretch_tilt: FloatParam,

    #[id = "stretch_width"]
    pub stretch_width: FloatParam,
}

impl Default for OfvGrainParams {
    fn default() -> Self {
        Self {
            editor_state: AspectWindowState::from_scale(crate::ui::user_store::load_saved_scale()),
            ui_dark: Mutex::new(crate::ui::user_store::load_saved_dark()),
            preset_idx_cloud: Mutex::new(0),
            preset_idx_quantic: Mutex::new(0),
            preset_idx_stretch: Mutex::new(0),
            active_preset_name: Mutex::new("Init".to_string()),
            fx_rack_json: Mutex::new(String::new()),
            mod_matrix_json: Mutex::new(String::new()),

            // Global
            engine: EnumParam::new("Engine", EngineMode::Cloud),
            engine_morph: FloatParam::new("Engine Morph", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            engine_morph_b: FloatParam::new("Engine Morph B", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(15.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            freeze: BoolParam::new("Cloud Freeze", false),
            quantic_freeze: BoolParam::new("Quantic Freeze", false),
            stretch_freeze: BoolParam::new("Stretch Freeze", false),
            master_bypass: BoolParam::new("Master Bypass", false),
            fx_rack_bypass: BoolParam::new("FX Rack Bypass", false),
            oversampling: EnumParam::new("Oversampling", OversamplingMode::Off1x),
            soft_clip: FloatParam::new("Soft Clip", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            macro_1: FloatParam::new("Macro 1", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            macro_2: FloatParam::new("Macro 2", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            macro_3: FloatParam::new("Macro 3", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            macro_4: FloatParam::new("Macro 4", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            grain_mix: FloatParam::new("Grain Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(12.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            post_mix: FloatParam::new("Post Mix", 1.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(12.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            output_db: FloatParam::new("Output", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(10.0))
                .with_value_to_string(db_formatter())
                .with_string_to_value(db_parser()),

            fx_s0: FxSlotAutoParams::new(1),
            fx_s1: FxSlotAutoParams::new(2),
            fx_s2: FxSlotAutoParams::new(3),
            fx_s3: FxSlotAutoParams::new(4),
            fx_s4: FxSlotAutoParams::new(5),
            fx_s5: FxSlotAutoParams::new(6),
            fx_s6: FxSlotAutoParams::new(7),
            fx_s7: FxSlotAutoParams::new(8),

            // Cloud grain envelope (independent)
            grain_env_preset: EnumParam::new("Grain Env", GrainEnvPreset::Hann),
            grain_env_attack: FloatParam::new("Env Attack", 0.50, FloatRange::Linear { min: 0.02, max: 0.95 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            grain_env_hold: FloatParam::new("Env Hold", 0.0, FloatRange::Linear { min: 0.0, max: 0.90 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            grain_env_curve: FloatParam::new("Env Curve", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(signed_pct_formatter())
                .with_string_to_value(signed_pct_parser()),

            // Quantic grain envelope (independent)
            quantic_env_preset: EnumParam::new("Q Grain Env", GrainEnvPreset::Hann),
            quantic_env_attack: FloatParam::new("Q Env Attack", 0.50, FloatRange::Linear { min: 0.02, max: 0.95 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_env_hold: FloatParam::new("Q Env Hold", 0.0, FloatRange::Linear { min: 0.0, max: 0.90 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_env_curve: FloatParam::new("Q Env Curve", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(signed_pct_formatter())
                .with_string_to_value(signed_pct_parser()),

            // Independent per-engine volume trims
            cloud_gain_db: FloatParam::new("Cloud Vol", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(12.0))
                .with_value_to_string(db_formatter())
                .with_string_to_value(db_parser()),
            quantic_gain_db: FloatParam::new("Quantic Vol", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(12.0))
                .with_value_to_string(db_formatter())
                .with_string_to_value(db_parser()),
            stretch_gain_db: FloatParam::new("Stretch Vol", 0.0, FloatRange::Linear { min: -24.0, max: 12.0 })
                .with_smoother(SmoothingStyle::Linear(12.0))
                .with_value_to_string(db_formatter())
                .with_string_to_value(db_parser()),

            // Cloud — clean, musical Init defaults (P.Spray = 0%, Scale = Octaves)
            cloud_max_grains: IntParam::new("Grains", 16, IntRange::Linear { min: 1, max: 64 }),
            cloud_size_ms: FloatParam::new(
                "Grain Size",
                100.0,
                FloatRange::Skewed {
                    min: 8.0,
                    max: 500.0,
                    factor: FloatRange::skew_factor(-1.5),
                },
            )
            .with_smoother(SmoothingStyle::Linear(20.0))
            .with_value_to_string(ms_formatter())
            .with_string_to_value(ms_parser()),
            cloud_sync: EnumParam::new("Grain Sync", SyncDiv::Free),
            cloud_density: FloatParam::new(
                "Density",
                14.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: 64.0,
                    factor: FloatRange::skew_factor(-1.2),
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{:.1} Hz", v)))
            .with_string_to_value(hz_parser()),
            cloud_position: FloatParam::new("Position", 0.15, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(18.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            cloud_spray: FloatParam::new("Spray", 0.12, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            cloud_pitch: FloatParam::new("Pitch", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_value_to_string(st_formatter())
                .with_string_to_value(st_parser()),
            cloud_scale: EnumParam::new("Scale", PitchScale::Octaves),
            cloud_pitch_spray: FloatParam::new("Pitch Spray", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            cloud_reverse: FloatParam::new("Reverse", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            cloud_spread: FloatParam::new("Spread", 0.48, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            cloud_feedback: FloatParam::new("Feedback", 0.15, FloatRange::Linear { min: 0.0, max: 0.92 })
                .with_smoother(SmoothingStyle::Linear(18.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            cloud_tone: FloatParam::new("Tone", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(signed_pct_formatter())
                .with_string_to_value(signed_pct_parser()),

            // Quantic
            quantic_playhead: FloatParam::new("Playhead", 0.25, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(12.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_speed: FloatParam::new("Head Speed", 0.0, FloatRange::Linear { min: -2.0, max: 2.0 })
                .with_value_to_string(speed_formatter())
                .with_string_to_value(speed_parser()),
            quantic_size_ms: FloatParam::new(
                "Q Size",
                95.0,
                FloatRange::Skewed {
                    min: 6.0,
                    max: 500.0,
                    factor: FloatRange::skew_factor(-1.6),
                },
            )
            .with_smoother(SmoothingStyle::Linear(18.0))
            .with_value_to_string(ms_formatter())
            .with_string_to_value(ms_parser()),
            quantic_density: FloatParam::new(
                "Q Density",
                24.0,
                FloatRange::Skewed {
                    min: 2.0,
                    max: 80.0,
                    factor: FloatRange::skew_factor(-1.2),
                },
            )
            .with_value_to_string(Arc::new(|v| format!("{:.1} Hz", v)))
            .with_string_to_value(hz_parser()),
            quantic_jitter: FloatParam::new("Q Jitter", 0.08, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_pitch: FloatParam::new("Q Pitch", 0.0, FloatRange::Linear { min: -24.0, max: 24.0 })
                .with_value_to_string(st_formatter())
                .with_string_to_value(st_parser()),
            quantic_pitch_jitter: FloatParam::new("Q Pitch Jit", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_reverse: FloatParam::new("Q Reverse", 0.0, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_spread: FloatParam::new("Q Spread", 0.55, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            quantic_tone: FloatParam::new("Q Tone", 0.0, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(signed_pct_formatter())
                .with_string_to_value(signed_pct_parser()),

            // Spectral Stretch (Wide Capture ON by default; selectable 12s..5m buffer + loop region)
            stretch_capture: BoolParam::new("Wide Capture", true),
            stretch_buf_len: EnumParam::new("Stretch Buffer", StretchBufLen::S12),
            stretch_start: FloatParam::new("Stretch Start", 0.0, FloatRange::Linear { min: 0.0, max: 0.98 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            stretch_end: FloatParam::new("Stretch End", 1.0, FloatRange::Linear { min: 0.02, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            stretch_factor: FloatParam::new(
                "Stretch Factor",
                24.0,
                FloatRange::Skewed {
                    min: 1.0,
                    max: 100.0,
                    factor: FloatRange::skew_factor(-2.0),
                },
            )
            .with_value_to_string(stretch_factor_formatter())
            .with_string_to_value(stretch_factor_parser()),
            stretch_position: FloatParam::new("Stretch Pos", 0.25, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_smoother(SmoothingStyle::Linear(20.0))
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            stretch_blur: FloatParam::new("Freq Blur", 0.38, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            stretch_shift: FloatParam::new("Spec Shift", 0.0, FloatRange::Linear { min: -12.0, max: 12.0 })
                .with_value_to_string(st_formatter())
                .with_string_to_value(st_parser()),
            stretch_shimmer: FloatParam::new("Shimmer", 0.25, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(signed_pct_formatter())
                .with_string_to_value(signed_pct_parser()),
            stretch_gate: FloatParam::new("Spec Gate", 0.10, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
            stretch_tilt: FloatParam::new("Spec Tilt", 0.08, FloatRange::Linear { min: -1.0, max: 1.0 })
                .with_value_to_string(signed_pct_formatter())
                .with_string_to_value(signed_pct_parser()),
            stretch_width: FloatParam::new("Stereo Width", 0.96, FloatRange::Linear { min: 0.0, max: 1.0 })
                .with_value_to_string(pct_formatter())
                .with_string_to_value(pct_parser()),
        }
    }
}

impl OfvGrainParams {
    pub fn freeze_param_for(&self, engine: EngineMode) -> &BoolParam {
        match engine {
            EngineMode::Cloud => &self.freeze,
            EngineMode::Quantic => &self.quantic_freeze,
            EngineMode::Stretch => &self.stretch_freeze,
        }
    }

    pub fn preset_index_for(&self, engine: EngineMode) -> usize {
        let m = match engine {
            EngineMode::Cloud => &self.preset_idx_cloud,
            EngineMode::Quantic => &self.preset_idx_quantic,
            EngineMode::Stretch => &self.preset_idx_stretch,
        };
        m.lock().map(|g| *g).unwrap_or(0)
    }

    pub fn set_preset_index_for(&self, engine: EngineMode, idx: usize) {
        let m = match engine {
            EngineMode::Cloud => &self.preset_idx_cloud,
            EngineMode::Quantic => &self.preset_idx_quantic,
            EngineMode::Stretch => &self.preset_idx_stretch,
        };
        if let Ok(mut g) = m.lock() {
            *g = idx;
        }
    }

    #[inline]
    pub fn fx_slot_auto(&self, idx: usize) -> Option<&FxSlotAutoParams> {
        match idx {
            0 => Some(&self.fx_s0),
            1 => Some(&self.fx_s1),
            2 => Some(&self.fx_s2),
            3 => Some(&self.fx_s3),
            4 => Some(&self.fx_s4),
            5 => Some(&self.fx_s5),
            6 => Some(&self.fx_s6),
            7 => Some(&self.fx_s7),
            _ => None,
        }
    }

    #[inline]
    pub fn macro_param(&self, idx: usize) -> &FloatParam {
        match idx {
            0 => &self.macro_1,
            1 => &self.macro_2,
            2 => &self.macro_3,
            _ => &self.macro_4,
        }
    }
}
