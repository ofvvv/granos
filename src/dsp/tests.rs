use crate::dsp::buffer::{BufferMode, StereoRingBuffer};
use crate::dsp::cloud::{CloudEngine, CloudParamsSnapshot};
use crate::dsp::databend::{DatabendFx, DatabendParams};
use crate::dsp::eval_grain_envelope;
use crate::dsp::post::eval_furnace_curve;
use crate::dsp::quantic::QuanticEngine;
use crate::dsp::rack::{FxKind, RackBridge, RackEngine};
use crate::dsp::recorder::{CaptureRecorder, CaptureState};
use crate::dsp::stretch::{StretchEngine, StretchParamsSnapshot, STRETCH_FFT_SIZE};
use crate::params::{FurnaceMode, OfvGrainParams, PitchScale};
use crate::telemetry::UiTelemetry;
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;

#[test]
fn init_defaults_are_musical_and_clean() {
    let params = OfvGrainParams::default();
    assert_eq!(params.cloud_pitch_spray.value(), 0.0);
    assert_eq!(params.cloud_scale.value(), PitchScale::Octaves);
    assert!(params.stretch_capture.value());
    assert_eq!(params.preset_index_for(crate::params::EngineMode::Cloud), 0);
}

#[test]
fn grain_envelope_endpoints_and_bounds() {
    for (atk, hold, curve) in [
        (0.5, 0.0, 0.0),
        (0.04, 0.0, -0.8),
        (0.85, 0.0, -0.5),
        (0.24, 0.52, 0.0),
        (0.3, 0.25, 0.85),
    ] {
        assert_eq!(eval_grain_envelope(0.0, atk, hold, curve), 0.0);
        assert_eq!(eval_grain_envelope(1.0, atk, hold, curve), 0.0);
        for i in 1..20 {
            let p = i as f32 / 20.0;
            let v = eval_grain_envelope(p, atk, hold, curve);
            assert!(v.is_finite() && (0.0..=1.0).contains(&v), "env out of bounds: {v}");
        }
    }
}

#[test]
fn cloud_respects_max_grains_and_independent_playheads() {
    let sr = 44100.0;
    let mut ring = StereoRingBuffer::new(sr);
    let mut cloud = CloudEngine::new(sr);
    let mut quantic = QuanticEngine::new(sr);
    let tel = UiTelemetry::new();
    let params = OfvGrainParams::default();

    // Default init Cloud (16 grains, 14 Hz, 100 ms) must populate >= 12 grains (not stuck at 0–1!)
    let snap_def = CloudParamsSnapshot::from_params(&params, 120.0);
    for i in 0..22050 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
        ring.push(s, s);
        let (l, r) = cloud.process_sample(&mut ring, &snap_def, &tel);
        assert!(l.is_finite() && r.is_finite());
    }
    let active_def = tel.cloud_active_grains.load(Ordering::Relaxed);
    assert!(
        (12..=16).contains(&active_def),
        "Expected 12..=16 active grains at default Cloud settings, got {active_def}"
    );

    // Changing legacy `density` (1 Hz vs 60 Hz) must NOT starve Cloud's `Grains + Size` count
    cloud.reset();
    let mut snap_low_d = CloudParamsSnapshot::from_params(&params, 120.0);
    snap_low_d.density = 1.0;
    for i in 0..22050 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
        ring.push(s, s);
        let (l, r) = cloud.process_sample(&mut ring, &snap_low_d, &tel);
        assert!(l.is_finite() && r.is_finite());
    }
    let active_low_d = tel.cloud_active_grains.load(Ordering::Relaxed);
    assert!(
        (12..=16).contains(&active_low_d),
        "Expected Grains + Size to stay independent of density=1 Hz, got {active_low_d}"
    );

    // Lowering max_grains cap to 4 must still strictly cap polyphony
    cloud.reset();
    let mut snap = CloudParamsSnapshot::from_params(&params, 120.0);
    snap.max_grains = 4;
    snap.density = 60.0;

    let mut energy = 0.0_f32;
    for i in 0..22050 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
        ring.push(s, s);
        let (l, r) = cloud.process_sample(&mut ring, &snap, &tel);
        assert!(l.is_finite() && r.is_finite());
        energy += l.abs() + r.abs();
    }
    assert!(energy > 1.0);
    assert!(
        tel.cloud_active_grains.load(Ordering::Relaxed) <= 4,
        "Cloud must never exceed max_grains cap"
    );

    // Verify independent playheads
    cloud.sync_head_to(0.12);
    quantic.sync_head_to(0.84);
    ring.set_mode(BufferMode::Frozen);
    assert!((cloud.current_head_norm() - 0.12).abs() < 1e-6);
    assert!((quantic.current_head_norm() - 0.84).abs() < 1e-6);
}

#[test]
fn databend_2d_paint_and_all_sections_are_stable() {
    let sr = 48000.0;
    let mut fx = DatabendFx::new(sr);
    let tel = UiTelemetry::new();
    let p = DatabendParams {
        paint_amt: 0.85,
        telecom_amt: 0.78,
        telecom_loss: 0.45,
        pitch_st: 5.0,
        pitch_formant: -0.6,
        pitch_quantize: 0.7,
        decimate: 0.65,
        decimate_smooth: 0.35,
        bitcrush: 0.62,
        futility: 0.55,
        bitrot: 0.75,
        ..Default::default()
    };

    let mut energy = 0.0_f32;
    for i in 0..24000 {
        let s = (TAU * 330.0 * i as f32 / sr).sin() * 0.55;
        let (l, r) = fx.process_sample(s, -s, &p, 120.0, Some(i as i64), &tel);
        assert!(l.is_finite() && r.is_finite(), "Databend NaN/Inf at {i}");
        assert!(l.abs() < 2.0 && r.abs() < 2.0, "Databend blew up at {i}");
        energy += l.abs() + r.abs();
    }
    assert!(energy > 1.0);
}

#[test]
fn spectral_stretch_16384_ola_and_wide_capture_are_smooth() {
    let sr = 44100.0;
    let mut ring = StereoRingBuffer::new(sr);
    let mut stretch = StretchEngine::new();
    let tel = UiTelemetry::new();
    let params = OfvGrainParams::default();
    let snap = StretchParamsSnapshot::from_params(&params);

    for i in 0..44100 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.35
            + (TAU * 330.0 * i as f32 / sr).sin() * 0.25;
        ring.push(s, s);
    }

    let mut energy = 0.0_f32;
    for i in 0..(STRETCH_FFT_SIZE * 2) {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.35;
        ring.push(s, s);
        let (l, r) = stretch.process_sample(&ring, &snap, &tel);
        assert!(l.is_finite() && r.is_finite(), "Stretch NaN/Inf at {i}");
        energy += l.abs() + r.abs();
    }
    assert!(energy > 10.0);
}

#[test]
fn all_12_furnace_modes_are_finite() {
    let modes = [
        FurnaceMode::WarmTube,
        FurnaceMode::AnalogTape,
        FurnaceMode::DiodeClip,
        FurnaceMode::HardClip,
        FurnaceMode::SineFold,
        FurnaceMode::TriFold,
        FurnaceMode::FullRectify,
        FurnaceMode::HalfRectify,
        FurnaceMode::BitCrush,
        FurnaceMode::ScreamFuzz,
        FurnaceMode::SlewGrit,
        FurnaceMode::PhaseWarp,
    ];
    for mode in modes {
        for i in -10..=10 {
            let x = i as f32 / 10.0;
            let y = eval_furnace_curve(x, mode, 0.85, 0.35);
            assert!(y.is_finite() && y.abs() <= 1.25);
        }
    }
}

#[test]
fn dynamic_rack_supports_unlimited_cards_reorder_and_json_roundtrip() {
    let sr = 44100.0;
    let bridge = RackBridge::new(sr);
    let mut engine = RackEngine::new(sr);
    let tel = UiTelemetry::new();

    // Starts empty (0 cards)
    assert_eq!(engine.slot_count(), 0);
    assert!(bridge.snapshot_ui_slots().is_empty());

    // Add all FX kinds + duplicate Reverb
    for kind in FxKind::ALL {
        bridge.add_slot(kind, true);
    }
    bridge.add_slot(FxKind::Reverb, true);
    engine.sync_commands(&bridge);
    assert_eq!(engine.slot_count(), FxKind::ALL.len() + 1);

    // Reorder mid-stream
    bridge.move_slot(1, 5);
    engine.sync_commands(&bridge);
    let midi = crate::dsp::midi::MidiState::default();
    let aux_zero = [(0.0_f32, 0.0_f32); 4];
    for i in 0..8192 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.4;
        let (l, r) = engine.process_sample(s, s, &aux_zero, 128.0, Some(i as i64), &midi, &tel);
        assert!(l.is_finite() && r.is_finite());
        assert!(l.abs() < 12.0 && r.abs() < 12.0);
    }

    // Remove one & reclaim garbage on UI thread
    let first_id = bridge.snapshot_ui_slots()[0].id;
    bridge.remove_slot(first_id);
    engine.sync_commands(&bridge);
    assert_eq!(engine.slot_count(), FxKind::ALL.len());
    bridge.drain_garbage();

    // Verify JSON round-trip persistence
    let json = bridge.serialize_json();
    let bridge2 = RackBridge::new(sr);
    assert!(bridge2.load_from_json(&json));
    assert_eq!(bridge2.snapshot_ui_slots().len(), FxKind::ALL.len());
}

#[test]
fn capture_recorder_records_and_exports_valid_24bit_wav() {
    let sr = 44100.0;
    let rec = CaptureRecorder::new(sr);
    rec.set_duration_secs(2);
    rec.start_recording();
    assert_eq!(rec.state(), CaptureState::Recording);

    let frames = 2048;
    for i in 0..frames {
        let s = (TAU * 440.0 * i as f32 / sr).sin() * 0.5;
        rec.push_sample(s, -s);
    }
    rec.stop_recording();
    assert_eq!(rec.state(), CaptureState::Ready);
    assert_eq!(rec.recorded_frames(), frames);

    let wav_path = rec.export_wav().expect("WAV export should succeed");
    let bytes = std::fs::read(&wav_path).expect("WAV file should be readable");
    let _ = std::fs::remove_file(&wav_path);

    let expected_len = 44 + frames * 2 * 3;
    assert_eq!(bytes.len(), expected_len);
    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(&bytes[12..16], b"fmt ");
    assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2);
    assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 44100);
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 24);
    assert_eq!(&bytes[36..40], b"data");
}

