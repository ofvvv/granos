//! Curated factory presets for every individual FX card kind (5 per FX = 35 presets).

use crate::dsp::databend::{
    paint_grid_bands, paint_grid_checker, paint_grid_diag, paint_grid_wave, DatabendParams,
};
use crate::dsp::post::{
    DelayParams, FurnaceParams, GrainDelayParams, ModSpaceParams, ReverbParams, ShaperParams,
};
use crate::dsp::rack::{FxKind, FxSlotParams};
use crate::params::{FurnaceBand, FurnaceMode, ModMode, ShaperRate, ShaperTarget, SyncDiv};
use crate::presets::{SHAPER_CHOP, SHAPER_DUCK, SHAPER_GATE, SHAPER_HALF, SHAPER_SAW, SHAPER_SWELL};

pub struct FxFactoryPreset {
    pub name: &'static str,
    pub mix: f32,
    pub build: fn() -> FxSlotParams,
}

const DATABEND_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "Spectral Wave",
        mix: 0.72,
        build: || {
            FxSlotParams::Databend(Box::new(DatabendParams {
                paint_grid: paint_grid_wave(),
                paint_amt: 0.78,
                telecom_amt: 0.14,
                telecom_loss: 0.06,
                decimate: 0.12,
                bitcrush: 0.10,
                futility: 0.08,
                bitrot: 0.08,
                pitch_st: 0.0,
                ..Default::default()
            }))
        },
    },
    FxFactoryPreset {
        name: "Dial-Up Telecom",
        mix: 0.85,
        build: || {
            FxSlotParams::Databend(Box::new(DatabendParams {
                paint_grid: paint_grid_bands(),
                paint_amt: 0.62,
                telecom_amt: 0.88,
                telecom_loss: 0.42,
                decimate: 0.34,
                bitcrush: 0.28,
                futility: 0.22,
                bitrot: 0.16,
                pitch_st: 0.0,
                ..Default::default()
            }))
        },
    },
    FxFactoryPreset {
        name: "Bitrot Cassette",
        mix: 0.68,
        build: || {
            FxSlotParams::Databend(Box::new(DatabendParams {
                paint_grid: paint_grid_wave(),
                paint_amt: 0.35,
                telecom_amt: 0.36,
                telecom_loss: 0.18,
                decimate: 0.42,
                bitcrush: 0.38,
                futility: 0.46,
                bitrot: 0.74,
                pitch_st: -2.0,
                ..Default::default()
            }))
        },
    },
    FxFactoryPreset {
        name: "Formant Choir",
        mix: 0.76,
        build: || {
            FxSlotParams::Databend(Box::new(DatabendParams {
                paint_grid: paint_grid_diag(),
                paint_amt: 0.84,
                telecom_amt: 0.08,
                telecom_loss: 0.0,
                decimate: 0.04,
                bitcrush: 0.04,
                futility: 0.05,
                bitrot: 0.04,
                pitch_st: 7.0,
                pitch_formant: 0.45,
                ..Default::default()
            }))
        },
    },
    FxFactoryPreset {
        name: "Glitch Matrix",
        mix: 0.90,
        build: || {
            FxSlotParams::Databend(Box::new(DatabendParams {
                paint_grid: paint_grid_checker(),
                paint_amt: 0.92,
                telecom_amt: 0.30,
                telecom_loss: 0.35,
                decimate: 0.56,
                bitcrush: 0.52,
                futility: 0.38,
                bitrot: 0.64,
                pitch_st: 12.0,
                pitch_quantize: 0.65,
                ..Default::default()
            }))
        },
    },
];

