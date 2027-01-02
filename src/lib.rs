pub mod dsp;
pub mod fx_presets;
pub mod params;
pub mod presets;
pub mod telemetry;
pub mod ui;

use crate::dsp::buffer::{BufferMode, StereoRingBuffer, StretchBufferBridge};
use crate::dsp::cloud::{CloudEngine, CloudParamsSnapshot};
use crate::dsp::midi::MidiState;
use crate::dsp::mod_matrix::{
    eval_global_offset, GlobalModParam, ModMatrixBridge, ModRoute, GLOBAL_MOD_COUNT, MAX_MOD_ROUTES,
};
use crate::dsp::oversampling::{soft_clip_sample, StereoOversampler};
use crate::dsp::quantic::{QuanticEngine, QuanticParamsSnapshot};
use crate::dsp::rack::{RackBridge, RackEngine};
use crate::dsp::recorder::CaptureRecorder;
use crate::dsp::stretch::{StretchEngine, StretchParamsSnapshot};
use crate::dsp::DcBlocker;
use crate::params::{compute_3way_morph_weights, smooth_morph_gain, EngineMode, OfvGrainParams};
use crate::telemetry::UiTelemetry;
use crate::ui::editor::create_aspect_locked_editor;
use crate::ui::{draw_ui, EditorState};
use nih_plug::prelude::*;
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub struct OfvGrain {
    params: Arc<OfvGrainParams>,
    telemetry: Arc<UiTelemetry>,
    recorder: Arc<CaptureRecorder>,
    rack_bridge: Arc<RackBridge>,
    mod_bridge: Arc<ModMatrixBridge>,
    stretch_buf_bridge: Arc<StretchBufferBridge>,

    cloud_buffer: StereoRingBuffer,
    quantic_buffer: StereoRingBuffer,
    stretch_buffer: StereoRingBuffer,
    cloud: CloudEngine,
    quantic: QuanticEngine,
    stretch: StretchEngine,
    rack: RackEngine,
    midi_state: MidiState,
    dc_blocker: DcBlocker,
    master_os: StereoOversampler,

    mod_routes: [Option<ModRoute>; MAX_MOD_ROUTES],
    mod_len: usize,
    last_mod_rev: u64,
    last_rack_rev: u64,
    fx_host_synced: bool,
    last_host_fx: [[f32; 10]; 8],

    sample_rate: f32,
    active_engine: EngineMode,
    prev_engine: EngineMode,
    xfade_pos: f32,
    xfade_inc: f32,
    reported_latency: u32,

    lp_bass: f32,
    lp_mid: f32,
    env_bass: f32,
    env_mid: f32,
    env_treble: f32,
    env_follow: f32,
    master_bypass_env: f32,
    rack_bypass_env: f32,
    smooth_g_c: f32,
    smooth_g_q: f32,
    smooth_g_s: f32,
    startup_mute_remaining: usize,
    startup_fade_pos: usize,
    startup_fade_len: usize,
}

impl Default for OfvGrain {
    fn default() -> Self {
        let sr = 44100.0;
        let mut dc_blocker = DcBlocker::default();
        dc_blocker.set_sample_rate(sr);
        let rack_bridge = Arc::new(RackBridge::new(sr));
        let mod_bridge = Arc::new(ModMatrixBridge::new());
        let params = Arc::new(OfvGrainParams::default());
        let init_stretch_secs = params.stretch_buf_len.value().seconds();
        let stretch_buf_bridge = Arc::new(StretchBufferBridge::new(sr, init_stretch_secs));
        if let Ok(mut j) = params.fx_rack_json.lock() {
            *j = rack_bridge.serialize_json();
        }
        Self {
            params,
            telemetry: Arc::new(UiTelemetry::new()),
            recorder: Arc::new(CaptureRecorder::new(sr)),
            rack_bridge,
            mod_bridge,
            stretch_buf_bridge,
            cloud_buffer: StereoRingBuffer::new(sr),
            quantic_buffer: StereoRingBuffer::new(sr),
            stretch_buffer: StereoRingBuffer::new_with_seconds(sr, init_stretch_secs),
            cloud: CloudEngine::new(sr),
            quantic: QuanticEngine::new(sr),
            stretch: StretchEngine::new(),
            rack: RackEngine::new(sr),
            midi_state: MidiState::default(),
            dc_blocker,
            master_os: StereoOversampler::new(),
            mod_routes: [None; MAX_MOD_ROUTES],
            mod_len: 0,
            last_mod_rev: 0,
            last_rack_rev: 0,
            fx_host_synced: false,
            last_host_fx: [[0.5; 10]; 8],
            sample_rate: sr,
            active_engine: EngineMode::Cloud,
            prev_engine: EngineMode::Cloud,
            xfade_pos: 1.0,
            xfade_inc: 1.0 / (sr * 0.015),
            reported_latency: 0,
            lp_bass: 0.0,
            lp_mid: 0.0,
            env_bass: 0.0,
            env_mid: 0.0,
            env_treble: 0.0,
            env_follow: 0.0,
            master_bypass_env: 0.0,
            rack_bypass_env: 0.0,
            smooth_g_c: 1.0,
            smooth_g_q: 0.0,
            smooth_g_s: 0.0,
            startup_mute_remaining: 0,
            startup_fade_pos: 0,
            startup_fade_len: 0,
        }
    }
}