#[test]
fn buffer_and_fx_survive_sub_ulp_negative_wrap_and_nan() {
    use crate::dsp::post::{
        DelayFx, DelayParams, GrainDelayFx, GrainDelayParams, ModSpaceFx, ModSpaceParams,
        ReverbFx, ReverbParams,
    };
    use crate::dsp::quantic::QuanticParamsSnapshot;
    use crate::dsp::{wrap_buffer_pos_f32, wrap_buffer_pos_f64};
    use crate::params::ModMode;

    let len = 529_200usize;
    for &pos in &[
        -1e-17_f64,
        -1e-14,
        -1e-12,
        -1e-11,
        -0.0,
        0.0,
        len as f64,
        len as f64 - 1e-12,
        -(len as f64) - 1e-12,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let (idx, frac) = wrap_buffer_pos_f64(pos, len);
        assert!(idx < len, "f64 wrap idx out of bounds for {pos}: {idx}");
        assert!(frac.is_finite() && (0.0..=1.0).contains(&frac));
    }

    for &pos in &[
        -1e-7_f32,
        -1e-6,
        -1e-5,
        -1e-4,
        -0.0,
        0.0,
        len as f32,
        4096.0,
        -4096.0 - 1e-4,
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
    ] {
        let (idx, frac) = wrap_buffer_pos_f32(pos, len);
        assert!(idx < len, "f32 wrap idx out of bounds for {pos}: {idx}");
        assert!(frac.is_finite() && (0.0..=1.0).contains(&frac));
    }
    assert_eq!(wrap_buffer_pos_f64(0.0, 0), (0, 0.0));
    assert_eq!(wrap_buffer_pos_f32(0.0, 0), (0, 0.0));

    let sr = 44100.0;
    let mut ring = StereoRingBuffer::new(sr);
    for i in 0..4096 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.4;
        ring.push(s, -s);
    }

    // Directly test exact sub-ULP negative positions that previously panicked
    for &abs_pos in &[
        -1e-14_f64,
        -1e-12,
        -1e-17,
        -5.82e-11,
        ring.len() as f64,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        let (l, r) = ring.read_abs_hermite(abs_pos);
        assert!(l.is_finite() && r.is_finite(), "read_abs_hermite non-finite at {abs_pos}");
    }

    let params = OfvGrainParams::default();
    let tel = UiTelemetry::new();

    // Stress Cloud with reverse = 1.0
    let mut cloud = CloudEngine::new(sr);
    let mut cloud_p = CloudParamsSnapshot::from_params(&params, 120.0);
    cloud_p.reverse = 1.0;
    cloud_p.density = 64.0;
    cloud_p.position = 0.0;
    ring.set_mode(BufferMode::Frozen);
    cloud.sync_head_to(0.0);
    for i in 0..8000 {
        let (l, r) = cloud.process_sample(&mut ring, &cloud_p, &tel);
        assert!(l.is_finite() && r.is_finite(), "cloud non-finite at {i}");
    }

    // Stress Quantic with reverse = 1.0 and speed = -1.0
    let mut quantic = QuanticEngine::new(sr);
    let mut quantic_p = QuanticParamsSnapshot::from_params(&params);
    quantic_p.reverse = 1.0;
    quantic_p.speed = -1.0;
    quantic_p.density = 72.0;
    quantic.sync_head_to(0.0);
    for i in 0..8000 {
        let (l, r) = quantic.process_sample(&ring, &quantic_p, &tel);
        assert!(l.is_finite() && r.is_finite(), "quantic non-finite at {i}");
    }

    // Stress Reverb, Delay, GrainDelay, ModSpace, and Databend (with NaN injected)
    let mut reverb = ReverbFx::new(sr);
    let rev_p = ReverbParams {
        modulation: 1.0,
        shimmer: 0.8,
        ..Default::default()
    };
    let mut delay = DelayFx::new(sr);
    let dly_p = DelayParams {
        wow: 1.0,
        feedback: 0.85,
        ..Default::default()
    };
    let mut gdelay = GrainDelayFx::new(sr);
    let gdly_p = GrainDelayParams {
        reverse: 1.0,
        scatter: 1.0,
        ..Default::default()
    };
    let mut modfx = ModSpaceFx::new(sr);
    let mut databend = DatabendFx::new(sr);
    let db_p = DatabendParams {
        paint_amt: 0.9,
        pitch_st: 7.0,
        bitrot: 0.8,
        ..Default::default()
    };

    for i in 0..8000 {
        let raw = if i == 100 || i == 4000 {
            f32::NAN
        } else {
            (TAU * 330.0 * i as f32 / sr).sin() * 0.45
        };
        let s = if raw.is_finite() { raw } else { 0.0 };

        let (rl, rr) = reverb.process_sample(s, -s, &rev_p);
        assert!(rl.is_finite() && rr.is_finite(), "reverb non-finite at {i}");

        let (dl, dr) = delay.process_sample(s, -s, &dly_p, 120.0, 0, &tel);
        assert!(dl.is_finite() && dr.is_finite(), "delay non-finite at {i}");

        let (gl, gr) = gdelay.process_sample(s, -s, &gdly_p, 120.0, 1, &tel);
        assert!(gl.is_finite() && gr.is_finite(), "grain delay non-finite at {i}");

        let mode = match i % 5 {
            0 => ModMode::Chorus,
            1 => ModMode::Ensemble,
            2 => ModMode::Flanger,
            3 => ModMode::Phaser,
            _ => ModMode::HaasWide,
        };
        let mod_p = ModSpaceParams {
            mode,
            depth: 1.0,
            ..Default::default()
        };
        let (ml, mr) = modfx.process_sample(s, -s, &mod_p, 2, &tel);
        assert!(ml.is_finite() && mr.is_finite(), "modspace non-finite at {i}");

        let (bl, br) = databend.process_sample(s, -s, &db_p, 120.0, Some(i as i64), &tel);
        assert!(bl.is_finite() && br.is_finite(), "databend non-finite at {i}");
    }
}

#[test]
fn shaper_all_modes_including_halftime_and_bands_are_stable() {
    use crate::dsp::post::{ShaperFx, ShaperParams};
    use crate::params::{FurnaceBand, ShaperRate, ShaperTarget};
    use crate::presets::SHAPER_DUCK;

    let sr = 44100.0;
    let tel = UiTelemetry::new();
    let targets = [
        ShaperTarget::Volume,
        ShaperTarget::HalfTime,
        ShaperTarget::TimeWarp,
        ShaperTarget::Reverse,
        ShaperTarget::TapeStop,
        ShaperTarget::Filter,
        ShaperTarget::FilterHp,
        ShaperTarget::FilterBp,
        ShaperTarget::Pan,
        ShaperTarget::Width,
        ShaperTarget::VolFilter,
    ];
    let bands = [
        FurnaceBand::Full,
        FurnaceBand::Highs,
        FurnaceBand::Mids,
        FurnaceBand::Lows,
    ];

    for (ti, target) in targets.into_iter().enumerate() {
        let mut fx = ShaperFx::new(sr);
        let p = ShaperParams {
            rate: ShaperRate::D1_2,
            target,
            depth: 0.95,
            smooth: 0.22,
            curve: if matches!(
                target,
                ShaperTarget::HalfTime | ShaperTarget::Reverse | ShaperTarget::TapeStop
            ) {
                [1.0; 16]
            } else {
                SHAPER_DUCK
            },
            band: bands[ti % bands.len()],
            res_tone: 0.48,
            ..Default::default()
        };
        let mut energy = 0.0_f32;
        for i in 0..32000 {
            let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
            let (l, r) = fx.process_sample(s, -s, &p, 120.0, Some(i as i64), 0, &tel);
            assert!(l.is_finite() && r.is_finite(), "Shaper {target:?} non-finite at {i}");
            assert!(l.abs() < 4.0 && r.abs() < 4.0, "Shaper {target:?} blew up at {i}");
            energy += l.abs() + r.abs();
        }
        assert!(energy > 10.0, "Shaper {target:?} produced silent output");
    }

    // Verify all 8 performance slot presets & all 10 step FX types (0..=9)
    for slot in 0..8u8 {
        let (tc, vc, steps, sl, td, vd, rr) = crate::dsp::post::shaper_slot_preset(slot);
        let mut fx = ShaperFx::new(sr);
        let p = ShaperParams {
            rate: ShaperRate::Bar1,
            target: ShaperTarget::Volume,
            time_curve: tc,
            curve: vc,
            steps,
            step_links: sl,
            time_depth: td,
            vol_depth: vd,
            retrig_rate: rr,
            active_slot: slot,
            ..Default::default()
        };
        let mut energy = 0.0_f32;
        for i in 0..44100 {
            let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
            let (l, r) = fx.process_sample(s, -s, &p, 120.0, Some(i as i64), 1, &tel);
            assert!(l.is_finite() && r.is_finite(), "Slot {slot} non-finite at {i}");
            assert!(l.abs() < 4.0 && r.abs() < 4.0, "Slot {slot} blew up at {i}");
            energy += l.abs() + r.abs();
        }
        assert!(energy > 10.0, "Slot {slot} produced silent output");
    }
}

#[test]
fn daw_variable_buffers_and_sample_rates() {
    use crate::OfvGrain;
    use nih_plug::prelude::Plugin;

    assert_eq!(OfvGrain::NAME, "granos");

    let tel = UiTelemetry::new();
    let params = OfvGrainParams::default();

    for sr in [44100.0_f32, 48000.0, 96000.0, 192000.0] {
        let mut ring = StereoRingBuffer::new(sr);
        let mut cloud = CloudEngine::new(sr);
        let mut quantic = QuanticEngine::new(sr);
        let mut stretch = StretchEngine::new();
        let bridge = RackBridge::new(sr);
        let mut rack = RackEngine::new(sr);
        for kind in FxKind::ALL {
            bridge.add_slot(kind, true);
        }
        rack.sync_commands(&bridge);

        let cloud_p = CloudParamsSnapshot::from_params(&params, 120.0);
        let quantic_p = crate::dsp::quantic::QuanticParamsSnapshot::from_params(&params);
        let stretch_p = StretchParamsSnapshot::from_params(&params);

        let mut sample_idx = 0usize;
        for block_len in [0usize, 1, 16, 64, 128, 256, 512, 1024] {
            for _ in 0..block_len {
                let s = (TAU * 220.0 * sample_idx as f32 / sr).sin() * 0.35;
                ring.push(s, -s);
                let (cl, cr) = cloud.process_sample(&mut ring, &cloud_p, &tel);
                let (ql, qr) = quantic.process_sample(&ring, &quantic_p, &tel);
                let (sl, sr_out) = stretch.process_sample(&ring, &stretch_p, &tel);
                let aux_zero = [(0.0_f32, 0.0_f32); 4];
                let (fl, fr) = rack.process_sample(
                    0.33 * (cl + ql + sl),
                    0.33 * (cr + qr + sr_out),
                    &aux_zero,
                    128.0,
                    Some(sample_idx as i64),
                    &crate::dsp::midi::MidiState::default(),
                    &tel,
                );
                assert!(
                    fl.is_finite() && fr.is_finite(),
                    "Non-finite output at sr={sr}, block={block_len}, sample={sample_idx}"
                );
                sample_idx += 1;
            }
        }
        cloud.reset();
        quantic.reset();
        stretch.reset();
        rack.reset();
    }
}

#[test]
fn independent_freeze_per_engine_and_defaults_unfrozen() {
    use crate::params::EngineMode;
    let params = OfvGrainParams::default();
    assert!(!params.freeze.value());
    assert!(!params.quantic_freeze.value());
    assert!(!params.stretch_freeze.value());
    assert!(!params.freeze_param_for(EngineMode::Cloud).value());
    assert!(!params.freeze_param_for(EngineMode::Quantic).value());
    assert!(!params.freeze_param_for(EngineMode::Stretch).value());

    let c_ptr = params.freeze_param_for(EngineMode::Cloud) as *const _;
    let q_ptr = params.freeze_param_for(EngineMode::Quantic) as *const _;
    let s_ptr = params.freeze_param_for(EngineMode::Stretch) as *const _;
    assert_ne!(c_ptr, q_ptr);
    assert_ne!(q_ptr, s_ptr);
    assert_ne!(c_ptr, s_ptr);
}