const FURNACE_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "Warm Console",
        mix: 0.55,
        build: || {
            FxSlotParams::Furnace(FurnaceParams {
                mode: FurnaceMode::WarmTube,
                band: FurnaceBand::Full,
                drive: 0.34,
                bias: 0.12,
                feedback: 0.0,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Analog Tape Glue",
        mix: 0.65,
        build: || {
            FxSlotParams::Furnace(FurnaceParams {
                mode: FurnaceMode::AnalogTape,
                band: FurnaceBand::Full,
                drive: 0.48,
                bias: -0.08,
                feedback: 0.08,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Screaming Fuzz",
        mix: 0.72,
        build: || {
            FxSlotParams::Furnace(FurnaceParams {
                mode: FurnaceMode::ScreamFuzz,
                band: FurnaceBand::Mids,
                drive: 0.82,
                bias: 0.28,
                feedback: 0.24,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Sine Sub Fold",
        mix: 0.62,
        build: || {
            FxSlotParams::Furnace(FurnaceParams {
                mode: FurnaceMode::SineFold,
                band: FurnaceBand::Lows,
                drive: 0.68,
                bias: 0.0,
                feedback: 0.12,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Crispy Air Drive",
        mix: 0.48,
        build: || {
            FxSlotParams::Furnace(FurnaceParams {
                mode: FurnaceMode::DiodeClip,
                band: FurnaceBand::Highs,
                drive: 0.62,
                bias: 0.16,
                feedback: 0.0,
                ..Default::default()
            })
        },
    },
];

const SHAPER_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "4/4 Sidechain Duck",
        mix: 0.90,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_4,
                target: ShaperTarget::Volume,
                depth: 0.86,
                smooth: 0.26,
                curve: SHAPER_DUCK,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Classic Half-Time (1/2)",
        mix: 1.0,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_2,
                target: ShaperTarget::HalfTime,
                depth: 1.0,
                smooth: 0.18,
                curve: SHAPER_HALF,
                band: FurnaceBand::Full,
                res_tone: 0.42,
            })
        },
    },
    FxFactoryPreset {
        name: "Melody Half-Time (Highs)",
        mix: 0.85,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::Bar1,
                target: ShaperTarget::HalfTime,
                depth: 0.92,
                smooth: 0.24,
                curve: SHAPER_HALF,
                band: FurnaceBand::Highs,
                res_tone: 0.48,
            })
        },
    },
    FxFactoryPreset {
        name: "Vinyl Tape Stop",
        mix: 1.0,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_2,
                target: ShaperTarget::TapeStop,
                depth: 1.0,
                smooth: 0.10,
                curve: SHAPER_HALF,
                band: FurnaceBand::Full,
                res_tone: 0.45,
            })
        },
    },
    FxFactoryPreset {
        name: "Backwards Slice",
        mix: 0.90,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_2,
                target: ShaperTarget::Reverse,
                depth: 1.0,
                smooth: 0.22,
                curve: SHAPER_HALF,
                band: FurnaceBand::Full,
                res_tone: 0.35,
            })
        },
    },
    FxFactoryPreset {
        name: "Stereo Auto-Pan",
        mix: 0.85,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_4,
                target: ShaperTarget::Pan,
                depth: 0.88,
                smooth: 0.35,
                curve: SHAPER_SWELL,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Trance Gate",
        mix: 0.85,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_2,
                target: ShaperTarget::Volume,
                depth: 0.92,
                smooth: 0.10,
                curve: SHAPER_GATE,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Saw Filter Pump",
        mix: 0.80,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_8,
                target: ShaperTarget::Filter,
                depth: 0.78,
                smooth: 0.22,
                curve: SHAPER_SAW,
                res_tone: 0.42,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Slow Ambient Swell",
        mix: 0.75,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::Bar1,
                target: ShaperTarget::VolFilter,
                depth: 0.68,
                smooth: 0.54,
                curve: SHAPER_SWELL,
                ..Default::default()
            })
        },
    },
    FxFactoryPreset {
        name: "Stutter Chop",
        mix: 0.88,
        build: || {
            FxSlotParams::Shaper(ShaperParams {
                rate: ShaperRate::D1_4,
                target: ShaperTarget::Volume,
                depth: 0.94,
                smooth: 0.06,
                curve: SHAPER_CHOP,
                ..Default::default()
            })
        },
    },
];