impl OfvGrain {
    fn snap_all_smoothers(params: &OfvGrainParams) {
        macro_rules! snap {
            ($($field:ident),* $(,)?) => {
                $(
                    let v = params.$field.value();
                    params.$field.smoothed.reset(v);
                )*
            };
        }
        snap!(
            engine_morph,
            engine_morph_b,
            soft_clip,
            macro_1,
            macro_2,
            macro_3,
            macro_4,
            grain_mix,
            post_mix,
            output_db,
            cloud_gain_db,
            quantic_gain_db,
            stretch_gain_db,
            cloud_size_ms,
            cloud_density,
            cloud_position,
            cloud_spray,
            cloud_pitch,
            cloud_pitch_spray,
            cloud_reverse,
            cloud_spread,
            cloud_feedback,
            cloud_tone,
            quantic_playhead,
            quantic_speed,
            quantic_size_ms,
            quantic_density,
            quantic_jitter,
            quantic_pitch,
            quantic_pitch_jitter,
            quantic_reverse,
            quantic_spread,
            quantic_tone,
            stretch_start,
            stretch_end,
            stretch_factor,
            stretch_position,
            stretch_blur,
            stretch_shift,
            stretch_shimmer,
            stretch_gate,
            stretch_tilt,
            stretch_width,
        );
    }

    fn arm_startup_safety(&mut self) {
        Self::snap_all_smoothers(&self.params);
        let (wc, wq, ws, _, _) = compute_3way_morph_weights(
            self.params.engine_morph.value(),
            self.params.engine_morph_b.value(),
        );
        self.smooth_g_c =
            smooth_morph_gain(wc) * util::db_to_gain_fast(self.params.cloud_gain_db.value());
        self.smooth_g_q =
            smooth_morph_gain(wq) * util::db_to_gain_fast(self.params.quantic_gain_db.value());
        self.smooth_g_s =
            smooth_morph_gain(ws) * util::db_to_gain_fast(self.params.stretch_gain_db.value());
        self.master_bypass_env = if self.params.master_bypass.value() { 1.0 } else { 0.0 };
        self.rack_bypass_env = if self.params.fx_rack_bypass.value() { 1.0 } else { 0.0 };
        self.env_follow = 0.0;
        self.startup_mute_remaining = 64;
        self.startup_fade_pos = 0;
        self.startup_fade_len = (0.045 * self.sample_rate).round().max(128.0) as usize;
    }
}

