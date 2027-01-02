use crate::dsp::databend::{DatabendFx, DatabendParams};
use crate::dsp::eq5::{Eq5Fx, Eq5Params};
use crate::dsp::fx_extra::{
    DynamicsFx, DynamicsParams, MorphFilterFx, MorphFilterParams, PitchFreqFx, PitchFreqParams,
    ResonatorFx, ResonatorParams, VocoderFx, VocoderParams,
};
use crate::dsp::midi::MidiState;
use crate::dsp::mod_matrix::{
    eval_target_offset_arr, ModRoute, ModTarget, GLOBAL_MOD_COUNT, MAX_MOD_ROUTES,
};
use crate::dsp::post::{
    DelayFx, DelayParams, FurnaceFx, FurnaceParams, GrainDelayFx, GrainDelayParams, ModSpaceFx,
    ModSpaceParams, ReverbFx, ReverbParams, ShaperFx, ShaperParams,
};
use crate::params::{OfvGrainParams, OversamplingMode};
use crate::telemetry::UiTelemetry;
use atomic_float::AtomicF32;
use nih_plug::prelude::ParamSetter;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FxKind {
    Databend,
    Furnace,
    Shaper,
    Reverb,
    Delay,
    GrainDelay,
    ModSpace,
    Resonator,
    MorphFilter,
    Vocoder,
    Dynamics,
    PitchFreq,
}