#[test]
fn fx_default_mix_is_50_and_delay_100_wet_has_zero_dry_bleed() {
    use crate::dsp::post::{DelayFx, DelayParams};
    use crate::params::SyncDiv;

    for kind in FxKind::ALL {
        assert!((kind.default_mix() - 1.0).abs() < 1e-6);
    }

    let sr = 44100.0;
    let tel = UiTelemetry::new();
    let mut dly = DelayFx::new(sr);
    let p = DelayParams {
        sync: SyncDiv::Free,
        time_ms: 200.0,
        feedback: 0.5,
        pingpong: 0.0,
        damp: 0.0,
        wow: 0.0,
        duck: 0.0,
        hz_mode: false,
        rate_hz: 4.0,
    };

    // First impulse sample at mix = 100% wet MUST output zero dry bleed!
    let (wl, wr) = dly.process_sample(1.0, 1.0, &p, 120.0, 0, &tel);
    assert!(
        wl.abs() < 1e-5 && wr.abs() < 1e-5,
        "Expected 0 dry bleed on sample 0 of Delay, got ({wl}, {wr})"
    );

    // After ~200 ms, delayed echo MUST arrive and emit a ripple pulse!
    let mut max_echo = 0.0_f32;
    for _ in 0..10_000 {
        let (l, r) = dly.process_sample(0.0, 0.0, &p, 120.0, 0, &tel);
        max_echo = max_echo.max(l.abs().max(r.abs()));
    }
    assert!(max_echo > 0.25, "Expected delayed echo after 200ms, got {max_echo}");
    assert!(tel.load_slot_pulse(0).0 >= 1, "Expected Delay to emit ripple pulse telemetry");
}

#[test]
fn eq5_is_flat_by_default_and_shapes_hp_peaks_lp() {
    use crate::dsp::eq5::{eval_eq5_response_db, Eq5Fx, Eq5Params};

    let sr = 48000.0;
    let mut eq_fx = Eq5Fx::new(sr);
    let flat = Eq5Params::default();
    assert!(flat.is_flat());
    assert_eq!(eval_eq5_response_db(&flat, 100.0, sr), 0.0);
    assert_eq!(eval_eq5_response_db(&flat, 1000.0, sr), 0.0);
    let (l, r) = eq_fx.process_sample(0.42, -0.31, &flat);
    assert_eq!((l, r), (0.42, -0.31));

    let mut shaped = flat;
    shaped.bands[0].freq = 500.0;
    shaped.bands[2].freq = 1500.0;
    shaped.bands[2].gain_db = 9.0;
    shaped.bands[2].q = 2.0;
    shaped.bands[4].freq = 6000.0;
    assert!(!shaped.is_flat());
    assert!(eval_eq5_response_db(&shaped, 60.0, sr) < -15.0);
    assert!(eval_eq5_response_db(&shaped, 1500.0, sr) > 6.0);
    assert!(eval_eq5_response_db(&shaped, 16000.0, sr) < -10.0);

    for i in 0..2048 {
        let s = (TAU * 440.0 * i as f32 / sr).sin() * 0.3;
        let (ol, or) = eq_fx.process_sample(s, -s, &shaped);
        assert!(ol.is_finite() && or.is_finite());
    }
}

#[test]
fn delay_and_grain_delay_hz_and_sync_modes_are_stable() {
    use crate::dsp::post::{effective_delay_seconds, DelayFx, DelayParams, GrainDelayFx, GrainDelayParams};
    use crate::params::SyncDiv;

    let d_sync = effective_delay_seconds(SyncDiv::D1_8, false, 4.0, 300.0, 120.0);
    assert!((d_sync - 0.25).abs() < 1e-4);
    let d_hz = effective_delay_seconds(SyncDiv::D1_8, true, 5.0, 300.0, 120.0);
    assert!((d_hz - 0.20).abs() < 1e-4);

    let sr = 44100.0;
    let tel = UiTelemetry::new();
    let mut dly = DelayFx::new(sr);
    let mut gdly = GrainDelayFx::new(sr);
    let dp = DelayParams {
        hz_mode: true,
        rate_hz: 8.0,
        ..Default::default()
    };
    let gp = GrainDelayParams {
        hz_mode: true,
        rate_hz: 6.0,
        scatter: 0.7,
        ..Default::default()
    };

    let mut g_energy = 0.0_f32;
    for i in 0..16000 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.4;
        let (dl, dr) = dly.process_sample(s, -s, &dp, 120.0, 1, &tel);
        let (gl, gr) = gdly.process_sample(s, -s, &gp, 120.0, 2, &tel);
        assert!(dl.is_finite() && dr.is_finite() && gl.is_finite() && gr.is_finite());
        g_energy += gl.abs() + gr.abs();
    }
    assert!(g_energy > 10.0);
    assert!(tel.load_slot_pulse(2).0 >= 1, "Expected GrainDelay to emit ripple pulses");
}

#[test]
fn grain_delay_stacked_silence_has_zero_static_and_preserves_highs() {
    use crate::dsp::post::{GrainDelayFx, GrainDelayParams};
    use crate::params::SyncDiv;

    let sr = 48000.0;
    let tel = UiTelemetry::new();

    // 1. 4 stacked GrainDelayFx cards fed with exact silence and -112 dB anti-denormal dither
    let mut stack = [
        GrainDelayFx::new(sr),
        GrainDelayFx::new(sr),
        GrainDelayFx::new(sr),
        GrainDelayFx::new(sr),
    ];
    let sp = GrainDelayParams {
        pitch: 12.0,
        feedback: 0.85,
        scatter: 0.7,
        reverse: 0.4,
        ..Default::default()
    };
    let mut max_idle = 0.0_f32;
    for i in 0..24000 {
        let dither = if i < 12000 {
            0.0
        } else if (i & 1) == 0 {
            2.5e-6
        } else {
            -2.5e-6
        };
        let (mut l, mut r) = (dither, -dither);
        for (idx, fx) in stack.iter_mut().enumerate() {
            (l, r) = fx.process_sample(l, r, &sp, 120.0, idx, &tel);
        }
        assert!(l.is_finite() && r.is_finite());
        max_idle = max_idle.max(l.abs().max(r.abs()));
    }
    assert!(
        max_idle < 1e-5,
        "Expected zero idle static across 4 stacked GrainDelay cards, got {max_idle}"
    );

    // 2. 10 kHz sine burst must retain strong energy in both first echo and feedback repeats
    let mut gdly = GrainDelayFx::new(sr);
    let hp = GrainDelayParams {
        sync: SyncDiv::D1_16, // 125 ms @ 120 BPM = 6000 samples @ 48 kHz
        hz_mode: false,
        pitch: 0.0,
        size_ms: 80.0,
        feedback: 0.70,
        scatter: 0.0,
        reverse: 0.0,
        spread: 0.0,
        ..Default::default()
    };
    let mut echo1_peak = 0.0_f32;
    let mut echo2_peak = 0.0_f32;
    for i in 0..20000 {
        let inp = if i < 4000 {
            (TAU * 10000.0 * i as f32 / sr).sin() * 0.5
        } else {
            0.0
        };
        let (ol, or) = gdly.process_sample(inp, inp, &hp, 120.0, 0, &tel);
        let mag = ol.abs().max(or.abs());
        if (6000..10500).contains(&i) {
            echo1_peak = echo1_peak.max(mag);
        } else if (12000..16500).contains(&i) {
            echo2_peak = echo2_peak.max(mag);
        }
    }
    assert!(
        echo1_peak > 0.18,
        "Expected strong 10 kHz granulated first echo, got {echo1_peak}"
    );
    assert!(
        echo2_peak > 0.08,
        "Expected strong 10 kHz granulated feedback echo, got {echo2_peak}"
    );

    // 3. Extreme stress test: +24 st, 280 ms grain, 20 Hz rate
    let mut extreme = GrainDelayFx::new(sr);
    let ep = GrainDelayParams {
        pitch: 24.0,
        size_ms: 280.0,
        hz_mode: true,
        rate_hz: 20.0,
        feedback: 0.85,
        scatter: 1.0,
        reverse: 0.5,
        spread: 1.0,
        ..Default::default()
    };
    for i in 0..24000 {
        let s = (TAU * 440.0 * i as f32 / sr).sin() * 0.6;
        let (ol, or) = extreme.process_sample(s, -s, &ep, 120.0, 0, &tel);
        assert!(ol.is_finite() && or.is_finite());
        assert!(ol.abs() < 6.0 && or.abs() < 6.0, "Extreme GrainDelay blew up at {i}: ({ol}, {or})");
    }
}