const REVERB_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "Cathedral Shimmer",
        mix: 0.48,
        build: || {
            FxSlotParams::Reverb(ReverbParams {
                size: 0.94,
                decay: 0.90,
                damp: 0.26,
                shimmer: 0.58,
                modulation: 0.48,
                predelay_ms: 42.0,
                lowcut: 160.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Tight Studio Plate",
        mix: 0.28,
        build: || {
            FxSlotParams::Reverb(ReverbParams {
                size: 0.44,
                decay: 0.36,
                damp: 0.52,
                shimmer: 0.0,
                modulation: 0.18,
                predelay_ms: 12.0,
                lowcut: 190.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Dark Abyss",
        mix: 0.56,
        build: || {
            FxSlotParams::Reverb(ReverbParams {
                size: 0.96,
                decay: 0.92,
                damp: 0.82,
                shimmer: 0.12,
                modulation: 0.55,
                predelay_ms: 58.0,
                lowcut: 100.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Bright Air Hall",
        mix: 0.36,
        build: || {
            FxSlotParams::Reverb(ReverbParams {
                size: 0.78,
                decay: 0.68,
                damp: 0.18,
                shimmer: 0.20,
                modulation: 0.34,
                predelay_ms: 28.0,
                lowcut: 240.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Frozen Cloud Tail",
        mix: 0.62,
        build: || {
            FxSlotParams::Reverb(ReverbParams {
                size: 1.0,
                decay: 0.98,
                damp: 0.34,
                shimmer: 0.42,
                modulation: 0.66,
                predelay_ms: 65.0,
                lowcut: 140.0,
            })
        },
    },
];

const DELAY_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "Ping-Pong 1/8",
        mix: 0.36,
        build: || {
            FxSlotParams::Delay(DelayParams {
                sync: SyncDiv::D1_8,
                time_ms: 250.0,
                feedback: 0.52,
                pingpong: 0.92,
                damp: 0.34,
                wow: 0.14,
                duck: 0.22,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Dub Tape 1/4",
        mix: 0.42,
        build: || {
            FxSlotParams::Delay(DelayParams {
                sync: SyncDiv::D1_4,
                time_ms: 500.0,
                feedback: 0.70,
                pingpong: 0.45,
                damp: 0.68,
                wow: 0.56,
                duck: 0.28,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Tight Slapback",
        mix: 0.30,
        build: || {
            FxSlotParams::Delay(DelayParams {
                sync: SyncDiv::Free,
                time_ms: 88.0,
                feedback: 0.18,
                pingpong: 0.60,
                damp: 0.48,
                wow: 0.10,
                duck: 0.0,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Dotted 1/8 Duck",
        mix: 0.38,
        build: || {
            FxSlotParams::Delay(DelayParams {
                sync: SyncDiv::D1_8T,
                time_ms: 375.0,
                feedback: 0.60,
                pingpong: 0.85,
                damp: 0.40,
                wow: 0.22,
                duck: 0.68,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Ambient Wash",
        mix: 0.48,
        build: || {
            FxSlotParams::Delay(DelayParams {
                sync: SyncDiv::D1_2,
                time_ms: 750.0,
                feedback: 0.78,
                pingpong: 0.88,
                damp: 0.52,
                wow: 0.40,
                duck: 0.16,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
];

const GRAIN_DELAY_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "Octave Shimmer",
        mix: 0.44,
        build: || {
            FxSlotParams::GrainDelay(GrainDelayParams {
                sync: SyncDiv::D1_8,
                time_ms: 260.0,
                size_ms: 95.0,
                pitch: 12.0,
                feedback: 0.48,
                scatter: 0.58,
                reverse: 0.18,
                spread: 0.86,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Reverse Swirl",
        mix: 0.50,
        build: || {
            FxSlotParams::GrainDelay(GrainDelayParams {
                sync: SyncDiv::D1_4,
                time_ms: 360.0,
                size_ms: 145.0,
                pitch: 0.0,
                feedback: 0.44,
                scatter: 0.72,
                reverse: 0.94,
                spread: 0.92,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Micro Scatter",
        mix: 0.42,
        build: || {
            FxSlotParams::GrainDelay(GrainDelayParams {
                sync: SyncDiv::D1_32,
                time_ms: 92.0,
                size_ms: 36.0,
                pitch: 7.0,
                feedback: 0.34,
                scatter: 0.88,
                reverse: 0.32,
                spread: 0.96,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Rhythmic 1/16",
        mix: 0.46,
        build: || {
            FxSlotParams::GrainDelay(GrainDelayParams {
                sync: SyncDiv::D1_16,
                time_ms: 125.0,
                size_ms: 62.0,
                pitch: 12.0,
                feedback: 0.56,
                scatter: 0.22,
                reverse: 0.10,
                spread: 0.74,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
    FxFactoryPreset {
        name: "Detuned Halo",
        mix: 0.38,
        build: || {
            FxSlotParams::GrainDelay(GrainDelayParams {
                sync: SyncDiv::D1_8,
                time_ms: 210.0,
                size_ms: 130.0,
                pitch: -12.0,
                feedback: 0.42,
                scatter: 0.64,
                reverse: 0.38,
                spread: 0.90,
                hz_mode: false,
                rate_hz: 4.0,
            })
        },
    },
];

const MOD_SPACE_PRESETS: &[FxFactoryPreset] = &[
    FxFactoryPreset {
        name: "Lush Chorus",
        mix: 0.48,
        build: || {
            FxSlotParams::ModSpace(ModSpaceParams {
                mode: ModMode::Chorus,
                rate: 0.62,
                depth: 0.58,
                feedback: 0.18,
                tone: 0.14,
                width: 1.45,
            })
        },
    },
    FxFactoryPreset {
        name: "Vintage Ensemble",
        mix: 0.52,
        build: || {
            FxSlotParams::ModSpace(ModSpaceParams {
                mode: ModMode::Ensemble,
                rate: 0.85,
                depth: 0.68,
                feedback: 0.24,
                tone: 0.05,
                width: 1.62,
            })
        },
    },
    FxFactoryPreset {
        name: "Jet Flanger",
        mix: 0.46,
        build: || {
            FxSlotParams::ModSpace(ModSpaceParams {
                mode: ModMode::Flanger,
                rate: 0.38,
                depth: 0.78,
                feedback: 0.72,
                tone: 0.22,
                width: 1.25,
            })
        },
    },
    FxFactoryPreset {
        name: "Deep Phaser",
        mix: 0.54,
        build: || {
            FxSlotParams::ModSpace(ModSpaceParams {
                mode: ModMode::Phaser,
                rate: 0.48,
                depth: 0.82,
                feedback: 0.58,
                tone: -0.06,
                width: 1.32,
            })
        },
    },
    FxFactoryPreset {
        name: "Haas Widener",
        mix: 0.64,
        build: || {
            FxSlotParams::ModSpace(ModSpaceParams {
                mode: ModMode::HaasWide,
                rate: 0.25,
                depth: 0.24,
                feedback: 0.0,
                tone: 0.10,
                width: 1.85,
            })
        },
    },
];

pub fn fx_factory_presets(kind: FxKind) -> &'static [FxFactoryPreset] {
    match kind {
        FxKind::Databend => DATABEND_PRESETS,
        FxKind::Furnace => FURNACE_PRESETS,
        FxKind::Shaper => SHAPER_PRESETS,
        FxKind::Reverb => REVERB_PRESETS,
        FxKind::Delay => DELAY_PRESETS,
        FxKind::GrainDelay => GRAIN_DELAY_PRESETS,
        FxKind::ModSpace => MOD_SPACE_PRESETS,
    }
}
