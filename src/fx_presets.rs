//! Curated factory presets for every individual FX card kind (5 per FX = 35 presets).

use crate::dsp::databend::{
    paint_grid_bands, paint_grid_checker, paint_grid_diag, paint_grid_full, paint_grid_wave,
    DatabendParams,
};
use crate::dsp::post::{
    shaper_slot_preset, DelayParams, FurnaceParams, GrainDelayParams, ModSpaceParams, ReverbParams,
    ShaperParams,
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
    FxFactoryPreset { name: "Radio Static", mix: 0.50, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_bands(), paint_amt: 0.45, telecom_amt: 0.72, telecom_loss: 0.28, decimate: 0.22, bitcrush: 0.14, ..Default::default() })) },
    FxFactoryPreset { name: "Glass Matrix", mix: 0.55, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_wave(), paint_amt: 0.90, telecom_amt: 0.10, decimate: 0.08, bitcrush: 0.06, pitch_st: 12.0, ..Default::default() })) },
    FxFactoryPreset { name: "Lost Packets", mix: 0.62, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_checker(), paint_amt: 0.40, telecom_amt: 0.58, telecom_loss: 0.78, decimate: 0.18, bitrot: 0.52, ..Default::default() })) },
    FxFactoryPreset { name: "Arcade Alias", mix: 0.50, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_full(), paint_amt: 0.20, decimate: 0.74, bitcrush: 0.62, futility: 0.30, ..Default::default() })) },
    FxFactoryPreset { name: "Submarine Codec", mix: 0.58, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_wave(), paint_amt: 0.65, telecom_amt: 0.84, telecom_loss: 0.22, pitch_st: -7.0, pitch_formant: -0.4, ..Default::default() })) },
    FxFactoryPreset { name: "Step Choir High", mix: 0.52, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_diag(), paint_amt: 0.88, pitch_st: 7.0, pitch_formant: 0.55, pitch_quantize: 0.82, ..Default::default() })) },
    FxFactoryPreset { name: "Broken Modem", mix: 0.70, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_checker(), paint_amt: 0.74, telecom_amt: 0.92, telecom_loss: 0.56, decimate: 0.58, bitcrush: 0.48, bitrot: 0.44, ..Default::default() })) },
    FxFactoryPreset { name: "Soft Bit Dust", mix: 0.42, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_wave(), paint_amt: 0.30, decimate: 0.24, decimate_smooth: 0.72, bitcrush: 0.26, futility: 0.28, ..Default::default() })) },
    FxFactoryPreset { name: "Tape Drop Glitch", mix: 0.56, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_bands(), paint_amt: 0.50, telecom_loss: 0.42, bitrot: 0.82, decimate: 0.28, ..Default::default() })) },
    FxFactoryPreset { name: "Octave Shards", mix: 0.60, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_diag(), paint_amt: 0.80, pitch_st: 12.0, pitch_quantize: 0.95, bitcrush: 0.22, ..Default::default() })) },
    FxFactoryPreset { name: "Crushed Drums", mix: 0.48, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_full(), paint_amt: 0.10, decimate: 0.48, bitcrush: 0.54, futility: 0.42, ..Default::default() })) },
    FxFactoryPreset { name: "Spectral Comb", mix: 0.64, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_bands(), paint_amt: 0.96, telecom_amt: 0.24, pitch_formant: 0.32, ..Default::default() })) },
    FxFactoryPreset { name: "VHS Warble", mix: 0.52, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_wave(), paint_amt: 0.42, telecom_amt: 0.46, bitrot: 0.66, decimate: 0.30, decimate_smooth: 0.55, ..Default::default() })) },
    FxFactoryPreset { name: "Pixel Hats", mix: 0.54, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_checker(), paint_amt: 0.72, decimate: 0.64, bitcrush: 0.42, pitch_st: 5.0, ..Default::default() })) },
    FxFactoryPreset { name: "Ghost Formant", mix: 0.50, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_diag(), paint_amt: 0.76, telecom_amt: 0.38, pitch_st: -5.0, pitch_formant: 0.72, ..Default::default() })) },
    FxFactoryPreset { name: "Chip Arpeggio", mix: 0.68, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_checker(), paint_amt: 0.85, decimate: 0.80, bitcrush: 0.74, pitch_quantize: 0.90, ..Default::default() })) },
    FxFactoryPreset { name: "Data Haze", mix: 0.44, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_wave(), paint_amt: 0.58, telecom_amt: 0.32, telecom_loss: 0.16, futility: 0.36, ..Default::default() })) },
    FxFactoryPreset { name: "Deep Rot Bass", mix: 0.50, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_full(), paint_amt: 0.18, decimate: 0.36, bitcrush: 0.44, bitrot: 0.58, pitch_st: -12.0, ..Default::default() })) },
    FxFactoryPreset { name: "Signal Decay", mix: 0.62, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_bands(), paint_amt: 0.68, telecom_amt: 0.66, telecom_loss: 0.68, bitrot: 0.48, ..Default::default() })) },
    FxFactoryPreset { name: "Crystal Codec", mix: 0.46, build: || FxSlotParams::Databend(Box::new(DatabendParams { paint_grid: paint_grid_diag(), paint_amt: 0.70, telecom_amt: 0.28, decimate: 0.14, pitch_st: 7.0, ..Default::default() })) },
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
    FxFactoryPreset { name: "Velvet Tube", mix: 0.48, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::WarmTube, band: FurnaceBand::Full, drive: 0.34, bias: 0.08, ..Default::default() }) },
    FxFactoryPreset { name: "Punchy Tape", mix: 0.52, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::AnalogTape, band: FurnaceBand::Full, drive: 0.46, bias: 0.04, ..Default::default() }) },
    FxFactoryPreset { name: "Low End Glue", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::AnalogTape, band: FurnaceBand::Lows, drive: 0.58, bias: 0.10, ..Default::default() }) },
    FxFactoryPreset { name: "Mid Bite", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::DiodeClip, band: FurnaceBand::Mids, drive: 0.55, bias: -0.06, ..Default::default() }) },
    FxFactoryPreset { name: "Brickwall Grit", mix: 0.42, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::HardClip, band: FurnaceBand::Full, drive: 0.78, bias: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "West Coast Fold", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::SineFold, band: FurnaceBand::Full, drive: 0.68, bias: 0.18, ..Default::default() }) },
    FxFactoryPreset { name: "Triangle Folder", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::TriFold, band: FurnaceBand::Mids, drive: 0.64, bias: -0.14, ..Default::default() }) },
    FxFactoryPreset { name: "Octave Fuzz", mix: 0.48, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::FullRectify, band: FurnaceBand::Full, drive: 0.72, bias: 0.05, ..Default::default() }) },
    FxFactoryPreset { name: "Half Diode", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::HalfRectify, band: FurnaceBand::Mids, drive: 0.58, bias: 0.12, ..Default::default() }) },
    FxFactoryPreset { name: "Digital Fry", mix: 0.46, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::BitCrush, band: FurnaceBand::Highs, drive: 0.74, bias: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Scream Lead", mix: 0.52, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::ScreamFuzz, band: FurnaceBand::Full, drive: 0.80, bias: 0.22, feedback: 0.24, ..Default::default() }) },
    FxFactoryPreset { name: "Slew Smear", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::SlewGrit, band: FurnaceBand::Full, drive: 0.66, bias: -0.10, ..Default::default() }) },
    FxFactoryPreset { name: "Phase Scorch", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::PhaseWarp, band: FurnaceBand::Full, drive: 0.62, bias: 0.28, feedback: 0.16, ..Default::default() }) },
    FxFactoryPreset { name: "808 Sub Heat", mix: 0.55, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::WarmTube, band: FurnaceBand::Lows, drive: 0.72, bias: 0.24, ..Default::default() }) },
    FxFactoryPreset { name: "Vocal Presence", mix: 0.36, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::WarmTube, band: FurnaceBand::Highs, drive: 0.38, bias: 0.12, ..Default::default() }) },
    FxFactoryPreset { name: "Snare Crack", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::HardClip, band: FurnaceBand::Mids, drive: 0.66, bias: 0.04, ..Default::default() }) },
    FxFactoryPreset { name: "Growl Feedback", mix: 0.44, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::ScreamFuzz, band: FurnaceBand::Lows, drive: 0.68, bias: -0.20, feedback: 0.46, ..Default::default() }) },
    FxFactoryPreset { name: "Shimmer Fold", mix: 0.42, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::SineFold, band: FurnaceBand::Highs, drive: 0.54, bias: 0.08, ..Default::default() }) },
    FxFactoryPreset { name: "Dusty Preamp", mix: 0.50, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::SlewGrit, band: FurnaceBand::Mids, drive: 0.48, bias: 0.18, ..Default::default() }) },
    FxFactoryPreset { name: "Warp Chaos", mix: 0.46, build: || FxSlotParams::Furnace(FurnaceParams { mode: FurnaceMode::PhaseWarp, band: FurnaceBand::Full, drive: 0.88, bias: -0.32, feedback: 0.38, ..Default::default() }) },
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
                ..Default::default()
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
                ..Default::default()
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
                ..Default::default()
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
                ..Default::default()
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
    FxFactoryPreset { name: "Slot: Half-Time", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(0); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 0, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Vinyl Brake", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(1); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 1, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Reverse Chop", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(2); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 2, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Stutter Roll", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(3); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 3, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Scratch Wave", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(4); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 4, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Gate Trance", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(5); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 5, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Pump Duck", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(6); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_4, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 6, ..Default::default() }) } },
    FxFactoryPreset { name: "Slot: Full Glitch", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(7); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, active_slot: 7, ..Default::default() }) } },
    FxFactoryPreset { name: "Top Half-Time", mix: 0.50, build: || { let (tc, vc, st, td, vd, rr) = shaper_slot_preset(0); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, band: FurnaceBand::Highs, time_curve: tc, curve: vc, steps: st, time_depth: td, vol_depth: vd, retrig_rate: rr, ..Default::default() }) } },
    FxFactoryPreset { name: "Fast 1/8 Retrig", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, steps: [0, 4, 0, 4, 0, 4, 0, 4, 0, 4, 4, 0, 0, 4, 4, 4], retrig_rate: 0.80, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Crush Breakdown", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, steps: [0, 0, 6, 0, 6, 6, 0, 0, 0, 6, 0, 6, 6, 6, 2, 2], retrig_rate: 0.65, res_tone: 0.75, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Backmask Melody", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, steps: [3, 3, 3, 3, 0, 0, 3, 3, 3, 3, 0, 0, 3, 3, 3, 3], smooth: 0.42, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Bar End Brake", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar2, steps: [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 2], res_tone: 0.62, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Mid Scratch Cut", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, band: FurnaceBand::Mids, steps: [5, 0, 7, 5, 0, 5, 7, 0, 5, 0, 5, 5, 0, 7, 5, 0], retrig_rate: 0.72, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Triplet Flip", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, steps: [1, 0, 3, 4, 0, 1, 3, 0, 4, 0, 1, 3, 4, 0, 2, 0], retrig_rate: 0.55, time_depth: 0.35, ..Default::default() }) },
    FxFactoryPreset { name: "Dual Duck+Half", mix: 0.50, build: || { let (tc, _, st, td, _, rr) = shaper_slot_preset(0); FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, time_curve: tc, curve: SHAPER_DUCK, steps: st, time_depth: td * 0.75, vol_depth: 0.75, retrig_rate: rr, ..Default::default() }) } },
    FxFactoryPreset { name: "LP Pump Sweep", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_4, target: ShaperTarget::Filter, depth: 0.85, res_tone: 0.48, curve: SHAPER_SWELL, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "HP Risers", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::Bar1, target: ShaperTarget::FilterHp, depth: 0.82, res_tone: 0.52, curve: SHAPER_SAW, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Stereo Bounce", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_4, target: ShaperTarget::Pan, depth: 0.88, curve: SHAPER_SWELL, time_depth: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Glitch Percussion", mix: 0.50, build: || FxSlotParams::Shaper(ShaperParams { rate: ShaperRate::D1_2, steps: [4, 7, 6, 0, 5, 0, 4, 7, 3, 6, 0, 4, 7, 5, 2, 6], retrig_rate: 0.86, res_tone: 0.68, time_depth: 0.25, ..Default::default() }) },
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
    FxFactoryPreset { name: "Small Studio", mix: 0.40, build: || FxSlotParams::Reverb(ReverbParams { size: 0.30, decay: 0.32, damp: 0.55, shimmer: 0.0, modulation: 0.12, predelay_ms: 6.0, lowcut: 180.0 }) },
    FxFactoryPreset { name: "Tiled Bathroom", mix: 0.46, build: || FxSlotParams::Reverb(ReverbParams { size: 0.24, decay: 0.44, damp: 0.18, shimmer: 0.0, modulation: 0.18, predelay_ms: 2.0, lowcut: 240.0 }) },
    FxFactoryPreset { name: "Vocal Plate", mix: 0.42, build: || FxSlotParams::Reverb(ReverbParams { size: 0.56, decay: 0.58, damp: 0.38, shimmer: 0.12, modulation: 0.28, predelay_ms: 28.0, lowcut: 220.0 }) },
    FxFactoryPreset { name: "Dark Chamber", mix: 0.48, build: || FxSlotParams::Reverb(ReverbParams { size: 0.62, decay: 0.68, damp: 0.78, shimmer: 0.0, modulation: 0.24, predelay_ms: 14.0, lowcut: 120.0 }) },
    FxFactoryPreset { name: "Neon Hall", mix: 0.52, build: || FxSlotParams::Reverb(ReverbParams { size: 0.82, decay: 0.76, damp: 0.22, shimmer: 0.34, modulation: 0.54, predelay_ms: 34.0, lowcut: 160.0 }) },
    FxFactoryPreset { name: "Orbit Shimmer", mix: 0.58, build: || FxSlotParams::Reverb(ReverbParams { size: 0.96, decay: 0.94, damp: 0.20, shimmer: 0.78, modulation: 0.64, predelay_ms: 48.0, lowcut: 200.0 }) },
    FxFactoryPreset { name: "Snare Room", mix: 0.40, build: || FxSlotParams::Reverb(ReverbParams { size: 0.44, decay: 0.38, damp: 0.42, shimmer: 0.0, modulation: 0.16, predelay_ms: 12.0, lowcut: 260.0 }) },
    FxFactoryPreset { name: "Drum Warehouse", mix: 0.50, build: || FxSlotParams::Reverb(ReverbParams { size: 0.88, decay: 0.66, damp: 0.48, shimmer: 0.0, modulation: 0.32, predelay_ms: 22.0, lowcut: 140.0 }) },
    FxFactoryPreset { name: "Air Halo", mix: 0.50, build: || FxSlotParams::Reverb(ReverbParams { size: 0.76, decay: 0.82, damp: 0.14, shimmer: 0.62, modulation: 0.46, predelay_ms: 52.0, lowcut: 380.0 }) },
    FxFactoryPreset { name: "Deep Abyss", mix: 0.60, build: || FxSlotParams::Reverb(ReverbParams { size: 1.0, decay: 0.97, damp: 0.72, shimmer: 0.14, modulation: 0.58, predelay_ms: 82.0, lowcut: 80.0 }) },
    FxFactoryPreset { name: "Wood Closet", mix: 0.38, build: || FxSlotParams::Reverb(ReverbParams { size: 0.18, decay: 0.24, damp: 0.68, shimmer: 0.0, modulation: 0.08, predelay_ms: 4.0, lowcut: 160.0 }) },
    FxFactoryPreset { name: "Chorus Hall", mix: 0.50, build: || FxSlotParams::Reverb(ReverbParams { size: 0.78, decay: 0.72, damp: 0.36, shimmer: 0.18, modulation: 0.88, predelay_ms: 26.0, lowcut: 150.0 }) },
    FxFactoryPreset { name: "Metallic Tank", mix: 0.46, build: || FxSlotParams::Reverb(ReverbParams { size: 0.52, decay: 0.74, damp: 0.08, shimmer: 0.26, modulation: 0.14, predelay_ms: 8.0, lowcut: 280.0 }) },
    FxFactoryPreset { name: "Soft Bloom", mix: 0.54, build: || FxSlotParams::Reverb(ReverbParams { size: 0.84, decay: 0.80, damp: 0.52, shimmer: 0.28, modulation: 0.44, predelay_ms: 74.0, lowcut: 190.0 }) },
    FxFactoryPreset { name: "Piano Concert", mix: 0.48, build: || FxSlotParams::Reverb(ReverbParams { size: 0.74, decay: 0.68, damp: 0.34, shimmer: 0.06, modulation: 0.30, predelay_ms: 36.0, lowcut: 130.0 }) },
    FxFactoryPreset { name: "Subtle Glue", mix: 0.28, build: || FxSlotParams::Reverb(ReverbParams { size: 0.40, decay: 0.36, damp: 0.60, shimmer: 0.0, modulation: 0.20, predelay_ms: 16.0, lowcut: 220.0 }) },
    FxFactoryPreset { name: "Ice Cavern", mix: 0.58, build: || FxSlotParams::Reverb(ReverbParams { size: 0.92, decay: 0.90, damp: 0.12, shimmer: 0.84, modulation: 0.52, predelay_ms: 42.0, lowcut: 340.0 }) },
    FxFactoryPreset { name: "Long Pre-Echo", mix: 0.50, build: || FxSlotParams::Reverb(ReverbParams { size: 0.70, decay: 0.70, damp: 0.40, shimmer: 0.18, modulation: 0.38, predelay_ms: 112.0, lowcut: 200.0 }) },
    FxFactoryPreset { name: "Warm Chapel", mix: 0.50, build: || FxSlotParams::Reverb(ReverbParams { size: 0.80, decay: 0.82, damp: 0.62, shimmer: 0.08, modulation: 0.26, predelay_ms: 30.0, lowcut: 110.0 }) },
    FxFactoryPreset { name: "Silk Horizon", mix: 0.62, build: || FxSlotParams::Reverb(ReverbParams { size: 0.98, decay: 0.95, damp: 0.30, shimmer: 0.54, modulation: 0.72, predelay_ms: 56.0, lowcut: 170.0 }) },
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
    FxFactoryPreset { name: "Tight 1/16", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_16, feedback: 0.42, pingpong: 0.78, damp: 0.28, wow: 0.10, duck: 0.18, ..Default::default() }) },
    FxFactoryPreset { name: "Dub 1/4T", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_8T, feedback: 0.72, pingpong: 0.62, damp: 0.64, wow: 0.38, duck: 0.34, ..Default::default() }) },
    FxFactoryPreset { name: "Wide 1/32", mix: 0.42, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_32, feedback: 0.28, pingpong: 0.96, damp: 0.22, wow: 0.08, duck: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Warm Half Bar", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_2, feedback: 0.66, pingpong: 0.52, damp: 0.58, wow: 0.44, duck: 0.24, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 2.5 Echo", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 2.5, feedback: 0.54, pingpong: 0.74, damp: 0.34, wow: 0.20, duck: 0.20, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 6.0 Flutter", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 6.0, feedback: 0.60, pingpong: 0.88, damp: 0.42, wow: 0.48, duck: 0.15, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 12.0 Comb", mix: 0.46, build: || FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 12.0, feedback: 0.72, pingpong: 0.50, damp: 0.26, wow: 0.16, duck: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Infinite Tape", mix: 0.52, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_4, feedback: 0.90, pingpong: 0.64, damp: 0.54, wow: 0.62, duck: 0.30, ..Default::default() }) },
    FxFactoryPreset { name: "Ducked Lead 1/4", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_4, feedback: 0.58, pingpong: 0.72, damp: 0.36, wow: 0.18, duck: 0.82, ..Default::default() }) },
    FxFactoryPreset { name: "Mono Vintage", mix: 0.48, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_8, feedback: 0.46, pingpong: 0.0, damp: 0.72, wow: 0.54, duck: 0.12, ..Default::default() }) },
    FxFactoryPreset { name: "Triplet Bounce", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_16T, feedback: 0.52, pingpong: 0.92, damp: 0.30, wow: 0.12, duck: 0.22, ..Default::default() }) },
    FxFactoryPreset { name: "Dark Whole Bar", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_1, feedback: 0.62, pingpong: 0.80, damp: 0.76, wow: 0.36, duck: 0.40, ..Default::default() }) },
    FxFactoryPreset { name: "Wobbly Cassette", mix: 0.52, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_8, feedback: 0.64, pingpong: 0.42, damp: 0.62, wow: 0.92, duck: 0.18, ..Default::default() }) },
    FxFactoryPreset { name: "Clean Digital", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_4, feedback: 0.50, pingpong: 0.85, damp: 0.04, wow: 0.0, duck: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 1.2 Horizon", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 1.2, feedback: 0.68, pingpong: 0.76, damp: 0.48, wow: 0.28, duck: 0.26, ..Default::default() }) },
    FxFactoryPreset { name: "Snare Slap", mix: 0.44, build: || FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 9.5, feedback: 0.24, pingpong: 0.68, damp: 0.38, wow: 0.06, duck: 0.0, ..Default::default() }) },
    FxFactoryPreset { name: "Crisp Ping 1/16", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_16, feedback: 0.56, pingpong: 1.0, damp: 0.12, wow: 0.04, duck: 0.32, ..Default::default() }) },
    FxFactoryPreset { name: "Lo-Fi Trail", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_8T, feedback: 0.66, pingpong: 0.58, damp: 0.84, wow: 0.68, duck: 0.20, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 4.0 Groove", mix: 0.50, build: || FxSlotParams::Delay(DelayParams { hz_mode: true, rate_hz: 4.0, feedback: 0.48, pingpong: 0.82, damp: 0.32, wow: 0.24, duck: 0.36, ..Default::default() }) },
    FxFactoryPreset { name: "Echo Wash", mix: 0.56, build: || FxSlotParams::Delay(DelayParams { sync: SyncDiv::D1_2, feedback: 0.82, pingpong: 0.90, damp: 0.46, wow: 0.52, duck: 0.44, ..Default::default() }) },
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
    FxFactoryPreset { name: "Octave Sparkle", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_8, size_ms: 82.0, pitch: 12.0, feedback: 0.54, scatter: 0.46, reverse: 0.20, spread: 0.92, ..Default::default() }) },
    FxFactoryPreset { name: "Fifth Cloud", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_4, size_ms: 140.0, pitch: 7.0, feedback: 0.58, scatter: 0.62, reverse: 0.32, spread: 0.88, ..Default::default() }) },
    FxFactoryPreset { name: "Sub Drop Echo", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_4, size_ms: 165.0, pitch: -12.0, feedback: 0.48, scatter: 0.42, reverse: 0.14, spread: 0.72, ..Default::default() }) },
    FxFactoryPreset { name: "Reverse Rain", mix: 0.52, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_8T, size_ms: 112.0, pitch: 0.0, feedback: 0.50, scatter: 0.78, reverse: 0.96, spread: 0.96, ..Default::default() }) },
    FxFactoryPreset { name: "Micro Chatter", mix: 0.48, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_32, size_ms: 28.0, pitch: 5.0, feedback: 0.42, scatter: 0.82, reverse: 0.26, spread: 0.94, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 3.0 Swirl", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { hz_mode: true, rate_hz: 3.0, size_ms: 96.0, pitch: 12.0, feedback: 0.52, scatter: 0.68, reverse: 0.44, spread: 0.90, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 8.0 Shards", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { hz_mode: true, rate_hz: 8.0, size_ms: 42.0, pitch: 7.0, feedback: 0.46, scatter: 0.74, reverse: 0.30, spread: 0.96, ..Default::default() }) },
    FxFactoryPreset { name: "Two Oct Up", mix: 0.44, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_8, size_ms: 68.0, pitch: 24.0, feedback: 0.40, scatter: 0.56, reverse: 0.38, spread: 0.98, ..Default::default() }) },
    FxFactoryPreset { name: "Abyssal Grain", mix: 0.52, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_2, size_ms: 220.0, pitch: -24.0, feedback: 0.56, scatter: 0.70, reverse: 0.42, spread: 0.84, ..Default::default() }) },
    FxFactoryPreset { name: "Tight Arp 1/16", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_16, size_ms: 54.0, pitch: 12.0, feedback: 0.64, scatter: 0.14, reverse: 0.05, spread: 0.76, ..Default::default() }) },
    FxFactoryPreset { name: "Lush Smear", mix: 0.54, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_4, size_ms: 240.0, pitch: 0.0, feedback: 0.66, scatter: 0.86, reverse: 0.50, spread: 0.94, ..Default::default() }) },
    FxFactoryPreset { name: "Triplet Shimmer", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_16T, size_ms: 60.0, pitch: 12.0, feedback: 0.52, scatter: 0.34, reverse: 0.22, spread: 0.88, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 1.5 Drift", mix: 0.52, build: || FxSlotParams::GrainDelay(GrainDelayParams { hz_mode: true, rate_hz: 1.5, size_ms: 175.0, pitch: -5.0, feedback: 0.60, scatter: 0.80, reverse: 0.58, spread: 0.92, ..Default::default() }) },
    FxFactoryPreset { name: "Glass Bounce", mix: 0.48, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_8, size_ms: 48.0, pitch: 19.0, feedback: 0.48, scatter: 0.40, reverse: 0.18, spread: 0.94, ..Default::default() }) },
    FxFactoryPreset { name: "Broken Choir", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_4, size_ms: 155.0, pitch: 4.0, feedback: 0.54, scatter: 0.66, reverse: 0.62, spread: 0.90, ..Default::default() }) },
    FxFactoryPreset { name: "Minor Third", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_8T, size_ms: 92.0, pitch: 3.0, feedback: 0.46, scatter: 0.48, reverse: 0.24, spread: 0.86, ..Default::default() }) },
    FxFactoryPreset { name: "Hz 14.0 Buzz", mix: 0.42, build: || FxSlotParams::GrainDelay(GrainDelayParams { hz_mode: true, rate_hz: 14.0, size_ms: 24.0, pitch: 0.0, feedback: 0.36, scatter: 0.90, reverse: 0.40, spread: 1.0, ..Default::default() }) },
    FxFactoryPreset { name: "Warm Reverse", mix: 0.50, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_2, size_ms: 190.0, pitch: -7.0, feedback: 0.52, scatter: 0.50, reverse: 0.88, spread: 0.84, ..Default::default() }) },
    FxFactoryPreset { name: "Hat Scatter", mix: 0.46, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_16, size_ms: 32.0, pitch: 12.0, feedback: 0.40, scatter: 0.78, reverse: 0.36, spread: 0.96, ..Default::default() }) },
    FxFactoryPreset { name: "Nebula Echo", mix: 0.56, build: || FxSlotParams::GrainDelay(GrainDelayParams { sync: SyncDiv::D1_2, size_ms: 250.0, pitch: 12.0, feedback: 0.74, scatter: 0.92, reverse: 0.64, spread: 0.98, ..Default::default() }) },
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
    FxFactoryPreset { name: "Soft Chorus", mix: 0.44, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Chorus, rate: 0.36, depth: 0.38, feedback: 0.12, tone: 0.08, width: 1.28 }) },
    FxFactoryPreset { name: "Wide Dimension", mix: 0.52, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Chorus, rate: 0.95, depth: 0.74, feedback: 0.28, tone: 0.16, width: 1.80 }) },
    FxFactoryPreset { name: "String Ensemble", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Ensemble, rate: 1.25, depth: 0.64, feedback: 0.22, tone: 0.10, width: 1.72 }) },
    FxFactoryPreset { name: "Dark Ensemble", mix: 0.48, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Ensemble, rate: 0.42, depth: 0.72, feedback: 0.32, tone: -0.34, width: 1.54 }) },
    FxFactoryPreset { name: "Laser Flanger", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Flanger, rate: 1.65, depth: 0.92, feedback: 0.80, tone: 0.28, width: 1.40 }) },
    FxFactoryPreset { name: "Slow Jet", mix: 0.46, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Flanger, rate: 0.14, depth: 0.84, feedback: 0.68, tone: 0.14, width: 1.48 }) },
    FxFactoryPreset { name: "Metallic Comb", mix: 0.48, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Flanger, rate: 3.40, depth: 0.68, feedback: 0.82, tone: 0.36, width: 1.20 }) },
    FxFactoryPreset { name: "Warm Phaser", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Phaser, rate: 0.28, depth: 0.68, feedback: 0.42, tone: -0.18, width: 1.36 }) },
    FxFactoryPreset { name: "Spiral Phaser", mix: 0.52, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Phaser, rate: 1.80, depth: 0.94, feedback: 0.76, tone: 0.18, width: 1.64 }) },
    FxFactoryPreset { name: "Liquid Pad", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Ensemble, rate: 0.55, depth: 0.88, feedback: 0.44, tone: 0.04, width: 1.90 }) },
    FxFactoryPreset { name: "Subtle Stereo", mix: 0.38, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::HaasWide, rate: 0.20, depth: 0.16, feedback: 0.0, tone: 0.0, width: 1.42 }) },
    FxFactoryPreset { name: "Ultra Haas", mix: 0.56, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::HaasWide, rate: 0.35, depth: 0.58, feedback: 0.0, tone: 0.18, width: 2.0 }) },
    FxFactoryPreset { name: "Tremble Chorus", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Chorus, rate: 4.80, depth: 0.52, feedback: 0.16, tone: 0.0, width: 1.38 }) },
    FxFactoryPreset { name: "Tape Flange", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Flanger, rate: 0.26, depth: 0.72, feedback: 0.48, tone: -0.26, width: 1.32 }) },
    FxFactoryPreset { name: "Shimmer Phase", mix: 0.48, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Phaser, rate: 0.72, depth: 0.78, feedback: 0.64, tone: 0.42, width: 1.56 }) },
    FxFactoryPreset { name: "Dream Wobble", mix: 0.52, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Chorus, rate: 2.15, depth: 0.86, feedback: 0.36, tone: -0.14, width: 1.74 }) },
    FxFactoryPreset { name: "Choir Spread", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Ensemble, rate: 0.68, depth: 0.54, feedback: 0.18, tone: 0.24, width: 1.88 }) },
    FxFactoryPreset { name: "Hollow Jet", mix: 0.46, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Flanger, rate: 0.52, depth: 0.90, feedback: 0.74, tone: -0.32, width: 1.60 }) },
    FxFactoryPreset { name: "Fast Rotary", mix: 0.50, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Phaser, rate: 5.80, depth: 0.66, feedback: 0.48, tone: 0.12, width: 1.52 }) },
    FxFactoryPreset { name: "Air Ensemble", mix: 0.48, build: || FxSlotParams::ModSpace(ModSpaceParams { mode: ModMode::Ensemble, rate: 1.05, depth: 0.48, feedback: 0.14, tone: 0.48, width: 1.96 }) },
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
