use crate::dsp::databend::{
    paint_grid_bands, paint_grid_checker, paint_grid_diag, paint_grid_full, paint_grid_wave,
    DatabendParams,
};
use crate::dsp::fx_extra::{
    voc_curve_from_16, DynamicsParams, MorphFilterParams, PitchFreqParams, ResonatorParams,
    VocoderParams,
};
use crate::dsp::grain_env_preset_values;
use crate::dsp::post::{
    shaper_slot_preset, DelayParams, FurnaceParams, GrainDelayParams, ModSpaceParams, ReverbParams,
    ShaperParams,
};
use crate::dsp::mod_matrix::ModMatrixBridge;
use crate::dsp::rack::{sync_rack_to_host_params, FxKind, FxSlotConfig, FxSlotParams, RackBridge};
use crate::params::*;
use crate::telemetry::SHAPER_POINTS;
use crate::ui::user_store::FullPluginSnapshot;
use nih_plug::prelude::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum PresetPurpose {
    Init,
    AmbientPads,
    RhythmicGlitch,
    TextureGrain,
    DistortionLoFi,
    SpaceReverb,
    PitchShimmer,
    SpectralFreeze,
}

impl PresetPurpose {
    pub const ALL: [PresetPurpose; 8] = [
        PresetPurpose::Init,
        PresetPurpose::AmbientPads,
        PresetPurpose::RhythmicGlitch,
        PresetPurpose::TextureGrain,
        PresetPurpose::DistortionLoFi,
        PresetPurpose::SpaceReverb,
        PresetPurpose::PitchShimmer,
        PresetPurpose::SpectralFreeze,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PresetPurpose::Init => "Init",
            PresetPurpose::AmbientPads => "Ambient / Pads",
            PresetPurpose::RhythmicGlitch => "Rhythmic / Glitch",
            PresetPurpose::TextureGrain => "Texture / Grain",
            PresetPurpose::DistortionLoFi => "Distortion / Lo-Fi",
            PresetPurpose::SpaceReverb => "Space / Reverb",
            PresetPurpose::PitchShimmer => "Pitch / Shimmer",
            PresetPurpose::SpectralFreeze => "Spectral Freeze",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum PresetInstrument {
    Utility,
    MelodicLeads,
    ChordsKeys,
    DrumsBus,
    HiHats,
    Snares,
    Percussion,
    Bass808,
    VocalsFx,
}

impl PresetInstrument {
    pub const ALL: [PresetInstrument; 9] = [
        PresetInstrument::Utility,
        PresetInstrument::MelodicLeads,
        PresetInstrument::ChordsKeys,
        PresetInstrument::DrumsBus,
        PresetInstrument::HiHats,
        PresetInstrument::Snares,
        PresetInstrument::Percussion,
        PresetInstrument::Bass808,
        PresetInstrument::VocalsFx,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PresetInstrument::Utility => "Utility / Clean",
            PresetInstrument::MelodicLeads => "Melodic / Leads",
            PresetInstrument::ChordsKeys => "Chords / Keys",
            PresetInstrument::DrumsBus => "Drums / Bus",
            PresetInstrument::HiHats => "Hi-Hats",
            PresetInstrument::Snares => "Snares",
            PresetInstrument::Percussion => "Percussion",
            PresetInstrument::Bass808 => "Bass / 808",
            PresetInstrument::VocalsFx => "Vocals / FX",
        }
    }
}

pub struct FullPreset {
    pub name: &'static str,
    pub engine: EngineMode,
    pub purpose: PresetPurpose,
    pub instrument: PresetInstrument,
    pub description: &'static str,
    pub fx_summary: &'static str,
    pub grain_mix: f32,
    pub post_mix: f32,
    pub output_db: f32,
    pub morph: f32,
    pub freeze: bool,
    pub apply: fn(&OfvGrainParams, &ParamSetter),
    pub build_rack: fn(&RackBridge) -> Vec<FxSlotConfig>,
}

pub const SHAPER_DUCK: [f32; SHAPER_POINTS] = [
    0.04, 0.10, 0.24, 0.48, 0.72, 0.88, 0.96, 1.0,
    1.0, 1.0, 1.0, 1.0, 1.0, 0.94, 0.58, 0.14,
];

pub const SHAPER_GATE: [f32; SHAPER_POINTS] = [
    1.0, 1.0, 0.05, 0.05, 1.0, 1.0, 0.95, 0.05,
    0.05, 1.0, 1.0, 0.05, 1.0, 0.05, 1.0, 0.05,
];

pub const SHAPER_SAW: [f32; SHAPER_POINTS] = [
    1.0, 0.93, 0.86, 0.79, 0.72, 0.65, 0.58, 0.50,
    0.42, 0.35, 0.28, 0.22, 0.16, 0.11, 0.06, 0.02,
];

pub const SHAPER_SWELL: [f32; SHAPER_POINTS] = [
    0.04, 0.08, 0.14, 0.22, 0.33, 0.46, 0.60, 0.75,
    0.88, 0.97, 1.0, 0.94, 0.78, 0.52, 0.28, 0.08,
];

pub const SHAPER_CHOP: [f32; SHAPER_POINTS] = [
    1.0, 0.08, 0.92, 0.08, 0.85, 0.08, 1.0, 0.08,
    0.75, 0.08, 0.95, 0.08, 1.0, 0.55, 0.08, 0.08,
];

pub const SHAPER_HALF: [f32; SHAPER_POINTS] = [1.0; SHAPER_POINTS];

fn set_i(setter: &ParamSetter, p: &IntParam, v: i32) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_f(setter: &ParamSetter, p: &FloatParam, v: f32) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_b(setter: &ParamSetter, p: &BoolParam, v: bool) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_e<T: Enum + PartialEq>(setter: &ParamSetter, p: &EnumParam<T>, v: T) {
    setter.begin_set_parameter(p);
    setter.set_parameter(p, v);
    setter.end_set_parameter(p);
}

fn set_env(p: &OfvGrainParams, s: &ParamSetter, preset: GrainEnvPreset) {
    let (atk, hold, curve) = grain_env_preset_values(preset);
    set_e(s, &p.grain_env_preset, preset);
    set_f(s, &p.grain_env_attack, atk);
    set_f(s, &p.grain_env_hold, hold);
    set_f(s, &p.grain_env_curve, curve);
}

fn set_q_env(p: &OfvGrainParams, s: &ParamSetter, preset: GrainEnvPreset) {
    let (atk, hold, curve) = grain_env_preset_values(preset);
    set_e(s, &p.quantic_env_preset, preset);
    set_f(s, &p.quantic_env_attack, atk);
    set_f(s, &p.quantic_env_hold, hold);
    set_f(s, &p.quantic_env_curve, curve);
}

fn set_morph3(p: &OfvGrainParams, s: &ParamSetter, wc: f32, ws: f32) {
    set_f(s, &p.engine_morph, (1.0 - wc.clamp(0.0, 1.0)).clamp(0.0, 1.0));
    set_f(s, &p.engine_morph_b, (1.0 - ws.clamp(0.0, 1.0)).clamp(0.0, 1.0));
}

fn set_engine_gains(p: &OfvGrainParams, s: &ParamSetter, c_db: f32, q_db: f32, s_db: f32) {
    set_f(s, &p.cloud_gain_db, c_db.clamp(-24.0, 12.0));
    set_f(s, &p.quantic_gain_db, q_db.clamp(-24.0, 12.0));
    set_f(s, &p.stretch_gain_db, s_db.clamp(-24.0, 12.0));
}

fn no_fx(_b: &RackBridge) -> Vec<FxSlotConfig> {
    Vec::new()
}

fn slot(b: &RackBridge, kind: FxKind, mix: f32, params: FxSlotParams) -> FxSlotConfig {
    FxSlotConfig {
        id: b.new_id(),
        kind,
        enabled: true,
        mix: mix.clamp(0.0, 1.0),
        params,
        eq: crate::dsp::eq5::Eq5Params::default(),
    }
}

fn fx_reverb(b: &RackBridge, mix: f32, size: f32, decay: f32, damp: f32, shimmer: f32) -> FxSlotConfig {
    slot(
        b,
        FxKind::Reverb,
        mix,
        FxSlotParams::Reverb(ReverbParams {
            size,
            decay,
            damp,
            shimmer,
            modulation: 0.36,
            predelay_ms: 22.0,
            lowcut: 160.0,
        }),
    )
}

fn fx_delay(b: &RackBridge, mix: f32, sync: SyncDiv, fb: f32, pp: f32, damp: f32, wow: f32, duck: f32) -> FxSlotConfig {
    slot(
        b,
        FxKind::Delay,
        mix,
        FxSlotParams::Delay(DelayParams {
            sync,
            time_ms: 300.0,
            feedback: fb,
            pingpong: pp,
            damp,
            wow,
            duck,
            hz_mode: false,
            rate_hz: 4.0,
        }),
    )
}

fn fx_gdly(b: &RackBridge, mix: f32, sync: SyncDiv, size_ms: f32, pitch: f32, fb: f32, scat: f32, rev: f32) -> FxSlotConfig {
    slot(
        b,
        FxKind::GrainDelay,
        mix,
        FxSlotParams::GrainDelay(GrainDelayParams {
            sync,
            time_ms: 240.0,
            size_ms,
            pitch,
            feedback: fb,
            scatter: scat,
            reverse: rev,
            spread: 0.85,
            hz_mode: false,
            rate_hz: 4.0,
        }),
    )
}

fn fx_furnace(b: &RackBridge, mix: f32, mode: FurnaceMode, band: FurnaceBand, drive: f32, bias: f32, fb: f32) -> FxSlotConfig {
    slot(
        b,
        FxKind::Furnace,
        mix,
        FxSlotParams::Furnace(FurnaceParams {
            mode,
            band,
            drive,
            bias,
            feedback: fb,
            ..Default::default()
        }),
    )
}

fn fx_shaper(b: &RackBridge, mix: f32, rate: ShaperRate, target: ShaperTarget, depth: f32, smooth: f32, curve: [f32; SHAPER_POINTS]) -> FxSlotConfig {
    slot(
        b,
        FxKind::Shaper,
        mix,
        FxSlotParams::Shaper(ShaperParams {
            rate,
            target,
            depth,
            smooth,
            curve,
            ..Default::default()
        }),
    )
}

fn fx_shaper_slot(b: &RackBridge, mix: f32, rate: ShaperRate, slot_idx: u8, band: FurnaceBand) -> FxSlotConfig {
    let (tc, vc, st, td, vd, rr) = shaper_slot_preset(slot_idx);
    slot(
        b,
        FxKind::Shaper,
        mix,
        FxSlotParams::Shaper(ShaperParams {
            rate,
            band,
            time_curve: tc,
            curve: vc,
            steps: st,
            time_depth: td,
            vol_depth: vd,
            retrig_rate: rr,
            active_slot: slot_idx,
            ..Default::default()
        }),
    )
}

fn fx_mod(b: &RackBridge, mix: f32, mode: ModMode, rate: f32, depth: f32, fb: f32, width: f32) -> FxSlotConfig {
    slot(
        b,
        FxKind::ModSpace,
        mix,
        FxSlotParams::ModSpace(ModSpaceParams {
            mode,
            rate,
            depth,
            feedback: fb,
            tone: 0.08,
            width,
        }),
    )
}

fn fx_resonator(b: &RackBridge, mix: f32, p: ResonatorParams) -> FxSlotConfig {
    slot(b, FxKind::Resonator, mix, FxSlotParams::Resonator(p))
}

fn fx_morph(b: &RackBridge, mix: f32, p: MorphFilterParams) -> FxSlotConfig {
    slot(b, FxKind::MorphFilter, mix, FxSlotParams::MorphFilter(p))
}

fn fx_vocoder(b: &RackBridge, mix: f32, p: VocoderParams) -> FxSlotConfig {
    slot(b, FxKind::Vocoder, mix, FxSlotParams::Vocoder(p))
}

fn fx_dynamics(b: &RackBridge, mix: f32, p: DynamicsParams) -> FxSlotConfig {
    slot(b, FxKind::Dynamics, mix, FxSlotParams::Dynamics(p))
}

fn fx_pitch_freq(b: &RackBridge, mix: f32, p: PitchFreqParams) -> FxSlotConfig {
    slot(b, FxKind::PitchFreq, mix, FxSlotParams::PitchFreq(p))
}

#[allow(clippy::too_many_arguments)]
fn fx_databend(
    b: &RackBridge,
    mix: f32,
    grid: [[bool; crate::telemetry::PAINT_COLS]; crate::telemetry::PAINT_ROWS],
    paint_amt: f32,
    telecom: f32,
    loss: f32,
    dec: f32,
    crush: f32,
    fut: f32,
    rot: f32,
    pitch: f32,
) -> FxSlotConfig {
    slot(
        b,
        FxKind::Databend,
        mix,
        FxSlotParams::Databend(Box::new(DatabendParams {
            paint_grid: grid,
            paint_amt,
            telecom_amt: telecom,
            telecom_loss: loss,
            decimate: dec,
            bitcrush: crush,
            futility: fut,
            bitrot: rot,
            pitch_st: pitch,
            ..Default::default()
        })),
    )
}

#[allow(clippy::too_many_arguments)]
fn apply_cloud(
    p: &OfvGrainParams,
    s: &ParamSetter,
    env: GrainEnvPreset,
    max_g: i32,
    dens: f32,
    size: f32,
    sync: SyncDiv,
    pos: f32,
    spray: f32,
    pitch: f32,
    scale: PitchScale,
    p_spray: f32,
    rev: f32,
    spread: f32,
    fb: f32,
    tone: f32,
) {
    set_env(p, s, env);
    set_i(s, &p.cloud_max_grains, max_g);
    set_f(s, &p.cloud_density, dens);
    set_f(s, &p.cloud_size_ms, size);
    set_e(s, &p.cloud_sync, sync);
    set_f(s, &p.cloud_position, pos);
    set_f(s, &p.cloud_spray, spray);
    set_f(s, &p.cloud_pitch, pitch);
    set_e(s, &p.cloud_scale, scale);
    set_f(s, &p.cloud_pitch_spray, p_spray);
    set_f(s, &p.cloud_reverse, rev);
    set_f(s, &p.cloud_spread, spread);
    set_f(s, &p.cloud_feedback, fb);
    set_f(s, &p.cloud_tone, tone);
}

#[allow(clippy::too_many_arguments)]
fn apply_quantic(
    p: &OfvGrainParams,
    s: &ParamSetter,
    env: GrainEnvPreset,
    head: f32,
    speed: f32,
    size: f32,
    dens: f32,
    jit: f32,
    pitch: f32,
    p_jit: f32,
    rev: f32,
    spread: f32,
    tone: f32,
) {
    set_q_env(p, s, env);
    set_f(s, &p.quantic_playhead, head);
    set_f(s, &p.quantic_speed, speed);
    set_f(s, &p.quantic_size_ms, size);
    set_f(s, &p.quantic_density, dens);
    set_f(s, &p.quantic_jitter, jit);
    set_f(s, &p.quantic_pitch, pitch);
    set_f(s, &p.quantic_pitch_jitter, p_jit);
    set_f(s, &p.quantic_reverse, rev);
    set_f(s, &p.quantic_spread, spread);
    set_f(s, &p.quantic_tone, tone);
}

#[allow(clippy::too_many_arguments)]
fn apply_stretch(
    p: &OfvGrainParams,
    s: &ParamSetter,
    wide: bool,
    factor: f32,
    pos: f32,
    blur: f32,
    shift: f32,
    shimmer: f32,
    gate: f32,
    tilt: f32,
    width: f32,
) {
    set_b(s, &p.stretch_capture, wide);
    set_f(s, &p.stretch_factor, factor);
    set_f(s, &p.stretch_position, pos);
    set_f(s, &p.stretch_blur, blur);
    set_f(s, &p.stretch_shift, shift);
    set_f(s, &p.stretch_shimmer, shimmer);
    set_f(s, &p.stretch_gate, gate);
    set_f(s, &p.stretch_tilt, tilt);
    set_f(s, &p.stretch_width, width);
}

// ===== 52 CURATED FULL-STATE FACTORY PRESETS (100% original naming) =====
pub const ALL_PRESETS: &[FullPreset] = &[
    // --- 01-03: INIT / CLEAN (0 FX cards) ---
    FullPreset {
        name: "00. Init Cloud",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::Init,
        instrument: PresetInstrument::Utility,
        description: "Clean starting patch with zero pitch scatter and empty FX chain.",
        fx_summary: "CLEAN",
        grain_mix: 0.50, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 16, 14.0, 100.0, SyncDiv::Free, 0.15, 0.12, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.48, 0.15, 0.0),
        build_rack: no_fx,
    },
    FullPreset {
        name: "01. Init Quantic",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::Init,
        instrument: PresetInstrument::Utility,
        description: "Neutral parked playhead granular engine ready for manual scrubbing.",
        fx_summary: "CLEAN",
        grain_mix: 0.55, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Hann, 0.25, 0.0, 95.0, 18.0, 0.06, 0.0, 0.0, 0.0, 0.45, 0.0),
        build_rack: no_fx,
    },
    FullPreset {
        name: "02. Init Stretch",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::Init,
        instrument: PresetInstrument::Utility,
        description: "Clean spectral freeze engine with wide 12s capture enabled.",
        fx_summary: "CLEAN",
        grain_mix: 0.65, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 16.0, 0.25, 0.25, 0.0, 0.0, 0.08, 0.0, 0.72),
        build_rack: no_fx,
    },

    // --- 04-11: MELODIC & LEADS (8) ---
    FullPreset {
        name: "Velour Shimmer",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::PitchShimmer,
        instrument: PresetInstrument::MelodicLeads,
        description: "Silky +12st octave shimmer tail built for plucks and lead lines.",
        fx_summary: "REVERB",
        grain_mix: 0.68, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 28, 22.0, 135.0, SyncDiv::Free, 0.24, 0.30, 12.0, PitchScale::Octaves, 0.22, 0.25, 0.88, 0.42, 0.22),
        build_rack: |b| vec![fx_reverb(b, 0.42, 0.84, 0.78, 0.26, 0.45)],
    },
    FullPreset {
        name: "Glass Arpeggio",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::MelodicLeads,
        description: "Tempo-synced 1/16 crystalline pentatonic grain echoes.",
        fx_summary: "GRAIN DLY > DELAY",
        grain_mix: 0.62, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 24, 18.0, 85.0, SyncDiv::D1_16, 0.18, 0.22, 0.0, PitchScale::Pentatonic, 0.55, 0.18, 0.82, 0.34, 0.30),
        build_rack: |b| vec![
            fx_gdly(b, 0.36, SyncDiv::D1_16, 60.0, 12.0, 0.44, 0.32, 0.12),
            fx_delay(b, 0.28, SyncDiv::D1_8, 0.46, 0.88, 0.32, 0.16, 0.24),
        ],
    },
    FullPreset {
        name: "Reverse Lead Halo",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::SpaceReverb,
        instrument: PresetInstrument::MelodicLeads,
        description: "Smooth reversed micro-swells floating behind any melodic solo.",
        fx_summary: "MOD > REVERB",
        grain_mix: 0.58, post_mix: 1.0, output_db: 0.0, morph: 0.15, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 20, 16.0, 175.0, SyncDiv::Free, 0.32, 0.26, 0.0, PitchScale::Octaves, 0.18, 0.92, 0.90, 0.36, 0.14),
        build_rack: |b| vec![
            fx_mod(b, 0.38, ModMode::Chorus, 0.58, 0.55, 0.18, 1.45),
            fx_reverb(b, 0.40, 0.80, 0.72, 0.34, 0.24),
        ],
    },
    FullPreset {
        name: "Tape Siren Lead",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::MelodicLeads,
        description: "Warm analog tape grit with subtle pitch drift and dub echo.",
        fx_summary: "FURNACE > DELAY",
        grain_mix: 0.52, post_mix: 1.0, output_db: -1.5, morph: 0.20, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 14, 12.0, 110.0, SyncDiv::Free, 0.20, 0.16, 0.0, PitchScale::Free, 0.06, 0.0, 0.65, 0.28, -0.18),
        build_rack: |b| vec![
            fx_furnace(b, 0.58, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.52, -0.06, 0.08),
            fx_delay(b, 0.34, SyncDiv::D1_4, 0.58, 0.55, 0.62, 0.52, 0.30),
        ],
    },
    FullPreset {
        name: "Quantic Bow",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::TextureGrain,
        instrument: PresetInstrument::MelodicLeads,
        description: "Slowly gliding scrubbed bow texture with silky reverb bloom.",
        fx_summary: "REVERB",
        grain_mix: 0.74, post_mix: 1.0, output_db: -0.5, morph: 0.85, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Swell, 0.28, 0.25, 165.0, 28.0, 0.18, 0.0, 0.04, 0.35, 0.82, 0.12),
        build_rack: |b| vec![fx_reverb(b, 0.44, 0.86, 0.76, 0.32, 0.30)],
    },
    FullPreset {
        name: "Fifths Horizon",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::PitchShimmer,
        instrument: PresetInstrument::MelodicLeads,
        description: "Harmonic fifths and octaves for wide soaring lead harmonies.",
        fx_summary: "MOD > REVERB",
        grain_mix: 0.64, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 26, 20.0, 128.0, SyncDiv::Free, 0.26, 0.28, 0.0, PitchScale::Fifths, 0.48, 0.15, 0.92, 0.38, 0.25),
        build_rack: |b| vec![
            fx_mod(b, 0.34, ModMode::Ensemble, 0.72, 0.60, 0.20, 1.55),
            fx_reverb(b, 0.36, 0.76, 0.68, 0.30, 0.32),
        ],
    },
    FullPreset {
        name: "Broken Flutes",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::MelodicLeads,
        description: "Delicate spectral paint & cassette bitrot for nostalgic leads.",
        fx_summary: "DATABEND > REVERB",
        grain_mix: 0.60, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Triangle, 0.35, 0.15, 118.0, 22.0, 0.22, 0.0, 0.08, 0.20, 0.74, -0.15),
        build_rack: |b| vec![
            fx_databend(b, 0.56, paint_grid_wave(), 0.48, 0.32, 0.18, 0.24, 0.20, 0.22, 0.45, 0.0),
            fx_reverb(b, 0.34, 0.72, 0.62, 0.52, 0.12),
        ],
    },
    FullPreset {
        name: "Prism Echo Solo",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::SpaceReverb,
        instrument: PresetInstrument::MelodicLeads,
        description: "Crisp stereo ping-pong grain reflections with ducking.",
        fx_summary: "DELAY > GRAIN DLY",
        grain_mix: 0.54, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 18, 16.0, 92.0, SyncDiv::D1_8, 0.16, 0.18, 0.0, PitchScale::Octaves, 0.26, 0.10, 0.78, 0.22, 0.28),
        build_rack: |b| vec![
            fx_delay(b, 0.36, SyncDiv::D1_8T, 0.56, 0.90, 0.36, 0.18, 0.55),
            fx_gdly(b, 0.32, SyncDiv::D1_4, 110.0, 12.0, 0.40, 0.54, 0.28),
        ],
    },

    // --- 12-19: CHORDS & KEYS (8) ---
    FullPreset {
        name: "Cathedral Pad",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::AmbientPads,
        instrument: PresetInstrument::ChordsKeys,
        description: "Infinite silky spectral wash turning any chord into a vast pad.",
        fx_summary: "MOD > REVERB",
        grain_mix: 0.88, post_mix: 1.0, output_db: -2.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 64.0, 0.30, 0.62, 0.0, 0.34, 0.06, 0.08, 0.94),
        build_rack: |b| vec![
            fx_mod(b, 0.42, ModMode::Ensemble, 0.48, 0.65, 0.20, 1.65),
            fx_reverb(b, 0.52, 0.96, 0.92, 0.28, 0.46),
        ],
    },
    FullPreset {
        name: "Nostalgic Rhodes",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::ChordsKeys,
        description: "Warm saturated keys with delicate vintage chorus & tape flutter.",
        fx_summary: "FURNACE > MOD > DELAY",
        grain_mix: 0.38, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 14, 12.0, 140.0, SyncDiv::Free, 0.14, 0.14, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.68, 0.18, -0.22),
        build_rack: |b| vec![
            fx_furnace(b, 0.42, FurnaceMode::WarmTube, FurnaceBand::Full, 0.36, 0.14, 0.0),
            fx_mod(b, 0.46, ModMode::Chorus, 0.68, 0.58, 0.16, 1.48),
            fx_delay(b, 0.24, SyncDiv::D1_4, 0.42, 0.65, 0.64, 0.48, 0.22),
        ],
    },
    FullPreset {
        name: "Frozen Organ",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::SpectralFreeze,
        instrument: PresetInstrument::ChordsKeys,
        description: "Locked harmonic spectrum with subtle sub-octave foundation.",
        fx_summary: "REVERB",
        grain_mix: 0.92, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 100.0, 0.40, 0.32, 0.0, -0.35, 0.12, -0.10, 0.86),
        build_rack: |b| vec![fx_reverb(b, 0.46, 0.88, 0.84, 0.40, 0.18)],
    },
    FullPreset {
        name: "Sidechain Dream",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::AmbientPads,
        instrument: PresetInstrument::ChordsKeys,
        description: "Lush granular chord cloud pumped cleanly on every quarter beat.",
        fx_summary: "REVERB > SHAPER",
        grain_mix: 0.78, post_mix: 1.0, output_db: -1.0, morph: 0.25, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 28, 24.0, 165.0, SyncDiv::Free, 0.28, 0.36, 12.0, PitchScale::Octaves, 0.24, 0.30, 0.92, 0.40, 0.16),
        build_rack: |b| vec![
            fx_reverb(b, 0.48, 0.88, 0.82, 0.30, 0.35),
            fx_shaper(b, 0.86, ShaperRate::D1_4, ShaperTarget::Volume, 0.82, 0.28, SHAPER_DUCK),
        ],
    },
    FullPreset {
        name: "Trance Chord Gate",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::ChordsKeys,
        description: "Wide shimmering chords sliced into tight rhythmic gate patterns.",
        fx_summary: "SHAPER > DELAY",
        grain_mix: 0.60, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 20, 18.0, 105.0, SyncDiv::D1_16, 0.22, 0.20, 0.0, PitchScale::Octaves, 0.15, 0.10, 0.85, 0.25, 0.24),
        build_rack: |b| vec![
            fx_shaper(b, 0.90, ShaperRate::D1_2, ShaperTarget::Volume, 0.92, 0.10, SHAPER_GATE),
            fx_delay(b, 0.30, SyncDiv::D1_8, 0.48, 0.85, 0.34, 0.12, 0.30),
        ],
    },
    FullPreset {
        name: "Velvet Haze",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::AmbientPads,
        instrument: PresetInstrument::ChordsKeys,
        description: "Soft darkened piano/synth smear with wide stereo diffusion.",
        fx_summary: "MOD > REVERB",
        grain_mix: 0.82, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 40.0, 0.26, 0.72, 0.0, 0.18, 0.10, -0.34, 0.96),
        build_rack: |b| vec![
            fx_mod(b, 0.36, ModMode::HaasWide, 0.22, 0.25, 0.0, 1.80),
            fx_reverb(b, 0.46, 0.92, 0.86, 0.62, 0.22),
        ],
    },
    FullPreset {
        name: "Minor Choir Swirl",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::PitchShimmer,
        instrument: PresetInstrument::ChordsKeys,
        description: "Quantized minor chord grains blooming upward in stereo.",
        fx_summary: "GRAIN DLY > REVERB",
        grain_mix: 0.76, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 32, 26.0, 180.0, SyncDiv::Free, 0.30, 0.40, 0.0, PitchScale::Minor, 0.46, 0.42, 0.95, 0.50, 0.12),
        build_rack: |b| vec![
            fx_gdly(b, 0.38, SyncDiv::D1_4, 150.0, 12.0, 0.45, 0.66, 0.55),
            fx_reverb(b, 0.44, 0.88, 0.82, 0.34, 0.40),
        ],
    },
    FullPreset {
        name: "Broken Cassette Keys",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::ChordsKeys,
        description: "Warbly chewed tape keyboard effect with subtle spectral holes.",
        fx_summary: "DATABEND > FURNACE",
        grain_mix: 0.62, post_mix: 1.0, output_db: -1.0, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Tukey, 0.30, 0.50, 125.0, 24.0, 0.20, 0.0, 0.10, 0.12, 0.72, -0.26),
        build_rack: |b| vec![
            fx_databend(b, 0.54, paint_grid_bands(), 0.34, 0.40, 0.20, 0.34, 0.28, 0.34, 0.66, -1.0),
            fx_furnace(b, 0.36, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.44, -0.10, 0.0),
        ],
    },

    // --- 20-25: DRUMS & BUS (6) ---
    FullPreset {
        name: "Drum Bus Glue",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::DrumsBus,
        description: "Subtle punchy parallel tape warmth with tight room ambience.",
        fx_summary: "FURNACE > REVERB",
        grain_mix: 0.18, post_mix: 0.75, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 10, 12.0, 48.0, SyncDiv::D1_16, 0.06, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.55, 0.0, 0.08),
        build_rack: |b| vec![
            fx_furnace(b, 0.52, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.46, 0.08, 0.0),
            fx_reverb(b, 0.16, 0.34, 0.26, 0.56, 0.0),
        ],
    },
    FullPreset {
        name: "Breakbeat Glitch",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::DrumsBus,
        description: "Erratic stuttering drum slicer powered by Databend matrix.",
        fx_summary: "DATABEND > SHAPER",
        grain_mix: 0.76, post_mix: 1.0, output_db: -1.0, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.18, 0.65, 58.0, 34.0, 0.48, 0.0, 0.16, 0.38, 0.78, 0.10),
        build_rack: |b| vec![
            fx_databend(b, 0.78, paint_grid_checker(), 0.72, 0.26, 0.32, 0.48, 0.42, 0.26, 0.56, 0.0),
            fx_shaper(b, 0.72, ShaperRate::D1_4, ShaperTarget::Volume, 0.85, 0.08, SHAPER_CHOP),
        ],
    },
    FullPreset {
        name: "Industrial Crush",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::DrumsBus,
        description: "Aggressive screaming fuzz and bitcrush slam for heavy drums.",
        fx_summary: "FURNACE > DATABEND",
        grain_mix: 0.34, post_mix: 0.90, output_db: -3.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 12, 16.0, 42.0, SyncDiv::Free, 0.05, 0.10, -5.0, PitchScale::Octaves, 0.0, 0.0, 0.62, 0.12, 0.14),
        build_rack: |b| vec![
            fx_furnace(b, 0.74, FurnaceMode::ScreamFuzz, FurnaceBand::Full, 0.78, 0.22, 0.16),
            fx_databend(b, 0.48, paint_grid_full(), 0.15, 0.20, 0.08, 0.46, 0.58, 0.20, 0.14, 0.0),
        ],
    },
    FullPreset {
        name: "Room Scatter",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::SpaceReverb,
        instrument: PresetInstrument::DrumsBus,
        description: "Crisp stereo plate room with playful micro-grain reflections.",
        fx_summary: "GRAIN DLY > REVERB",
        grain_mix: 0.32, post_mix: 0.90, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 16, 20.0, 56.0, SyncDiv::D1_32, 0.12, 0.20, 0.0, PitchScale::Octaves, 0.0, 0.18, 0.88, 0.14, 0.18),
        build_rack: |b| vec![
            fx_gdly(b, 0.28, SyncDiv::D1_16, 42.0, 0.0, 0.32, 0.72, 0.26),
            fx_reverb(b, 0.24, 0.50, 0.38, 0.46, 0.06),
        ],
    },
    FullPreset {
        name: "Pump & Filter Bus",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::DrumsBus,
        description: "Dynamic saw-wave filter pumping for energetic drum transitions.",
        fx_summary: "SHAPER > FURNACE",
        grain_mix: 0.24, post_mix: 0.95, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 12, 14.0, 60.0, SyncDiv::D1_16, 0.10, 0.12, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.50, 0.10, 0.0),
        build_rack: |b| vec![
            fx_shaper(b, 0.84, ShaperRate::D1_4, ShaperTarget::VolFilter, 0.82, 0.18, SHAPER_SAW),
            fx_furnace(b, 0.40, FurnaceMode::WarmTube, FurnaceBand::Full, 0.44, 0.06, 0.0),
        ],
    },
    FullPreset {
        name: "Radio Kit",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::DrumsBus,
        description: "Narrow telephone-band drum intro effect with subtle dropout.",
        fx_summary: "DATABEND",
        grain_mix: 0.28, post_mix: 1.0, output_db: 0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 10, 12.0, 52.0, SyncDiv::Free, 0.08, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.25, 0.0, 0.35),
        build_rack: |b| vec![
            fx_databend(b, 0.88, paint_grid_bands(), 0.55, 0.92, 0.34, 0.36, 0.30, 0.18, 0.24, 0.0),
        ],
    },

    // --- 26-31: HI-HATS (6) ---
    FullPreset {
        name: "Cyber Hat Roll",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::HiHats,
        description: "Rapid 1/64 metallic micro-grain bursts and stereo panning.",
        fx_summary: "GRAIN DLY",
        grain_mix: 0.72, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 24, 48.0, 22.0, SyncDiv::D1_64, 0.04, 0.18, 0.0, PitchScale::Chromatic, 0.18, 0.25, 0.96, 0.26, 0.42),
        build_rack: |b| vec![fx_gdly(b, 0.46, SyncDiv::D1_32, 28.0, 12.0, 0.52, 0.65, 0.22)],
    },
    FullPreset {
        name: "Crisp Sizzle Hats",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::HiHats,
        description: "High-band diode harmonic air and ultra-wide Haas sheen.",
        fx_summary: "FURNACE > MOD",
        grain_mix: 0.20, post_mix: 0.85, output_db: -1.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 12, 20.0, 30.0, SyncDiv::Free, 0.04, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.84, 0.0, 0.55),
        build_rack: |b| vec![
            fx_furnace(b, 0.52, FurnaceMode::DiodeClip, FurnaceBand::Highs, 0.64, 0.18, 0.0),
            fx_mod(b, 0.58, ModMode::HaasWide, 0.24, 0.26, 0.0, 1.88),
        ],
    },
    FullPreset {
        name: "Metallic Shimmer",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::PitchShimmer,
        instrument: PresetInstrument::HiHats,
        description: "Sparkling high-pitched reversed hat dust floating in stereo.",
        fx_summary: "GRAIN DLY > REVERB",
        grain_mix: 0.66, post_mix: 1.0, output_db: -1.0, morph: 0.18, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 22, 34.0, 38.0, SyncDiv::D1_32, 0.10, 0.28, 12.0, PitchScale::Fifths, 0.34, 0.72, 0.96, 0.30, 0.60),
        build_rack: |b| vec![
            fx_gdly(b, 0.42, SyncDiv::D1_16, 48.0, 12.0, 0.46, 0.82, 0.68),
            fx_reverb(b, 0.28, 0.62, 0.48, 0.12, 0.50),
        ],
    },
    FullPreset {
        name: "Laser Flanger Hats",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::TextureGrain,
        instrument: PresetInstrument::HiHats,
        description: "Tight jet-flanged metallic sheen for kinetic trap/house tops.",
        fx_summary: "MOD > SHAPER",
        grain_mix: 0.42, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.14, 0.35, 32.0, 42.0, 0.14, 0.0, 0.08, 0.18, 0.90, 0.45),
        build_rack: |b| vec![
            fx_mod(b, 0.64, ModMode::Flanger, 0.56, 0.82, 0.74, 1.40),
            fx_shaper(b, 0.54, ShaperRate::D1_8, ShaperTarget::Width, 0.75, 0.20, SHAPER_SAW),
        ],
    },
    FullPreset {
        name: "Bitcrushed Hats",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::HiHats,
        description: "Aliased arcade top-end crunch with choppy packet drops.",
        fx_summary: "DATABEND",
        grain_mix: 0.48, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 16, 28.0, 26.0, SyncDiv::Free, 0.06, 0.14, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.86, 0.10, 0.48),
        build_rack: |b| vec![
            fx_databend(b, 0.76, paint_grid_diag(), 0.42, 0.22, 0.36, 0.62, 0.56, 0.18, 0.32, 0.0),
        ],
    },
    FullPreset {
        name: "Swing Micro Delay",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::HiHats,
        description: "Triplet stereo bounce multiplying simple hats into full grooves.",
        fx_summary: "DELAY",
        grain_mix: 0.38, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 14, 22.0, 34.0, SyncDiv::D1_16T, 0.08, 0.12, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.88, 0.12, 0.34),
        build_rack: |b| vec![fx_delay(b, 0.46, SyncDiv::D1_16T, 0.54, 0.96, 0.24, 0.12, 0.18)],
    },

    // --- 32-37: SNARES (6) ---
    FullPreset {
        name: "Plate Snare Tail",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::SpaceReverb,
        instrument: PresetInstrument::Snares,
        description: "Classic punchy studio plate with tight pre-delay clarity.",
        fx_summary: "REVERB > FURNACE",
        grain_mix: 0.24, post_mix: 0.90, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 12, 16.0, 48.0, SyncDiv::Free, 0.08, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.72, 0.0, 0.16),
        build_rack: |b| vec![
            fx_reverb(b, 0.36, 0.52, 0.44, 0.46, 0.08),
            fx_furnace(b, 0.30, FurnaceMode::WarmTube, FurnaceBand::Mids, 0.40, 0.08, 0.0),
        ],
    },
    FullPreset {
        name: "Spectral Clap Smear",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::SpectralFreeze,
        instrument: PresetInstrument::Snares,
        description: "Wide ethereal snare/clap ghost tail suspended in stereo.",
        fx_summary: "REVERB",
        grain_mix: 0.62, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 24.0, 0.20, 0.52, 0.0, 0.24, 0.18, 0.22, 0.95),
        build_rack: |b| vec![fx_reverb(b, 0.42, 0.82, 0.72, 0.32, 0.28)],
    },
    FullPreset {
        name: "Reverse Snare Pull",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::TextureGrain,
        instrument: PresetInstrument::Snares,
        description: "Backwards granular suction tail giving snares dramatic motion.",
        fx_summary: "DELAY > REVERB",
        grain_mix: 0.58, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 18, 18.0, 120.0, SyncDiv::D1_16, 0.14, 0.16, 0.0, PitchScale::Octaves, 0.0, 0.96, 0.84, 0.22, 0.12),
        build_rack: |b| vec![
            fx_delay(b, 0.26, SyncDiv::D1_8, 0.38, 0.78, 0.44, 0.18, 0.35),
            fx_reverb(b, 0.30, 0.68, 0.56, 0.40, 0.14),
        ],
    },
    FullPreset {
        name: "Dub Snare Echo",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::SpaceReverb,
        instrument: PresetInstrument::Snares,
        description: "Warm darkened 1/4 tape dub throws drenched in spring-like wash.",
        fx_summary: "DELAY > REVERB",
        grain_mix: 0.22, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 10, 10.0, 56.0, SyncDiv::Free, 0.10, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.65, 0.12, -0.14),
        build_rack: |b| vec![
            fx_delay(b, 0.48, SyncDiv::D1_4, 0.72, 0.62, 0.72, 0.54, 0.42),
            fx_reverb(b, 0.32, 0.66, 0.60, 0.58, 0.05),
        ],
    },
    FullPreset {
        name: "Crunch Rimshot",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::Snares,
        description: "Snappy mid-band fuzz and decimation cutting straight through.",
        fx_summary: "FURNACE > DATABEND",
        grain_mix: 0.26, post_mix: 0.90, output_db: -2.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 10, 14.0, 36.0, SyncDiv::Free, 0.05, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.48, 0.0, 0.24),
        build_rack: |b| vec![
            fx_furnace(b, 0.66, FurnaceMode::HardClip, FurnaceBand::Mids, 0.72, 0.12, 0.08),
            fx_databend(b, 0.34, paint_grid_bands(), 0.20, 0.26, 0.0, 0.36, 0.40, 0.12, 0.08, 0.0),
        ],
    },
    FullPreset {
        name: "Scatter Snare Stutter",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::Snares,
        description: "Tight micro-stuttering snare fill generator with rising pitch.",
        fx_summary: "GRAIN DLY",
        grain_mix: 0.68, post_mix: 1.0, output_db: -1.0, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.10, 0.25, 40.0, 38.0, 0.24, 5.0, 0.14, 0.28, 0.80, 0.18),
        build_rack: |b| vec![fx_gdly(b, 0.48, SyncDiv::D1_16, 46.0, 7.0, 0.56, 0.48, 0.20)],
    },

    // --- 38-42: PERCUSSION (5) ---
    FullPreset {
        name: "Tribal Grain Bounce",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::Percussion,
        description: "Polyrhythmic 1/8T organic percussion bounces across stereo.",
        fx_summary: "GRAIN DLY > DELAY",
        grain_mix: 0.62, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 22, 22.0, 62.0, SyncDiv::D1_8T, 0.16, 0.34, 0.0, PitchScale::Pentatonic, 0.32, 0.22, 0.94, 0.26, 0.10),
        build_rack: |b| vec![
            fx_gdly(b, 0.40, SyncDiv::D1_8T, 68.0, 7.0, 0.44, 0.62, 0.24),
            fx_delay(b, 0.30, SyncDiv::D1_8, 0.48, 0.94, 0.40, 0.20, 0.22),
        ],
    },
    FullPreset {
        name: "Woodblock Space",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::SpaceReverb,
        instrument: PresetInstrument::Percussion,
        description: "Bright resonant chamber echoes for crisp shakers and rims.",
        fx_summary: "DELAY > REVERB",
        grain_mix: 0.44, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 16, 18.0, 46.0, SyncDiv::Free, 0.12, 0.20, 0.0, PitchScale::Fifths, 0.24, 0.12, 0.88, 0.18, 0.28),
        build_rack: |b| vec![
            fx_delay(b, 0.38, SyncDiv::D1_16, 0.56, 0.92, 0.30, 0.14, 0.20),
            fx_reverb(b, 0.32, 0.64, 0.58, 0.26, 0.18),
        ],
    },
    FullPreset {
        name: "Glitch Conga Paint",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::TextureGrain,
        instrument: PresetInstrument::Percussion,
        description: "Animated 12-band spectral paint sweep animating dry percussion.",
        fx_summary: "DATABEND > MOD",
        grain_mix: 0.56, post_mix: 1.0, output_db: -0.5, morph: 0.72, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Triangle, 0.22, 0.50, 72.0, 26.0, 0.30, 0.0, 0.12, 0.25, 0.82, 0.08),
        build_rack: |b| vec![
            fx_databend(b, 0.72, paint_grid_wave(), 0.84, 0.18, 0.12, 0.18, 0.16, 0.14, 0.20, 0.0),
            fx_mod(b, 0.42, ModMode::Phaser, 0.44, 0.74, 0.52, 1.38),
        ],
    },
    FullPreset {
        name: "Tuned Kalimba Dust",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::PitchShimmer,
        instrument: PresetInstrument::Percussion,
        description: "Turns dry clicks and percussion into twinkling major bells.",
        fx_summary: "REVERB",
        grain_mix: 0.78, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 28, 30.0, 88.0, SyncDiv::Free, 0.22, 0.34, 12.0, PitchScale::Major, 0.62, 0.24, 0.96, 0.46, 0.34),
        build_rack: |b| vec![fx_reverb(b, 0.44, 0.86, 0.76, 0.20, 0.48)],
    },
    FullPreset {
        name: "Analog Shaker Drive",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::Percussion,
        description: "Silky top-end saturation and rhythmic stereo width motion.",
        fx_summary: "FURNACE > SHAPER",
        grain_mix: 0.26, post_mix: 0.90, output_db: -1.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 12, 24.0, 32.0, SyncDiv::Free, 0.06, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.82, 0.0, 0.40),
        build_rack: |b| vec![
            fx_furnace(b, 0.54, FurnaceMode::AnalogTape, FurnaceBand::Highs, 0.58, 0.12, 0.0),
            fx_shaper(b, 0.64, ShaperRate::D1_8, ShaperTarget::Width, 0.72, 0.26, SHAPER_SWELL),
        ],
    },

    // --- 43-46: BASS & 808 (4) ---
    FullPreset {
        name: "Sub Fold 808",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::Bass808,
        description: "Warm wavefolded low-end presence keeping subs solid and thick.",
        fx_summary: "FURNACE",
        grain_mix: 0.14, post_mix: 0.88, output_db: -2.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 8, 10.0, 74.0, SyncDiv::Free, 0.06, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.08, 0.0, -0.25),
        build_rack: |b| vec![fx_furnace(b, 0.64, FurnaceMode::SineFold, FurnaceBand::Lows, 0.62, 0.04, 0.08)],
    },
    FullPreset {
        name: "Acid Reese Grit",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::Bass808,
        description: "Wide detuned mid-bass smear with screaming fuzz & chorus.",
        fx_summary: "MOD > FURNACE",
        grain_mix: 0.46, post_mix: 0.95, output_db: -2.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 18, 22.0, 96.0, SyncDiv::Free, 0.16, 0.18, 0.0, PitchScale::Free, 0.06, 0.0, 0.86, 0.20, -0.06),
        build_rack: |b| vec![
            fx_mod(b, 0.56, ModMode::Chorus, 0.92, 0.72, 0.24, 1.65),
            fx_furnace(b, 0.70, FurnaceMode::ScreamFuzz, FurnaceBand::Mids, 0.74, 0.18, 0.14),
        ],
    },
    FullPreset {
        name: "Dark Sub Drone",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::SpectralFreeze,
        instrument: PresetInstrument::Bass808,
        description: "Infinite heavy sub-octave rumble tuned -12 semitones down.",
        fx_summary: "FURNACE > REVERB",
        grain_mix: 0.84, post_mix: 1.0, output_db: -2.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 80.0, 0.34, 0.45, -12.0, -0.45, 0.10, -0.42, 0.42),
        build_rack: |b| vec![
            fx_furnace(b, 0.44, FurnaceMode::WarmTube, FurnaceBand::Full, 0.42, 0.0, 0.0),
            fx_reverb(b, 0.28, 0.78, 0.74, 0.82, 0.0),
        ],
    },
    FullPreset {
        name: "Chopped Bass Pump",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::Bass808,
        description: "Tight sidechained drive groove turning sustained bass kinetic.",
        fx_summary: "FURNACE > SHAPER",
        grain_mix: 0.22, post_mix: 0.95, output_db: -1.5, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 10, 12.0, 64.0, SyncDiv::D1_16, 0.08, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.20, 0.0, -0.10),
        build_rack: |b| vec![
            fx_furnace(b, 0.56, FurnaceMode::TriFold, FurnaceBand::Mids, 0.58, 0.06, 0.0),
            fx_shaper(b, 0.88, ShaperRate::D1_4, ShaperTarget::Volume, 0.86, 0.22, SHAPER_DUCK),
        ],
    },

    // --- 47-52: VOCALS & FX / TRANSITIONS (6) ---
    FullPreset {
        name: "Angelic Vocal Cloud",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::PitchShimmer,
        instrument: PresetInstrument::VocalsFx,
        description: "Ethereal +12st vocal harmony cloud drenched in airy hall.",
        fx_summary: "MOD > REVERB",
        grain_mix: 0.68, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 28, 24.0, 155.0, SyncDiv::Free, 0.26, 0.30, 12.0, PitchScale::Octaves, 0.16, 0.28, 0.94, 0.38, 0.24),
        build_rack: |b| vec![
            fx_mod(b, 0.38, ModMode::Ensemble, 0.52, 0.62, 0.16, 1.56),
            fx_reverb(b, 0.52, 0.92, 0.86, 0.24, 0.48),
        ],
    },
    FullPreset {
        name: "Telecom Voice",
        engine: EngineMode::Cloud,
        purpose: PresetPurpose::DistortionLoFi,
        instrument: PresetInstrument::VocalsFx,
        description: "Vintage radio intercom voice with packet loss and tape echo.",
        fx_summary: "DATABEND > DELAY",
        grain_mix: 0.24, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 12.0, 80.0, SyncDiv::Free, 0.08, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.20, 0.0, 0.20),
        build_rack: |b| vec![
            fx_databend(b, 0.90, paint_grid_bands(), 0.42, 0.94, 0.38, 0.34, 0.28, 0.16, 0.14, 0.0),
            fx_delay(b, 0.26, SyncDiv::D1_8, 0.38, 0.50, 0.68, 0.24, 0.32),
        ],
    },
    FullPreset {
        name: "Reverse Ghost Riser",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::AmbientPads,
        instrument: PresetInstrument::VocalsFx,
        description: "Huge cinematic swell turning single words into endless risers.",
        fx_summary: "REVERB > SHAPER",
        grain_mix: 0.90, post_mix: 1.0, output_db: -2.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 100.0, 0.28, 0.78, 7.0, 0.42, 0.08, 0.18, 0.98),
        build_rack: |b| vec![
            fx_reverb(b, 0.58, 0.98, 0.94, 0.28, 0.52),
            fx_shaper(b, 0.72, ShaperRate::Bar2, ShaperTarget::VolFilter, 0.76, 0.56, SHAPER_SWELL),
        ],
    },
    FullPreset {
        name: "Stutter Vox Chop",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::RhythmicGlitch,
        instrument: PresetInstrument::VocalsFx,
        description: "Scrubbable vocal glitch slicer with octave grain echoes.",
        fx_summary: "GRAIN DLY > SHAPER",
        grain_mix: 0.78, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Tukey, 0.22, 0.10, 68.0, 26.0, 0.16, 0.0, 0.08, 0.32, 0.80, 0.16),
        build_rack: |b| vec![
            fx_gdly(b, 0.42, SyncDiv::D1_16, 62.0, 12.0, 0.46, 0.44, 0.22),
            fx_shaper(b, 0.76, ShaperRate::D1_4, ShaperTarget::Volume, 0.88, 0.10, SHAPER_GATE),
        ],
    },
    FullPreset {
        name: "Abyssal Monster",
        engine: EngineMode::Stretch,
        purpose: PresetPurpose::SpectralFreeze,
        instrument: PresetInstrument::VocalsFx,
        description: "Dark -12st pitched spectral texture for cinematic sound design.",
        fx_summary: "FURNACE > REVERB",
        grain_mix: 0.86, post_mix: 1.0, output_db: -2.0, morph: 0.0, freeze: false,
        apply: |p, s| apply_stretch(p, s, true, 48.0, 0.30, 0.40, -12.0, -0.58, 0.12, -0.38, 0.90),
        build_rack: |b| vec![
            fx_furnace(b, 0.56, FurnaceMode::DiodeClip, FurnaceBand::Mids, 0.62, -0.18, 0.10),
            fx_reverb(b, 0.54, 0.96, 0.92, 0.74, 0.08),
        ],
    },
    FullPreset {
        name: "Rift Transition",
        engine: EngineMode::Quantic,
        purpose: PresetPurpose::TextureGrain,
        instrument: PresetInstrument::VocalsFx,
        description: "Sweeping spectral paint + reverse grain swirl for track drops.",
        fx_summary: "DATABEND > GRAIN DLY > REVERB",
        grain_mix: 0.80, post_mix: 1.0, output_db: -1.5, morph: 0.55, freeze: false,
        apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Swell, 0.40, 0.75, 140.0, 32.0, 0.42, 7.0, 0.18, 0.84, 0.96, 0.22),
        build_rack: |b| vec![
            fx_databend(b, 0.64, paint_grid_diag(), 0.76, 0.24, 0.16, 0.22, 0.20, 0.14, 0.28, 7.0),
            fx_gdly(b, 0.44, SyncDiv::D1_8, 128.0, 12.0, 0.50, 0.78, 0.80),
            fx_reverb(b, 0.48, 0.92, 0.88, 0.28, 0.42),
        ],
    },
    // === +48 NEW CURATED FULL PRESETS (52 + 48 = 100 TOTAL) ===
    FullPreset { name: "Half-Time Keys", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::ChordsKeys, description: "Classic 1/2-bar time slowdown draped in warm tape dust.", fx_summary: "SHAPER > FURNACE", grain_mix: 0.22, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 110.0, 12.0, SyncDiv::Free, 0.12, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.45, 0.08, -0.05), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::D1_2, 0, FurnaceBand::Full), fx_furnace(b, 0.36, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.34, 0.04, 0.0)] },
    FullPreset { name: "Vinyl Stop Drop", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::DrumsBus, description: "Concave tape-brake tail hitting the end of every bar.", fx_summary: "SHAPER", grain_mix: 0.18, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.20, 0.0, 60.0, 20.0, 0.08, 0.0, 0.0, 0.0, 0.40, 0.0), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::Bar1, 1, FurnaceBand::Full)] },
    FullPreset { name: "Reverse Beat Chop", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::DrumsBus, description: "Alternating reversed drum slices with snappy transients.", fx_summary: "SHAPER > FURNACE", grain_mix: 0.15, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Pluck, 0.25, 0.0, 54.0, 18.0, 0.12, 0.0, 0.0, 0.24, 0.48, 0.05), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::Bar1, 2, FurnaceBand::Full), fx_furnace(b, 0.32, FurnaceMode::HardClip, FurnaceBand::Mids, 0.44, 0.0, 0.0)] },
    FullPreset { name: "Stutter Hat Roll", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::HiHats, description: "Rhythmic 16-step retrigger stutters tailored for tops.", fx_summary: "SHAPER > DELAY", grain_mix: 0.12, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.20, 0.0, 32.0, 28.0, 0.06, 0.0, 0.0, 0.12, 0.72, 0.18), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::D1_2, 3, FurnaceBand::Highs), fx_delay(b, 0.32, SyncDiv::D1_16, 0.38, 0.88, 0.20, 0.08, 0.0)] },
    FullPreset { name: "Scratch Turntable", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::VocalsFx, description: "Sinusoidal vinyl scratch wave and accent cuts.", fx_summary: "SHAPER > DATABEND", grain_mix: 0.26, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Triangle, 0.22, 0.0, 82.0, 22.0, 0.18, 0.0, 0.0, 0.20, 0.62, 0.0), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::Bar1, 4, FurnaceBand::Full), fx_databend(b, 0.34, paint_grid_wave(), 0.40, 0.30, 0.12, 0.14, 0.10, 0.12, 0.08, 0.0)] },
    FullPreset { name: "Trance Gate Chords", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::ChordsKeys, description: "Crisp 16-step volume gate slicing lush grain chords.", fx_summary: "SHAPER > REVERB", grain_mix: 0.56, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 18, 130.0, 18.0, SyncDiv::Free, 0.20, 0.16, 0.0, PitchScale::Octaves, 0.15, 0.10, 0.72, 0.22, 0.08), build_rack: |b| vec![fx_shaper_slot(b, 0.62, ShaperRate::D1_2, 5, FurnaceBand::Full), fx_reverb(b, 0.42, 0.76, 0.72, 0.32, 0.24)] },
    FullPreset { name: "Sidechain Velvet", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::ChordsKeys, description: "Smooth 1/4 pump envelope on shimmering stereo clouds.", fx_summary: "SHAPER > MOD/SPACE", grain_mix: 0.60, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 20, 160.0, 14.0, SyncDiv::Free, 0.24, 0.20, 0.0, PitchScale::Fifths, 0.18, 0.15, 0.80, 0.28, 0.10), build_rack: |b| vec![fx_shaper_slot(b, 0.65, ShaperRate::D1_4, 6, FurnaceBand::Full), fx_mod(b, 0.42, ModMode::Ensemble, 0.65, 0.60, 0.20, 1.65)] },
    FullPreset { name: "Multi-Glitch Lab", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Percussion, description: "All-in-one sequence combining half, retrig, crush, reverse & mute.", fx_summary: "SHAPER > GRAIN DLY", grain_mix: 0.28, post_mix: 1.0, output_db: -0.5, morph: 0.75, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.16, 0.0, 48.0, 30.0, 0.24, 0.0, 0.04, 0.30, 0.84, 0.12), build_rack: |b| vec![fx_shaper_slot(b, 0.56, ShaperRate::Bar1, 7, FurnaceBand::Full), fx_gdly(b, 0.38, SyncDiv::D1_8, 74.0, 12.0, 0.42, 0.62, 0.34)] },
    FullPreset { name: "Aurora Veil", engine: EngineMode::Stretch, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::ChordsKeys, description: "Silky upper-octave spectral wash gliding across stereo space.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.82, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 60.0, 0.34, 0.78, 0.0, 0.48, 0.08, 0.22, 0.98), build_rack: |b| vec![fx_mod(b, 0.46, ModMode::Ensemble, 0.48, 0.72, 0.24, 1.82), fx_reverb(b, 0.56, 0.94, 0.92, 0.22, 0.56)] },
    FullPreset { name: "Obsidian Drone", engine: EngineMode::Stretch, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::Bass808, description: "Sub-octave frozen mass warmed by analog tube saturation.", fx_summary: "FURNACE > REVERB", grain_mix: 0.86, post_mix: 1.0, output_db: -2.0, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 88.0, 0.22, 0.62, -12.0, -0.72, 0.14, -0.46, 0.82), build_rack: |b| vec![fx_furnace(b, 0.52, FurnaceMode::WarmTube, FurnaceBand::Lows, 0.58, 0.18, 0.12), fx_reverb(b, 0.48, 0.90, 0.88, 0.72, 0.0)] },
    FullPreset { name: "Coral Horizon", engine: EngineMode::Stretch, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::MelodicLeads, description: "Bright harmonic blur floating over wide ping-pong repeats.", fx_summary: "DELAY > REVERB", grain_mix: 0.74, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 32.0, 0.42, 0.58, 0.0, 0.28, 0.08, 0.30, 0.94), build_rack: |b| vec![fx_delay(b, 0.42, SyncDiv::D1_4, 0.60, 0.86, 0.38, 0.26, 0.30), fx_reverb(b, 0.50, 0.88, 0.86, 0.28, 0.40)] },
    FullPreset { name: "Prism Plucks", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::MelodicLeads, description: "Crisp octave-quantized grain sparkles bouncing in stereo.", fx_summary: "GRAIN DLY > MOD/SPACE", grain_mix: 0.64, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 16, 72.0, 22.0, SyncDiv::D1_16, 0.18, 0.22, 12.0, PitchScale::Octaves, 0.40, 0.18, 0.86, 0.26, 0.24), build_rack: |b| vec![fx_gdly(b, 0.44, SyncDiv::D1_8, 68.0, 12.0, 0.48, 0.54, 0.22), fx_mod(b, 0.36, ModMode::Chorus, 0.72, 0.52, 0.16, 1.48)] },
    FullPreset { name: "Fifths Cathedral", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::ChordsKeys, description: "Harmonious fifths spraying softly into a cavernous shimmer.", fx_summary: "REVERB", grain_mix: 0.70, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 22, 180.0, 14.0, SyncDiv::Free, 0.28, 0.26, 0.0, PitchScale::Fifths, 0.45, 0.24, 0.90, 0.32, 0.12), build_rack: |b| vec![fx_reverb(b, 0.58, 0.96, 0.94, 0.20, 0.66)] },
    FullPreset { name: "Clean Init Quantic", engine: EngineMode::Quantic, purpose: PresetPurpose::Init, instrument: PresetInstrument::Utility, description: "Transparent static playhead starting point for sculpting.", fx_summary: "NO FX", grain_mix: 0.50, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Hann, 0.25, 0.0, 90.0, 22.0, 0.04, 0.0, 0.0, 0.0, 0.48, 0.0), build_rack: no_fx },
    FullPreset { name: "Clean Init Stretch", engine: EngineMode::Stretch, purpose: PresetPurpose::Init, instrument: PresetInstrument::Utility, description: "Balanced N=16384 spectral stretch ready for wide capture.", fx_summary: "NO FX", grain_mix: 0.50, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 16.0, 0.25, 0.32, 0.0, 0.0, 0.06, 0.0, 0.88), build_rack: no_fx },
    FullPreset { name: "Tape Fuzz 808", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Bass808, description: "Thick analog saturation pushing low-end sub harmonics.", fx_summary: "FURNACE", grain_mix: 0.16, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 8, 95.0, 10.0, SyncDiv::Free, 0.08, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.18, 0.0, -0.22), build_rack: |b| vec![fx_furnace(b, 0.58, FurnaceMode::ScreamFuzz, FurnaceBand::Lows, 0.66, 0.16, 0.20)] },
    FullPreset { name: "Folded Bassline", engine: EngineMode::Quantic, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Bass808, description: "Wavefolded mid harmonics over tight un-touched sub.", fx_summary: "FURNACE > SHAPER", grain_mix: 0.14, post_mix: 1.0, output_db: -1.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Hann, 0.16, 0.0, 70.0, 18.0, 0.06, 0.0, 0.0, 0.0, 0.30, 0.0), build_rack: |b| vec![fx_furnace(b, 0.50, FurnaceMode::SineFold, FurnaceBand::Mids, 0.64, 0.12, 0.08), fx_shaper_slot(b, 0.42, ShaperRate::D1_4, 6, FurnaceBand::Full)] },
    FullPreset { name: "Cassette Choir", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::VocalsFx, description: "Nostalgic fluttering vocals smeared with bitrot skips.", fx_summary: "DATABEND > DELAY", grain_mix: 0.48, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 14, 140.0, 14.0, SyncDiv::Free, 0.20, 0.14, 0.0, PitchScale::Octaves, 0.0, 0.12, 0.58, 0.18, -0.14), build_rack: |b| vec![fx_databend(b, 0.52, paint_grid_wave(), 0.38, 0.44, 0.20, 0.30, 0.24, 0.18, 0.66, 0.0), fx_delay(b, 0.40, SyncDiv::D1_8, 0.54, 0.60, 0.68, 0.72, 0.16)] },
    FullPreset { name: "Radio Snare Snap", engine: EngineMode::Quantic, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Snares, description: "Telephone codec crunch tightening mid-range snare crack.", fx_summary: "DATABEND > FURNACE", grain_mix: 0.16, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.12, 0.0, 44.0, 18.0, 0.05, 0.0, 0.0, 0.0, 0.32, 0.14), build_rack: |b| vec![fx_databend(b, 0.50, paint_grid_bands(), 0.56, 0.80, 0.26, 0.24, 0.18, 0.12, 0.14, 0.0), fx_furnace(b, 0.44, FurnaceMode::HardClip, FurnaceBand::Mids, 0.52, 0.0, 0.0)] },
    FullPreset { name: "Chamber Snare", engine: EngineMode::Cloud, purpose: PresetPurpose::SpaceReverb, instrument: PresetInstrument::Snares, description: "Punchy dark snare tail breathing in a warm chamber.", fx_summary: "REVERB", grain_mix: 0.20, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 10, 62.0, 12.0, SyncDiv::Free, 0.10, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.44, 0.08, -0.08), build_rack: |b| vec![fx_reverb(b, 0.48, 0.64, 0.58, 0.66, 0.0)] },
    FullPreset { name: "Liquid Snare Verb", engine: EngineMode::Cloud, purpose: PresetPurpose::SpaceReverb, instrument: PresetInstrument::Snares, description: "Lush modulated chorus room turning claps into clouds.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.36, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 12, 88.0, 14.0, SyncDiv::Free, 0.16, 0.14, 0.0, PitchScale::Octaves, 0.0, 0.18, 0.72, 0.14, 0.10), build_rack: |b| vec![fx_mod(b, 0.46, ModMode::Flanger, 0.48, 0.68, 0.52, 1.48), fx_reverb(b, 0.52, 0.80, 0.76, 0.30, 0.28)] },
    FullPreset { name: "Shuffled Hat Cloud", engine: EngineMode::Cloud, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::HiHats, description: "Silky stereo dust halo floating behind crisp hi-hats.", fx_summary: "GRAIN DLY > MOD/SPACE", grain_mix: 0.44, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 14, 38.0, 24.0, SyncDiv::D1_32, 0.12, 0.18, 0.0, PitchScale::Octaves, 0.0, 0.26, 0.86, 0.18, 0.30), build_rack: |b| vec![fx_gdly(b, 0.40, SyncDiv::D1_16, 36.0, 12.0, 0.38, 0.78, 0.34), fx_mod(b, 0.36, ModMode::HaasWide, 0.22, 0.28, 0.0, 1.80)] },
    FullPreset { name: "Jet Flanger Hats", engine: EngineMode::Quantic, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::HiHats, description: "Tight jet comb sweep riding static micro-grain hats.", fx_summary: "MOD/SPACE", grain_mix: 0.30, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.14, 0.0, 34.0, 26.0, 0.08, 0.0, 0.0, 0.16, 0.78, 0.22), build_rack: |b| vec![fx_mod(b, 0.56, ModMode::Flanger, 0.62, 0.84, 0.76, 1.54)] },
    FullPreset { name: "Pixel Shaker", engine: EngineMode::Quantic, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Percussion, description: "Decimated checker-matrix percussive fizz and stereo bounce.", fx_summary: "DATABEND > DELAY", grain_mix: 0.28, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.18, 0.0, 36.0, 24.0, 0.14, 0.0, 0.0, 0.12, 0.82, 0.16), build_rack: |b| vec![fx_databend(b, 0.54, paint_grid_checker(), 0.74, 0.28, 0.22, 0.52, 0.44, 0.28, 0.24, 0.0), fx_delay(b, 0.38, SyncDiv::D1_16T, 0.48, 0.94, 0.24, 0.10, 0.18)] },
    FullPreset { name: "Tribal Reverse Perc", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Percussion, description: "Swirling backward hand-drum echoes across a wide room.", fx_summary: "SHAPER > REVERB", grain_mix: 0.50, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 12, 92.0, 16.0, SyncDiv::D1_16, 0.16, 0.18, 0.0, PitchScale::Octaves, 0.0, 0.72, 0.82, 0.22, 0.08), build_rack: |b| vec![fx_shaper_slot(b, 0.46, ShaperRate::Bar1, 2, FurnaceBand::Full), fx_reverb(b, 0.44, 0.74, 0.66, 0.42, 0.12)] },
    FullPreset { name: "Vocal Ghost Swell", engine: EngineMode::Stretch, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::VocalsFx, description: "Lush endless vocal pad sculpted with subtle chorus motion.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.84, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 54.0, 0.38, 0.72, 0.0, 0.36, 0.10, 0.16, 0.96), build_rack: |b| vec![fx_mod(b, 0.44, ModMode::Chorus, 0.44, 0.64, 0.22, 1.72), fx_reverb(b, 0.56, 0.92, 0.90, 0.26, 0.48)] },
    FullPreset { name: "Formant Robot Vox", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::VocalsFx, description: "Quantized pitch steps and telecom grit for futuristic hooks.", fx_summary: "DATABEND > DELAY", grain_mix: 0.42, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Triangle, 12, 78.0, 18.0, SyncDiv::Free, 0.14, 0.08, 0.0, PitchScale::Chromatic, 0.22, 0.0, 0.60, 0.12, 0.14), build_rack: |b| vec![fx_databend(b, 0.62, paint_grid_diag(), 0.78, 0.66, 0.18, 0.20, 0.16, 0.12, 0.14, 7.0), fx_delay(b, 0.36, SyncDiv::D1_8, 0.46, 0.78, 0.38, 0.18, 0.48)] },
    FullPreset { name: "Tape Echo Lead", engine: EngineMode::Cloud, purpose: PresetPurpose::SpaceReverb, instrument: PresetInstrument::MelodicLeads, description: "Ducked analog ping-pong repeats carrying singing leads.", fx_summary: "DELAY > FURNACE", grain_mix: 0.24, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 105.0, 14.0, SyncDiv::Free, 0.12, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.56, 0.14, 0.06), build_rack: |b| vec![fx_delay(b, 0.46, SyncDiv::D1_8T, 0.62, 0.84, 0.44, 0.46, 0.74), fx_furnace(b, 0.32, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.34, 0.06, 0.0)] },
    FullPreset { name: "Harmonic Mirror", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::MelodicLeads, description: "Morphing Cloud/Quantic lead halo tuned in fifths.", fx_summary: "GRAIN DLY > REVERB", grain_mix: 0.66, post_mix: 1.0, output_db: -0.5, morph: 0.45, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 16, 120.0, 16.0, SyncDiv::Free, 0.22, 0.18, 0.0, PitchScale::Fifths, 0.32, 0.22, 0.82, 0.22, 0.10), build_rack: |b| vec![fx_gdly(b, 0.44, SyncDiv::D1_4, 118.0, 7.0, 0.48, 0.62, 0.28), fx_reverb(b, 0.46, 0.84, 0.82, 0.28, 0.36)] },
    FullPreset { name: "Frozen Piano Glass", engine: EngineMode::Stretch, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::ChordsKeys, description: "Pure spectral bloom holding piano overtones smoothly.", fx_summary: "REVERB", grain_mix: 0.78, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 72.0, 0.32, 0.82, 0.0, 0.56, 0.08, 0.18, 0.96), build_rack: |b| vec![fx_reverb(b, 0.54, 0.94, 0.92, 0.18, 0.62)] },
    FullPreset { name: "Phased Electric Keys", engine: EngineMode::Cloud, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::ChordsKeys, description: "Warm swirling stereo phaser on velvet keyboard grains.", fx_summary: "MOD/SPACE > DELAY", grain_mix: 0.44, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 12, 128.0, 12.0, SyncDiv::Free, 0.16, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.68, 0.16, -0.04), build_rack: |b| vec![fx_mod(b, 0.52, ModMode::Phaser, 0.44, 0.78, 0.58, 1.56), fx_delay(b, 0.34, SyncDiv::D1_4, 0.48, 0.68, 0.52, 0.32, 0.22)] },
    FullPreset { name: "Lo-Fi Dust Keys", engine: EngineMode::Quantic, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::ChordsKeys, description: "Warm muffled vinyl pitch wobble with subtle bit grit.", fx_summary: "DATABEND > FURNACE", grain_mix: 0.36, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Hann, 0.22, 0.02, 118.0, 16.0, 0.10, 0.0, 0.10, 0.0, 0.52, -0.22), build_rack: |b| vec![fx_databend(b, 0.38, paint_grid_wave(), 0.24, 0.34, 0.14, 0.22, 0.20, 0.18, 0.46, 0.0), fx_furnace(b, 0.42, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.42, 0.10, 0.0)] },
    FullPreset { name: "Parallel Drum Crush", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::DrumsBus, description: "Hard-hitting parallel saturation & room glue for drum buses.", fx_summary: "FURNACE > REVERB", grain_mix: 0.10, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 8, 56.0, 12.0, SyncDiv::Free, 0.08, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.36, 0.0, 0.0), build_rack: |b| vec![fx_furnace(b, 0.52, FurnaceMode::DiodeClip, FurnaceBand::Full, 0.62, 0.06, 0.0), fx_reverb(b, 0.28, 0.48, 0.42, 0.56, 0.0)] },
    FullPreset { name: "Half-Time Drum Bus", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::DrumsBus, description: "Heavy half-speed beat groove with bright un-touched tops.", fx_summary: "SHAPER", grain_mix: 0.08, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 8, 60.0, 12.0, SyncDiv::Free, 0.08, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.30, 0.0, 0.0), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::Bar1, 0, FurnaceBand::Lows)] },
    FullPreset { name: "Reverse Cymbal Rise", engine: EngineMode::Stretch, purpose: PresetPurpose::SpaceReverb, instrument: PresetInstrument::HiHats, description: "Airy upward spectral swell ending in wide shimmering space.", fx_summary: "GRAIN DLY > REVERB", grain_mix: 0.78, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 28.0, 0.36, 0.62, 12.0, 0.64, 0.12, 0.48, 0.96), build_rack: |b| vec![fx_gdly(b, 0.48, SyncDiv::D1_4, 148.0, 12.0, 0.56, 0.72, 0.88), fx_reverb(b, 0.58, 0.96, 0.92, 0.14, 0.72)] },
    FullPreset { name: "Glitch Hat Matrix", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::HiHats, description: "Rapid checkerboard filter sweeps and micro-retriggers.", fx_summary: "DATABEND > SHAPER", grain_mix: 0.24, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.10, 0.0, 28.0, 32.0, 0.12, 0.0, 0.0, 0.24, 0.88, 0.20), build_rack: |b| vec![fx_databend(b, 0.48, paint_grid_checker(), 0.78, 0.20, 0.14, 0.32, 0.26, 0.16, 0.18, 0.0), fx_shaper_slot(b, 0.50, ShaperRate::D1_2, 7, FurnaceBand::Highs)] },
    FullPreset { name: "Subtle Stereo Bus", engine: EngineMode::Cloud, purpose: PresetPurpose::Init, instrument: PresetInstrument::Utility, description: "Clean ultra-subtle stereo widening and gentle tube warmth.", fx_summary: "FURNACE > MOD/SPACE", grain_mix: 0.0, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 12, 100.0, 12.0, SyncDiv::Free, 0.15, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.48, 0.0, 0.0), build_rack: |b| vec![fx_furnace(b, 0.26, FurnaceMode::WarmTube, FurnaceBand::Full, 0.22, 0.04, 0.0), fx_mod(b, 0.28, ModMode::HaasWide, 0.20, 0.18, 0.0, 1.48)] },
    FullPreset { name: "Warm Vocal Air", engine: EngineMode::Cloud, purpose: PresetPurpose::SpaceReverb, instrument: PresetInstrument::VocalsFx, description: "Polished vocal plate with crisp pre-delay and subtle duck echo.", fx_summary: "DELAY > REVERB", grain_mix: 0.08, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 100.0, 12.0, SyncDiv::Free, 0.12, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.50, 0.0, 0.08), build_rack: |b| vec![fx_delay(b, 0.34, SyncDiv::D1_8, 0.42, 0.72, 0.38, 0.12, 0.78), fx_reverb(b, 0.38, 0.58, 0.56, 0.34, 0.16)] },
    FullPreset { name: "Hz Micro Comb", engine: EngineMode::Quantic, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::Percussion, description: "Metallic resonant Hz-rate delay turning hits into pitched rings.", fx_summary: "DELAY > MOD/SPACE", grain_mix: 0.22, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.16, 0.0, 42.0, 20.0, 0.08, 0.0, 0.0, 0.10, 0.74, 0.0), build_rack: |b| vec![slot(b, FxKind::Delay, 0.48, FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 11.0, feedback: 0.72, pingpong: 0.80, damp: 0.24, wow: 0.16, duck: 0.0, ..Default::default() })), fx_mod(b, 0.34, ModMode::Flanger, 0.40, 0.62, 0.48, 1.44)] },
    FullPreset { name: "Deep Space Arp", engine: EngineMode::Cloud, purpose: PresetPurpose::SpaceReverb, instrument: PresetInstrument::MelodicLeads, description: "Bouncing triplet grain delays launching melodies into orbit.", fx_summary: "GRAIN DLY > REVERB", grain_mix: 0.46, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 14, 80.0, 18.0, SyncDiv::D1_16T, 0.18, 0.16, 0.0, PitchScale::Pentatonic, 0.36, 0.14, 0.80, 0.24, 0.12), build_rack: |b| vec![fx_gdly(b, 0.48, SyncDiv::D1_8T, 72.0, 12.0, 0.54, 0.44, 0.24), fx_reverb(b, 0.52, 0.90, 0.88, 0.26, 0.44)] },
    FullPreset { name: "Sub Warp 808", engine: EngineMode::Stretch, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Bass808, description: "Wide phase-warped bass texture for cinematic transitions.", fx_summary: "FURNACE > SHAPER", grain_mix: 0.70, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 24.0, 0.26, 0.48, -12.0, -0.45, 0.12, -0.34, 0.76), build_rack: |b| vec![fx_furnace(b, 0.56, FurnaceMode::PhaseWarp, FurnaceBand::Full, 0.64, -0.18, 0.24), fx_shaper_slot(b, 0.46, ShaperRate::D1_4, 6, FurnaceBand::Full)] },
    FullPreset { name: "Stellar Pad Drift", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::ChordsKeys, description: "Slowly drifting 24-grain Major cloud wrapped in wide ensemble.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.78, post_mix: 1.0, output_db: -1.0, morph: 0.25, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 24, 210.0, 12.0, SyncDiv::Free, 0.30, 0.26, 0.0, PitchScale::Major, 0.28, 0.24, 0.92, 0.36, 0.14), build_rack: |b| vec![fx_mod(b, 0.48, ModMode::Ensemble, 0.52, 0.74, 0.28, 1.88), fx_reverb(b, 0.56, 0.96, 0.94, 0.22, 0.52)] },
    FullPreset { name: "Dorian Cloud Drift", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::ChordsKeys, description: "Moody Dorian harmonic spray layered with soft shimmer reverb.", fx_summary: "REVERB > DELAY", grain_mix: 0.72, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 18, 150.0, 16.0, SyncDiv::Free, 0.24, 0.22, 0.0, PitchScale::Dorian, 0.38, 0.20, 0.86, 0.30, 0.06), build_rack: |b| vec![fx_reverb(b, 0.52, 0.88, 0.86, 0.32, 0.42), fx_delay(b, 0.38, SyncDiv::D1_4, 0.54, 0.80, 0.46, 0.24, 0.26)] },
    FullPreset { name: "Shattered Snare", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Snares, description: "Instant step-sequenced snare stutter + crush fill.", fx_summary: "SHAPER > DATABEND", grain_mix: 0.20, post_mix: 1.0, output_db: 0.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.14, 0.0, 40.0, 24.0, 0.12, 0.0, 0.0, 0.22, 0.68, 0.10), build_rack: |b| vec![fx_shaper_slot(b, 0.50, ShaperRate::D1_2, 7, FurnaceBand::Full), fx_databend(b, 0.38, paint_grid_diag(), 0.42, 0.30, 0.18, 0.36, 0.32, 0.22, 0.28, 0.0)] },
    FullPreset { name: "Silky Morph Bed", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::VocalsFx, description: "Equal 50/50 Cloud & Quantic blend for dense evolving pads.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.82, post_mix: 1.0, output_db: -1.5, morph: 0.50, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 20, 175.0, 14.0, SyncDiv::Free, 0.26, 0.22, 0.0, PitchScale::Octaves, 0.16, 0.28, 0.90, 0.28, 0.08), build_rack: |b| vec![fx_mod(b, 0.46, ModMode::Chorus, 0.40, 0.68, 0.22, 1.76), fx_reverb(b, 0.54, 0.94, 0.92, 0.28, 0.44)] },
    FullPreset { name: "Kinetic Percussion", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Percussion, description: "Fast rhythmic delay + gate chops pushing grooves forward.", fx_summary: "SHAPER > DELAY", grain_mix: 0.28, post_mix: 1.0, output_db: 0.0, morph: 0.80, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.18, 0.0, 48.0, 26.0, 0.16, 0.0, 0.0, 0.18, 0.84, 0.12), build_rack: |b| vec![fx_shaper_slot(b, 0.48, ShaperRate::D1_2, 5, FurnaceBand::Full), fx_delay(b, 0.42, SyncDiv::D1_16, 0.52, 0.92, 0.28, 0.14, 0.24)] },
    FullPreset { name: "Spectral Embers", engine: EngineMode::Stretch, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::MelodicLeads, description: "Luminous high-frequency spectral tail gently warmed by tape.", fx_summary: "FURNACE > REVERB", grain_mix: 0.80, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 42.0, 0.44, 0.66, 0.0, 0.42, 0.10, 0.36, 0.94), build_rack: |b| vec![fx_furnace(b, 0.36, FurnaceMode::AnalogTape, FurnaceBand::Highs, 0.42, 0.10, 0.0), fx_reverb(b, 0.52, 0.92, 0.90, 0.22, 0.58)] },
    FullPreset { name: "Midnight Sub Wash", engine: EngineMode::Stretch, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::Bass808, description: "Dark low-passed endless sub bed with slow chorus motion.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.76, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 64.0, 0.20, 0.70, -12.0, -0.60, 0.12, -0.52, 0.84), build_rack: |b| vec![fx_mod(b, 0.38, ModMode::Ensemble, 0.34, 0.58, 0.24, 1.50), fx_reverb(b, 0.48, 0.90, 0.88, 0.80, 0.0)] },

    // --- 101-125: NEW MODULAR FX SHOWCASE (+25 full presets) ---
    FullPreset { name: "Prism Spectral Vox", engine: EngineMode::Cloud, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::VocalsFx, description: "40-band spectral colorizer sculpting vocal sheen and air.", fx_summary: "VOCODER > REVERB", grain_mix: 0.36, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 14, 110.0, 14.0, SyncDiv::Free, 0.14, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.62, 0.10, 0.12), build_rack: |b| vec![fx_vocoder(b, 0.62, VocoderParams { carrier: VocoderCarrier::Spectral, order: VocoderOrder::Crisp2x, dist: VocoderDist::Vocal, bands: 40.0, bandwidth: 0.44, unison: 0.55, stereo_width: 0.90, ..Default::default() }), fx_reverb(b, 0.40, 0.76, 0.74, 0.32, 0.32)] },
    FullPreset { name: "Liquid Disperser Bass", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Bass808, description: "32-stage all-pass phase chirp with Over-Top low-end glue.", fx_summary: "RESONATOR > DYNAMICS", grain_mix: 0.12, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Tukey, 8, 90.0, 12.0, SyncDiv::Free, 0.10, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.25, 0.0, 0.0), build_rack: |b| vec![fx_resonator(b, 0.60, ResonatorParams { mode: ResonatorMode::DisperseOnly, disp_freq: 185.0, disp_amt: 0.95, disp_pinch: 0.76, ..Default::default() }), fx_dynamics(b, 0.58, DynamicsParams { mode: DynamicsMode::OverTop, depth: 0.78, time: 0.34, low_gain: 3.0, mid_gain: -0.5, high_gain: 2.0, ..Default::default() })] },
    FullPreset { name: "Choir Whisper Cloud", engine: EngineMode::Stretch, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::VocalsFx, description: "Airy stereo Whisper vocoder draped over a frozen stretch halo.", fx_summary: "VOCODER > REVERB", grain_mix: 0.72, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 36.0, 0.32, 0.65, 0.0, 0.38, 0.10, 0.28, 0.94), build_rack: |b| vec![fx_vocoder(b, 0.65, VocoderParams { carrier: VocoderCarrier::Whisper, order: VocoderOrder::Crisp2x, dist: VocoderDist::Vocal, bands: 32.0, bandwidth: 0.56, release: 0.58, unvoiced: 0.72, stereo_width: 0.96, ..Default::default() }), fx_reverb(b, 0.50, 0.88, 0.86, 0.28, 0.44)] },
    FullPreset { name: "Cyber Robot Talker", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::VocalsFx, description: "16-band stepped Self-Robot vocoder with tight hold and crisp delay.", fx_summary: "VOCODER > DELAY", grain_mix: 0.24, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.16, 0.0, 62.0, 22.0, 0.08, 0.0, 0.0, 0.0, 0.62, 0.12), build_rack: |b| vec![fx_vocoder(b, 0.70, VocoderParams { carrier: VocoderCarrier::SelfRobot, order: VocoderOrder::Sharp3x, dist: VocoderDist::Linear, bands: 16.0, hold: 0.52, release: 0.18, unison: 0.74, ..Default::default() }), fx_delay(b, 0.36, SyncDiv::D1_8, 0.46, 0.82, 0.34, 0.14, 0.40)] },
    FullPreset { name: "SC/MIDI Synth Talk", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::VocalsFx, description: "External sidechain or MIDI carrier vocoder ready for synth chords.", fx_summary: "VOCODER > DYNAMICS", grain_mix: 0.0, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 8, 100.0, 12.0, SyncDiv::Free, 0.10, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.50, 0.0, 0.0), build_rack: |b| vec![fx_vocoder(b, 0.85, VocoderParams { carrier: VocoderCarrier::Spectral, ext_carrier: true, order: VocoderOrder::Crisp2x, dist: VocoderDist::Vocal, bands: 36.0, bandwidth: 0.44, unvoiced: 0.54, stereo_width: 0.88, ..Default::default() }), fx_dynamics(b, 0.48, DynamicsParams { mode: DynamicsMode::OverTop, depth: 0.68, high_gain: 3.0, ..Default::default() })] },
    FullPreset { name: "Crystal Comb Keys", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::ChordsKeys, description: "Tuned Fifth comb resonator + phase shimmer for glassy keys.", fx_summary: "RESONATOR > REVERB", grain_mix: 0.44, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 16, 130.0, 14.0, SyncDiv::Free, 0.18, 0.14, 0.0, PitchScale::Fifths, 0.22, 0.12, 0.78, 0.22, 0.14), build_rack: |b| vec![fx_resonator(b, 0.54, ResonatorParams { mode: ResonatorMode::Hybrid, chord: ResonatorChord::Fifth, note: 52.0, decay: 0.82, damp: 0.28, disp_freq: 620.0, disp_amt: 0.52, disp_pinch: 0.48, spread: 0.82 }), fx_reverb(b, 0.46, 0.86, 0.82, 0.28, 0.40)] },
    FullPreset { name: "Formant Acid Morph", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Bass808, description: "Driven vocal formant filter driven by envelope and 1/8 LFO.", fx_summary: "MORPH FILT > FURNACE", grain_mix: 0.18, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Tukey, 0.14, 0.0, 82.0, 18.0, 0.06, 0.0, 0.0, 0.0, 0.40, 0.0), build_rack: |b| vec![fx_morph(b, 0.68, MorphFilterParams { mode: MorphFilterType::VocalFormant, cutoff: 960.0, morph: 0.35, resonance: 0.76, env_amt: 0.65, lfo_rate: SyncDiv::D1_8, lfo_depth: 0.48, drive: 0.48 }), fx_furnace(b, 0.36, FurnaceMode::DiodeClip, FurnaceBand::Mids, 0.46, 0.08, 0.0)] },
    FullPreset { name: "Over-Top Drum Smash", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::DrumsBus, description: "Punchy 3-band LR4 upward/downward drum bus excitement.", fx_summary: "DYNAMICS > FURNACE", grain_mix: 0.0, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 8, 56.0, 12.0, SyncDiv::Free, 0.08, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.25, 0.0, 0.0), build_rack: |b| vec![fx_dynamics(b, 0.62, DynamicsParams { mode: DynamicsMode::OverTop, depth: 0.85, time: 0.36, upward: 0.88, downward: 0.88, low_gain: 2.2, mid_gain: 0.5, high_gain: 3.0, punch: 0.28 }), fx_furnace(b, 0.28, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.36, 0.06, 0.0)] },
    FullPreset { name: "Barberpole Shift Pad", engine: EngineMode::Stretch, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::ChordsKeys, description: "Linear Hilbert SSB stereo swirl lifting endless pads sideways.", fx_summary: "VOICE/FREQ > REVERB", grain_mix: 0.78, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 48.0, 0.34, 0.76, 0.0, 0.42, 0.08, 0.14, 0.96), build_rack: |b| vec![fx_pitch_freq(b, 0.54, PitchFreqParams { mode: PitchFreqMode::FreqShift, freq_hz: 7.5, stereo_shift: 1.0, drive: 0.18, ..Default::default() }), fx_reverb(b, 0.52, 0.92, 0.90, 0.22, 0.46)] },
    FullPreset { name: "Hard Tune Lead Hook", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::VocalsFx, description: "Chromatic hard-tuned voice + subtle +2st bright formant lift.", fx_summary: "VOICE/FREQ > DELAY", grain_mix: 0.16, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 95.0, 14.0, SyncDiv::Free, 0.12, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.52, 0.0, 0.08), build_rack: |b| vec![fx_pitch_freq(b, 0.68, PitchFreqParams { mode: PitchFreqMode::Quantize, pitch_st: 0.0, formant_st: 2.5, drive: 0.28, ..Default::default() }), fx_delay(b, 0.34, SyncDiv::D1_8, 0.44, 0.78, 0.40, 0.24, 0.55)] },
    FullPreset { name: "Deep Monster Formant", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::VocalsFx, description: "Pitch -7st and vocal formant -8st with warm tube saturation.", fx_summary: "VOICE/FREQ > DYNAMICS", grain_mix: 0.14, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 100.0, 12.0, SyncDiv::Free, 0.10, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.40, 0.0, -0.10), build_rack: |b| vec![fx_pitch_freq(b, 0.72, PitchFreqParams { mode: PitchFreqMode::Transpose, pitch_st: -7.0, formant_st: -8.0, drive: 0.46, ..Default::default() }), fx_dynamics(b, 0.46, DynamicsParams { mode: DynamicsMode::Glue, depth: 0.72, low_gain: 2.0, high_gain: 1.5, ..Default::default() })] },
    FullPreset { name: "Linear Glass Hats", engine: EngineMode::Quantic, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::HiHats, description: "Sharp 3x linear-spaced spectral bands turning hats into chrome.", fx_summary: "VOCODER > DYNAMICS", grain_mix: 0.22, post_mix: 1.0, output_db: -0.5, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Perc, 0.12, 0.0, 28.0, 30.0, 0.08, 0.0, 0.0, 0.18, 0.88, 0.24), build_rack: |b| vec![fx_vocoder(b, 0.56, VocoderParams { carrier: VocoderCarrier::Spectral, order: VocoderOrder::Sharp3x, dist: VocoderDist::Linear, bands: 28.0, bandwidth: 0.22, stereo_width: 0.96, unvoiced: 0.65, ..Default::default() }), fx_dynamics(b, 0.50, DynamicsParams { mode: DynamicsMode::Transient, depth: 0.78, punch: 0.82, high_gain: 2.2, ..Default::default() })] },
    FullPreset { name: "Modal Bell Percussion", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::Percussion, description: "Inharmonic 4-voice modal resonator ringing over crisp transients.", fx_summary: "RESONATOR > GRAIN DLY", grain_mix: 0.24, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 10, 48.0, 18.0, SyncDiv::Free, 0.12, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.72, 0.14, 0.16), build_rack: |b| vec![fx_resonator(b, 0.58, ResonatorParams { mode: ResonatorMode::ModalBank, chord: ResonatorChord::Inharm, note: 60.0, decay: 0.86, spread: 0.90, ..Default::default() }), fx_gdly(b, 0.36, SyncDiv::D1_8, 68.0, 12.0, 0.42, 0.46, 0.25)] },
    FullPreset { name: "Snare Crack Phase", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Snares, description: "Tight all-pass phase laser paired with +85% transient punch.", fx_summary: "RESONATOR > DYNAMICS", grain_mix: 0.0, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 8, 52.0, 12.0, SyncDiv::Free, 0.08, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.32, 0.0, 0.0), build_rack: |b| vec![fx_resonator(b, 0.52, ResonatorParams { mode: ResonatorMode::DisperseOnly, disp_freq: 720.0, disp_amt: 0.74, disp_pinch: 0.62, ..Default::default() }), fx_dynamics(b, 0.56, DynamicsParams { mode: DynamicsMode::Transient, depth: 0.88, punch: 0.86, mid_gain: 1.5, high_gain: 2.0, ..Default::default() })] },
    FullPreset { name: "Dual Peak Stereo Arp", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::MelodicLeads, description: "BPM-synced dual peak stereo resonator chasing melodic arps.", fx_summary: "MORPH FILT > DELAY", grain_mix: 0.36, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 14, 72.0, 18.0, SyncDiv::D1_16, 0.16, 0.14, 0.0, PitchScale::Pentatonic, 0.30, 0.12, 0.80, 0.22, 0.14), build_rack: |b| vec![fx_morph(b, 0.56, MorphFilterParams { mode: MorphFilterType::DualPeak, cutoff: 1380.0, morph: 0.72, resonance: 0.78, lfo_rate: SyncDiv::D1_8, lfo_depth: 0.55, env_amt: 0.32, drive: 0.26 }), fx_delay(b, 0.38, SyncDiv::D1_8T, 0.54, 0.90, 0.34, 0.18, 0.32)] },
    FullPreset { name: "Ring Mod Sci-Fi FX", engine: EngineMode::Quantic, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::VocalsFx, description: "Metallic ring modulator + Hilbert SSB sweep on parked grains.", fx_summary: "VOICE/FREQ > REVERB", grain_mix: 0.58, post_mix: 1.0, output_db: -1.0, morph: 1.0, freeze: false, apply: |p, s| apply_quantic(p, s, GrainEnvPreset::Triangle, 0.28, 0.04, 110.0, 18.0, 0.18, 0.0, 0.0, 0.35, 0.86, 0.12), build_rack: |b| vec![fx_pitch_freq(b, 0.58, PitchFreqParams { mode: PitchFreqMode::Hybrid, pitch_st: 0.0, formant_st: 5.0, freq_hz: 112.0, ring_amt: 0.55, stereo_shift: 0.85, drive: 0.36, ..Default::default() }), fx_reverb(b, 0.48, 0.84, 0.80, 0.28, 0.42)] },
    FullPreset { name: "Notch Comb Pulse", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Percussion, description: "Rhythmic 1/16 comb-notch filter sweep sculpted over drums.", fx_summary: "MORPH FILT > SHAPER", grain_mix: 0.20, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 10, 44.0, 22.0, SyncDiv::Free, 0.10, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.65, 0.12, 0.10), build_rack: |b| vec![fx_morph(b, 0.56, MorphFilterParams { mode: MorphFilterType::CombNotch, cutoff: 760.0, morph: 0.82, resonance: 0.80, lfo_rate: SyncDiv::D1_16, lfo_depth: 0.68, env_amt: 0.24, drive: 0.24 }), fx_shaper_slot(b, 0.42, ShaperRate::D1_2, 5, FurnaceBand::Full)] },
    FullPreset { name: "Velvet Glue Master", engine: EngineMode::Cloud, purpose: PresetPurpose::Init, instrument: PresetInstrument::Utility, description: "Transparent 3-band bus glue with gentle high-end sheen.", fx_summary: "DYNAMICS", grain_mix: 0.0, post_mix: 1.0, output_db: 0.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 10, 100.0, 12.0, SyncDiv::Free, 0.12, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.48, 0.0, 0.0), build_rack: |b| vec![fx_dynamics(b, 0.48, DynamicsParams { mode: DynamicsMode::Glue, depth: 0.65, time: 0.64, downward: 0.62, low_gain: 0.6, mid_gain: 0.0, high_gain: 1.2, punch: 0.10, ..Default::default() })] },
    FullPreset { name: "Frozen Comb Pad", engine: EngineMode::Stretch, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::ChordsKeys, description: "Minor9 comb chord resonating inside a huge frozen stretch cloud.", fx_summary: "RESONATOR > REVERB", grain_mix: 0.76, post_mix: 1.0, output_db: -1.5, morph: 0.0, freeze: false, apply: |p, s| apply_stretch(p, s, true, 60.0, 0.36, 0.78, 0.0, 0.48, 0.08, 0.06, 0.94), build_rack: |b| vec![fx_resonator(b, 0.56, ResonatorParams { mode: ResonatorMode::CombChord, chord: ResonatorChord::Min9, note: 45.0, decay: 0.90, damp: 0.44, spread: 0.92, ..Default::default() }), fx_reverb(b, 0.54, 0.94, 0.92, 0.24, 0.50)] },
    FullPreset { name: "Scooped Spectral Arp", engine: EngineMode::Cloud, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::MelodicLeads, description: "Mid-scooped 32-band spectral vocoder polishing bright melodies.", fx_summary: "VOCODER > DELAY", grain_mix: 0.32, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Pluck, 12, 84.0, 16.0, SyncDiv::Free, 0.14, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.68, 0.18, 0.12), build_rack: |b| vec![fx_vocoder(b, 0.58, VocoderParams { carrier: VocoderCarrier::Spectral, order: VocoderOrder::Crisp2x, dist: VocoderDist::Log, bands: 32.0, band_gains: voc_curve_from_16(&[1.6, 1.5, 1.2, 0.85, 0.45, 0.3, 0.25, 0.25, 0.3, 0.45, 0.75, 1.1, 1.4, 1.6, 1.65, 1.5]), unison: 0.52, stereo_width: 0.86, ..Default::default() }), fx_delay(b, 0.36, SyncDiv::D1_8, 0.50, 0.86, 0.36, 0.16, 0.36)] },
    FullPreset { name: "Morph Vowel Pad", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::ChordsKeys, description: "Slow breathing vowel filter gliding across lush 20-grain chords.", fx_summary: "MORPH FILT > REVERB", grain_mix: 0.72, post_mix: 1.0, output_db: -1.0, morph: 0.25, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Swell, 20, 190.0, 12.0, SyncDiv::Free, 0.28, 0.22, 0.0, PitchScale::Minor, 0.18, 0.20, 0.88, 0.30, 0.08), build_rack: |b| vec![fx_morph(b, 0.58, MorphFilterParams { mode: MorphFilterType::VocalFormant, cutoff: 1080.0, morph: 0.52, resonance: 0.66, lfo_rate: SyncDiv::D1_1, lfo_depth: 0.62, env_amt: 0.18, drive: 0.20 }), fx_reverb(b, 0.52, 0.90, 0.88, 0.28, 0.42)] },
    FullPreset { name: "Robot Choir Hook", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::VocalsFx, description: "Monotone C4 Robot mode ready to track live MIDI melodies.", fx_summary: "VOICE/FREQ > VOCODER", grain_mix: 0.10, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 8, 96.0, 12.0, SyncDiv::Free, 0.10, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.48, 0.0, 0.0), build_rack: |b| vec![fx_pitch_freq(b, 0.72, PitchFreqParams { mode: PitchFreqMode::Robot, pitch_st: 0.0, formant_st: -1.5, drive: 0.38, ..Default::default() }), fx_vocoder(b, 0.48, VocoderParams { carrier: VocoderCarrier::Spectral, bands: 32.0, unison: 0.68, stereo_width: 0.92, ..Default::default() })] },
    FullPreset { name: "Sub Punch Disperser", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Bass808, description: "Low-end phase rounding + upward detail lift for thick 808s.", fx_summary: "RESONATOR > DYNAMICS", grain_mix: 0.0, post_mix: 1.0, output_db: -0.5, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 8, 80.0, 12.0, SyncDiv::Free, 0.08, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.20, 0.0, 0.0), build_rack: |b| vec![fx_resonator(b, 0.48, ResonatorParams { mode: ResonatorMode::DisperseOnly, disp_freq: 110.0, disp_amt: 0.64, disp_pinch: 0.48, ..Default::default() }), fx_dynamics(b, 0.54, DynamicsParams { mode: DynamicsMode::OverTop, depth: 0.72, low_gain: 3.5, mid_gain: 0.5, high_gain: 1.2, punch: 0.45, ..Default::default() })] },
    FullPreset { name: "Detuned Oct Shimmer", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::MelodicLeads, description: "+12st airy pitch voice softened by wide spectral unison.", fx_summary: "VOICE/FREQ > REVERB", grain_mix: 0.42, post_mix: 1.0, output_db: -1.0, morph: 0.15, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Hann, 14, 130.0, 14.0, SyncDiv::Free, 0.20, 0.16, 0.0, PitchScale::Octaves, 0.20, 0.18, 0.84, 0.26, 0.10), build_rack: |b| vec![fx_pitch_freq(b, 0.52, PitchFreqParams { mode: PitchFreqMode::Hybrid, pitch_st: 12.0, formant_st: 4.5, freq_hz: 5.5, stereo_shift: 0.90, drive: 0.16, ..Default::default() }), fx_reverb(b, 0.54, 0.92, 0.90, 0.22, 0.54)] },
    FullPreset { name: "Hyper Air Lift", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::HiHats, description: "Brings out delicate cymbal shimmer with gated upward dynamics.", fx_summary: "DYNAMICS > MOD/SPACE", grain_mix: 0.22, post_mix: 1.0, output_db: -1.0, morph: 0.0, freeze: false, apply: |p, s| apply_cloud(p, s, GrainEnvPreset::Perc, 12, 42.0, 20.0, SyncDiv::Free, 0.10, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.82, 0.10, 0.28), build_rack: |b| vec![fx_dynamics(b, 0.58, DynamicsParams { mode: DynamicsMode::OverTop, depth: 0.76, time: 0.60, upward: 0.94, downward: 0.52, low_gain: -2.0, mid_gain: 0.0, high_gain: 4.5, punch: 0.18 }), fx_mod(b, 0.36, ModMode::Ensemble, 0.68, 0.44, 0.14, 1.88)] },
    // --- 126-140: 3-WAY MORPH & INDEPENDENT DUAL-ENVELOPE HYBRIDS ---
    FullPreset { name: "Trinity Ambient Wash", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::ChordsKeys, description: "Equal 33/34/33 Cloud + Quantic + Stretch blend with independent envelopes.", fx_summary: "REVERB > MOD/SPACE", grain_mix: 0.78, post_mix: 1.0, output_db: -1.0, morph: 0.67, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Swell, 24, 18.0, 210.0, SyncDiv::Free, 0.22, 0.24, 0.0, PitchScale::Fifths, 0.12, 0.18, 0.88, 0.22, 0.08); apply_quantic(p, s, GrainEnvPreset::Triangle, 0.30, 0.05, 130.0, 22.0, 0.12, 0.0, 0.02, 0.15, 0.78, 0.12); apply_stretch(p, s, true, 32.0, 0.28, 0.62, 0.0, 0.30, 0.08, 0.14, 0.96); set_morph3(p, s, 0.33, 0.33); set_engine_gains(p, s, 0.0, -1.5, -2.0); }, build_rack: |b| vec![fx_reverb(b, 0.52, 0.92, 0.88, 0.28, 0.44), fx_mod(b, 0.30, ModMode::Ensemble, 0.52, 0.40, 0.12, 1.82)] },
    FullPreset { name: "Cloud + Stretch Halo", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::ChordsKeys, description: "50/0/50 Pluck cloud over a silky spectral shimmer bed (Quantic off).", fx_summary: "REVERB", grain_mix: 0.72, post_mix: 1.0, output_db: -1.0, morph: 0.5, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Pluck, 18, 16.0, 95.0, SyncDiv::Free, 0.14, 0.16, 12.0, PitchScale::Octaves, 0.0, 0.10, 0.86, 0.20, 0.22); apply_stretch(p, s, true, 48.0, 0.32, 0.70, 0.0, 0.45, 0.10, 0.16, 0.96); set_morph3(p, s, 0.50, 0.50); set_engine_gains(p, s, -1.5, 0.0, -1.0); }, build_rack: |b| vec![fx_reverb(b, 0.48, 0.90, 0.86, 0.22, 0.48)] },
    FullPreset { name: "Quantic + Stretch Ghost", engine: EngineMode::Quantic, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::VocalsFx, description: "0/55/45 parked vocal grains fused with spectral formant wash.", fx_summary: "VOCODER > REVERB", grain_mix: 0.76, post_mix: 1.0, output_db: -1.0, morph: 1.0, freeze: false, apply: |p, s| { apply_quantic(p, s, GrainEnvPreset::Perc, 0.26, 0.0, 88.0, 24.0, 0.08, 0.0, 0.0, 0.20, 0.76, 0.18); apply_stretch(p, s, true, 64.0, 0.26, 0.78, 0.0, 0.28, 0.12, 0.10, 0.94); set_morph3(p, s, 0.0, 0.45); set_engine_gains(p, s, 0.0, 0.0, -1.5); }, build_rack: |b| vec![fx_vocoder(b, 0.34, VocoderParams { carrier: VocoderCarrier::Whisper, bands: 28.0, stereo_width: 0.94, ..Default::default() }), fx_reverb(b, 0.44, 0.88, 0.84, 0.28, 0.40)] },
    FullPreset { name: "Dual Env Pluck Cloud", engine: EngineMode::Cloud, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::MelodicLeads, description: "Crisp Perc Cloud grains paired with soft Hann Quantic tail (60/40/0).", fx_summary: "DELAY", grain_mix: 0.56, post_mix: 1.0, output_db: -0.5, morph: 0.4, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Perc, 16, 18.0, 48.0, SyncDiv::D1_16, 0.08, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.70, 0.12, 0.16); apply_quantic(p, s, GrainEnvPreset::Hann, 0.18, 0.08, 165.0, 14.0, 0.14, 12.0, 0.0, 0.25, 0.84, 0.20); set_morph3(p, s, 0.60, 0.0); set_engine_gains(p, s, 0.0, -2.5, 0.0); }, build_rack: |b| vec![fx_delay(b, 0.38, SyncDiv::D1_8, 0.48, 0.85, 0.36, 0.18, 0.42)] },
    FullPreset { name: "Sub Stretch 808 Bed", engine: EngineMode::Cloud, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Bass808, description: "Tight Cloud sub layer fused with dark -12st Stretch room weight.", fx_summary: "DYNAMICS > FURNACE", grain_mix: 0.46, post_mix: 1.0, output_db: -0.5, morph: 0.3, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Tukey, 8, 12.0, 82.0, SyncDiv::Free, 0.06, 0.04, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.20, 0.0, -0.30); apply_stretch(p, s, true, 16.0, 0.20, 0.38, -12.0, -0.45, 0.14, -0.42, 0.45); set_morph3(p, s, 0.70, 0.30); set_engine_gains(p, s, 0.0, 0.0, -3.5); }, build_rack: |b| vec![fx_dynamics(b, 0.56, DynamicsParams { mode: DynamicsMode::OverTop, depth: 0.72, low_gain: 3.0, mid_gain: -0.5, high_gain: 1.0, ..Default::default() }), fx_furnace(b, 0.28, FurnaceMode::WarmTube, FurnaceBand::Lows, 0.40, 0.04, 0.0)] },
    FullPreset { name: "Liquid Tri-Morph Keys", engine: EngineMode::Cloud, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::ChordsKeys, description: "Lush 45/25/30 hybrid blending glassy keys into wide spectral air.", fx_summary: "MOD/SPACE > REVERB", grain_mix: 0.68, post_mix: 1.0, output_db: -1.0, morph: 0.55, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Hann, 20, 14.0, 140.0, SyncDiv::Free, 0.18, 0.16, 0.0, PitchScale::Major, 0.14, 0.12, 0.80, 0.18, 0.10); apply_quantic(p, s, GrainEnvPreset::Swell, 0.24, 0.04, 180.0, 16.0, 0.10, 0.0, 0.0, 0.10, 0.84, 0.08); apply_stretch(p, s, true, 24.0, 0.30, 0.55, 0.0, 0.22, 0.08, 0.12, 0.92); set_morph3(p, s, 0.45, 0.30); set_engine_gains(p, s, 0.0, -1.0, -2.0); }, build_rack: |b| vec![fx_mod(b, 0.34, ModMode::Chorus, 0.44, 0.38, 0.10, 1.72), fx_reverb(b, 0.46, 0.88, 0.84, 0.28, 0.40)] },
    FullPreset { name: "Cyber Grain Percussion", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::Percussion, description: "Staccato Perc Cloud hits + jittered Quantic metallic echoes.", fx_summary: "MORPH FILT > GRAIN DLY", grain_mix: 0.52, post_mix: 1.0, output_db: -0.5, morph: 0.5, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Perc, 12, 22.0, 34.0, SyncDiv::D1_16, 0.06, 0.12, 0.0, PitchScale::Octaves, 0.0, 0.24, 0.72, 0.14, 0.22); apply_quantic(p, s, GrainEnvPreset::Pluck, 0.14, 0.20, 56.0, 26.0, 0.16, 7.0, 0.06, 0.55, 0.82, 0.18); apply_stretch(p, s, true, 8.0, 0.22, 0.42, 0.0, 0.12, 0.20, 0.26, 0.90); set_morph3(p, s, 0.35, 0.20); set_engine_gains(p, s, 0.0, -1.0, -4.0); }, build_rack: |b| vec![fx_morph(b, 0.42, MorphFilterParams { mode: MorphFilterType::CombNotch, cutoff: 1400.0, morph: 0.66, resonance: 0.74, lfo_rate: SyncDiv::D1_8, lfo_depth: 0.52, ..Default::default() }), fx_gdly(b, 0.36, SyncDiv::D1_8T, 52.0, 0.0, 0.42, 0.48, 0.32)] },
    FullPreset { name: "Velvet Snare Tail", engine: EngineMode::Stretch, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::Snares, description: "40/0/60 crisp snare transient bloom dissolving into wide red haze.", fx_summary: "DYNAMICS > REVERB", grain_mix: 0.44, post_mix: 1.0, output_db: -0.5, morph: 0.6, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Perc, 10, 16.0, 42.0, SyncDiv::Free, 0.06, 0.08, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.58, 0.08, 0.14); apply_stretch(p, s, true, 28.0, 0.18, 0.66, 0.0, 0.18, 0.16, 0.24, 0.96); set_morph3(p, s, 0.40, 0.60); set_engine_gains(p, s, 0.0, 0.0, -2.5); }, build_rack: |b| vec![fx_dynamics(b, 0.44, DynamicsParams { mode: DynamicsMode::Transient, depth: 0.70, punch: 0.62, high_gain: 1.8, ..Default::default() }), fx_reverb(b, 0.42, 0.86, 0.78, 0.32, 0.46)] },
    FullPreset { name: "Chrome Hat Shimmer", engine: EngineMode::Cloud, purpose: PresetPurpose::TextureGrain, instrument: PresetInstrument::HiHats, description: "25/45/30 high-frequency sparkle across all 3 engines.", fx_summary: "GRAIN DLY", grain_mix: 0.48, post_mix: 1.0, output_db: -1.0, morph: 0.75, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Perc, 16, 28.0, 22.0, SyncDiv::D1_32, 0.06, 0.14, 12.0, PitchScale::Octaves, 0.0, 0.20, 0.88, 0.16, 0.38); apply_quantic(p, s, GrainEnvPreset::Pluck, 0.12, 0.12, 36.0, 32.0, 0.12, 0.0, 0.04, 0.32, 0.92, 0.32); apply_stretch(p, s, true, 14.0, 0.20, 0.50, 12.0, 0.35, 0.24, 0.44, 0.98); set_morph3(p, s, 0.25, 0.30); set_engine_gains(p, s, -1.5, -1.0, -4.5); }, build_rack: |b| vec![fx_gdly(b, 0.40, SyncDiv::D1_16, 40.0, 12.0, 0.44, 0.52, 0.28)] },
    FullPreset { name: "Eternal Drone Organ", engine: EngineMode::Stretch, purpose: PresetPurpose::SpectralFreeze, instrument: PresetInstrument::ChordsKeys, description: "20/20/60 cathedral stretch wash anchored by subtle tonal grains.", fx_summary: "RESONATOR > REVERB", grain_mix: 0.88, post_mix: 1.0, output_db: -1.5, morph: 0.8, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Swell, 20, 12.0, 260.0, SyncDiv::Free, 0.28, 0.18, 0.0, PitchScale::Octaves, 0.0, 0.25, 0.82, 0.28, 0.0); apply_quantic(p, s, GrainEnvPreset::Tukey, 0.28, 0.0, 220.0, 12.0, 0.06, -12.0, 0.0, 0.0, 0.60, -0.22); apply_stretch(p, s, true, 88.0, 0.28, 0.82, 0.0, 0.50, 0.06, 0.10, 0.98); set_morph3(p, s, 0.20, 0.60); set_engine_gains(p, s, -1.5, -2.0, -1.0); }, build_rack: |b| vec![fx_resonator(b, 0.38, ResonatorParams { mode: ResonatorMode::CombChord, chord: ResonatorChord::Sus4, note: 48.0, decay: 0.84, damp: 0.40, spread: 0.90, ..Default::default() }), fx_reverb(b, 0.56, 0.96, 0.94, 0.20, 0.48)] },
    FullPreset { name: "Glass Choir Morph", engine: EngineMode::Cloud, purpose: PresetPurpose::PitchShimmer, instrument: PresetInstrument::VocalsFx, description: "40/30/30 angelic vocal prism with Reverse Quantic micro-swells.", fx_summary: "VOICE/FREQ > REVERB", grain_mix: 0.64, post_mix: 1.0, output_db: -1.0, morph: 0.6, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Hann, 18, 16.0, 150.0, SyncDiv::Free, 0.20, 0.18, 0.0, PitchScale::Fifths, 0.18, 0.10, 0.86, 0.22, 0.18); apply_quantic(p, s, GrainEnvPreset::Swell, 0.24, 0.04, 140.0, 16.0, 0.10, 12.0, 0.0, 0.85, 0.90, 0.24); apply_stretch(p, s, true, 36.0, 0.26, 0.64, 0.0, 0.44, 0.10, 0.22, 0.96); set_morph3(p, s, 0.40, 0.30); set_engine_gains(p, s, 0.0, -2.0, -2.0); }, build_rack: |b| vec![fx_pitch_freq(b, 0.40, PitchFreqParams { mode: PitchFreqMode::Transpose, pitch_st: 0.0, formant_st: 2.5, drive: 0.14, ..Default::default() }), fx_reverb(b, 0.50, 0.92, 0.90, 0.24, 0.46)] },
    FullPreset { name: "Tape Glitch Collage", engine: EngineMode::Quantic, purpose: PresetPurpose::DistortionLoFi, instrument: PresetInstrument::Utility, description: "Warm lo-fi 30/50/20 splice blending crushed grains with soft wash.", fx_summary: "DATABEND > FURNACE", grain_mix: 0.58, post_mix: 1.0, output_db: -0.5, morph: 0.7, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Tukey, 14, 16.0, 92.0, SyncDiv::Free, 0.16, 0.24, 0.0, PitchScale::Octaves, 0.0, 0.32, 0.72, 0.18, -0.18); apply_quantic(p, s, GrainEnvPreset::Perc, 0.32, -0.14, 72.0, 20.0, 0.22, 0.0, 0.04, 0.42, 0.78, -0.12); apply_stretch(p, s, true, 18.0, 0.30, 0.52, 0.0, -0.18, 0.12, -0.16, 0.80); set_morph3(p, s, 0.30, 0.20); set_engine_gains(p, s, -1.0, 0.0, -3.0); }, build_rack: |b| vec![fx_databend(b, 0.44, DatabendParams::default().paint_grid, 0.36, 0.42, 0.16, 0.22, 0.18, 0.16, 0.12, 0.0), fx_furnace(b, 0.36, FurnaceMode::AnalogTape, FurnaceBand::Full, 0.44, 0.08, 0.0)] },
    FullPreset { name: "Cinematic Swell Trio", engine: EngineMode::Stretch, purpose: PresetPurpose::AmbientPads, instrument: PresetInstrument::MelodicLeads, description: "Expansive 25/25/50 orchestral rise with calibrated engine levels.", fx_summary: "MORPH FILT > REVERB", grain_mix: 0.82, post_mix: 1.0, output_db: -1.5, morph: 0.75, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Swell, 28, 16.0, 240.0, SyncDiv::Free, 0.28, 0.24, 0.0, PitchScale::Minor, 0.14, 0.35, 0.90, 0.28, 0.06); apply_quantic(p, s, GrainEnvPreset::Swell, 0.32, 0.03, 210.0, 14.0, 0.12, 0.0, 0.0, 0.40, 0.88, 0.10); apply_stretch(p, s, true, 54.0, 0.32, 0.74, 0.0, 0.36, 0.06, 0.14, 0.98); set_morph3(p, s, 0.25, 0.50); set_engine_gains(p, s, -1.0, -1.5, -1.5); }, build_rack: |b| vec![fx_morph(b, 0.46, MorphFilterParams { mode: MorphFilterType::LpBpHp, cutoff: 1200.0, morph: 0.28, resonance: 0.45, lfo_rate: SyncDiv::D1_1, lfo_depth: 0.48, ..Default::default() }), fx_reverb(b, 0.58, 0.94, 0.92, 0.24, 0.52)] },
    FullPreset { name: "Zero-Latency Stutter", engine: EngineMode::Quantic, purpose: PresetPurpose::RhythmicGlitch, instrument: PresetInstrument::DrumsBus, description: "Tight synced Cloud + parked Quantic chops for live drum fills (50/50/0).", fx_summary: "SHAPER", grain_mix: 0.48, post_mix: 1.0, output_db: 0.0, morph: 0.5, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Perc, 12, 24.0, 40.0, SyncDiv::D1_16, 0.04, 0.06, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.62, 0.08, 0.10); apply_quantic(p, s, GrainEnvPreset::Perc, 0.10, 0.0, 32.0, 30.0, 0.04, 0.0, 0.0, 0.15, 0.66, 0.12); set_morph3(p, s, 0.50, 0.0); set_engine_gains(p, s, 0.0, -1.0, 0.0); }, build_rack: |b| vec![fx_shaper_slot(b, 0.48, ShaperRate::D1_2, 2, FurnaceBand::Full)] },
    FullPreset { name: "Prism Morph Init", engine: EngineMode::Cloud, purpose: PresetPurpose::Init, instrument: PresetInstrument::Utility, description: "Balanced 33/34/33 clean starting point for exploring the Morph Triangle.", fx_summary: "NONE", grain_mix: 0.50, post_mix: 1.0, output_db: 0.0, morph: 0.67, freeze: false, apply: |p, s| { apply_cloud(p, s, GrainEnvPreset::Hann, 16, 14.0, 110.0, SyncDiv::Free, 0.15, 0.10, 0.0, PitchScale::Octaves, 0.0, 0.0, 0.55, 0.10, 0.0); apply_quantic(p, s, GrainEnvPreset::Hann, 0.22, 0.0, 95.0, 20.0, 0.08, 0.0, 0.0, 0.0, 0.60, 0.0); apply_stretch(p, s, true, 16.0, 0.22, 0.36, 0.0, 0.10, 0.08, 0.06, 0.90); set_morph3(p, s, 0.33, 0.33); set_engine_gains(p, s, 0.0, -1.0, -2.0); }, build_rack: no_fx },
];

