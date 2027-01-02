//! Persistent user storage: UI scale preference, per-FX user presets,
//! and full-state user plugin presets stored under `%APPDATA%\OFV Audio\ofv_grain`.

use crate::dsp::eq5::Eq5Params;
use crate::dsp::mod_matrix::ModRoute;
use crate::dsp::rack::{FxKind, FxSlotConfig, FxSlotParams};
use crate::params::{EngineMode, GrainEnvPreset, OversamplingMode, PitchScale, StretchBufLen, SyncDiv};
use crate::presets::{PresetInstrument, PresetPurpose};
use crate::ui::i18n::UiLang;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

pub const DEFAULT_UI_SCALE: f32 = 1.25;
pub const DEFAULT_UI_DARK: bool = false;
pub const MIN_UI_SCALE: f32 = 0.75;
pub const MAX_UI_SCALE: f32 = 1.85;

pub fn user_data_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home)
                    .join("Library")
                    .join("Application Support")
                    .join("OFV Audio")
                    .join("granos");
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return PathBuf::from(appdata).join("OFV Audio").join("ofv_grain");
            }
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg).join("ofv_grain");
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".config").join("ofv_grain");
            }
        }
    }
    std::env::temp_dir().join("ofv_grain_user")
}

fn fx_kind_key(kind: FxKind) -> &'static str {
    match kind {
        FxKind::Databend => "databend",
        FxKind::Furnace => "furnace",
        FxKind::Shaper => "shaper",
        FxKind::Reverb => "reverb",
        FxKind::Delay => "delay",
        FxKind::GrainDelay => "grain_delay",
        FxKind::ModSpace => "mod_space",
        FxKind::Resonator => "resonator",
        FxKind::MorphFilter => "morph_filter",
        FxKind::Vocoder => "vocoder",
        FxKind::Dynamics => "dynamics",
        FxKind::PitchFreq => "pitch_freq",
    }
}

fn default_ui_scale() -> f32 {
    DEFAULT_UI_SCALE
}

fn default_stretch_end() -> f32 {
    1.0
}

fn default_morph_b() -> f32 {
    1.0
}

fn default_auto_update() -> bool {
    true
}

fn default_env_attack() -> f32 {
    0.50
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPrefs {
    #[serde(default = "default_ui_scale")]
    pub ui_scale: f32,
    #[serde(default)]
    pub ui_dark: bool,
    #[serde(default)]
    pub ui_lang: UiLang,
    #[serde(default)]
    pub reduce_motion: bool,
    #[serde(default = "default_auto_update")]
    pub auto_update: bool,
    #[serde(default)]
    pub last_update_check_unix: u64,
    #[serde(default)]
    pub favorite_presets: Vec<String>,
}

impl Default for UserPrefs {
    fn default() -> Self {
        Self {
            ui_scale: DEFAULT_UI_SCALE,
            ui_dark: DEFAULT_UI_DARK,
            ui_lang: UiLang::En,
            reduce_motion: false,
            auto_update: true,
            last_update_check_unix: 0,
            favorite_presets: Vec::new(),
        }
    }
}

fn prefs_path() -> PathBuf {
    user_data_dir().join("prefs.json")
}

pub fn load_saved_prefs() -> UserPrefs {
    let path = prefs_path();
    let Ok(raw) = fs::read_to_string(&path) else {
        return UserPrefs::default();
    };
    serde_json::from_str::<UserPrefs>(&raw).unwrap_or_default()
}

fn write_prefs(prefs: &UserPrefs) {
    let dir = user_data_dir();
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = fs::write(prefs_path(), json);
    }
}

pub fn load_saved_scale() -> f32 {
    load_saved_prefs()
        .ui_scale
        .clamp(MIN_UI_SCALE, MAX_UI_SCALE)
}

pub fn load_saved_dark() -> bool {
    load_saved_prefs().ui_dark
}

pub fn save_user_scale(scale: f32) {
    let mut prefs = load_saved_prefs();
    prefs.ui_scale = scale.clamp(MIN_UI_SCALE, MAX_UI_SCALE);
    write_prefs(&prefs);
}