impl FxKind {
    pub const ALL: [FxKind; 12] = [
        FxKind::Databend,
        FxKind::Furnace,
        FxKind::Shaper,
        FxKind::Reverb,
        FxKind::Delay,
        FxKind::GrainDelay,
        FxKind::ModSpace,
        FxKind::Resonator,
        FxKind::MorphFilter,
        FxKind::Vocoder,
        FxKind::Dynamics,
        FxKind::PitchFreq,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            FxKind::Databend => "DATABEND",
            FxKind::Furnace => "FURNACE",
            FxKind::Shaper => "GLITCHER",
            FxKind::Reverb => "REVERB",
            FxKind::Delay => "DELAY",
            FxKind::GrainDelay => "GRAIN DLY",
            FxKind::ModSpace => "SPACER",
            FxKind::Resonator => "RESONATOR",
            FxKind::MorphFilter => "MORPH",
            FxKind::Vocoder => "VOCODER",
            FxKind::Dynamics => "DYNAMICS",
            FxKind::PitchFreq => "SHIFTER",
        }
    }

    pub fn description(self, es: bool) -> &'static str {
        match (self, es) {
            (FxKind::Databend, false) => "Spectral paint matrix, telecom codec grit, bitcrush & dropout glitches",
            (FxKind::Databend, true) => "Matriz de pintura espectral, coloración telecom, bitcrush y fallos digitales",
            (FxKind::Furnace, false) => "14 distortion & waveshaping topologies plus sine/noise Erosion modulation",
            (FxKind::Furnace, true) => "14 topologías de distorsión y saturación más modulación Erosion (seno/ruido)",
            (FxKind::Shaper, false) => "Time-warp, half-time, volume gate & 16-step rhythmic glitch sequencer",
            (FxKind::Shaper, true) => "Manipulación temporal, half-time, puerta de volumen y secuenciador glitch",
            (FxKind::Reverb, false) => "8-line feedback delay network reverb with damping, modulation & shimmer",
            (FxKind::Reverb, true) => "Reverb de red de retardo de 8 líneas con amortiguación, modulación y brillo",
            (FxKind::Delay, false) => "Synced or free Hz stereo tape & ping-pong delay with wow and ducking",
            (FxKind::Delay, true) => "Delay estéreo tape y ping-pong en tempo o Hz con wow y ducking",
            (FxKind::GrainDelay, false) => "Pitch-shifted granular echo cloud with scatter, reverse & stereo spread",
            (FxKind::GrainDelay, true) => "Nube de ecos granulares con tono, dispersión, reversa y amplitud estéreo",
            (FxKind::ModSpace, false) => "Stereo chorus, ensemble, flanger, phaser & wide spatial modulation",
            (FxKind::ModSpace, true) => "Chorus estéreo, ensemble, flanger, phaser y modulación espacial amplia",
            (FxKind::Resonator, false) => "4-voice tuned comb/modal resonator with 32-stage phase disperser",
            (FxKind::Resonator, true) => "Resonador comb/modal afinado de 4 voces con dispersor de fase de 32 etapas",
            (FxKind::MorphFilter, false) => "5-topology morphing stereo filter with drive, envelope & tempo LFO",
            (FxKind::MorphFilter, true) => "Filtro estéreo morphing de 5 topologías con saturación, envolvente y LFO",
            (FxKind::Vocoder, false) => "40-band spectral vocoder with internal, whisper, robot & sidechain modes",
            (FxKind::Vocoder, true) => "Vocoder espectral de 40 bandas con modos interno, susurro, robot y sidechain",
            (FxKind::Dynamics, false) => "3-band upward/downward hyper-compressor, Opto leveler & transient shaper",
            (FxKind::Dynamics, true) => "Compresor multibanda ascendente/descendente, Opto y moldeador de transientes",
            (FxKind::PitchFreq, false) => "Pitch, formant, hard-tune, robot, Hilbert frequency shifter & ring mod",
            (FxKind::PitchFreq, true) => "Tono, formantes, afinación dura, robot, shifter de frecuencia y ring mod",
        }
    }

    pub fn default_mix(self) -> f32 {
        // Every FX card starts at 100% wet so newly added effects are immediately unmistakable.
        1.0
    }

    pub fn accent_rgb(self) -> [f32; 3] {
        match self {
            FxKind::Databend => [92.0, 206.0, 178.0],
            FxKind::Furnace => [244.0, 132.0, 74.0],
            FxKind::Shaper => [124.0, 168.0, 248.0],
            FxKind::Reverb => [146.0, 126.0, 246.0],
            FxKind::Delay => [86.0, 196.0, 232.0],
            FxKind::GrainDelay => [226.0, 118.0, 196.0],
            FxKind::ModSpace => [156.0, 212.0, 108.0],
            FxKind::Resonator => [238.0, 184.0, 78.0],
            FxKind::MorphFilter => [102.0, 224.0, 152.0],
            FxKind::Vocoder => [198.0, 122.0, 248.0],
            FxKind::Dynamics => [246.0, 104.0, 124.0],
            FxKind::PitchFreq => [78.0, 218.0, 214.0],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FxSlotParams {
    Databend(Box<DatabendParams>),
    Furnace(FurnaceParams),
    Shaper(ShaperParams),
    Reverb(ReverbParams),
    Delay(DelayParams),
    GrainDelay(GrainDelayParams),
    ModSpace(ModSpaceParams),
    Resonator(ResonatorParams),
    MorphFilter(MorphFilterParams),
    Vocoder(VocoderParams),
    Dynamics(DynamicsParams),
    PitchFreq(PitchFreqParams),
}

impl FxSlotParams {
    pub fn default_for(kind: FxKind) -> Self {
        match kind {
            FxKind::Databend => Self::Databend(Box::new(DatabendParams::default())),
            FxKind::Furnace => Self::Furnace(FurnaceParams::default()),
            FxKind::Shaper => Self::Shaper(ShaperParams::default()),
            FxKind::Reverb => Self::Reverb(ReverbParams::default()),
            FxKind::Delay => Self::Delay(DelayParams::default()),
            FxKind::GrainDelay => Self::GrainDelay(GrainDelayParams::default()),
            FxKind::ModSpace => Self::ModSpace(ModSpaceParams::default()),
            FxKind::Resonator => Self::Resonator(ResonatorParams::default()),
            FxKind::MorphFilter => Self::MorphFilter(MorphFilterParams::default()),
            FxKind::Vocoder => Self::Vocoder(VocoderParams::default()),
            FxKind::Dynamics => Self::Dynamics(DynamicsParams::default()),
            FxKind::PitchFreq => Self::PitchFreq(PitchFreqParams::default()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxSlotConfig {
    pub id: u64,
    pub kind: FxKind,
    pub enabled: bool,
    pub mix: f32,
    pub params: FxSlotParams,
    #[serde(default)]
    pub eq: Eq5Params,
}

pub enum FxInstance {
    Databend(Box<DatabendFx>),
    Furnace(Box<FurnaceFx>),
    Shaper(Box<ShaperFx>),
    Reverb(Box<ReverbFx>),
    Delay(Box<DelayFx>),
    GrainDelay(Box<GrainDelayFx>),
    ModSpace(Box<ModSpaceFx>),
    Resonator(Box<ResonatorFx>),
    MorphFilter(Box<MorphFilterFx>),
    Vocoder(Box<VocoderFx>),
    Dynamics(Box<DynamicsFx>),
    PitchFreq(Box<PitchFreqFx>),
}

impl FxInstance {
    pub fn new(kind: FxKind, sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        match kind {
            FxKind::Databend => Self::Databend(Box::new(DatabendFx::new(sr))),
            FxKind::Furnace => Self::Furnace(Box::new(FurnaceFx::new(sr))),
            FxKind::Shaper => Self::Shaper(Box::new(ShaperFx::new(sr))),
            FxKind::Reverb => Self::Reverb(Box::new(ReverbFx::new(sr))),
            FxKind::Delay => Self::Delay(Box::new(DelayFx::new(sr))),
            FxKind::GrainDelay => Self::GrainDelay(Box::new(GrainDelayFx::new(sr))),
            FxKind::ModSpace => Self::ModSpace(Box::new(ModSpaceFx::new(sr))),
            FxKind::Resonator => Self::Resonator(Box::new(ResonatorFx::new(sr))),
            FxKind::MorphFilter => Self::MorphFilter(Box::new(MorphFilterFx::new(sr))),
            FxKind::Vocoder => Self::Vocoder(Box::new(VocoderFx::new(sr))),
            FxKind::Dynamics => Self::Dynamics(Box::new(DynamicsFx::new(sr))),
            FxKind::PitchFreq => Self::PitchFreq(Box::new(PitchFreqFx::new(sr))),
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        match self {
            FxInstance::Databend(fx) => fx.set_sample_rate(sr),
            FxInstance::Furnace(fx) => fx.set_sample_rate(sr),
            FxInstance::Shaper(fx) => fx.set_sample_rate(sr),
            FxInstance::Reverb(fx) => fx.set_sample_rate(sr),
            FxInstance::Delay(fx) => fx.set_sample_rate(sr),
            FxInstance::GrainDelay(fx) => fx.set_sample_rate(sr),
            FxInstance::ModSpace(fx) => fx.set_sample_rate(sr),
            FxInstance::Resonator(fx) => fx.set_sample_rate(sr),
            FxInstance::MorphFilter(fx) => fx.set_sample_rate(sr),
            FxInstance::Vocoder(fx) => fx.set_sample_rate(sr),
            FxInstance::Dynamics(fx) => fx.set_sample_rate(sr),
            FxInstance::PitchFreq(fx) => fx.set_sample_rate(sr),
        }
    }

    pub fn reset(&mut self) {
        match self {
            FxInstance::Databend(fx) => fx.reset(),
            FxInstance::Furnace(fx) => fx.reset(),
            FxInstance::Shaper(fx) => fx.reset(),
            FxInstance::Reverb(fx) => fx.reset(),
            FxInstance::Delay(fx) => fx.reset(),
            FxInstance::GrainDelay(fx) => fx.reset(),
            FxInstance::ModSpace(fx) => fx.reset(),
            FxInstance::Resonator(fx) => fx.reset(),
            FxInstance::MorphFilter(fx) => fx.reset(),
            FxInstance::Vocoder(fx) => fx.reset(),
            FxInstance::Dynamics(fx) => fx.reset(),
            FxInstance::PitchFreq(fx) => fx.reset(),
        }
    }
}

#[inline]
fn lin_to_norm(v: f32, min: f32, max: f32) -> f32 {
    ((v - min) / (max - min).max(1e-6)).clamp(0.0, 1.0)
}

#[inline]
fn norm_to_lin(n: f32, min: f32, max: f32) -> f32 {
    min + n.clamp(0.0, 1.0) * (max - min)
}

#[inline]
fn log_to_norm(v: f32, min: f32, max: f32) -> f32 {
    let lo = min.max(1e-3).ln();
    let hi = max.max(min + 1e-3).ln();
    ((v.clamp(min, max).ln() - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0)
}

#[inline]
fn norm_to_log(n: f32, min: f32, max: f32) -> f32 {
    let lo = min.max(1e-3).ln();
    let hi = max.max(min + 1e-3).ln();
    (lo + n.clamp(0.0, 1.0) * (hi - lo)).exp().clamp(min, max)
}

/// Normalized `[0.0, 1.0]` read accessor matching the exact knob ranges in `rack_ui.rs`.
pub fn fx_param_get_norm(params: &FxSlotParams, k: usize) -> Option<f32> {
    match (params, k) {
        (FxSlotParams::Databend(p), 0) => Some(p.paint_amt.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 1) => Some(p.telecom_amt.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 2) => Some(p.telecom_loss.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 3) => Some(p.decimate.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 4) => Some(p.bitcrush.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 5) => Some(p.futility.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 6) => Some(p.bitrot.clamp(0.0, 1.0)),
        (FxSlotParams::Databend(p), 7) => Some(lin_to_norm(p.pitch_st, -12.0, 12.0)),

        (FxSlotParams::Furnace(p), 0) => Some(p.drive.clamp(0.0, 1.0)),
        (FxSlotParams::Furnace(p), 1) => Some(lin_to_norm(p.bias, -1.0, 1.0)),
        (FxSlotParams::Furnace(p), 2) => {
            if matches!(
                p.mode,
                crate::params::FurnaceMode::ErosionSine | crate::params::FurnaceMode::ErosionNoise
            ) {
                Some(log_to_norm(p.erosion_freq, 200.0, 18000.0))
            } else {
                Some(lin_to_norm(p.feedback, 0.0, 0.72))
            }
        }
        (FxSlotParams::Furnace(p), 3) => Some(lin_to_norm(p.feedback, 0.0, 0.72)),

        (FxSlotParams::Delay(p), 0) => Some(lin_to_norm(p.feedback, 0.0, 0.94)),
        (FxSlotParams::Delay(p), 1) => Some(p.pingpong.clamp(0.0, 1.0)),
        (FxSlotParams::Delay(p), 2) => Some(p.damp.clamp(0.0, 1.0)),
        (FxSlotParams::Delay(p), 3) => Some(p.wow.clamp(0.0, 1.0)),
        (FxSlotParams::Delay(p), 4) => Some(p.duck.clamp(0.0, 1.0)),
        (FxSlotParams::Delay(p), 5) => Some(log_to_norm(p.rate_hz, 0.5, 20.0)),

        (FxSlotParams::GrainDelay(p), 0) => Some(lin_to_norm(p.size_ms, 15.0, 280.0)),
        (FxSlotParams::GrainDelay(p), 1) => Some(lin_to_norm(p.pitch, -24.0, 24.0)),
        (FxSlotParams::GrainDelay(p), 2) => Some(lin_to_norm(p.feedback, 0.0, 0.86)),
        (FxSlotParams::GrainDelay(p), 3) => Some(p.scatter.clamp(0.0, 1.0)),
        (FxSlotParams::GrainDelay(p), 4) => Some(p.reverse.clamp(0.0, 1.0)),
        (FxSlotParams::GrainDelay(p), 5) => Some(log_to_norm(p.rate_hz, 0.5, 20.0)),

        (FxSlotParams::Reverb(p), 0) => Some(lin_to_norm(p.size, 0.1, 1.0)),
        (FxSlotParams::Reverb(p), 1) => Some(lin_to_norm(p.decay, 0.1, 1.0)),
        (FxSlotParams::Reverb(p), 2) => Some(p.damp.clamp(0.0, 1.0)),
        (FxSlotParams::Reverb(p), 3) => Some(p.shimmer.clamp(0.0, 1.0)),
        (FxSlotParams::Reverb(p), 4) => Some(p.modulation.clamp(0.0, 1.0)),
        (FxSlotParams::Reverb(p), 5) => Some(lin_to_norm(p.predelay_ms, 0.0, 120.0)),

        (FxSlotParams::ModSpace(p), 0) => Some(lin_to_norm(p.rate, 0.05, 8.0)),
        (FxSlotParams::ModSpace(p), 1) => Some(p.depth.clamp(0.0, 1.0)),
        (FxSlotParams::ModSpace(p), 2) => Some(lin_to_norm(p.feedback, 0.0, 0.85)),
        (FxSlotParams::ModSpace(p), 3) => Some(lin_to_norm(p.tone, -1.0, 1.0)),
        (FxSlotParams::ModSpace(p), 4) => Some(lin_to_norm(p.width, 0.0, 2.0)),

        (FxSlotParams::Shaper(p), 0) => Some(p.time_depth.clamp(0.0, 1.0)),
        (FxSlotParams::Shaper(p), 1) => Some(p.vol_depth.clamp(0.0, 1.0)),
        (FxSlotParams::Shaper(p), 2) => Some(p.smooth.clamp(0.0, 1.0)),
        (FxSlotParams::Shaper(p), 3) => Some(p.retrig_rate.clamp(0.0, 1.0)),
        (FxSlotParams::Shaper(p), 4) => Some(p.res_tone.clamp(0.0, 1.0)),

        (FxSlotParams::Resonator(p), 0) => Some(lin_to_norm(p.note, 24.0, 84.0)),
        (FxSlotParams::Resonator(p), 1) => Some(lin_to_norm(p.decay, 0.05, 0.96)),
        (FxSlotParams::Resonator(p), 2) => Some(lin_to_norm(p.damp, 0.0, 0.95)),
        (FxSlotParams::Resonator(p), 3) => Some(p.spread.clamp(0.0, 1.0)),
        (FxSlotParams::Resonator(p), 4) => Some(log_to_norm(p.disp_freq, 40.0, 8000.0)),
        (FxSlotParams::Resonator(p), 5) => Some(p.disp_amt.clamp(0.0, 1.0)),
        (FxSlotParams::Resonator(p), 6) => Some(p.disp_pinch.clamp(0.0, 1.0)),

        (FxSlotParams::MorphFilter(p), 0) => Some(log_to_norm(p.cutoff, 40.0, 18000.0)),
        (FxSlotParams::MorphFilter(p), 1) => Some(p.morph.clamp(0.0, 1.0)),
        (FxSlotParams::MorphFilter(p), 2) => Some(lin_to_norm(p.resonance, 0.0, 0.93)),
        (FxSlotParams::MorphFilter(p), 3) => Some(p.drive.clamp(0.0, 1.0)),
        (FxSlotParams::MorphFilter(p), 4) => Some(lin_to_norm(p.env_amt, -1.0, 1.0)),
        (FxSlotParams::MorphFilter(p), 5) => Some(p.lfo_depth.clamp(0.0, 1.0)),

        (FxSlotParams::Vocoder(p), 0) => Some(lin_to_norm(p.bands, 8.0, 40.0)),
        (FxSlotParams::Vocoder(p), 1) => Some(lin_to_norm(p.bandwidth, 0.15, 1.0)),
        (FxSlotParams::Vocoder(p), 2) => Some(lin_to_norm(p.formant, -12.0, 12.0)),
        (FxSlotParams::Vocoder(p), 3) => Some(p.hold.clamp(0.0, 1.0)),
        (FxSlotParams::Vocoder(p), 4) => Some(p.release.clamp(0.0, 1.0)),
        (FxSlotParams::Vocoder(p), 5) => Some(p.unvoiced.clamp(0.0, 1.0)),
        (FxSlotParams::Vocoder(p), 6) => Some(p.unison.clamp(0.0, 1.0)),
        (FxSlotParams::Vocoder(p), 7) => Some(p.stereo_width.clamp(0.0, 1.0)),

        (FxSlotParams::Dynamics(p), 0) => Some(p.depth.clamp(0.0, 1.0)),
        (FxSlotParams::Dynamics(p), 1) => Some(p.time.clamp(0.0, 1.0)),
        (FxSlotParams::Dynamics(p), 2) => Some(p.upward.clamp(0.0, 1.0)),
        (FxSlotParams::Dynamics(p), 3) => Some(p.downward.clamp(0.0, 1.0)),
        (FxSlotParams::Dynamics(p), 4) => Some(lin_to_norm(p.low_gain, -12.0, 12.0)),
        (FxSlotParams::Dynamics(p), 5) => Some(lin_to_norm(p.mid_gain, -12.0, 12.0)),
        (FxSlotParams::Dynamics(p), 6) => Some(lin_to_norm(p.high_gain, -12.0, 12.0)),
        (FxSlotParams::Dynamics(p), 7) => Some(lin_to_norm(p.punch, -1.0, 1.0)),

        (FxSlotParams::PitchFreq(p), 0) => Some(lin_to_norm(p.pitch_st, -12.0, 12.0)),
        (FxSlotParams::PitchFreq(p), 1) => Some(lin_to_norm(p.formant_st, -12.0, 12.0)),
        (FxSlotParams::PitchFreq(p), 2) => Some(lin_to_norm(p.freq_hz, -500.0, 500.0)),
        (FxSlotParams::PitchFreq(p), 3) => Some(p.ring_amt.clamp(0.0, 1.0)),
        (FxSlotParams::PitchFreq(p), 4) => Some(p.drive.clamp(0.0, 1.0)),
        (FxSlotParams::PitchFreq(p), 5) => Some(p.stereo_shift.clamp(0.0, 1.0)),

        _ => None,
    }
}

/// Normalized `[0.0, 1.0]` write accessor matching the exact knob ranges in `rack_ui.rs`.
pub fn fx_param_set_norm(params: &mut FxSlotParams, k: usize, norm: f32) -> bool {
    let n = norm.clamp(0.0, 1.0);
    match (params, k) {
        (FxSlotParams::Databend(p), 0) => p.paint_amt = n,
        (FxSlotParams::Databend(p), 1) => p.telecom_amt = n,
        (FxSlotParams::Databend(p), 2) => p.telecom_loss = n,
        (FxSlotParams::Databend(p), 3) => p.decimate = n,
        (FxSlotParams::Databend(p), 4) => p.bitcrush = n,
        (FxSlotParams::Databend(p), 5) => p.futility = n,
        (FxSlotParams::Databend(p), 6) => p.bitrot = n,
        (FxSlotParams::Databend(p), 7) => p.pitch_st = norm_to_lin(n, -12.0, 12.0),

        (FxSlotParams::Furnace(p), 0) => p.drive = n,
        (FxSlotParams::Furnace(p), 1) => p.bias = norm_to_lin(n, -1.0, 1.0),
        (FxSlotParams::Furnace(p), 2) => {
            if matches!(
                p.mode,
                crate::params::FurnaceMode::ErosionSine | crate::params::FurnaceMode::ErosionNoise
            ) {
                p.erosion_freq = norm_to_log(n, 200.0, 18000.0);
            } else {
                p.feedback = norm_to_lin(n, 0.0, 0.72);
            }
        }
        (FxSlotParams::Furnace(p), 3) => p.feedback = norm_to_lin(n, 0.0, 0.72),

        (FxSlotParams::Delay(p), 0) => p.feedback = norm_to_lin(n, 0.0, 0.94),
        (FxSlotParams::Delay(p), 1) => p.pingpong = n,
        (FxSlotParams::Delay(p), 2) => p.damp = n,
        (FxSlotParams::Delay(p), 3) => p.wow = n,
        (FxSlotParams::Delay(p), 4) => p.duck = n,
        (FxSlotParams::Delay(p), 5) => p.rate_hz = norm_to_log(n, 0.5, 20.0),

        (FxSlotParams::GrainDelay(p), 0) => p.size_ms = norm_to_lin(n, 15.0, 280.0),
        (FxSlotParams::GrainDelay(p), 1) => p.pitch = norm_to_lin(n, -24.0, 24.0),
        (FxSlotParams::GrainDelay(p), 2) => p.feedback = norm_to_lin(n, 0.0, 0.86),
        (FxSlotParams::GrainDelay(p), 3) => p.scatter = n,
        (FxSlotParams::GrainDelay(p), 4) => p.reverse = n,
        (FxSlotParams::GrainDelay(p), 5) => p.rate_hz = norm_to_log(n, 0.5, 20.0),

        (FxSlotParams::Reverb(p), 0) => p.size = norm_to_lin(n, 0.1, 1.0),
        (FxSlotParams::Reverb(p), 1) => p.decay = norm_to_lin(n, 0.1, 1.0),
        (FxSlotParams::Reverb(p), 2) => p.damp = n,
        (FxSlotParams::Reverb(p), 3) => p.shimmer = n,
        (FxSlotParams::Reverb(p), 4) => p.modulation = n,
        (FxSlotParams::Reverb(p), 5) => p.predelay_ms = norm_to_lin(n, 0.0, 120.0),

        (FxSlotParams::ModSpace(p), 0) => p.rate = norm_to_lin(n, 0.05, 8.0),
        (FxSlotParams::ModSpace(p), 1) => p.depth = n,
        (FxSlotParams::ModSpace(p), 2) => p.feedback = norm_to_lin(n, 0.0, 0.85),
        (FxSlotParams::ModSpace(p), 3) => p.tone = norm_to_lin(n, -1.0, 1.0),
        (FxSlotParams::ModSpace(p), 4) => p.width = norm_to_lin(n, 0.0, 2.0),

        (FxSlotParams::Shaper(p), 0) => p.time_depth = n,
        (FxSlotParams::Shaper(p), 1) => p.vol_depth = n,
        (FxSlotParams::Shaper(p), 2) => p.smooth = n,
        (FxSlotParams::Shaper(p), 3) => p.retrig_rate = n,
        (FxSlotParams::Shaper(p), 4) => p.res_tone = n,

        (FxSlotParams::Resonator(p), 0) => p.note = norm_to_lin(n, 24.0, 84.0),
        (FxSlotParams::Resonator(p), 1) => p.decay = norm_to_lin(n, 0.05, 0.96),
        (FxSlotParams::Resonator(p), 2) => p.damp = norm_to_lin(n, 0.0, 0.95),
        (FxSlotParams::Resonator(p), 3) => p.spread = n,
        (FxSlotParams::Resonator(p), 4) => p.disp_freq = norm_to_log(n, 40.0, 8000.0),
        (FxSlotParams::Resonator(p), 5) => p.disp_amt = n,
        (FxSlotParams::Resonator(p), 6) => p.disp_pinch = n,

        (FxSlotParams::MorphFilter(p), 0) => p.cutoff = norm_to_log(n, 40.0, 18000.0),
        (FxSlotParams::MorphFilter(p), 1) => p.morph = n,
        (FxSlotParams::MorphFilter(p), 2) => p.resonance = norm_to_lin(n, 0.0, 0.93),
        (FxSlotParams::MorphFilter(p), 3) => p.drive = n,
        (FxSlotParams::MorphFilter(p), 4) => p.env_amt = norm_to_lin(n, -1.0, 1.0),
        (FxSlotParams::MorphFilter(p), 5) => p.lfo_depth = n,

        (FxSlotParams::Vocoder(p), 0) => p.bands = norm_to_lin(n, 8.0, 40.0),
        (FxSlotParams::Vocoder(p), 1) => p.bandwidth = norm_to_lin(n, 0.15, 1.0),
        (FxSlotParams::Vocoder(p), 2) => p.formant = norm_to_lin(n, -12.0, 12.0),
        (FxSlotParams::Vocoder(p), 3) => p.hold = n,
        (FxSlotParams::Vocoder(p), 4) => p.release = n,
        (FxSlotParams::Vocoder(p), 5) => p.unvoiced = n,
        (FxSlotParams::Vocoder(p), 6) => p.unison = n,
        (FxSlotParams::Vocoder(p), 7) => p.stereo_width = n,

        (FxSlotParams::Dynamics(p), 0) => p.depth = n,
        (FxSlotParams::Dynamics(p), 1) => p.time = n,
        (FxSlotParams::Dynamics(p), 2) => p.upward = n,
        (FxSlotParams::Dynamics(p), 3) => p.downward = n,
        (FxSlotParams::Dynamics(p), 4) => p.low_gain = norm_to_lin(n, -12.0, 12.0),
        (FxSlotParams::Dynamics(p), 5) => p.mid_gain = norm_to_lin(n, -12.0, 12.0),
        (FxSlotParams::Dynamics(p), 6) => p.high_gain = norm_to_lin(n, -12.0, 12.0),
        (FxSlotParams::Dynamics(p), 7) => p.punch = norm_to_lin(n, -1.0, 1.0),

        (FxSlotParams::PitchFreq(p), 0) => p.pitch_st = norm_to_lin(n, -12.0, 12.0),
        (FxSlotParams::PitchFreq(p), 1) => p.formant_st = norm_to_lin(n, -12.0, 12.0),
        (FxSlotParams::PitchFreq(p), 2) => p.freq_hz = norm_to_lin(n, -500.0, 500.0),
        (FxSlotParams::PitchFreq(p), 3) => p.ring_amt = n,
        (FxSlotParams::PitchFreq(p), 4) => p.drive = n,
        (FxSlotParams::PitchFreq(p), 5) => p.stereo_shift = n,

        _ => return false,
    }
    true
}

/// Mirror the first 8 dynamic FX slots into DAW-automatable host parameters.
pub fn sync_rack_to_host_params(
    rack_bridge: &RackBridge,
    params: &OfvGrainParams,
    setter: &ParamSetter,
) {
    rack_bridge.begin_ui_host_sync();
    let slots = rack_bridge.snapshot_ui_slots();
    for (idx, slot) in slots.iter().take(8).enumerate() {
        let Some(ap) = params.fx_slot_auto(idx) else {
            continue;
        };
        if ap.enabled.value() != slot.enabled {
            setter.begin_set_parameter(&ap.enabled);
            setter.set_parameter(&ap.enabled, slot.enabled);
            setter.end_set_parameter(&ap.enabled);
        }
        if (ap.mix.value() - slot.mix).abs() > 1e-4 {
            setter.begin_set_parameter(&ap.mix);
            setter.set_parameter_normalized(&ap.mix, slot.mix.clamp(0.0, 1.0));
            setter.end_set_parameter(&ap.mix);
        }
        for k in 0..8 {
            if let (Some(hp), Some(nv)) = (ap.param_by_idx(k), fx_param_get_norm(&slot.params, k)) {
                if (hp.value() - nv).abs() > 1e-4 {
                    setter.begin_set_parameter(hp);
                    setter.set_parameter_normalized(hp, nv);
                    setter.end_set_parameter(hp);
                }
            }
        }
    }
    rack_bridge.end_ui_host_sync();
}

pub enum RackCommand {
    Add {
        config: FxSlotConfig,
        dsp: FxInstance,
    },
    InsertAt {
        index: usize,
        config: FxSlotConfig,
        dsp: FxInstance,
    },
    Remove {
        id: u64,
    },
    Move {
        from: usize,
        to: usize,
    },
    Update {
        id: u64,
        enabled: bool,
        mix: f32,
        params: FxSlotParams,
        eq: Eq5Params,
    },
    ReplaceAll {
        slots: Vec<(FxSlotConfig, FxInstance)>,
    },
}

/// Default initial rack: starts completely empty (0 FX cards) so users build their chain with `+`.
pub fn default_initial_slots() -> Vec<FxSlotConfig> {
    Vec::new()
}

/// Shared UI <-> Audio bridge. All DSP allocations happen on UI/init threads;
/// removed DSP instances are pushed to `garbage` and dropped on the UI thread
/// so the real-time audio thread never allocates, frees, or blocks.
pub struct RackBridge {
    cmd_queue: Mutex<VecDeque<RackCommand>>,
    garbage: Mutex<Vec<FxInstance>>,
    ui_slots: Mutex<Vec<FxSlotConfig>>,
    next_id: AtomicU64,
    revision: AtomicU64,
    sample_rate: AtomicF32,
    host_sync_in_progress: AtomicBool,
    host_sync_gen: AtomicU64,
}

impl RackBridge {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            cmd_queue: Mutex::new(VecDeque::with_capacity(16)),
            garbage: Mutex::new(Vec::with_capacity(8)),
            ui_slots: Mutex::new(default_initial_slots()),
            next_id: AtomicU64::new(2),
            revision: AtomicU64::new(1),
            sample_rate: AtomicF32::new(sample_rate.max(8000.0)),
            host_sync_in_progress: AtomicBool::new(false),
            host_sync_gen: AtomicU64::new(0),
        }
    }

    #[inline]
    pub fn begin_ui_host_sync(&self) {
        self.host_sync_in_progress.store(true, Ordering::Release);
    }

    #[inline]
    pub fn end_ui_host_sync(&self) {
        self.host_sync_gen.fetch_add(1, Ordering::Release);
        self.host_sync_in_progress.store(false, Ordering::Release);
    }

    #[inline]
    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    pub fn set_sample_rate(&self, sr: f32) {
        self.sample_rate.store(sr.max(8000.0), Ordering::Relaxed);
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate.load(Ordering::Relaxed).max(8000.0)
    }

    /// Reclaim removed DSP instances on the UI thread.
    pub fn drain_garbage(&self) {
        if let Ok(mut g) = self.garbage.try_lock() {
            g.clear();
        }
    }

    pub fn snapshot_ui_slots(&self) -> Vec<FxSlotConfig> {
        self.ui_slots.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn serialize_json(&self) -> String {
        let slots = self.snapshot_ui_slots();
        serde_json::to_string(&slots).unwrap_or_default()
    }

    pub fn add_slot(&self, kind: FxKind, enabled: bool) -> FxSlotConfig {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let config = FxSlotConfig {
            id,
            kind,
            enabled,
            mix: kind.default_mix(),
            params: FxSlotParams::default_for(kind),
            eq: Eq5Params::default(),
        };
        let dsp = FxInstance::new(kind, self.sample_rate());
        if let Ok(mut slots) = self.ui_slots.lock() {
            slots.push(config.clone());
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Add {
                config: config.clone(),
                dsp,
            });
        }
        self.revision.fetch_add(1, Ordering::Release);
        config
    }

    pub fn duplicate_slot(&self, id: u64) -> Option<FxSlotConfig> {
        let (idx, mut cloned) = {
            let slots = self.ui_slots.lock().ok()?;
            let pos = slots.iter().position(|s| s.id == id)?;
            (pos + 1, slots[pos].clone())
        };
        cloned.id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let dsp = FxInstance::new(cloned.kind, self.sample_rate());
        if let Ok(mut slots) = self.ui_slots.lock() {
            let ins = idx.min(slots.len());
            slots.insert(ins, cloned.clone());
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::InsertAt {
                index: idx,
                config: cloned.clone(),
                dsp,
            });
        }
        self.revision.fetch_add(1, Ordering::Release);
        Some(cloned)
    }

    pub fn paste_slot_after(&self, after_id: Option<u64>, template: &FxSlotConfig) -> FxSlotConfig {
        let idx = {
            if let Ok(slots) = self.ui_slots.lock() {
                if let Some(aid) = after_id {
                    slots
                        .iter()
                        .position(|s| s.id == aid)
                        .map(|p| p + 1)
                        .unwrap_or(slots.len())
                } else {
                    slots.len()
                }
            } else {
                0
            }
        };
        let mut cloned = template.clone();
        cloned.id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let dsp = FxInstance::new(cloned.kind, self.sample_rate());
        if let Ok(mut slots) = self.ui_slots.lock() {
            let ins = idx.min(slots.len());
            slots.insert(ins, cloned.clone());
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::InsertAt {
                index: idx,
                config: cloned.clone(),
                dsp,
            });
        }
        self.revision.fetch_add(1, Ordering::Release);
        cloned
    }

    pub fn remove_slot(&self, id: u64) {
        if let Ok(mut slots) = self.ui_slots.lock() {
            slots.retain(|s| s.id != id);
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Remove { id });
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn move_slot(&self, from: usize, to: usize) {
        if from == to {
            return;
        }
        if let Ok(mut slots) = self.ui_slots.lock() {
            if from < slots.len() && to < slots.len() {
                let item = slots.remove(from);
                slots.insert(to, item);
            }
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Move { from, to });
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn update_slot(&self, slot: &FxSlotConfig) {
        if let Ok(mut slots) = self.ui_slots.lock() {
            if let Some(target) = slots.iter_mut().find(|s| s.id == slot.id) {
                *target = slot.clone();
            }
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Update {
                id: slot.id,
                enabled: slot.enabled,
                mix: slot.mix,
                params: slot.params.clone(),
                eq: slot.eq,
            });
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    /// Update ONLY the specific masked fields of one UI slot from genuine DAW host automation.
    /// Never overwrites untouched fields or other slots. Returns `true` if any value changed.
    pub fn mirror_ui_from_host_masked(
        &self,
        slot_idx: usize,
        norms: &[f32; 10],
        dirty_mask: u32,
    ) -> bool {
        if dirty_mask == 0 {
            return false;
        }
        let Ok(mut slots) = self.ui_slots.lock() else {
            return false;
        };
        let Some(slot) = slots.get_mut(slot_idx) else {
            return false;
        };
        let mut changed = false;
        if (dirty_mask & (1 << 0)) != 0 {
            let en = norms[0] >= 0.5;
            if slot.enabled != en {
                slot.enabled = en;
                changed = true;
            }
        }
        if (dirty_mask & (1 << 1)) != 0 {
            let m = norms[1].clamp(0.0, 1.0);
            if (slot.mix - m).abs() > 1e-4 {
                slot.mix = m;
                changed = true;
            }
        }
        for k in 0..8 {
            if (dirty_mask & (1 << (2 + k))) != 0 {
                let target = norms[2 + k].clamp(0.0, 1.0);
                let prev = fx_param_get_norm(&slot.params, k).unwrap_or(-1.0);
                if (prev - target).abs() > 1e-4 && fx_param_set_norm(&mut slot.params, k, target) {
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn replace_all(&self, configs: Vec<FxSlotConfig>) {
        let sr = self.sample_rate();
        let mut max_id = 0u64;
        let mut pairs = Vec::with_capacity(configs.len());
        let mut normalized = Vec::with_capacity(configs.len());
        for mut cfg in configs {
            if cfg.id == 0 {
                cfg.id = self.next_id.fetch_add(1, Ordering::Relaxed);
            }
            max_id = max_id.max(cfg.id);
            let dsp = FxInstance::new(cfg.kind, sr);
            normalized.push(cfg.clone());
            pairs.push((cfg, dsp));
        }
        let cur_next = self.next_id.load(Ordering::Relaxed);
        if max_id >= cur_next {
            self.next_id.store(max_id + 1, Ordering::Relaxed);
        }
        if let Ok(mut slots) = self.ui_slots.lock() {
            *slots = normalized;
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::ReplaceAll { slots: pairs });
        }
        self.revision.fetch_add(1, Ordering::Release);
    }

    pub fn load_from_json(&self, json: &str) -> bool {
        if json.trim().is_empty() {
            return false;
        }
        if let Ok(parsed) = serde_json::from_str::<Vec<FxSlotConfig>>(json) {
            self.replace_all(parsed);
            return true;
        }
        false
    }

    pub fn new_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    #[inline]
    fn drain_into(&self, engine: &mut RackEngine) -> bool {
        let mut drained = false;
        if let Ok(mut q) = self.cmd_queue.try_lock() {
            while let Some(cmd) = q.pop_front() {
                drained = true;
                match cmd {
                    RackCommand::Add { config, dsp } => {
                        let eq = Eq5Fx::new(self.sample_rate());
                        engine.slots.push(ActiveSlot { config, dsp, eq });
                    }
                    RackCommand::InsertAt { index, config, dsp } => {
                        let eq = Eq5Fx::new(self.sample_rate());
                        let ins = index.min(engine.slots.len());
                        engine.slots.insert(ins, ActiveSlot { config, dsp, eq });
                    }
                    RackCommand::Remove { id } => {
                        if let Some(idx) = engine.slots.iter().position(|s| s.config.id == id) {
                            let removed = engine.slots.remove(idx);
                            if let Ok(mut g) = self.garbage.try_lock() {
                                g.push(removed.dsp);
                            }
                        }
                    }
                    RackCommand::Move { from, to } => {
                        if from < engine.slots.len() && to < engine.slots.len() && from != to {
                            let item = engine.slots.remove(from);
                            engine.slots.insert(to, item);
                        }
                    }
                    RackCommand::Update {
                        id,
                        enabled,
                        mix,
                        params,
                        eq,
                    } => {
                        if let Some(slot) = engine.slots.iter_mut().find(|s| s.config.id == id) {
                            slot.config.enabled = enabled;
                            slot.config.mix = mix.clamp(0.0, 1.0);
                            slot.config.params = params;
                            slot.config.eq = eq;
                        }
                    }
                    RackCommand::ReplaceAll { slots } => {
                        let old = std::mem::take(&mut engine.slots);
                        if let Ok(mut g) = self.garbage.try_lock() {
                            for s in old {
                                g.push(s.dsp);
                            }
                        }
                        let sr = self.sample_rate();
                        engine.slots = slots
                            .into_iter()
                            .map(|(config, dsp)| ActiveSlot {
                                config,
                                dsp,
                                eq: Eq5Fx::new(sr),
                            })
                            .collect();
                    }
                }
            }
        }
        drained
    }
}

struct ActiveSlot {
    config: FxSlotConfig,
    dsp: FxInstance,
    eq: Eq5Fx,
}

/// Real-time serial modular FX engine supporting unlimited user-ordered cards.
pub struct RackEngine {
    slots: Vec<ActiveSlot>,
    last_host_sync_gen: u64,
    host_sync_cooldown_blocks: u32,
    host_initialized: [bool; 8],
}

impl RackEngine {
    pub fn new(sample_rate: f32) -> Self {
        let slots = default_initial_slots()
            .into_iter()
            .map(|config| {
                let dsp = FxInstance::new(config.kind, sample_rate);
                let eq = Eq5Fx::new(sample_rate);
                ActiveSlot { config, dsp, eq }
            })
            .collect();
        Self {
            slots,
            last_host_sync_gen: 0,
            host_sync_cooldown_blocks: 0,
            host_initialized: [false; 8],
        }
    }

    pub fn arm_host_sync_cooldown(&mut self, blocks: u32) {
        self.host_sync_cooldown_blocks = self.host_sync_cooldown_blocks.max(blocks);
        self.host_initialized = [false; 8];
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        for slot in &mut self.slots {
            slot.dsp.set_sample_rate(sr);
            slot.eq.set_sample_rate(sr);
        }
    }

    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.dsp.reset();
            slot.eq.reset();
        }
    }

    #[inline]
    pub fn sync_commands(&mut self, bridge: &RackBridge) -> bool {
        bridge.drain_into(self)
    }

    #[inline]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Applies genuine DAW host automation changes from `fx_s0..fx_s7` into live rack slots (zero alloc).
    /// Suppresses UI->host echo bursts and DAW project-load bursts with per-slot dirty masks.
    pub fn apply_host_automation(
        &mut self,
        bridge: &RackBridge,
        params: &OfvGrainParams,
        last_host: &mut [[f32; 10]; 8],
        sync_baseline: bool,
        telemetry: &UiTelemetry,
    ) {
        let gen = bridge.host_sync_gen.load(Ordering::Acquire);
        if gen != self.last_host_sync_gen {
            self.last_host_sync_gen = gen;
            self.arm_host_sync_cooldown(24);
        }
        let in_ui_sync = bridge.host_sync_in_progress.load(Ordering::Acquire);
        let in_cooldown = if self.host_sync_cooldown_blocks > 0 {
            self.host_sync_cooldown_blocks -= 1;
            true
        } else {
            false
        };

        let count = self.slots.len().min(8);
        for s in 0..count {
            let Some(ap) = params.fx_slot_auto(s) else {
                continue;
            };
            let mut cur = [0.0_f32; 10];
            cur[0] = if ap.enabled.value() { 1.0 } else { 0.0 };
            cur[1] = ap.mix.value().clamp(0.0, 1.0);
            for k in 0..8 {
                cur[2 + k] = ap.param_by_idx(k).map(|p| p.value().clamp(0.0, 1.0)).unwrap_or(0.5);
            }
            if sync_baseline || in_ui_sync || in_cooldown || !self.host_initialized[s] {
                last_host[s] = cur;
                self.host_initialized[s] = true;
                continue;
            }
            let slot = &mut self.slots[s];
            let mut changed_mask: u32 = 0;
            if (cur[0] - last_host[s][0]).abs() > 0.25 {
                let en = cur[0] >= 0.5;
                slot.config.enabled = en;
                last_host[s][0] = cur[0];
                telemetry.fx_live_norm[s][0].store(cur[0], Ordering::Relaxed);
                changed_mask |= 1 << 0;
            }
            if (cur[1] - last_host[s][1]).abs() > 1e-4 {
                slot.config.mix = cur[1];
                last_host[s][1] = cur[1];
                telemetry.fx_live_norm[s][1].store(cur[1], Ordering::Relaxed);
                changed_mask |= 1 << 1;
            }
            for k in 0..8 {
                if (cur[2 + k] - last_host[s][2 + k]).abs() > 1e-4 {
                    if fx_param_set_norm(&mut slot.config.params, k, cur[2 + k]) {
                        let nv = fx_param_get_norm(&slot.config.params, k).unwrap_or(cur[2 + k]);
                        telemetry.fx_live_norm[s][2 + k].store(nv, Ordering::Relaxed);
                        changed_mask |= 1 << (2 + k);
                    }
                    last_host[s][2 + k] = cur[2 + k];
                }
            }
            if changed_mask != 0 {
                telemetry.fx_live_dirty_mask[s].fetch_or(changed_mask, Ordering::AcqRel);
                telemetry.fx_live_rev[s].fetch_add(1, Ordering::Release);
            }
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        aux: &[(f32, f32); 4],
        bpm: f64,
        pos_samples: Option<i64>,
        midi: &MidiState,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let empty_routes: [Option<ModRoute>; MAX_MOD_ROUTES] = [None; MAX_MOD_ROUTES];
        let zero_g = [0.0_f32; GLOBAL_MOD_COUNT];
        self.process_sample_full(
            l,
            r,
            aux,
            bpm,
            pos_samples,
            midi,
            OversamplingMode::Off1x,
            &empty_routes,
            0,
            &[0.0; 4],
            0.0,
            &zero_g,
            telemetry,
        )
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_sample_full(
        &mut self,
        mut l: f32,
        mut r: f32,
        aux: &[(f32, f32); 4],
        bpm: f64,
        pos_samples: Option<i64>,
        midi: &MidiState,
        os_mode: OversamplingMode,
        mod_routes: &[Option<ModRoute>; MAX_MOD_ROUTES],
        mod_len: usize,
        macros: &[f32; 4],
        env_val: f32,
        global_norms: &[f32; GLOBAL_MOD_COUNT],
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        // Stack-resident FX normalized cache (first 16 cards) for knob-to-knob FX modulation
        let mut fx_norms = [(0u64, 0.0_f32, [0.0_f32; 8]); 16];
        let fx_norm_len = if mod_len > 0 {
            let n = self.slots.len().min(16);
            for i in 0..n {
                let s = &self.slots[i];
                let mut ps = [0.0_f32; 8];
                for k in 0..8 {
                    ps[k] = fx_param_get_norm(&s.config.params, k).unwrap_or(0.0);
                }
                fx_norms[i] = (s.config.id, s.config.mix, ps);
            }
            n
        } else {
            0
        };
        let fx_norm_slice = &fx_norms[..fx_norm_len];

        for (idx, slot) in self.slots.iter_mut().enumerate() {
            let sid = slot.config.id;
            let mix_off = if mod_len > 0 {
                eval_target_offset_arr(
                    mod_routes,
                    mod_len,
                    ModTarget::FxMix { slot_id: sid },
                    macros,
                    env_val,
                    global_norms,
                    fx_norm_slice,
                )
            } else {
                0.0
            };
            let mix = (slot.config.mix + mix_off).clamp(0.0, 1.0);
            if !slot.config.enabled || mix <= 0.002 {
                continue;
            }

            // Check if any active modulation route targets this card's knobs (non-destructive!)
            let mut has_param_mod = false;
            if mod_len > 0 {
                for r in mod_routes.iter().take(mod_len).flatten() {
                    if matches!(r.target, ModTarget::FxParam { slot_id, .. } if slot_id == sid) {
                        has_param_mod = true;
                        break;
                    }
                }
            }

            let mut saved_norms = [0.0_f32; 8];
            let mut touched_mask = 0u8;
            if has_param_mod {
                for k in 0..8 {
                    let off = eval_target_offset_arr(
                        mod_routes,
                        mod_len,
                        ModTarget::FxParam {
                            slot_id: sid,
                            param_idx: k as u8,
                        },
                        macros,
                        env_val,
                        global_norms,
                        fx_norm_slice,
                    );
                    if off.abs() > 1e-4 {
                        if let Some(base) = fx_param_get_norm(&slot.config.params, k) {
                            saved_norms[k] = base;
                            touched_mask |= 1u8 << k;
                            let _ = fx_param_set_norm(&mut slot.config.params, k, (base + off).clamp(0.0, 1.0));
                        }
                    }
                }
            }

            let (wl, wr) = match (&mut slot.dsp, &slot.config.params) {
                (FxInstance::Databend(fx), FxSlotParams::Databend(p)) => {
                    fx.process_sample(l, r, p, bpm, pos_samples, telemetry)
                }
                (FxInstance::Furnace(fx), FxSlotParams::Furnace(p)) => {
                    fx.process_sample_os(l, r, p, os_mode, telemetry)
                }
                (FxInstance::Shaper(fx), FxSlotParams::Shaper(p)) => {
                    fx.process_sample(l, r, p, bpm, pos_samples, idx, telemetry)
                }
                (FxInstance::Reverb(fx), FxSlotParams::Reverb(p)) => fx.process_sample(l, r, p),
                (FxInstance::Delay(fx), FxSlotParams::Delay(p)) => {
                    fx.process_sample(l, r, p, bpm, idx, telemetry)
                }
                (FxInstance::GrainDelay(fx), FxSlotParams::GrainDelay(p)) => {
                    fx.process_sample(l, r, p, bpm, idx, telemetry)
                }
                (FxInstance::ModSpace(fx), FxSlotParams::ModSpace(p)) => {
                    fx.process_sample(l, r, p, idx, telemetry)
                }
                (FxInstance::Resonator(fx), FxSlotParams::Resonator(p)) => {
                    fx.process_sample(l, r, p, midi)
                }
                (FxInstance::MorphFilter(fx), FxSlotParams::MorphFilter(p)) => {
                    fx.process_sample(l, r, p, bpm, idx, telemetry)
                }
                (FxInstance::Vocoder(fx), FxSlotParams::Vocoder(p)) => {
                    fx.process_sample(l, r, aux, p, midi, telemetry)
                }
                (FxInstance::Dynamics(fx), FxSlotParams::Dynamics(p)) => {
                    fx.process_sample(l, r, p, telemetry)
                }
                (FxInstance::PitchFreq(fx), FxSlotParams::PitchFreq(p)) => {
                    fx.process_sample_os(l, r, p, midi, os_mode)
                }
                _ => (l, r),
            };

            // Restore unmodulated base parameters immediately after processing this sample
            if touched_mask != 0 {
                for k in 0..8 {
                    if (touched_mask & (1u8 << k)) != 0 {
                        let _ = fx_param_set_norm(&mut slot.config.params, k, saved_norms[k]);
                    }
                }
            }

            let (wl, wr) = slot.eq.process_sample(wl, wr, &slot.config.eq);
            let dl = wl - l;
            let dr = wr - r;
            let act = (dl.abs().max(dr.abs()) * 2.5).clamp(0.0, 1.0);
            telemetry.store_slot_level(idx, act);

            l = l * (1.0 - mix) + wl * mix;
            r = r * (1.0 - mix) + wr * mix;
        }
        (l, r)
    }
}