pub fn apply_full_preset(
    idx: usize,
    params: &OfvGrainParams,
    rack_bridge: &RackBridge,
    setter: &ParamSetter,
) {
    let safe_idx = idx.min(ALL_PRESETS.len().saturating_sub(1));
    let preset = &ALL_PRESETS[safe_idx];

    set_e(setter, &params.engine, preset.engine);
    if preset.engine == EngineMode::Stretch {
        set_f(setter, &params.engine_morph, 1.0);
        set_f(setter, &params.engine_morph_b, 0.0);
    } else {
        set_f(setter, &params.engine_morph, preset.morph);
        set_f(setter, &params.engine_morph_b, 1.0);
    }
    set_b(setter, &params.freeze, preset.engine == EngineMode::Cloud && preset.freeze);
    set_b(setter, &params.quantic_freeze, preset.engine == EngineMode::Quantic && preset.freeze);
    set_b(setter, &params.stretch_freeze, preset.engine == EngineMode::Stretch && preset.freeze);
    set_f(setter, &params.grain_mix, preset.grain_mix);
    set_f(setter, &params.post_mix, preset.post_mix);
    set_f(setter, &params.output_db, preset.output_db);
    set_engine_gains(params, setter, 0.0, 0.0, 0.0);

    (preset.apply)(params, setter);

    let new_slots = (preset.build_rack)(rack_bridge);
    rack_bridge.replace_all(new_slots);
    sync_rack_to_host_params(rack_bridge, params, setter);
    if let Ok(mut j) = params.fx_rack_json.lock() {
        *j = rack_bridge.serialize_json();
    }
    params.set_preset_index_for(preset.engine, safe_idx);
    if let Ok(mut n) = params.active_preset_name.lock() {
        *n = preset.name.to_string();
    }
}