pub fn save_user_dark(is_dark: bool) {
    let mut prefs = load_saved_prefs();
    prefs.ui_dark = is_dark;
    write_prefs(&prefs);
}

pub fn load_saved_lang() -> UiLang {
    load_saved_prefs().ui_lang
}

pub fn save_user_lang(lang: UiLang) {
    let mut prefs = load_saved_prefs();
    prefs.ui_lang = lang;
    write_prefs(&prefs);
}

pub fn load_saved_reduce_motion() -> bool {
    load_saved_prefs().reduce_motion
}

pub fn save_user_reduce_motion(reduce: bool) {
    let mut prefs = load_saved_prefs();
    prefs.reduce_motion = reduce;
    write_prefs(&prefs);
}

pub fn load_saved_auto_update() -> bool {
    load_saved_prefs().auto_update
}

pub fn save_user_auto_update(enabled: bool) {
    let mut prefs = load_saved_prefs();
    prefs.auto_update = enabled;
    write_prefs(&prefs);
}

pub fn load_last_update_check_unix() -> u64 {
    load_saved_prefs().last_update_check_unix
}

pub fn save_last_update_check_unix(ts: u64) {
    let mut prefs = load_saved_prefs();
    prefs.last_update_check_unix = ts;
    write_prefs(&prefs);
}

pub fn updates_cache_dir() -> PathBuf {
    user_data_dir().join("updates")
}

pub fn load_favorite_presets() -> HashSet<String> {
    load_saved_prefs()
        .favorite_presets
        .into_iter()
        .collect()
}