impl Plugin for OfvGrain {
    const NAME: &'static str = "granos";
    const VENDOR: &'static str = "ofv";
    const URL: &'static str = "https://github.com/ofvvv/granos";
    const EMAIL: &'static str = "dev@ofvaudio.local";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");

    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[
                new_nonzero_u32(2),
                new_nonzero_u32(2),
                new_nonzero_u32(2),
                new_nonzero_u32(2),
            ],
            aux_output_ports: &[],
            names: PortNames {
                layout: Some("Stereo + 4 Sidechain Buses"),
                main_input: Some("Main In"),
                main_output: Some("Main Out"),
                aux_inputs: &["Aux 1", "Aux 2", "Aux 3", "Aux 4"],
                aux_outputs: &[],
            },
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            aux_input_ports: &[new_nonzero_u32(2)],
            aux_output_ports: &[],
            names: PortNames {
                layout: Some("Stereo + Sidechain Carrier"),
                main_input: Some("Main In"),
                main_output: Some("Main Out"),
                aux_inputs: &["Aux 1"],
                aux_outputs: &[],
            },
        },
        AudioIOLayout {
            main_input_channels: NonZeroU32::new(2),
            main_output_channels: NonZeroU32::new(2),
            ..AudioIOLayout::const_default()
        },
    ];

    const MIDI_INPUT: MidiConfig = MidiConfig::Basic;
    const MIDI_OUTPUT: MidiConfig = MidiConfig::None;
    const SAMPLE_ACCURATE_AUTOMATION: bool = false;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.params.clone()
    }

    fn editor(&mut self, _async_executor: AsyncExecutor<Self>) -> Option<Box<dyn Editor>> {
        let params = self.params.clone();
        let telemetry = self.telemetry.clone();
        let recorder = self.recorder.clone();
        let rack_bridge = self.rack_bridge.clone();
        let mod_bridge = self.mod_bridge.clone();
        let stretch_buf_bridge = self.stretch_buf_bridge.clone();
        let window_state = self.params.editor_state.clone();
        create_aspect_locked_editor(
            self.params.editor_state.clone(),
            EditorState::default(),
            |egui_ctx, state| {
                crate::ui::theme::setup_fonts(egui_ctx);
                state.dither_bg.invalidate_texture();
                state.dither_surface.invalidate_texture();
                state.waveform_vis.invalidate_texture();
                state.morph_vis.invalidate_texture();
                state.meter_vis.invalidate_texture();
                state.initialized = true;
            },
            move |egui_ctx, setter, state| {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    draw_ui(
                        egui_ctx,
                        setter,
                        &params,
                        &telemetry,
                        &recorder,
                        &rack_bridge,
                        &mod_bridge,
                        &stretch_buf_bridge,
                        &window_state,
                        state,
                    );
                }));
            },
        )
    }

    fn initialize(
        &mut self,
        _audio_io_layout: &AudioIOLayout,
        buffer_config: &BufferConfig,
        context: &mut impl InitContext<Self>,
    ) -> bool {
        let sr = buffer_config.sample_rate.max(8000.0);
        let stretch_secs = self.params.stretch_buf_len.value().seconds();
        self.sample_rate = sr;
        self.cloud_buffer.resize(sr);
        self.quantic_buffer.resize(sr);
        self.stretch_buffer.resize_seconds(sr, stretch_secs);
        self.stretch_buf_bridge
            .set_sample_rate_and_secs(sr, stretch_secs);
        self.cloud.set_sample_rate(sr);
        self.quantic.set_sample_rate(sr);
        self.stretch.reset();
        self.rack_bridge.set_sample_rate(sr);
        self.rack.set_sample_rate(sr);
        if let Ok(json) = self.params.fx_rack_json.lock() {
            let _ = self.rack_bridge.load_from_json(&json);
        }
        self.rack.sync_commands(&self.rack_bridge);
        self.last_rack_rev = self.rack_bridge.revision();
        self.rack.arm_host_sync_cooldown(48);
        self.rack.apply_host_automation(
            &self.rack_bridge,
            &self.params,
            &mut self.last_host_fx,
            true,
            &self.telemetry,
        );
        self.fx_host_synced = true;
        if let Ok(mjson) = self.params.mod_matrix_json.lock() {
            let _ = self.mod_bridge.load_from_json(&mjson);
        }
        self.mod_bridge
            .sync_into(&mut self.mod_routes, &mut self.mod_len, &mut self.last_mod_rev);
        self.master_os.reset();
        self.dc_blocker.set_sample_rate(sr);
        self.xfade_inc = 1.0 / (sr * 0.015).max(32.0);
        self.xfade_pos = 1.0;

        self.active_engine = self.params.engine.value();
        self.prev_engine = self.active_engine;
        // 0.0 ms PDC across ALL 3 engines (Cloud, Quantic & Stretch N=16384)!
        self.reported_latency = 0;
        context.set_latency_samples(0);

        self.telemetry.sample_rate.store(sr, Ordering::Relaxed);
        self.telemetry.latency_samples.store(0, Ordering::Relaxed);
        self.recorder.set_sample_rate(sr);
        self.arm_startup_safety();
        true
    }

    fn reset(&mut self) {
        self.cloud_buffer.clear();
        self.quantic_buffer.clear();
        self.stretch_buffer.clear();
        self.cloud.reset();
        self.quantic.reset();
        self.stretch.reset();
        self.rack.reset();
        self.rack.arm_host_sync_cooldown(48);
        self.midi_state.reset();
        self.master_os.reset();
        self.dc_blocker.reset();
        self.telemetry.clear_vis_grains();
        self.xfade_pos = 1.0;
        self.arm_startup_safety();
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        aux: &mut AuxiliaryBuffers,
        context: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let num_samples = buffer.samples();
        if num_samples == 0 {
            return ProcessStatus::Normal;
        }

        // Apply any queued dynamic FX card changes, Stretch buffer swap & mod routes (non-blocking, zero alloc!)
        if self.stretch_buf_bridge.try_swap_into(&mut self.stretch_buffer) {
            self.stretch.reset();
            for pk in &self.telemetry.stretch_waveform_peaks {
                pk.store(0.0, Ordering::Relaxed);
            }
            self.telemetry
                .stretch_write_head_norm
                .store(0.0, Ordering::Relaxed);
        }
        let rack_rev = self.rack_bridge.revision();
        let did_rack_cmd = self.rack.sync_commands(&self.rack_bridge);
        let rack_changed = did_rack_cmd || rack_rev != self.last_rack_rev;
        self.last_rack_rev = rack_rev;
        self.mod_bridge
            .sync_into(&mut self.mod_routes, &mut self.mod_len, &mut self.last_mod_rev);
        let sync_baseline = rack_changed || !self.fx_host_synced;
        self.rack.apply_host_automation(
            &self.rack_bridge,
            &self.params,
            &mut self.last_host_fx,
            sync_baseline,
            &self.telemetry,
        );
        self.fx_host_synced = true;

        let c_freeze = self.params.freeze.value();
        let q_freeze = self.params.quantic_freeze.value();
        let s_freeze = self.params.stretch_freeze.value();
        self.cloud_buffer
            .set_mode(if c_freeze { BufferMode::Frozen } else { BufferMode::Live });
        self.quantic_buffer
            .set_mode(if q_freeze { BufferMode::Frozen } else { BufferMode::Live });
        self.stretch_buffer
            .set_mode(if s_freeze { BufferMode::Frozen } else { BufferMode::Live });

        // Active tab strictly controls which editor panel is shown; all 3 engines run with 0 ms PDC
        // and mix continuously via the 3-way parallel morph ribbon!
        let target_engine = self.params.engine.value();
        if target_engine != self.active_engine {
            self.prev_engine = self.active_engine;
            self.active_engine = target_engine;
        }
        if self.reported_latency != 0 {
            self.reported_latency = 0;
            context.set_latency_samples(0);
            self.telemetry.latency_samples.store(0, Ordering::Relaxed);
        }

        let transport = context.transport();
        let bpm = transport.tempo.unwrap_or(120.0).clamp(20.0, 400.0);
        let pos_samples = if transport.playing {
            transport.pos_samples()
        } else {
            None
        };

        let cloud_base = CloudParamsSnapshot::from_params(&self.params, bpm);
        let mut quantic_base = QuanticParamsSnapshot::from_params(&self.params);
        let mut stretch_base = StretchParamsSnapshot::from_params(&self.params);
        let os_mode = self.params.oversampling.value();
        let master_byp_tgt = if self.params.master_bypass.value() { 1.0_f32 } else { 0.0_f32 };
        let rack_byp_tgt = if self.params.fx_rack_bypass.value() { 1.0_f32 } else { 0.0_f32 };
        let bypass_c = 1.0 - (-1.0 / (0.005 * self.sample_rate)).exp();
        let morph_c = 1.0 - (-1.0 / (0.015 * self.sample_rate)).exp();
        let env_att_c = 1.0 - (-1.0 / (0.003 * self.sample_rate)).exp();
        let env_rel_c = 1.0 - (-1.0 / (0.090 * self.sample_rate)).exp();

        let mut peak_l = 0.0_f32;
        let mut peak_r = 0.0_f32;
        let mut sum_sq_l = 0.0_f32;
        let mut sum_sq_r = 0.0_f32;
        let mut in_peak = 0.0_f32;
        let mut lim_hit_max = 0.0_f32;
        let mut clip_act_max = 0.0_f32;

        let bass_c = 1.0 - (-2.0 * std::f32::consts::PI * 160.0 / self.sample_rate).exp();
        let mid_c = 1.0 - (-2.0 * std::f32::consts::PI * 1800.0 / self.sample_rate).exp();

        let channel_slices = buffer.as_slice();
        if channel_slices.len() < 2 {
            return ProcessStatus::Normal;
        }
        let (left_slice, rest) = channel_slices.split_at_mut(1);
        let left = &mut left_slice[0];
        let right = &mut rest[0];

        let mut sample_pos_cur = pos_samples;
        let frame_count = num_samples.min(left.len()).min(right.len());
        let mut aux_slices: [Option<&mut [&mut [f32]]>; 4] = [None, None, None, None];
        for (dst, buf) in aux_slices.iter_mut().zip(aux.inputs.iter_mut().take(4)) {
            if buf.channels() > 0 && buf.samples() > 0 {
                *dst = Some(buf.as_slice());
            }
        }
        let mut aux_peaks = [0.0_f32; 4];
        let mut next_event = context.next_event();

        for i in 0..frame_count {
            while let Some(ev) = next_event {
                if ev.timing() > i as u32 {
                    break;
                }
                match ev {
                    NoteEvent::NoteOn { note, velocity, .. } => {
                        self.midi_state.note_on(note, velocity);
                    }
                    NoteEvent::NoteOff { note, .. } | NoteEvent::Choke { note, .. } => {
                        self.midi_state.note_off(note);
                    }
                    NoteEvent::MidiPitchBend { value, .. } => {
                        self.midi_state.set_pitch_bend(value);
                    }
                    _ => {}
                }
                next_event = context.next_event();
            }

            let dry_l = if left[i].is_finite() { left[i] } else { 0.0 };
            let dry_r = if right[i].is_finite() { right[i] } else { 0.0 };
            let mut aux_bus = [(0.0_f32, 0.0_f32); 4];
            for k in 0..4 {
                if let Some(ref sc) = aux_slices[k] {
                    let raw_l = sc.first().and_then(|c| c.get(i)).copied().unwrap_or(0.0);
                    let raw_r = sc
                        .get(1)
                        .or_else(|| sc.first())
                        .and_then(|c| c.get(i))
                        .copied()
                        .unwrap_or(0.0);
                    let al = if raw_l.is_finite() { raw_l } else { 0.0 };
                    let ar = if raw_r.is_finite() { raw_r } else { 0.0 };
                    aux_bus[k] = (al, ar);
                    aux_peaks[k] = aux_peaks[k].max(al.abs().max(ar.abs()));
                }
            }
            let in_mag = dry_l.abs().max(dry_r.abs());
            in_peak = in_peak.max(in_mag);
            let ec = if in_mag > self.env_follow { env_att_c } else { env_rel_c };
            self.env_follow += ec * (in_mag - self.env_follow);
            let env_val = (self.env_follow * 1.45).clamp(0.0, 1.0);

            if let Some(ref mut p) = sample_pos_cur {
                *p += 1;
            }
            quantic_base.playhead = self.params.quantic_playhead.smoothed.next();
            stretch_base.position = self.params.stretch_position.smoothed.next();
            let base_morph = self.params.engine_morph.smoothed.next().clamp(0.0, 1.0);
            let base_morph_b = self.params.engine_morph_b.smoothed.next().clamp(0.0, 1.0);
            let base_grain_mix = self.params.grain_mix.smoothed.next().clamp(0.0, 1.0);
            let base_post_mix = self.params.post_mix.smoothed.next().clamp(0.0, 1.0);
            let base_soft_clip = self.params.soft_clip.smoothed.next().clamp(0.0, 1.0);
            let base_out_db = self.params.output_db.smoothed.next();
            let base_c_gain_db = self.params.cloud_gain_db.smoothed.next();
            let base_q_gain_db = self.params.quantic_gain_db.smoothed.next();
            let base_s_gain_db = self.params.stretch_gain_db.smoothed.next();
            let macros = [
                self.params.macro_1.smoothed.next().clamp(0.0, 1.0),
                self.params.macro_2.smoothed.next().clamp(0.0, 1.0),
                self.params.macro_3.smoothed.next().clamp(0.0, 1.0),
                self.params.macro_4.smoothed.next().clamp(0.0, 1.0),
            ];

            self.master_bypass_env += bypass_c * (master_byp_tgt - self.master_bypass_env);
            self.rack_bypass_env += bypass_c * (rack_byp_tgt - self.rack_bypass_env);

            // Evaluate universal modulation matrix offsets (zero heap alloc, cycle-free)
            let mut global_norms = [0.0_f32; GLOBAL_MOD_COUNT];
            let mut morph = base_morph;
            let mut morph_b = base_morph_b;
            let mut grain_mix = base_grain_mix;
            let mut post_mix = base_post_mix;
            let mut soft_clip = base_soft_clip;
            let mut out_db = base_out_db;
            let mut c_gain_db = base_c_gain_db;
            let mut q_gain_db = base_q_gain_db;
            let mut s_gain_db = base_s_gain_db;
            let mut cloud_p = CloudParamsSnapshot { ..cloud_base };
            let mut quantic_p = QuanticParamsSnapshot { ..quantic_base };
            let mut stretch_p = StretchParamsSnapshot { ..stretch_base };

            if self.mod_len > 0 {
                global_norms[GlobalModParam::EngineMorph.index()] = base_morph;
                global_norms[GlobalModParam::EngineMorphB.index()] = base_morph_b;
                global_norms[GlobalModParam::CloudGain.index()] = ((base_c_gain_db + 24.0) / 36.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::QuanticGain.index()] = ((base_q_gain_db + 24.0) / 36.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::StretchGain.index()] = ((base_s_gain_db + 24.0) / 36.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::GrainMix.index()] = base_grain_mix;
                global_norms[GlobalModParam::PostMix.index()] = base_post_mix;
                global_norms[GlobalModParam::SoftClip.index()] = base_soft_clip;
                global_norms[GlobalModParam::OutputDb.index()] = ((base_out_db + 24.0) / 36.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::CloudGrains.index()] = ((cloud_base.max_grains as f32 - 1.0) / 63.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::CloudSize.index()] = ((cloud_base.size_ms - 8.0) / 492.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::CloudPosition.index()] = cloud_base.position;
                global_norms[GlobalModParam::CloudSpray.index()] = cloud_base.spray;
                global_norms[GlobalModParam::CloudPitch.index()] = ((cloud_base.pitch + 24.0) / 48.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::CloudPitchSpray.index()] = cloud_base.pitch_spray;
                global_norms[GlobalModParam::CloudReverse.index()] = cloud_base.reverse;
                global_norms[GlobalModParam::CloudSpread.index()] = cloud_base.spread;
                global_norms[GlobalModParam::CloudFeedback.index()] = (cloud_base.feedback / 0.92).clamp(0.0, 1.0);
                global_norms[GlobalModParam::CloudTone.index()] = (cloud_base.tone * 0.5 + 0.5).clamp(0.0, 1.0);
                global_norms[GlobalModParam::QuanticPlayhead.index()] = quantic_base.playhead;
                global_norms[GlobalModParam::QuanticSpeed.index()] = ((quantic_base.speed + 2.0) / 4.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::QuanticSize.index()] = ((quantic_base.size_ms - 6.0) / 494.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::QuanticDensity.index()] = ((quantic_base.density - 2.0) / 78.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::QuanticJitter.index()] = quantic_base.jitter;
                global_norms[GlobalModParam::QuanticPitch.index()] = ((quantic_base.pitch + 24.0) / 48.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::QuanticPitchJitter.index()] = quantic_base.pitch_jitter;
                global_norms[GlobalModParam::QuanticReverse.index()] = quantic_base.reverse;
                global_norms[GlobalModParam::QuanticSpread.index()] = quantic_base.spread;
                global_norms[GlobalModParam::QuanticTone.index()] = (quantic_base.tone * 0.5 + 0.5).clamp(0.0, 1.0);
                global_norms[GlobalModParam::StretchFactor.index()] = ((stretch_base.factor - 1.0) / 99.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::StretchPosition.index()] = stretch_base.position;
                global_norms[GlobalModParam::StretchBlur.index()] = stretch_base.blur;
                global_norms[GlobalModParam::StretchShift.index()] = ((stretch_base.shift + 12.0) / 24.0).clamp(0.0, 1.0);
                global_norms[GlobalModParam::StretchShimmer.index()] = (stretch_base.shimmer * 0.5 + 0.5).clamp(0.0, 1.0);
                global_norms[GlobalModParam::StretchGate.index()] = stretch_base.gate;
                global_norms[GlobalModParam::StretchTilt.index()] = (stretch_base.tilt * 0.5 + 0.5).clamp(0.0, 1.0);
                global_norms[GlobalModParam::StretchWidth.index()] = stretch_base.width;

                let empty_fx: &[(u64, f32, [f32; 8])] = &[];
                let mr = &self.mod_routes;
                let ml = self.mod_len;
                let mo = |g: GlobalModParam| eval_global_offset(mr, ml, g, &macros, env_val, &global_norms, empty_fx);

                morph = (base_morph + mo(GlobalModParam::EngineMorph)).clamp(0.0, 1.0);
                morph_b = (base_morph_b + mo(GlobalModParam::EngineMorphB)).clamp(0.0, 1.0);
                grain_mix = (base_grain_mix + mo(GlobalModParam::GrainMix)).clamp(0.0, 1.0);
                post_mix = (base_post_mix + mo(GlobalModParam::PostMix)).clamp(0.0, 1.0);
                soft_clip = (base_soft_clip + mo(GlobalModParam::SoftClip)).clamp(0.0, 1.0);
                out_db = (base_out_db + mo(GlobalModParam::OutputDb) * 36.0).clamp(-24.0, 12.0);
                c_gain_db = (base_c_gain_db + mo(GlobalModParam::CloudGain) * 36.0).clamp(-24.0, 12.0);
                q_gain_db = (base_q_gain_db + mo(GlobalModParam::QuanticGain) * 36.0).clamp(-24.0, 12.0);
                s_gain_db = (base_s_gain_db + mo(GlobalModParam::StretchGain) * 36.0).clamp(-24.0, 12.0);

                cloud_p.max_grains = ((cloud_base.max_grains as f32 + mo(GlobalModParam::CloudGrains) * 63.0).round() as i32).clamp(1, 64) as usize;
                cloud_p.size_ms = (cloud_base.size_ms + mo(GlobalModParam::CloudSize) * 492.0).clamp(8.0, 500.0);
                cloud_p.position = (cloud_base.position + mo(GlobalModParam::CloudPosition)).clamp(0.0, 1.0);
                cloud_p.spray = (cloud_base.spray + mo(GlobalModParam::CloudSpray)).clamp(0.0, 1.0);
                cloud_p.pitch = (cloud_base.pitch + mo(GlobalModParam::CloudPitch) * 48.0).clamp(-24.0, 24.0);
                cloud_p.pitch_spray = (cloud_base.pitch_spray + mo(GlobalModParam::CloudPitchSpray)).clamp(0.0, 1.0);
                cloud_p.reverse = (cloud_base.reverse + mo(GlobalModParam::CloudReverse)).clamp(0.0, 1.0);
                cloud_p.spread = (cloud_base.spread + mo(GlobalModParam::CloudSpread)).clamp(0.0, 1.0);
                cloud_p.feedback = (cloud_base.feedback + mo(GlobalModParam::CloudFeedback) * 0.92).clamp(0.0, 0.92);
                cloud_p.tone = (cloud_base.tone + mo(GlobalModParam::CloudTone) * 2.0).clamp(-1.0, 1.0);

                quantic_p.playhead = (quantic_base.playhead + mo(GlobalModParam::QuanticPlayhead)).clamp(0.0, 1.0);
                quantic_p.speed = (quantic_base.speed + mo(GlobalModParam::QuanticSpeed) * 4.0).clamp(-2.0, 2.0);
                quantic_p.size_ms = (quantic_base.size_ms + mo(GlobalModParam::QuanticSize) * 494.0).clamp(6.0, 500.0);
                quantic_p.density = (quantic_base.density + mo(GlobalModParam::QuanticDensity) * 78.0).clamp(2.0, 80.0);
                quantic_p.jitter = (quantic_base.jitter + mo(GlobalModParam::QuanticJitter)).clamp(0.0, 1.0);
                quantic_p.pitch = (quantic_base.pitch + mo(GlobalModParam::QuanticPitch) * 48.0).clamp(-24.0, 24.0);
                quantic_p.pitch_jitter = (quantic_base.pitch_jitter + mo(GlobalModParam::QuanticPitchJitter)).clamp(0.0, 1.0);
                quantic_p.reverse = (quantic_base.reverse + mo(GlobalModParam::QuanticReverse)).clamp(0.0, 1.0);
                quantic_p.spread = (quantic_base.spread + mo(GlobalModParam::QuanticSpread)).clamp(0.0, 1.0);
                quantic_p.tone = (quantic_base.tone + mo(GlobalModParam::QuanticTone) * 2.0).clamp(-1.0, 1.0);

                stretch_p.factor = (stretch_base.factor + mo(GlobalModParam::StretchFactor) * 99.0).clamp(1.0, 100.0);
                stretch_p.position = (stretch_base.position + mo(GlobalModParam::StretchPosition)).clamp(0.0, 1.0);
                stretch_p.blur = (stretch_base.blur + mo(GlobalModParam::StretchBlur)).clamp(0.0, 1.0);
                stretch_p.shift = (stretch_base.shift + mo(GlobalModParam::StretchShift) * 24.0).clamp(-12.0, 12.0);
                stretch_p.shimmer = (stretch_base.shimmer + mo(GlobalModParam::StretchShimmer) * 2.0).clamp(-1.0, 1.0);
                stretch_p.gate = (stretch_base.gate + mo(GlobalModParam::StretchGate)).clamp(0.0, 1.0);
                stretch_p.tilt = (stretch_base.tilt + mo(GlobalModParam::StretchTilt) * 2.0).clamp(-1.0, 1.0);
                stretch_p.width = (stretch_base.width + mo(GlobalModParam::StretchWidth)).clamp(0.0, 1.0);
            }

            self.cloud_buffer.push(dry_l, dry_r);
            self.quantic_buffer.push(dry_l, dry_r);
            self.stretch_buffer.push(dry_l, dry_r);
            self.cloud_buffer.update_telemetry_target(
                &self.telemetry.cloud_waveform_peaks,
                &self.telemetry.cloud_write_head_norm,
                &self.telemetry.cloud_frozen,
            );
            self.quantic_buffer.update_telemetry_target(
                &self.telemetry.quantic_waveform_peaks,
                &self.telemetry.quantic_write_head_norm,
                &self.telemetry.quantic_frozen,
            );
            self.stretch_buffer.update_telemetry_target(
                &self.telemetry.stretch_waveform_peaks,
                &self.telemetry.stretch_write_head_norm,
                &self.telemetry.stretch_frozen,
            );
            // Keep legacy fields mirrored to the currently active engine
            let active_frozen = match self.active_engine {
                EngineMode::Cloud => c_freeze,
                EngineMode::Quantic => q_freeze,
                EngineMode::Stretch => s_freeze,
            };
            self.telemetry.is_frozen.store(active_frozen, Ordering::Relaxed);
            let active_head = if self.active_engine == EngineMode::Quantic {
                self.telemetry.quantic_write_head_norm.load(Ordering::Relaxed)
            } else {
                self.telemetry.cloud_write_head_norm.load(Ordering::Relaxed)
            };
            self.telemetry.write_head_norm.store(active_head, Ordering::Relaxed);

            // Stage 1: Ultra-smooth 0-ms PDC parallel 3-engine mix (sin curve + 15 ms per-engine ramp)
            let (w_c, w_q, w_s, _, _) = compute_3way_morph_weights(morph, morph_b);
            let (tgt_gc, tgt_gq, tgt_gs) = if grain_mix <= 0.001 {
                (0.0, 0.0, 0.0)
            } else {
                (
                    smooth_morph_gain(w_c) * util::db_to_gain_fast(c_gain_db),
                    smooth_morph_gain(w_q) * util::db_to_gain_fast(q_gain_db),
                    smooth_morph_gain(w_s) * util::db_to_gain_fast(s_gain_db),
                )
            };
            self.smooth_g_c += morph_c * (tgt_gc - self.smooth_g_c);
            self.smooth_g_q += morph_c * (tgt_gq - self.smooth_g_q);
            self.smooth_g_s += morph_c * (tgt_gs - self.smooth_g_s);

            let (eng_l, eng_r) = {
                let mut wl = 0.0_f32;
                let mut wr = 0.0_f32;
                if self.smooth_g_c > 1e-4 {
                    let (cl, cr) = self
                        .cloud
                        .process_sample(&mut self.cloud_buffer, &cloud_p, &self.telemetry);
                    wl += cl * self.smooth_g_c;
                    wr += cr * self.smooth_g_c;
                } else {
                    self.smooth_g_c = 0.0;
                    self.telemetry.cloud_active_grains.store(0, Ordering::Relaxed);
                }
                if self.smooth_g_q > 1e-4 {
                    let (ql, qr) = self
                        .quantic
                        .process_sample(&self.quantic_buffer, &quantic_p, &self.telemetry);
                    wl += ql * self.smooth_g_q;
                    wr += qr * self.smooth_g_q;
                } else {
                    self.smooth_g_q = 0.0;
                }
                if self.smooth_g_s > 1e-4 {
                    let (sl, sr) = self
                        .stretch
                        .process_sample(&self.stretch_buffer, &stretch_p, &self.telemetry);
                    wl += sl * self.smooth_g_s;
                    wr += sr * self.smooth_g_s;
                } else {
                    self.smooth_g_s = 0.0;
                }
                (wl, wr)
            };

            // Independent Granular Dry/Wet mix
            let dry_g = (grain_mix * FRAC_PI_2).cos();
            let wet_g = (grain_mix * FRAC_PI_2).sin();
            let stage1_l = dry_l * dry_g + eng_l * wet_g;
            let stage1_r = dry_r * dry_g + eng_r * wet_g;

            // Stage 2: Independent unlimited dynamic FX card rack (with click-free Rack Bypass)
            let eff_post_mix = post_mix * (1.0 - self.rack_bypass_env);
            let (post_l, post_r) = if eff_post_mix > 0.0005 {
                self.rack.process_sample_full(
                    stage1_l,
                    stage1_r,
                    &aux_bus,
                    bpm,
                    sample_pos_cur,
                    &self.midi_state,
                    os_mode,
                    &self.mod_routes,
                    self.mod_len,
                    &macros,
                    env_val,
                    &global_norms,
                    &self.telemetry,
                )
            } else {
                (stage1_l, stage1_r)
            };
            let out_gain = util::db_to_gain_fast(out_db);
            let mixed_l = (stage1_l * (1.0 - eff_post_mix) + post_l * eff_post_mix) * out_gain;
            let mixed_r = (stage1_r * (1.0 - eff_post_mix) + post_r * eff_post_mix) * out_gain;

            let (dc_l, dc_r) = self.dc_blocker.process(mixed_l, mixed_r);
            let (mut wet_l, mut wet_r) = if soft_clip > 0.001 {
                let mut ca = 0.0_f32;
                let (cl, cr) = self.master_os.process(os_mode, dc_l, dc_r, |sl, sr| {
                    let (ol, al) = soft_clip_sample(sl, soft_clip);
                    let (or, ar) = soft_clip_sample(sr, soft_clip);
                    ca = ca.max(al.max(ar));
                    (ol, or)
                });
                clip_act_max = clip_act_max.max(ca);
                (cl, cr)
            } else {
                (dc_l, dc_r)
            };
            if !wet_l.is_finite() {
                wet_l = 0.0;
            }
            if !wet_r.is_finite() {
                wet_r = 0.0;
            }
            // Click-free global Master Bypass crossfade
            let mut out_l = wet_l * (1.0 - self.master_bypass_env) + dry_l * self.master_bypass_env;
            let mut out_r = wet_r * (1.0 - self.master_bypass_env) + dry_r * self.master_bypass_env;

            // Startup mute + 45 ms raised-cosine fade-in guard + hard finite safety clamp
            if self.startup_mute_remaining > 0 {
                self.startup_mute_remaining -= 1;
                out_l = 0.0;
                out_r = 0.0;
            } else if self.startup_fade_pos < self.startup_fade_len {
                let u = self.startup_fade_pos as f32 / self.startup_fade_len.max(1) as f32;
                let g = 0.5 - 0.5 * (std::f32::consts::PI * u).cos();
                out_l *= g;
                out_r *= g;
                self.startup_fade_pos += 1;
            }
            if !out_l.is_finite() {
                out_l = 0.0;
            }
            if !out_r.is_finite() {
                out_r = 0.0;
            }
            out_l = out_l.clamp(-4.0, 4.0);
            out_r = out_r.clamp(-4.0, 4.0);
            let clip_flag = if out_l.abs() >= 1.0 || out_r.abs() >= 1.0 {
                1.0
            } else {
                0.0
            };

            left[i] = out_l;
            right[i] = out_r;
            self.recorder.push_sample(out_l, out_r);

            peak_l = peak_l.max(out_l.abs());
            peak_r = peak_r.max(out_r.abs());
            sum_sq_l += out_l * out_l;
            sum_sq_r += out_r * out_r;
            lim_hit_max = lim_hit_max.max(clip_flag);

            let mono_sig = (0.5 * (out_l + out_r)).abs().max((0.5 * (dry_l + dry_r)).abs());
            self.lp_bass += bass_c * (mono_sig - self.lp_bass);
            self.lp_mid += mid_c * (mono_sig - self.lp_mid);
            self.env_bass = self.env_bass * 0.994 + self.lp_bass.abs() * 0.006;
            self.env_mid = self.env_mid * 0.994 + (self.lp_mid - self.lp_bass).abs() * 0.006;
            self.env_treble = self.env_treble * 0.993 + (mono_sig - self.lp_mid).abs() * 0.007;
        }

        let inv_n = 1.0 / num_samples as f32;
        let rms_l = (sum_sq_l * inv_n).sqrt();
        let rms_r = (sum_sq_r * inv_n).sqrt();

        let prev_l = self.telemetry.out_peak_l.load(Ordering::Relaxed);
        let prev_r = self.telemetry.out_peak_r.load(Ordering::Relaxed);
        self.telemetry
            .out_peak_l
            .store(prev_l.max(peak_l), Ordering::Relaxed);
        self.telemetry
            .out_peak_r
            .store(prev_r.max(peak_r), Ordering::Relaxed);
        self.telemetry.out_rms_l.store(rms_l, Ordering::Relaxed);
        self.telemetry.out_rms_r.store(rms_r, Ordering::Relaxed);
        self.telemetry.in_peak.store(in_peak, Ordering::Relaxed);
        let prev_lim = self.telemetry.limiter_hit.load(Ordering::Relaxed);
        self.telemetry
            .limiter_hit
            .store(prev_lim.max(lim_hit_max), Ordering::Relaxed);

        self.telemetry
            .energy_bass
            .store((self.env_bass * 4.5).clamp(0.0, 1.0), Ordering::Relaxed);
        self.telemetry
            .energy_mid
            .store((self.env_mid * 5.0).clamp(0.0, 1.0), Ordering::Relaxed);
        self.telemetry
            .energy_treble
            .store((self.env_treble * 5.8).clamp(0.0, 1.0), Ordering::Relaxed);
        self.telemetry
            .env_follow_val
            .store((self.env_follow * 1.45).clamp(0.0, 1.0), Ordering::Relaxed);
        let prev_clip_act = self.telemetry.soft_clip_activity.load(Ordering::Relaxed);
        self.telemetry
            .soft_clip_activity
            .store(prev_clip_act.max(clip_act_max), Ordering::Relaxed);
        let mut aux_mask = 0u32;
        for (k, &pk) in aux_peaks.iter().enumerate() {
            if pk > 1e-4 {
                aux_mask |= 1u32 << k;
            }
        }
        self.telemetry
            .midi_active_voices
            .store(self.midi_state.active_count() as u32, Ordering::Relaxed);
        self.telemetry
            .main_in_active
            .store(in_peak > 1e-4, Ordering::Relaxed);
        self.telemetry
            .aux_active_mask
            .store(aux_mask, Ordering::Relaxed);
        self.telemetry
            .sidechain_active
            .store(aux_mask != 0, Ordering::Relaxed);

        ProcessStatus::Normal
    }
}

impl ClapPlugin for OfvGrain {
    const CLAP_ID: &'static str = "com.ofvaudio.ofv-grain";
    const CLAP_DESCRIPTION: Option<&'static str> =
        Some("Multi-engine real-time granular processor, spectral stretch & modular FX card rack");
    const CLAP_MANUAL_URL: Option<&'static str> = Some(Self::URL);
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::AudioEffect,
        ClapFeature::Stereo,
        ClapFeature::Granular,
        ClapFeature::Glitch,
        ClapFeature::Filter,
        ClapFeature::Distortion,
        ClapFeature::Reverb,
        ClapFeature::Delay,
    ];
}

impl Vst3Plugin for OfvGrain {
    const VST3_CLASS_ID: [u8; 16] = *b"OfvGrainMultiFx1";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] = &[
        Vst3SubCategory::Fx,
        Vst3SubCategory::Delay,
        Vst3SubCategory::Reverb,
        Vst3SubCategory::Modulation,
        Vst3SubCategory::Filter,
        Vst3SubCategory::Distortion,
    ];
}

nih_export_clap!(OfvGrain);
nih_export_vst3!(OfvGrain);