pub fn capture_full_snapshot(
    params: &OfvGrainParams,
    rack_bridge: &RackBridge,
    mod_bridge: &ModMatrixBridge,
) -> FullPluginSnapshot {
    FullPluginSnapshot {
        engine: params.engine.value(),
        engine_morph: params.engine_morph.value(),
        engine_morph_b: params.engine_morph_b.value(),
        freeze: params.freeze.value(),
        quantic_freeze: params.quantic_freeze.value(),
        stretch_freeze: params.stretch_freeze.value(),
        grain_mix: params.grain_mix.value(),
        post_mix: params.post_mix.value(),
        output_db: params.output_db.value(),
        master_bypass: params.master_bypass.value(),
        fx_rack_bypass: params.fx_rack_bypass.value(),
        soft_clip: params.soft_clip.value(),
        oversampling: params.oversampling.value(),
        macros: [
            params.macro_1.value(),
            params.macro_2.value(),
            params.macro_3.value(),
            params.macro_4.value(),
        ],
        mod_routes: mod_bridge.snapshot_routes(),

        grain_env_preset: params.grain_env_preset.value(),
        grain_env_attack: params.grain_env_attack.value(),
        grain_env_hold: params.grain_env_hold.value(),
        grain_env_curve: params.grain_env_curve.value(),

        quantic_env_preset: params.quantic_env_preset.value(),
        quantic_env_attack: params.quantic_env_attack.value(),
        quantic_env_hold: params.quantic_env_hold.value(),
        quantic_env_curve: params.quantic_env_curve.value(),

        cloud_gain_db: params.cloud_gain_db.value(),
        quantic_gain_db: params.quantic_gain_db.value(),
        stretch_gain_db: params.stretch_gain_db.value(),

        cloud_max_grains: params.cloud_max_grains.value(),
        cloud_size_ms: params.cloud_size_ms.value(),
        cloud_sync: params.cloud_sync.value(),
        cloud_density: params.cloud_density.value(),
        cloud_position: params.cloud_position.value(),
        cloud_spray: params.cloud_spray.value(),
        cloud_pitch: params.cloud_pitch.value(),
        cloud_scale: params.cloud_scale.value(),
        cloud_pitch_spray: params.cloud_pitch_spray.value(),
        cloud_reverse: params.cloud_reverse.value(),
        cloud_spread: params.cloud_spread.value(),
        cloud_feedback: params.cloud_feedback.value(),
        cloud_tone: params.cloud_tone.value(),

        quantic_playhead: params.quantic_playhead.value(),
        quantic_speed: params.quantic_speed.value(),
        quantic_size_ms: params.quantic_size_ms.value(),
        quantic_density: params.quantic_density.value(),
        quantic_jitter: params.quantic_jitter.value(),
        quantic_pitch: params.quantic_pitch.value(),
        quantic_pitch_jitter: params.quantic_pitch_jitter.value(),
        quantic_reverse: params.quantic_reverse.value(),
        quantic_spread: params.quantic_spread.value(),
        quantic_tone: params.quantic_tone.value(),

        stretch_capture: params.stretch_capture.value(),
        stretch_buf_len: params.stretch_buf_len.value(),
        stretch_start: params.stretch_start.value(),
        stretch_end: params.stretch_end.value(),
        stretch_factor: params.stretch_factor.value(),
        stretch_position: params.stretch_position.value(),
        stretch_blur: params.stretch_blur.value(),
        stretch_shift: params.stretch_shift.value(),
        stretch_shimmer: params.stretch_shimmer.value(),
        stretch_gate: params.stretch_gate.value(),
        stretch_tilt: params.stretch_tilt.value(),
        stretch_width: params.stretch_width.value(),

        fx_slots: rack_bridge.snapshot_ui_slots(),
    }
}