/// Toggle favorite state for a preset name. Returns the new `is_favorite` state.
pub fn toggle_favorite_preset(name: &str) -> bool {
    let mut prefs = load_saved_prefs();
    if let Some(pos) = prefs.favorite_presets.iter().position(|n| n == name) {
        prefs.favorite_presets.remove(pos);
        write_prefs(&prefs);
        false
    } else {
        prefs.favorite_presets.push(name.to_string());
        write_prefs(&prefs);
        true
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxUserPreset {
    pub name: String,
    pub mix: f32,
    pub params: FxSlotParams,
    #[serde(default)]
    pub eq: Eq5Params,
}

fn fx_presets_path(kind: FxKind) -> PathBuf {
    user_data_dir()
        .join("fx_presets")
        .join(format!("{}.json", fx_kind_key(kind)))
}

pub fn load_fx_user_presets(kind: FxKind) -> Vec<FxUserPreset> {
    let Ok(raw) = fs::read_to_string(fx_presets_path(kind)) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<FxUserPreset>>(&raw).unwrap_or_default()
}

pub fn save_fx_user_preset(kind: FxKind, preset: FxUserPreset) -> bool {
    let name = preset.name.trim();
    if name.is_empty() {
        return false;
    }
    let path = fx_presets_path(kind);
    if let Some(parent) = path.parent() {
        if fs::create_dir_all(parent).is_err() {
            return false;
        }
    }
    let mut list = load_fx_user_presets(kind);
    let clean = FxUserPreset {
        name: name.to_string(),
        mix: preset.mix.clamp(0.0, 1.0),
        params: preset.params,
        eq: preset.eq,
    };
    if let Some(existing) = list.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
        *existing = clean;
    } else {
        list.push(clean);
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        return fs::write(path, json).is_ok();
    }
    false
}

pub fn delete_fx_user_preset(kind: FxKind, name: &str) -> bool {
    let path = fx_presets_path(kind);
    let mut list = load_fx_user_presets(kind);
    let before = list.len();
    list.retain(|p| !p.name.eq_ignore_ascii_case(name));
    if list.len() == before {
        return false;
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        return fs::write(path, json).is_ok();
    }
    false
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FullPluginSnapshot {
    pub engine: EngineMode,
    pub engine_morph: f32,
    #[serde(default = "default_morph_b")]
    pub engine_morph_b: f32,
    pub freeze: bool,
    #[serde(default)]
    pub quantic_freeze: bool,
    #[serde(default)]
    pub stretch_freeze: bool,
    pub grain_mix: f32,
    pub post_mix: f32,
    pub output_db: f32,
    #[serde(default)]
    pub master_bypass: bool,
    #[serde(default)]
    pub fx_rack_bypass: bool,
    #[serde(default)]
    pub soft_clip: f32,
    #[serde(default)]
    pub oversampling: OversamplingMode,
    #[serde(default)]
    pub macros: [f32; 4],
    #[serde(default)]
    pub mod_routes: Vec<ModRoute>,

    pub grain_env_preset: GrainEnvPreset,
    pub grain_env_attack: f32,
    pub grain_env_hold: f32,
    pub grain_env_curve: f32,

    #[serde(default)]
    pub quantic_env_preset: GrainEnvPreset,
    #[serde(default = "default_env_attack")]
    pub quantic_env_attack: f32,
    #[serde(default)]
    pub quantic_env_hold: f32,
    #[serde(default)]
    pub quantic_env_curve: f32,

    #[serde(default)]
    pub cloud_gain_db: f32,
    #[serde(default)]
    pub quantic_gain_db: f32,
    #[serde(default)]
    pub stretch_gain_db: f32,

    pub cloud_max_grains: i32,
    pub cloud_size_ms: f32,
    pub cloud_sync: SyncDiv,
    pub cloud_density: f32,
    pub cloud_position: f32,
    pub cloud_spray: f32,
    pub cloud_pitch: f32,
    pub cloud_scale: PitchScale,
    pub cloud_pitch_spray: f32,
    pub cloud_reverse: f32,
    pub cloud_spread: f32,
    pub cloud_feedback: f32,
    pub cloud_tone: f32,

    pub quantic_playhead: f32,
    pub quantic_speed: f32,
    pub quantic_size_ms: f32,
    pub quantic_density: f32,
    pub quantic_jitter: f32,
    pub quantic_pitch: f32,
    pub quantic_pitch_jitter: f32,
    pub quantic_reverse: f32,
    pub quantic_spread: f32,
    pub quantic_tone: f32,

    pub stretch_capture: bool,
    #[serde(default)]
    pub stretch_buf_len: StretchBufLen,
    #[serde(default)]
    pub stretch_start: f32,
    #[serde(default = "default_stretch_end")]
    pub stretch_end: f32,
    pub stretch_factor: f32,
    pub stretch_position: f32,
    pub stretch_blur: f32,
    pub stretch_shift: f32,
    pub stretch_shimmer: f32,
    pub stretch_gate: f32,
    pub stretch_tilt: f32,
    pub stretch_width: f32,

    pub fx_slots: Vec<FxSlotConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserFullPreset {
    pub name: String,
    pub purpose: PresetPurpose,
    pub instrument: PresetInstrument,
    pub description: String,
    pub snapshot: FullPluginSnapshot,
}

fn full_presets_path() -> PathBuf {
    user_data_dir().join("full_presets.json")
}

pub fn load_user_full_presets() -> Vec<UserFullPreset> {
    let Ok(raw) = fs::read_to_string(full_presets_path()) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<UserFullPreset>>(&raw).unwrap_or_default()
}

pub fn save_user_full_preset(preset: UserFullPreset) -> bool {
    let name = preset.name.trim();
    if name.is_empty() {
        return false;
    }
    let dir = user_data_dir();
    if fs::create_dir_all(&dir).is_err() {
        return false;
    }
    let mut list = load_user_full_presets();
    let clean = UserFullPreset {
        name: name.to_string(),
        purpose: preset.purpose,
        instrument: preset.instrument,
        description: preset.description,
        snapshot: preset.snapshot,
    };
    if let Some(existing) = list.iter_mut().find(|p| p.name.eq_ignore_ascii_case(name)) {
        *existing = clean;
    } else {
        list.push(clean);
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        return fs::write(full_presets_path(), json).is_ok();
    }
    false
}

pub fn delete_user_full_preset(name: &str) -> bool {
    let mut list = load_user_full_presets();
    let before = list.len();
    list.retain(|p| !p.name.eq_ignore_ascii_case(name));
    if list.len() == before {
        return false;
    }
    if let Ok(json) = serde_json::to_string_pretty(&list) {
        return fs::write(full_presets_path(), json).is_ok();
    }
    false
}