#[test]
fn all_5_new_fx_dsp_and_polyphonic_midi_vocoder_are_stable() {
    use crate::dsp::fx_extra::{
        DynamicsFx, DynamicsParams, MorphFilterFx, MorphFilterParams, PitchFreqFx, PitchFreqParams,
        ResonatorFx, ResonatorParams, VocoderFx, VocoderParams,
    };
    use crate::dsp::midi::MidiState;
    use crate::params::{
        DynamicsMode, MorphFilterType, PitchFreqMode, ResonatorMode, VocoderCarrier,
    };

    let sr = 48000.0;
    let tel = UiTelemetry::new();
    let empty_midi = MidiState::default();
    let mut chord_midi = MidiState::default();
    chord_midi.note_on(60, 0.9); // C4
    chord_midi.note_on(64, 0.85); // E4
    chord_midi.note_on(67, 0.8); // G4
    assert_eq!(chord_midi.active_count(), 3);

    // 1. Resonator + 32-stage all-pass phase disperser
    for mode in [
        ResonatorMode::CombChord,
        ResonatorMode::ModalBank,
        ResonatorMode::DisperseOnly,
        ResonatorMode::Hybrid,
    ] {
        let mut fx = ResonatorFx::new(sr);
        let p = ResonatorParams {
            mode,
            disp_amt: 1.0,
            disp_pinch: 0.7,
            decay: 0.82,
            ..Default::default()
        };
        let mut energy = 0.0_f32;
        let mut diff = 0.0_f32;
        for i in 0..8000 {
            let s = (TAU * 330.0 * i as f32 / sr).sin() * 0.4;
            let (l, r) = fx.process_sample(s, s, &p, &chord_midi);
            assert!(l.is_finite() && r.is_finite(), "Resonator {mode:?} non-finite");
            energy += l.abs() + r.abs();
            diff += (l - s).abs();
        }
        assert!(energy > 20.0, "Resonator {mode:?} silent");
        if mode == ResonatorMode::DisperseOnly {
            assert!(diff > 20.0, "Disperser must shift phase vs dry");
        }
    }

    // 2. Morph Filter across all 5 topologies
    for mode in [
        MorphFilterType::LpBpHp,
        MorphFilterType::LpNotchHp,
        MorphFilterType::VocalFormant,
        MorphFilterType::CombNotch,
        MorphFilterType::DualPeak,
    ] {
        let mut fx = MorphFilterFx::new(sr);
        let p = MorphFilterParams {
            mode,
            morph: 0.45,
            resonance: 0.65,
            env_amt: 0.5,
            lfo_depth: 0.4,
            drive: 0.35,
            ..Default::default()
        };
        let mut energy = 0.0_f32;
        for i in 0..8000 {
            let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.35
                + (TAU * 1320.0 * i as f32 / sr).sin() * 0.2;
            let (l, r) = fx.process_sample(s, -s, &p, 120.0, 0, &tel);
            assert!(l.is_finite() && r.is_finite(), "MorphFilter {mode:?} non-finite");
            energy += l.abs() + r.abs();
        }
        assert!(energy > 10.0, "MorphFilter {mode:?} silent");
    }

    // 3. Vocoder: Spectral default (no MIDI/SC) + 40-band sculpting + universal ext_carrier across ALL 3 modes + 100k-sample safety sweep
    let mut v1 = VocoderFx::new(sr);
    let mut v2 = VocoderFx::new(sr);
    let vp_spec = VocoderParams::default();
    assert_eq!(vp_spec.carrier, VocoderCarrier::Spectral);
    assert!(!vp_spec.ext_carrier);
    let mut vp_spec_cut = vp_spec.clone();
    vp_spec_cut.band_gains = [0.0; 40];
    let mut e_spec = 0.0_f32;
    let mut e_spec_cut = 0.0_f32;
    let aux_zero = [(0.0_f32, 0.0_f32); 4];
    for i in 0..6000 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.45
            + (TAU * 1320.0 * i as f32 / sr).sin() * 0.25;
        let (l, r) = v1.process_sample(s, s * 0.9, &aux_zero, &vp_spec, &empty_midi, &tel);
        assert!(l.is_finite() && r.is_finite());
        e_spec += l.abs() + r.abs();
    }
    v1.reset();
    for i in 0..6000 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.45
            + (TAU * 1320.0 * i as f32 / sr).sin() * 0.25;
        let (l, r) = v1.process_sample(s, s * 0.9, &aux_zero, &vp_spec_cut, &empty_midi, &tel);
        e_spec_cut += l.abs() + r.abs();
    }
    assert!(e_spec > 20.0, "Vocoder Spectral default should be strongly audible, got {e_spec}");
    assert!(e_spec_cut < e_spec * 0.5, "40-band gain curve must visibly attenuate output: {e_spec_cut} vs {e_spec}");

    // Universal ext_carrier toggle works in ALL 3 modes (Spectral, Whisper, Self-Robot)
    for mode in [
        VocoderCarrier::Spectral,
        VocoderCarrier::Whisper,
        VocoderCarrier::SelfRobot,
    ] {
        // Standalone (ext_carrier = false)
        v1.reset();
        let vp_self = VocoderParams {
            carrier: mode,
            ext_carrier: false,
            ..Default::default()
        };
        let mut e_self = 0.0_f32;
        for i in 0..4000 {
            let m = (TAU * 330.0 * i as f32 / sr).sin() * 0.45;
            let (l, r) = v1.process_sample(m, -m, &aux_zero, &vp_self, &empty_midi, &tel);
            assert!(l.is_finite() && r.is_finite(), "Vocoder {mode:?} non-finite");
            e_self += l.abs() + r.abs();
        }
        assert!(e_self > 10.0, "Vocoder {mode:?} standalone should be audible, got {e_self}");

        // External sidechain (ext_carrier = true, stacked 2 Vocoders)
        v1.reset();
        v2.reset();
        let vp_ext = VocoderParams {
            carrier: mode,
            ext_carrier: true,
            bands: 24.0,
            unvoiced: 0.0,
            ..Default::default()
        };
        let mut e_ext = 0.0_f32;
        let mut e_midi = 0.0_f32;
        let mut e_wait = 0.0_f32;
        for i in 0..4000 {
            let m = (TAU * 220.0 * i as f32 / sr).sin() * 0.45
                + (TAU * 880.0 * i as f32 / sr).sin() * 0.25;
            let sc = (TAU * 261.6 * i as f32 / sr).sin() * 0.40
                + (TAU * 523.2 * i as f32 / sr).sin() * 0.30;
            let aux1 = [(sc, -sc * 0.8), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
            let aux2 = [(sc, sc), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
            let (a1l, a1r) = v1.process_sample(m, m, &aux1, &vp_ext, &empty_midi, &tel);
            let (a2l, a2r) = v2.process_sample(a1l, a1r, &aux2, &vp_ext, &empty_midi, &tel);
            assert!(a2l.is_finite() && a2r.is_finite());
            e_ext += a2l.abs() + a2r.abs();
        }
        v1.reset();
        v2.reset();
        for i in 0..4000 {
            let m = (TAU * 220.0 * i as f32 / sr).sin() * 0.45
                + (TAU * 1100.0 * i as f32 / sr).sin() * 0.25;
            let (m1l, m1r) = v1.process_sample(m, m, &aux_zero, &vp_ext, &chord_midi, &tel);
            let (m2l, m2r) = v2.process_sample(m1l, m1r, &aux_zero, &vp_ext, &chord_midi, &tel);
            assert!(m2l.is_finite() && m2r.is_finite());
            e_midi += m2l.abs() + m2r.abs();
        }
        v1.reset();
        for i in 0..2000 {
            let m = (TAU * 220.0 * i as f32 / sr).sin() * 0.45;
            let (wl, wr) = v1.process_sample(m, m, &aux_zero, &vp_ext, &empty_midi, &tel);
            e_wait += wl.abs() + wr.abs();
        }
        assert!(e_ext > 5.0, "Vocoder {mode:?} ext SC should be audible, got {e_ext}");
        assert!(e_midi > 5.0, "Vocoder {mode:?} MIDI fallback should be audible, got {e_midi}");
        assert!(e_wait < 1e-3, "Vocoder {mode:?} ext_carrier with no SC & no MIDI must stay silent, got {e_wait}");
    }

    // Legacy 16-element band_gains JSON deserialization compatibility
    let legacy_json = r#"{"carrier":"Spectral","bands":24.0,"band_gains":[0.2,0.4,0.6,0.8,1.0,1.2,1.4,1.6,1.6,1.4,1.2,1.0,0.8,0.6,0.4,0.2]}"#;
    let parsed_legacy: VocoderParams = serde_json::from_str(legacy_json).expect("legacy 16-band JSON must parse");
    assert_eq!(parsed_legacy.band_gains.len(), 40);
    assert!((parsed_legacy.band_gains[0] - 0.2).abs() < 0.01);
    assert!((parsed_legacy.band_gains[39] - 0.2).abs() < 0.01);

    // Crash regression sweep: 100,000 samples across unison shimmer buffer wraps (zero OOB panic!)
    v1.reset();
    let vp_sweep = VocoderParams {
        carrier: VocoderCarrier::Spectral,
        bands: 8.0,
        unison: 1.0,
        ..Default::default()
    };
    for i in 0..100_000 {
        let s = (TAU * 180.0 * i as f32 / sr).sin() * 0.35;
        let (l, r) = v1.process_sample(s, -s, &aux_zero, &vp_sweep, &empty_midi, &tel);
        assert!(l.is_finite() && r.is_finite());
    }

    // 4. Dynamics (Over-Top boosts quiet -35 dB, tames loud 0.9, keeps silence clean)
    let mut dyn_fx = DynamicsFx::new(sr);
    let op = DynamicsParams {
        mode: DynamicsMode::OverTop,
        depth: 1.0,
        time: 0.25,
        upward: 1.0,
        downward: 1.0,
        low_gain: 0.0,
        mid_gain: 0.0,
        high_gain: 0.0,
        punch: 0.0,
        ..Default::default()
    };
    let mut max_sil = 0.0_f32;
    for _ in 0..2000 {
        let (l, r) = dyn_fx.process_sample(0.0, 0.0, &op, &tel);
        max_sil = max_sil.max(l.abs().max(r.abs()));
    }
    assert!(max_sil < 1e-5, "Dynamics OverTop must not boost silence");

    let quiet_amp = 0.0178_f32; // ~-35 dB
    let mut quiet_out_peak = 0.0_f32;
    for i in 0..12000 {
        let s = (TAU * 600.0 * i as f32 / sr).sin() * quiet_amp;
        let (l, _) = dyn_fx.process_sample(s, s, &op, &tel);
        if i > 6000 {
            quiet_out_peak = quiet_out_peak.max(l.abs());
        }
    }
    assert!(
        quiet_out_peak > quiet_amp * 1.35,
        "OverTop upward comp should boost quiet signal: {quiet_out_peak} vs {quiet_amp}"
    );

    dyn_fx.reset();
    let mut loud_out_peak = 0.0_f32;
    for i in 0..12000 {
        let s = (TAU * 600.0 * i as f32 / sr).sin() * 0.90;
        let (l, _) = dyn_fx.process_sample(s, s, &op, &tel);
        if i > 6000 {
            loud_out_peak = loud_out_peak.max(l.abs());
        }
    }
    assert!(
        loud_out_peak < 0.72,
        "OverTop downward comp should tame loud peak: {loud_out_peak}"
    );

    // 5. Pitch / Formant / Hard Tune / Robot (MIDI) / Hilbert SSB / Ring Mod
    for mode in [
        PitchFreqMode::Transpose,
        PitchFreqMode::Quantize,
        PitchFreqMode::Robot,
        PitchFreqMode::FreqShift,
        PitchFreqMode::RingMod,
        PitchFreqMode::Hybrid,
    ] {
        let mut pf = PitchFreqFx::new(sr);
        let p = PitchFreqParams {
            mode,
            pitch_st: 5.0,
            formant_st: -4.0,
            freq_hz: 65.0,
            ring_amt: 0.4,
            drive: 0.35,
            stereo_shift: 0.5,
            ..Default::default()
        };
        let mut energy = 0.0_f32;
        for i in 0..8000 {
            let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.45;
            let (l, r) = pf.process_sample(s, -s, &p, &chord_midi);
            assert!(l.is_finite() && r.is_finite(), "PitchFreq {mode:?} non-finite");
            energy += l.abs() + r.abs();
        }
        assert!(energy > 10.0, "PitchFreq {mode:?} silent");
    }
}

#[test]
fn vocoder_mod_car_bus_routing_coupling_and_zero_bleed() {
    use crate::dsp::fx_extra::{VocoderFx, VocoderParams};
    use crate::dsp::midi::MidiState;
    use crate::params::{VocoderCarSrc, VocoderCarrier, VocoderModSrc};

    let sr = 48000.0;
    let tel = UiTelemetry::new();
    let empty_midi = MidiState::default();
    let mut chord_midi = MidiState::default();
    chord_midi.note_on(60, 0.9);
    chord_midi.note_on(64, 0.85);
    let mut fx = VocoderFx::new(sr);

    // 1. MOD = Main (vocal-like formant tone), CAR = Aux 1 (continuous bright synth)
    let p_fwd = VocoderParams {
        carrier: VocoderCarrier::Spectral,
        mod_src: VocoderModSrc::Main,
        car_src: VocoderCarSrc::Aux1,
        bands: 32.0,
        unvoiced: 0.0,
        freeze: false,
        ..Default::default()
    };

    // Active MOD pulse -> strong audible coupling
    let mut sum_sq_active = 0.0_f32;
    let n_act = 6000usize;
    for i in 0..n_act {
        let t = i as f32 / sr;
        let vocal = (TAU * 220.0 * t).sin() * 0.4 + (TAU * 880.0 * t).sin() * 0.3;
        let synth = (TAU * 130.8 * t).sin() * 0.15
            + (TAU * 261.6 * t).sin() * 0.12
            + (TAU * 523.2 * t).sin() * 0.10
            + (TAU * 1046.4 * t).sin() * 0.08;
        let aux = [(synth, synth), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
        let (l, r) = fx.process_sample(vocal, vocal, &aux, &p_fwd, &empty_midi, &tel);
        assert!(l.is_finite() && r.is_finite());
        if i >= 1000 {
            sum_sq_active += 0.5 * (l * l + r * r);
        }
    }
    let rms_active = (sum_sq_active / (n_act - 1000) as f32).sqrt();
    assert!(
        rms_active > 0.05,
        "Vocoder MOD=Main / CAR=Aux1 should couple strongly, got rms={rms_active}"
    );

    // Silence MOD while CAR keeps playing -> strict zero carrier bleed after gate closes
    fx.reset();
    let mut max_bleed = 0.0_f32;
    for i in 0..4000 {
        let t = i as f32 / sr;
        let synth = (TAU * 130.8 * t).sin() * 0.4 + (TAU * 523.2 * t).sin() * 0.3;
        let aux = [(synth, synth), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
        let (l, r) = fx.process_sample(0.0, 0.0, &aux, &p_fwd, &empty_midi, &tel);
        if i > 1000 {
            max_bleed = max_bleed.max(l.abs().max(r.abs()));
        }
    }
    assert!(
        max_bleed < 0.002,
        "External CAR must NOT bleed when MOD is silent, got max_bleed={max_bleed}"
    );

    // 2. Swapped roles: MOD = Aux 1, CAR = Main
    let p_swap = VocoderParams {
        mod_src: VocoderModSrc::Aux1,
        car_src: VocoderCarSrc::Main,
        ..p_fwd.clone()
    };
    fx.reset();
    let mut max_swap_bleed = 0.0_f32;
    for i in 0..4000 {
        let t = i as f32 / sr;
        let synth = (TAU * 220.0 * t).sin() * 0.5;
        let aux = [(0.0, 0.0); 4];
        let (l, r) = fx.process_sample(synth, synth, &aux, &p_swap, &empty_midi, &tel);
        if i > 1000 {
            max_swap_bleed = max_swap_bleed.max(l.abs().max(r.abs()));
        }
    }
    assert!(
        max_swap_bleed < 0.002,
        "Swapped CAR=Main must NOT bleed when MOD=Aux1 is silent, got {max_swap_bleed}"
    );

    fx.reset();
    let mut sum_sq_swap = 0.0_f32;
    for i in 0..6000 {
        let t = i as f32 / sr;
        let vocal = (TAU * 260.0 * t).sin() * 0.4 + (TAU * 1040.0 * t).sin() * 0.3;
        let synth = (TAU * 196.0 * t).sin() * 0.25 + (TAU * 784.0 * t).sin() * 0.20;
        let aux = [(vocal, vocal), (0.0, 0.0), (0.0, 0.0), (0.0, 0.0)];
        let (l, r) = fx.process_sample(synth, synth, &aux, &p_swap, &empty_midi, &tel);
        if i >= 1000 {
            sum_sq_swap += 0.5 * (l * l + r * r);
        }
    }
    let rms_swap = (sum_sq_swap / 5000.0).sqrt();
    assert!(
        rms_swap > 0.05,
        "Swapped MOD=Aux1 / CAR=Main should couple strongly, got rms={rms_swap}"
    );

    // 3. Verify Aux 2..4 bus selection & MIDI toggle across all 3 carrier modes
    for (mod_src, car_src, aux_idx) in [
        (VocoderModSrc::Aux2, VocoderCarSrc::Aux3, (1usize, 2usize)),
        (VocoderModSrc::Main, VocoderCarSrc::Aux4, (99usize, 3usize)),
    ] {
        let p_bus = VocoderParams {
            mod_src,
            car_src,
            ext_carrier: true,
            unvoiced: 0.0,
            ..Default::default()
        };
        fx.reset();
        let mut e = 0.0_f32;
        for i in 0..4000 {
            let t = i as f32 / sr;
            let sig_m = (TAU * 330.0 * t).sin() * 0.45;
            let sig_c = (TAU * 220.0 * t).sin() * 0.35 + (TAU * 440.0 * t).sin() * 0.25;
            let mut aux = [(0.0, 0.0); 4];
            if aux_idx.0 < 4 {
                aux[aux_idx.0] = (sig_m, sig_m);
            }
            aux[aux_idx.1] = (sig_c, sig_c);
            let main_s = if aux_idx.0 == 99 { sig_m } else { 0.0 };
            let (l, r) = fx.process_sample(main_s, main_s, &aux, &p_bus, &chord_midi, &tel);
            assert!(l.is_finite() && r.is_finite());
            e += l.abs() + r.abs();
        }
        assert!(e > 15.0, "Bus routing {mod_src:?}->{car_src:?} should be audible, got {e}");
    }
}

#[test]
fn oversampling_1x_2x_4x_unity_gain_and_soft_clipper_bounds() {
    use crate::dsp::oversampling::{soft_clip_sample, StereoOversampler};
    use crate::params::OversamplingMode;

    let sr = 48000.0;
    for mode in [OversamplingMode::Off1x, OversamplingMode::X2, OversamplingMode::X4] {
        let mut os = StereoOversampler::new();
        let mut in_sq = 0.0_f32;
        let mut out_sq = 0.0_f32;
        for i in 0..4000 {
            let s = (TAU * 440.0 * i as f32 / sr).sin() * 0.5;
            let (ol, or) = os.process(mode, s, -s, |l, r| (l, r));
            assert!(ol.is_finite() && or.is_finite());
            if i >= 1000 {
                in_sq += s * s;
                out_sq += ol * ol;
            }
        }
        let gain_err_db = (20.0 * (out_sq / in_sq).sqrt().log10()).abs();
        assert!(
            gain_err_db < 0.15,
            "Oversampling {mode:?} passband gain error too high: {gain_err_db} dB"
        );
    }

    // Soft clipper: 0.0 is bit-transparent; 1.0 bounds hot 3.0 peak smoothly <= 1.0 with activity
    let (bypass_y, bypass_act) = soft_clip_sample(0.625, 0.0);
    assert_eq!(bypass_y, 0.625);
    assert_eq!(bypass_act, 0.0);

    let (hot_y, hot_act) = soft_clip_sample(3.0, 1.0);
    assert!(hot_y.is_finite() && hot_y > 0.4 && hot_y <= 1.0);
    assert!(hot_act > 0.5);
    let (neg_y, _) = soft_clip_sample(-3.0, 1.0);
    assert!((hot_y + neg_y).abs() < 1e-5, "Soft clipper should be odd-symmetric");
}

#[test]
fn mod_matrix_macros_param_to_param_and_cycle_rejection() {
    use crate::dsp::mod_matrix::{
        eval_global_offset, GlobalModParam, ModMatrixBridge, ModSource, ModTarget,
        GLOBAL_MOD_COUNT, MAX_MOD_ROUTES,
    };

    let bridge = ModMatrixBridge::new();
    let t_a = ModTarget::Global(GlobalModParam::CloudSize);
    let t_b = ModTarget::Global(GlobalModParam::CloudFeedback);
    let t_c = ModTarget::Global(GlobalModParam::CloudTone);

    assert!(bridge.add_or_update_route(ModSource::Macro(0), t_a, 0.5));
    assert!(bridge.add_or_update_route(ModSource::Param(t_a), t_b, 0.4));
    assert!(bridge.add_or_update_route(ModSource::Param(t_b), t_c, -0.5));
    // Self-loop and indirect cycle MUST be rejected
    assert!(!bridge.add_or_update_route(ModSource::Param(t_a), t_a, 0.5));
    assert!(!bridge.add_or_update_route(ModSource::Param(t_c), t_a, 0.5));

    let mut arr = [None; MAX_MOD_ROUTES];
    let mut len = 0usize;
    let mut rev = 0u64;
    bridge.sync_into(&mut arr, &mut len, &mut rev);
    assert_eq!(len, 3);

    let mut g = [0.0_f32; GLOBAL_MOD_COUNT];
    g[GlobalModParam::CloudSize.index()] = 0.5;
    let off_a = eval_global_offset(&arr, len, GlobalModParam::CloudSize, &[0.8, 0.0, 0.0, 0.0], 0.0, &g, &[]);
    let off_b = eval_global_offset(&arr, len, GlobalModParam::CloudFeedback, &[0.8, 0.0, 0.0, 0.0], 0.0, &g, &[]);
    assert!((off_a - 0.4).abs() < 1e-4);
    assert!((off_b - 0.2).abs() < 1e-4);

    let json = bridge.serialize_json();
    let b2 = ModMatrixBridge::new();
    assert!(b2.load_from_json(&json));
    assert_eq!(b2.snapshot_routes().len(), 3);
}

#[test]
fn fx_slot_host_automation_bidirectional_and_duplicate_slot() {
    use crate::dsp::rack::{fx_param_get_norm, fx_param_set_norm, FxSlotParams};

    let sr = 44100.0;
    let bridge = RackBridge::new(sr);
    let mut engine = RackEngine::new(sr);

    // Every FxKind's normalized parameter getters/setters roundtrip cleanly
    for kind in FxKind::ALL {
        let mut p = FxSlotParams::default_for(kind);
        for k in 0..8 {
            if fx_param_get_norm(&p, k).is_some() {
                assert!(fx_param_set_norm(&mut p, k, 0.73));
                let read = fx_param_get_norm(&p, k).expect("getter");
                assert!((read - 0.73).abs() < 0.02, "{kind:?} param {k} roundtrip err: {read}");
            }
        }
    }

    // Duplicate places clone right after original with a fresh unique ID
    let s1 = bridge.add_slot(FxKind::Furnace, true);
    let s2 = bridge.add_slot(FxKind::Reverb, true);
    let dup = bridge.duplicate_slot(s1.id).expect("duplicate");
    assert_ne!(dup.id, s1.id);
    assert_eq!(dup.kind, FxKind::Furnace);
    let ids: Vec<(u64, FxKind)> = bridge.snapshot_ui_slots().into_iter().map(|s| (s.id, s.kind)).collect();
    assert_eq!(ids, vec![(s1.id, FxKind::Furnace), (dup.id, FxKind::Furnace), (s2.id, FxKind::Reverb)]);

    engine.sync_commands(&bridge);
    assert_eq!(engine.slot_count(), 3);
}

#[test]
fn undo_redo_history_and_favorites_persistence() {
    use crate::dsp::mod_matrix::ModMatrixBridge;
    use crate::params::OfvGrainParams;
    use crate::presets::capture_full_snapshot;
    use crate::ui::history::UndoHistory;

    let params = OfvGrainParams::default();
    let bridge = RackBridge::new(44100.0);
    let mod_bridge = ModMatrixBridge::new();
    let mut hist = UndoHistory::new();

    let snap0 = capture_full_snapshot(&params, &bridge, &mod_bridge);
    hist.record_if_changed("Init", snap0);
    assert!(!hist.can_undo());

    bridge.add_slot(FxKind::Delay, true);
    let snap1 = capture_full_snapshot(&params, &bridge, &mod_bridge);
    hist.record_if_changed("With Delay", snap1);
    assert!(hist.can_undo());
    assert!(!hist.can_redo());

    let (n_undo, s_undo) = hist.undo().expect("undo");
    assert_eq!(n_undo, "Init");
    assert_eq!(s_undo.fx_slots.len(), 0);
    assert!(hist.can_redo());

    let (n_redo, s_redo) = hist.redo().expect("redo");
    assert_eq!(n_redo, "With Delay");
    assert_eq!(s_redo.fx_slots.len(), 1);
}

#[test]
fn fx_auto_instant_response_no_smoother_lag() {
    use crate::params::OfvGrainParams;

    let sr = 48000.0;
    let params = OfvGrainParams::default();
    let bridge = RackBridge::new(sr);
    let mut engine = RackEngine::new(sr);
    let tel = UiTelemetry::new();
    let mut last_host = [[0.5_f32; 10]; 8];

    bridge.add_slot(FxKind::Furnace, true);
    let did = engine.sync_commands(&bridge);
    assert!(did, "sync_commands should report true when commands were drained");
    engine.apply_host_automation(&bridge, &params, &mut last_host, true, &tel);
    let rev0 = tel.fx_live_rev[0].load(Ordering::Relaxed);

    // Simulate instant DAW automation jump on FX 1 Mix from 0.20 -> 1.0 (default) in ONE block, zero smoother lag!
    last_host[0][1] = 0.20;
    engine.apply_host_automation(&bridge, &params, &mut last_host, false, &tel);
    let rev1 = tel.fx_live_rev[0].load(Ordering::Relaxed);
    assert!(rev1 > rev0, "Expected fx_live_rev[0] bump on host automation");
    let got_mix = tel.fx_live_norm[0][1].load(Ordering::Relaxed);
    assert!(
        (got_mix - 1.0).abs() < 1e-3,
        "Expected instant FX mix 1.0 in 1 block with zero smoother lag, got {got_mix}"
    );
    assert!((last_host[0][1] - 1.0).abs() < 1e-6);

    // Next block with unchanged value must NOT re-bump fx_live_rev (no drag-fight echo!)
    engine.apply_host_automation(&bridge, &params, &mut last_host, false, &tel);
    assert_eq!(tel.fx_live_rev[0].load(Ordering::Relaxed), rev1);
}

#[test]
fn cloud_reaches_64_grains_at_8ms_and_size_affects_sync() {
    use crate::params::{PitchScale, SyncDiv};

    let sr = 44100.0;
    let mut buf = StereoRingBuffer::new(sr);
    for i in 0..44100 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.55;
        buf.push(s, s);
    }

    // 1. Grains = 64, Size = 8ms must hit >= 60 active grains (previously capped at ~14!)
    let mut cloud = CloudEngine::new(sr);
    let tel = UiTelemetry::new();
    let p64 = CloudParamsSnapshot {
        max_grains: 64,
        size_ms: 8.0,
        sync: SyncDiv::Free,
        density: 14.0,
        position: 0.25,
        spray: 0.03,
        pitch: 0.0,
        scale: PitchScale::Octaves,
        pitch_spray: 0.0,
        reverse: 0.0,
        env_attack: 0.5,
        env_hold: 0.2,
        env_curve: 0.0,
        spread: 0.5,
        feedback: 0.0,
        tone: 0.0,
        bpm: 120.0,
    };
    for _ in 0..4096 {
        let (l, r) = cloud.process_sample(&mut buf, &p64, &tel);
        assert!(l.is_finite() && r.is_finite());
    }
    let active = tel.cloud_active_grains.load(Ordering::Relaxed);
    assert!(
        active >= 60,
        "Expected Cloud to sustain >=60/64 active grains at Size=8ms, got {active}"
    );

    // 2. Sync = 1/8: Size=12ms vs Size=400ms must produce clearly different audio energy!
    let mut run_sync = |size_ms: f32| -> f32 {
        let mut c = CloudEngine::new(sr);
        let t = UiTelemetry::new();
        let p = CloudParamsSnapshot {
            size_ms,
            sync: SyncDiv::D1_8,
            max_grains: 12,
            spray: 0.0,
            ..p64
        };
        let mut energy = 0.0_f32;
        for i in 0..22050 {
            let (l, r) = c.process_sample(&mut buf, &p, &t);
            if i > 4000 {
                energy += l * l + r * r;
            }
        }
        (energy / 18050.0).sqrt()
    };
    let rms_short = run_sync(12.0);
    let rms_long = run_sync(400.0);
    assert!(
        (rms_long - rms_short).abs() > 0.02,
        "Expected Size to shape audio in Sync mode: short={rms_short:.4}, long={rms_long:.4}"
    );
}

#[test]
fn stretch_1x_min_loop_region_and_5min_buffer_resize() {
    use crate::dsp::buffer::StretchBufferBridge;
    use crate::dsp::stretch::{StretchEngine, StretchParamsSnapshot};
    use crate::params::StretchBufLen;

    let sr = 44100.0;
    assert_eq!(StretchBufLen::M5.seconds(), 300);

    // Non-blocking bridge grows cleanly across 12s -> 60s -> 300s (5m)
    let bridge = StretchBufferBridge::new(sr, 12);
    let mut buf = StereoRingBuffer::new_with_seconds(sr, 12);
    bridge.ensure_length(60);
    assert!(bridge.try_swap_into(&mut buf));
    assert!((buf.duration_seconds(sr) - 60.0).abs() < 0.05);
    assert!(!bridge.try_swap_into(&mut buf));

    // Stretch at 1.0x min inside strict [0.25, 0.50] loop region
    let mut test_buf = StereoRingBuffer::new_with_seconds(sr, 4);
    for i in 0..(4 * 44100) {
        let s = (TAU * 330.0 * i as f32 / sr).sin() * 0.45;
        test_buf.push(s, s);
    }
    let mut st = StretchEngine::new();
    let tel = UiTelemetry::new();
    let p = StretchParamsSnapshot {
        factor: 1.0,
        position: 0.30,
        start: 0.25,
        end: 0.50,
        blur: 0.2,
        shift: 0.0,
        shimmer: 0.0,
        gate: 0.0,
        tilt: 0.0,
        width: 0.8,
        freeze: false,
        capture: true,
    };
    for _ in 0..40000 {
        let (l, r) = st.process_sample(&test_buf, &p, &tel);
        assert!(l.is_finite() && r.is_finite());
        let h = st.current_head_norm();
        assert!(
            (0.249..=0.501).contains(&h),
            "Stretch read head escaped [0.25, 0.50] loop region: {h}"
        );
    }
}

#[test]
fn pitch_magnetic_snap_and_knob_text_parse() {
    use crate::ui::widgets::{apply_magnetic_int_snap, parse_knob_numeric_input};

    assert_eq!(apply_magnetic_int_snap(0.15, 0.22), 0.0);
    assert_eq!(apply_magnetic_int_snap(-0.18, 0.22), 0.0);
    assert_eq!(apply_magnetic_int_snap(3.12, 0.22), 3.0);
    assert_eq!(apply_magnetic_int_snap(-7.19, 0.22), -7.0);
    let mid = apply_magnetic_int_snap(3.45, 0.22);
    assert!(mid > 3.2 && mid < 3.5, "Expected smooth decimal outside magnet, got {mid}");

    assert_eq!(parse_knob_numeric_input("-3.5 st"), Some(-3.5));
    assert_eq!(parse_knob_numeric_input("1.2k"), Some(1200.0));
    assert_eq!(parse_knob_numeric_input("50%"), Some(50.0));
    assert_eq!(parse_knob_numeric_input("+2.5 dB"), Some(2.5));
    assert_eq!(parse_knob_numeric_input("120 ms"), Some(120.0));
    assert_eq!(parse_knob_numeric_input("HOLD"), Some(0.0));
    assert_eq!(parse_knob_numeric_input("abc"), None);
}

#[test]
fn three_way_morph_weights_and_zero_pdc_parallel_mix() {
    use crate::dsp::quantic::{QuanticEngine, QuanticParamsSnapshot};
    use crate::dsp::stretch::{StretchEngine, StretchParamsSnapshot};
    use crate::params::{compute_3way_morph_weights, PitchScale, SyncDiv};

    // Pure corners
    let (wc, wq, ws, _, _) = compute_3way_morph_weights(0.0, 1.0);
    assert!((wc - 1.0).abs() < 1e-5 && wq < 1e-5 && ws < 1e-5);
    let (wc, wq, ws, _, _) = compute_3way_morph_weights(1.0, 1.0);
    assert!(wc < 1e-5 && (wq - 1.0).abs() < 1e-5 && ws < 1e-5);
    let (wc, wq, ws, _, _) = compute_3way_morph_weights(1.0, 0.0);
    assert!(wc < 1e-5 && wq < 1e-5 && (ws - 1.0).abs() < 1e-5);

    // Cloud + Stretch (50/0/50) with Quantic zeroed by touching handles!
    let (wc, wq, ws, s1, s2) = compute_3way_morph_weights(0.5, 0.5);
    assert!((wc - 0.5).abs() < 1e-5 && wq < 1e-5 && (ws - 0.5).abs() < 1e-5);
    assert!((s1 - s2).abs() < 1e-5);

    // Equal 3-way split & crossed automation inputs stay strictly normalized
    for (a, b) in [(0.6667, 0.6667), (0.2, 0.3), (0.9, 0.4), (0.0, 0.0)] {
        let (wc, wq, ws, s1, s2) = compute_3way_morph_weights(a, b);
        assert!(wc >= 0.0 && wq >= 0.0 && ws >= 0.0);
        assert!(s1 <= s2);
        let sum = wc + wq + ws;
        assert!((sum - 1.0).abs() < 1e-5, "Weights must sum to 1.0, got {sum}");
        let pow_sum = wc.sqrt().powi(2) + wq.sqrt().powi(2) + ws.sqrt().powi(2);
        assert!((pow_sum - 1.0).abs() < 1e-4, "Equal-power gain sum must be 1.0, got {pow_sum}");
    }

    // Parallel 3-engine mix produces clean finite audio when all 3 are blended simultaneously
    let sr = 44100.0;
    let mut buf = StereoRingBuffer::new_with_seconds(sr, 4);
    for i in 0..(4 * 44100) {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.4;
        buf.push(s, s);
    }
    let mut cloud = CloudEngine::new(sr);
    let mut quantic = QuanticEngine::new(sr);
    let mut stretch = StretchEngine::new();
    let tel = UiTelemetry::new();
    let cp = CloudParamsSnapshot {
        max_grains: 8,
        size_ms: 80.0,
        sync: SyncDiv::Free,
        density: 12.0,
        position: 0.25,
        spray: 0.05,
        pitch: 0.0,
        scale: PitchScale::Octaves,
        pitch_spray: 0.0,
        reverse: 0.0,
        env_attack: 0.5,
        env_hold: 0.0,
        env_curve: 0.0,
        spread: 0.5,
        feedback: 0.0,
        tone: 0.0,
        bpm: 120.0,
    };
    let qp = QuanticParamsSnapshot {
        playhead: 0.3,
        speed: 0.0,
        size_ms: 70.0,
        density: 18.0,
        jitter: 0.05,
        pitch: 0.0,
        pitch_jitter: 0.0,
        reverse: 0.0,
        spread: 0.5,
        tone: 0.0,
        env_attack: 0.5,
        env_hold: 0.0,
        env_curve: 0.0,
    };
    let sp = StretchParamsSnapshot {
        factor: 4.0,
        position: 0.25,
        start: 0.0,
        end: 1.0,
        blur: 0.2,
        shift: 0.0,
        shimmer: 0.0,
        gate: 0.0,
        tilt: 0.0,
        width: 0.8,
        freeze: false,
        capture: true,
    };
    let (wc, wq, ws, _, _) = compute_3way_morph_weights(2.0 / 3.0, 2.0 / 3.0);
    let (gc, gq, gs) = (wc.sqrt(), wq.sqrt(), ws.sqrt());
    let mut energy = 0.0_f32;
    for _ in 0..20000 {
        let (cl, cr) = cloud.process_sample(&mut buf, &cp, &tel);
        let (ql, qr) = quantic.process_sample(&buf, &qp, &tel);
        let (sl, sr_o) = stretch.process_sample(&buf, &sp, &tel);
        let ml = cl * gc + ql * gq + sl * gs;
        let mr = cr * gc + qr * gq + sr_o * gs;
        assert!(ml.is_finite() && mr.is_finite());
        energy += ml.abs() + mr.abs();
    }
    assert!(energy > 100.0, "Expected strong 3-way parallel mix energy, got {energy}");
}

#[test]
fn morph_triangle_barycentric_projection_and_corners() {
    use crate::params::compute_3way_morph_weights;
    use crate::ui::widgets::project_point_to_triangle_barycentric;
    use nih_plug_egui::egui::pos2;

    let vc = pos2(50.0, 10.0);
    let vq = pos2(10.0, 80.0);
    let vs = pos2(90.0, 80.0);

    assert_eq!(project_point_to_triangle_barycentric(vc.x, vc.y, vc, vq, vs), (1.0, 0.0, 0.0));
    assert_eq!(project_point_to_triangle_barycentric(vq.x, vq.y, vc, vq, vs), (0.0, 1.0, 0.0));
    assert_eq!(project_point_to_triangle_barycentric(vs.x, vs.y, vc, vq, vs), (0.0, 0.0, 1.0));
    let (def_c, def_q, def_s, _, _) = compute_3way_morph_weights(0.0, 1.0);
    assert!((def_c - 1.0).abs() < 1e-5 && def_q < 1e-5 && def_s < 1e-5);

    let cx = (vc.x + vq.x + vs.x) / 3.0;
    let cy = (vc.y + vq.y + vs.y) / 3.0;
    let (bc, bq, bs) = project_point_to_triangle_barycentric(cx, cy, vc, vq, vs);
    assert!((bc - 1.0 / 3.0).abs() < 1e-3);
    assert!((bq - 1.0 / 3.0).abs() < 1e-3);
    assert!((bs - 1.0 / 3.0).abs() < 1e-3);

    for (px, py) in [(-50.0, 120.0), (50.0, 120.0), (140.0, 40.0), (50.0, -30.0)] {
        let (wc, wq, ws) = project_point_to_triangle_barycentric(px, py, vc, vq, vs);
        assert!(wc >= 0.0 && wq >= 0.0 && ws >= 0.0);
        assert!((wc + wq + ws - 1.0).abs() < 1e-4);
    }
    let (wc, wq, ws) = project_point_to_triangle_barycentric(50.0, 120.0, vc, vq, vs);
    assert!(wc < 1e-4 && (wq - 0.5).abs() < 1e-3 && (ws - 0.5).abs() < 1e-3);
}

#[test]
fn smooth_morph_gain_and_independent_envelopes_and_volumes() {
    use crate::params::{smooth_morph_gain, OfvGrainParams};

    assert!(smooth_morph_gain(0.0) == 0.0);
    assert!(smooth_morph_gain(0.005) < 0.01, "Expected gentle fade-in near 0%, got {}", smooth_morph_gain(0.005));
    assert!((smooth_morph_gain(0.5) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4);
    assert!((smooth_morph_gain(1.0) - 1.0).abs() < 1e-5);

    let p = OfvGrainParams::default();
    assert!((p.cloud_gain_db.value()).abs() < 1e-5);
    assert!((p.quantic_gain_db.value()).abs() < 1e-5);
    assert!((p.stretch_gain_db.value()).abs() < 1e-5);
    assert_ne!(
        &p.grain_env_attack as *const _,
        &p.quantic_env_attack as *const _
    );
}

#[test]
fn cloud_single_grain_never_drops_to_zero() {
    let sr = 44100.0;
    let tel = UiTelemetry::new();
    let mut buf = StereoRingBuffer::new(sr);
    let mut cloud = CloudEngine::new(sr);
    let params = OfvGrainParams::default();
    let mut snap = CloudParamsSnapshot::from_params(&params, 120.0);
    snap.max_grains = 1;
    snap.size_ms = 24.0;
    snap.sync = crate::params::SyncDiv::Free;
    snap.spray = 0.0;
    snap.pitch = 0.0;
    snap.pitch_spray = 0.0;
    snap.reverse = 0.0;

    for i in 0..8192 {
        let s = (TAU * 220.0 * i as f32 / sr).sin() * 0.4;
        buf.push(s, s);
        let _ = cloud.process_sample(&mut buf, &snap, &tel);
    }

    let mut drops = 0usize;
    let mut checks = 0usize;
    for i in 0..16384 {
        let s = (TAU * 220.0 * (i + 8192) as f32 / sr).sin() * 0.4;
        buf.push(s, s);
        let _ = cloud.process_sample(&mut buf, &snap, &tel);
        if i % 256 == 0 {
            checks += 1;
            let active = tel.cloud_active_grains.load(Ordering::Relaxed);
            if active != 1 {
                drops += 1;
            }
        }
    }
    assert!(checks > 30);
    assert_eq!(drops, 0, "Expected rock-solid 1/1 active grain count, got {drops} drops out of {checks}");
}

#[test]
fn recorder_auto_expanding_up_to_5min_and_exports_wav() {
    let sr = 44100.0;
    let rec = CaptureRecorder::new(sr);
    assert_eq!(rec.duration_secs(), 300);
    assert_eq!(crate::dsp::recorder::MAX_CAPTURE_SECS, 300);

    rec.start_recording();
    assert_eq!(rec.state(), CaptureState::Recording);
    for i in 0..4096 {
        let s = (TAU * 330.0 * i as f32 / sr).sin() * 0.6;
        rec.push_sample(s, -s);
    }
    rec.drain_into_storage();
    assert_eq!(rec.recorded_frames(), 4096);
    let active_peaks = rec
        .peaks
        .iter()
        .filter(|p| p.load(Ordering::Relaxed) > 0.1)
        .count();
    assert!(
        active_peaks > crate::dsp::recorder::CAPTURE_PEAKS / 2,
        "Expected auto-expanding waveform to span across bar, got {active_peaks} active peaks"
    );

    rec.stop_recording();
    assert_eq!(rec.state(), CaptureState::Ready);
    let wav_path = rec.export_wav().expect("WAV export should succeed");
    let bytes = std::fs::read(&wav_path).expect("WAV file should be readable");
    let _ = std::fs::remove_file(&wav_path);
    assert_eq!(bytes.len(), 44 + 4096 * 2 * 3);
    assert_eq!(&bytes[0..4], b"RIFF");
}

#[test]
fn speed_knob_magnetic_snap_hits_musical_targets() {
    use crate::ui::widgets::apply_magnetic_targets_snap;
    const TARGETS: &[f32] = &[-2.0, -1.5, -1.0, -0.5, -0.25, 0.0, 0.25, 0.5, 1.0, 1.5, 2.0];

    for &t in TARGETS {
        assert_eq!(apply_magnetic_targets_snap(t + 0.055, TARGETS, 0.065), t);
        assert_eq!(apply_magnetic_targets_snap(t - 0.055, TARGETS, 0.065), t);
    }
    let free = apply_magnetic_targets_snap(0.73, TARGETS, 0.065);
    assert!((free - 0.73).abs() < 1e-6);
    let free_neg = apply_magnetic_targets_snap(-0.73, TARGETS, 0.065);
    assert!((free_neg + 0.73).abs() < 1e-6);
}

#[test]
fn undo_history_preserves_redo_on_sync_and_host_undo() {
    use crate::dsp::mod_matrix::ModMatrixBridge;
    use crate::params::OfvGrainParams;
    use crate::presets::capture_full_snapshot;
    use crate::ui::history::UndoHistory;

    let params = OfvGrainParams::default();
    let bridge = RackBridge::new(44100.0);
    let mod_bridge = ModMatrixBridge::new();
    let mut hist = UndoHistory::new();

    let snap0 = capture_full_snapshot(&params, &bridge, &mod_bridge);
    hist.record_if_changed("Init", snap0.clone());

    let mut slot = bridge.add_slot(FxKind::Delay, true);
    let snap1 = capture_full_snapshot(&params, &bridge, &mod_bridge);
    hist.record_if_changed("With Delay", snap1.clone());
    assert!(hist.can_undo());

    // Simulate Undo + slight float roundtrip drift via sync_current_entry
    let (n, _s) = hist.undo().expect("undo");
    assert_eq!(n, "Init");
    let mut drifted = snap0.clone();
    drifted.grain_mix += 0.0001;
    hist.sync_current_entry(&n, drifted.clone());
    for _ in 0..5 {
        hist.record_if_changed(&n, drifted.clone());
    }
    assert!(hist.can_redo(), "Redo MUST remain enabled after undo + sync!");

    // Redo back, then simulate host-initiated Ctrl+Z matching previous entry
    let _ = hist.redo().expect("redo");
    assert!(!hist.can_redo());
    slot.mix = 0.75;
    bridge.update_slot(&slot);
    let snap2 = capture_full_snapshot(&params, &bridge, &mod_bridge);
    hist.record_if_changed("With Delay", snap2);
    assert!(hist.can_undo());
    // Host reverts state back to snap1
    hist.record_if_changed("With Delay", snap1);
    assert!(hist.can_redo(), "Host-initiated Ctrl+Z must preserve Redo stack!");
}

#[test]
fn fx_rack_masked_host_mirror_never_resets_other_slots() {
    let sr = 44100.0;
    let bridge = RackBridge::new(sr);
    let mut s0 = bridge.add_slot(FxKind::Furnace, true);
    let mut s1 = bridge.add_slot(FxKind::ModSpace, true);
    s0.mix = 0.85;
    s1.mix = 0.72;
    if let crate::dsp::rack::FxSlotParams::ModSpace(ref mut mp) = s1.params {
        mp.depth = 0.91;
    }
    bridge.update_slot(&s0);
    bridge.update_slot(&s1);

    // Mirror ONLY slot 0 field k=2 (p0 / drive) — dirty bit = 1 << 2
    let mut fake_norms = [0.0_f32; 10];
    fake_norms[2] = 0.33;
    assert!(bridge.mirror_ui_from_host_masked(0, &fake_norms, 1 << 2));

    let after = bridge.snapshot_ui_slots();
    assert!(after[0].enabled, "Untouched slot 0 enabled must stay true");
    assert!((after[0].mix - 0.85).abs() < 1e-4, "Untouched slot 0 mix must stay 0.85");
    assert!(after[1].enabled, "Untouched slot 1 enabled must stay true");
    assert!((after[1].mix - 0.72).abs() < 1e-4, "Untouched slot 1 mix must stay 0.72");
    if let crate::dsp::rack::FxSlotParams::ModSpace(ref mp) = after[1].params {
        assert!((mp.depth - 0.91).abs() < 1e-4, "Untouched slot 1 depth must stay 0.91");
    } else {
        panic!("Slot 1 should remain ModSpace");
    }
    // Verify 100% wet default on newly created cards
    assert!((FxKind::Delay.default_mix() - 1.0).abs() < 1e-6);
    assert!((FxKind::Furnace.default_mix() - 1.0).abs() < 1e-6);
    assert!((FxKind::Vocoder.default_mix() - 1.0).abs() < 1e-6);
}

#[test]
fn startup_fade_in_prevents_frequency_sweep_and_clamps() {
    use crate::dsp::post::{DelayFx, DelayParams};
    use crate::params::SyncDiv;

    let sr = 44100.0;
    let mut dly = DelayFx::new(sr);
    let tel = UiTelemetry::new();
    let dp = DelayParams {
        sync: SyncDiv::D1_2,
        hz_mode: false,
        rate_hz: 1.0,
        time_ms: 900.0,
        feedback: 0.4,
        pingpong: 0.5,
        damp: 0.2,
        wow: 0.0,
        duck: 0.0,
    };
    // First call after reset snaps delay time immediately without ramping from 250ms -> 1000ms
    let (l, r) = dly.process_sample(0.5, -0.5, &dp, 120.0, 0, &tel);
    assert!(l.is_finite() && r.is_finite());
    assert!((tel.load_slot_delay_sec(0) - 1.0).abs() < 0.02);

    // Grain Mix default must be 100% wet
    let params = crate::params::OfvGrainParams::default();
    assert!((params.grain_mix.value() - 1.0).abs() < 1e-6);
    assert!((params.fx_s0.mix.value() - 1.0).abs() < 1e-6);
}

#[test]
fn dynamics_overtop_and_opto_produce_audible_compression() {
    use crate::dsp::fx_extra::{DynamicsFx, DynamicsParams};
    use crate::params::DynamicsMode;

    let sr = 44100.0;
    let tel = UiTelemetry::new();

    // Over-Top lifts quiet signal (-36 dB) and compresses loud signal (-2 dB)
    let mut fx_ot = DynamicsFx::new(sr);
    let p_ot = DynamicsParams::default();
    let quiet = 0.0158_f32;
    let mut q_peak = 0.0_f32;
    for i in 0..16000 {
        let s = (TAU * 500.0 * i as f32 / sr).sin() * quiet;
        let (l, _) = fx_ot.process_sample(s, s, &p_ot, &tel);
        if i > 10000 {
            q_peak = q_peak.max(l.abs());
        }
    }
    assert!(q_peak > quiet * 1.4, "Over-Top must lift quiet audio: in={quiet:.4} out={q_peak:.4}");

    // Opto produces smooth audible leveling distinct from dry input
    let mut fx_opto = DynamicsFx::new(sr);
    let p_opto = DynamicsParams {
        mode: DynamicsMode::Opto,
        depth: 1.0,
        downward: 0.85,
        time: 0.40,
        low_gain: 0.0,
        mid_gain: 0.0,
        high_gain: 0.0,
        ..Default::default()
    };
    let loud = 0.85_f32;
    let mut l_peak = 0.0_f32;
    for i in 0..16000 {
        let s = (TAU * 1000.0 * i as f32 / sr).sin() * loud;
        let (l, _) = fx_opto.process_sample(s, s, &p_opto, &tel);
        if i > 10000 {
            l_peak = l_peak.max(l.abs());
        }
    }
    assert!(l_peak < loud * 0.78 && l_peak > 0.05, "Opto must smoothly compress loud audio: out={l_peak:.4}");

    // Lowering band threshold must noticeably increase compression
    let mut fx_thr = DynamicsFx::new(sr);
    let p_low_thr = DynamicsParams {
        band_dn_thresh: [-40.0, -40.0, -40.0],
        ..p_opto.clone()
    };
    let mut thr_peak = 0.0_f32;
    for i in 0..16000 {
        let s = (TAU * 1000.0 * i as f32 / sr).sin() * loud;
        let (l, _) = fx_thr.process_sample(s, s, &p_low_thr, &tel);
        if i > 10000 {
            thr_peak = thr_peak.max(l.abs());
        }
    }
    assert!(thr_peak < l_peak, "Lower threshold must compress more: thr={thr_peak:.4} vs norm={l_peak:.4}");
}

#[test]
fn furnace_erosion_sine_and_noise_are_finite_and_audible() {
    use crate::dsp::post::{FurnaceFx, FurnaceParams};
    use crate::params::FurnaceMode;

    let sr = 44100.0;
    let tel = UiTelemetry::new();
    let def_f = FurnaceParams::default();
    assert!((def_f.drive - 0.10).abs() < 1e-6, "Furnace default drive must be 10%");

    let run = |mode: FurnaceMode, drive: f32, freq: f32| -> (f32, Vec<f32>) {
        let mut fx = FurnaceFx::new(sr);
        let p = FurnaceParams {
            mode,
            drive,
            erosion_freq: freq,
            ..Default::default()
        };
        let mut rms = 0.0_f32;
        let mut out = Vec::with_capacity(3840);
        for i in 0..4096 {
            let x = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
            let (l, r) = fx.process_sample(x, x, &p, &tel);
            assert!(l.is_finite() && r.is_finite());
            if i > 256 {
                rms += l * l;
                out.push(l);
            }
        }
        ((rms / 3840.0).sqrt(), out)
    };
    let mean_abs_diff = |a: &[f32], b: &[f32]| -> f32 {
        a.iter().zip(b.iter()).map(|(x, y)| (x - y).abs()).sum::<f32>() / a.len().max(1) as f32
    };

    let (_, s_ref) = run(FurnaceMode::ErosionSine, 0.0, 2800.0);
    let (r_sine_lo, s_lo) = run(FurnaceMode::ErosionSine, 0.10, 2800.0);
    let (r_sine_hi, s_hi) = run(FurnaceMode::ErosionSine, 0.70, 8200.0);
    let (_, n_ref) = run(FurnaceMode::ErosionNoise, 0.0, 4200.0);
    let (r_noise_lo, n_lo) = run(FurnaceMode::ErosionNoise, 0.10, 4200.0);
    let (r_noise_hi, n_hi) = run(FurnaceMode::ErosionNoise, 0.70, 12000.0);
    let d_sine_lo = mean_abs_diff(&s_lo, &s_ref);
    let d_sine_hi = mean_abs_diff(&s_hi, &s_ref);
    let d_noise_lo = mean_abs_diff(&n_lo, &n_ref);
    let d_noise_hi = mean_abs_diff(&n_hi, &n_ref);
    assert!(r_sine_lo > 0.08 && r_sine_hi > 0.08 && r_noise_lo > 0.08 && r_noise_hi > 0.08);
    assert!(d_sine_hi > d_sine_lo && d_noise_hi > d_noise_lo, "d_sine: {d_sine_lo:.4}->{d_sine_hi:.4}, d_noise: {d_noise_lo:.4}->{d_noise_hi:.4}");
}

#[test]
fn vocoder_default_is_audible_and_unity_level() {
    use crate::dsp::fx_extra::{VocoderFx, VocoderParams};
    use crate::dsp::midi::MidiState;

    let sr = 44100.0;
    let tel = UiTelemetry::new();
    let midi = MidiState::default();
    let aux_zero = [(0.0_f32, 0.0_f32); 4];
    let mut voc = VocoderFx::new(sr);
    let vp = VocoderParams::default();

    let mut in_sq = 0.0_f32;
    let mut out_sq = 0.0_f32;
    for i in 0..16000 {
        // Rich harmonic test voice signal
        let t = i as f32 / sr;
        let x = ((TAU * 220.0 * t).sin() + 0.5 * (TAU * 440.0 * t).sin() + 0.3 * (TAU * 880.0 * t).sin()) * 0.28;
        let (l, r) = voc.process_sample(x, x, &aux_zero, &vp, &midi, &tel);
        assert!(l.is_finite() && r.is_finite());
        if i > 4000 {
            in_sq += x * x;
            out_sq += 0.5 * (l * l + r * r);
        }
    }
    let in_rms = (in_sq / 12000.0).sqrt();
    let out_rms = (out_sq / 12000.0).sqrt();
    assert!(
        out_rms > in_rms * 0.55,
        "Default Vocoder must be clearly audible near unity: in_rms={in_rms:.4}, out_rms={out_rms:.4}"
    );
}

#[test]
fn glitcher_merged_multi_step_blocks_span_full_duration() {
    use crate::dsp::post::{
        shaper_block_bounds, ShaperFx, ShaperParams, STEP_HALF, STEP_PITCH_DN, STEP_REV,
        STEP_STRETCH, STEP_TAPE,
    };
    use crate::params::{ShaperRate, ShaperTarget};

    let mut steps = [0u8; 16];
    let mut links = [false; 16];
    for k in 4..8 {
        steps[k] = STEP_TAPE;
        links[k] = k > 4;
    }
    for idx in 4..8 {
        assert_eq!(shaper_block_bounds(&steps, &links, idx), (4, 4));
    }
    assert_eq!(shaper_block_bounds(&steps, &links, 3), (3, 1));
    assert_eq!(shaper_block_bounds(&steps, &links, 8), (8, 1));

    let sr = 44100.0;
    let tel = UiTelemetry::new();
    for code in [STEP_HALF, STEP_TAPE, STEP_REV, STEP_STRETCH, STEP_PITCH_DN] {
        let mut st = [0u8; 16];
        let mut lk = [false; 16];
        for k in 0..4 {
            st[k] = code;
            lk[k] = k > 0;
        }
        let mut fx = ShaperFx::new(sr);
        let p = ShaperParams {
            rate: ShaperRate::Bar1,
            target: ShaperTarget::Volume,
            steps: st,
            step_links: lk,
            time_depth: 0.0,
            vol_depth: 0.0,
            ..Default::default()
        };
        let mut energy = 0.0_f32;
        for i in 0..44100 {
            let x = (TAU * 220.0 * i as f32 / sr).sin() * 0.5;
            let (l, r) = fx.process_sample(x, -x, &p, 120.0, Some(i as i64), 0, &tel);
            assert!(l.is_finite() && r.is_finite(), "Merged step {code} non-finite at {i}");
            assert!(l.abs() < 4.0 && r.abs() < 4.0);
            energy += l * l + r * r;
        }
        assert!(energy > 10.0, "Merged step {code} produced silent output");
    }
}

#[test]
fn glitcher_step_links_serde_backwards_compat() {
    use crate::dsp::post::ShaperParams;

    let legacy = r#"{
        "rate":"Bar1",
        "target":"HalfTime",
        "depth":1.0,
        "smooth":0.25,
        "curve":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],
        "band":"Full",
        "res_tone":0.5,
        "time_curve":[1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1],
        "steps":[0,0,2,2,0,0,0,0,0,0,0,0,0,0,0,0],
        "time_depth":0.0,
        "vol_depth":0.0,
        "retrig_rate":0.5,
        "active_slot":0
    }"#;
    let parsed: ShaperParams = serde_json::from_str(legacy).expect("legacy ShaperParams JSON");
    assert_eq!(parsed.step_links, [false; 16]);
    assert_eq!(parsed.steps[2], 2);
}