pub fn apply_full_snapshot(
    name: &str,
    snap: &FullPluginSnapshot,
    params: &OfvGrainParams,
    rack_bridge: &RackBridge,
    mod_bridge: &ModMatrixBridge,
    setter: &ParamSetter,
) {
    set_e(setter, &params.engine, snap.engine);
    set_f(setter, &params.engine_morph, snap.engine_morph);
    set_f(setter, &params.engine_morph_b, snap.engine_morph_b);
    set_b(setter, &params.freeze, snap.freeze);
    set_b(setter, &params.quantic_freeze, snap.quantic_freeze);
    set_b(setter, &params.stretch_freeze, snap.stretch_freeze);
    set_f(setter, &params.grain_mix, snap.grain_mix);
    set_f(setter, &params.post_mix, snap.post_mix);
    set_f(setter, &params.output_db, snap.output_db);
    set_b(setter, &params.master_bypass, snap.master_bypass);
    set_b(setter, &params.fx_rack_bypass, snap.fx_rack_bypass);
    set_f(setter, &params.soft_clip, snap.soft_clip);
    set_e(setter, &params.oversampling, snap.oversampling);
    set_f(setter, &params.macro_1, snap.macros[0]);
    set_f(setter, &params.macro_2, snap.macros[1]);
    set_f(setter, &params.macro_3, snap.macros[2]);
    set_f(setter, &params.macro_4, snap.macros[3]);

    set_e(setter, &params.grain_env_preset, snap.grain_env_preset);
    set_f(setter, &params.grain_env_attack, snap.grain_env_attack);
    set_f(setter, &params.grain_env_hold, snap.grain_env_hold);
    set_f(setter, &params.grain_env_curve, snap.grain_env_curve);

    set_e(setter, &params.quantic_env_preset, snap.quantic_env_preset);
    set_f(setter, &params.quantic_env_attack, snap.quantic_env_attack);
    set_f(setter, &params.quantic_env_hold, snap.quantic_env_hold);
    set_f(setter, &params.quantic_env_curve, snap.quantic_env_curve);

    set_f(setter, &params.cloud_gain_db, snap.cloud_gain_db);
    set_f(setter, &params.quantic_gain_db, snap.quantic_gain_db);
    set_f(setter, &params.stretch_gain_db, snap.stretch_gain_db);

    set_i(setter, &params.cloud_max_grains, snap.cloud_max_grains);
    set_f(setter, &params.cloud_size_ms, snap.cloud_size_ms);
    set_e(setter, &params.cloud_sync, snap.cloud_sync);
    set_f(setter, &params.cloud_density, snap.cloud_density);
    set_f(setter, &params.cloud_position, snap.cloud_position);
    set_f(setter, &params.cloud_spray, snap.cloud_spray);
    set_f(setter, &params.cloud_pitch, snap.cloud_pitch);
    set_e(setter, &params.cloud_scale, snap.cloud_scale);
    set_f(setter, &params.cloud_pitch_spray, snap.cloud_pitch_spray);
    set_f(setter, &params.cloud_reverse, snap.cloud_reverse);
    set_f(setter, &params.cloud_spread, snap.cloud_spread);
    set_f(setter, &params.cloud_feedback, snap.cloud_feedback);
    set_f(setter, &params.cloud_tone, snap.cloud_tone);

    set_f(setter, &params.quantic_playhead, snap.quantic_playhead);
    set_f(setter, &params.quantic_speed, snap.quantic_speed);
    set_f(setter, &params.quantic_size_ms, snap.quantic_size_ms);
    set_f(setter, &params.quantic_density, snap.quantic_density);
    set_f(setter, &params.quantic_jitter, snap.quantic_jitter);
    set_f(setter, &params.quantic_pitch, snap.quantic_pitch);
    set_f(setter, &params.quantic_pitch_jitter, snap.quantic_pitch_jitter);
    set_f(setter, &params.quantic_reverse, snap.quantic_reverse);
    set_f(setter, &params.quantic_spread, snap.quantic_spread);
    set_f(setter, &params.quantic_tone, snap.quantic_tone);

    set_b(setter, &params.stretch_capture, snap.stretch_capture);
    set_e(setter, &params.stretch_buf_len, snap.stretch_buf_len);
    set_f(setter, &params.stretch_start, snap.stretch_start);
    set_f(setter, &params.stretch_end, snap.stretch_end);
    set_f(setter, &params.stretch_factor, snap.stretch_factor);
    set_f(setter, &params.stretch_position, snap.stretch_position);
    set_f(setter, &params.stretch_blur, snap.stretch_blur);
    set_f(setter, &params.stretch_shift, snap.stretch_shift);
    set_f(setter, &params.stretch_shimmer, snap.stretch_shimmer);
    set_f(setter, &params.stretch_gate, snap.stretch_gate);
    set_f(setter, &params.stretch_tilt, snap.stretch_tilt);
    set_f(setter, &params.stretch_width, snap.stretch_width);

    rack_bridge.replace_all(snap.fx_slots.clone());
    sync_rack_to_host_params(rack_bridge, params, setter);
    if let Ok(mut j) = params.fx_rack_json.lock() {
        *j = rack_bridge.serialize_json();
    }
    mod_bridge.replace_all(snap.mod_routes.clone());
    if let Ok(mut mj) = params.mod_matrix_json.lock() {
        *mj = mod_bridge.serialize_json();
    }
    if let Ok(mut n) = params.active_preset_name.lock() {
        *n = name.to_string();
    }
}
