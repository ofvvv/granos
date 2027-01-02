pub mod dither_bg;
pub mod drag_drop;
pub mod editor;
pub mod fx_visuals;
pub mod history;
pub mod i18n;
pub mod preset_browser;
pub mod rack_ui;
pub mod settings_modal;
pub mod surface;
pub mod theme;
pub mod updater;
pub mod user_store;
pub mod waveform;
pub mod widgets;

use crate::dsp::buffer::StretchBufferBridge;
use crate::dsp::mod_matrix::{
    GlobalModParam, ModMatrixBridge, ModSource, ModTarget, GLOBAL_MOD_COUNT,
};
use crate::dsp::rack::{fx_param_get_norm, RackBridge};
use crate::dsp::recorder::{CaptureRecorder, CaptureState};
use crate::params::{compute_3way_morph_weights, EngineMode, OfvGrainParams, StretchBufLen};
use crate::presets::{
    apply_full_preset, apply_full_snapshot, capture_full_snapshot, reset_to_init, ALL_PRESETS,
};
use crate::telemetry::UiTelemetry;
use crate::ui::dither_bg::{DitherBackground, FxHaloSpec};
use crate::ui::editor::{AspectWindowState, BASE_HEIGHT, BASE_WIDTH};
use crate::ui::history::UndoHistory;
use crate::ui::i18n::{anim_time, set_reduce_motion, set_ui_lang, tr, UiLang};
use crate::ui::preset_browser::{draw_preset_browser_stage, PresetBrowserState};
use crate::ui::rack_ui::draw_fx_card_rack;
use crate::ui::settings_modal::draw_settings_modal;
use crate::ui::surface::{
    paint_square_h_dither_fade, paint_square_radial_dither, DitherSurfacePainter,
};
use crate::ui::theme::{
    accent_color, accent_for_theme, clear_hover_hint, configure_visuals, desaturate_accent,
    font_brand, font_control, font_micro, font_section, get_hover_hint, lerp_color,
    set_hover_hint, ThemePalette, UiTab, ENGINE_KNOB_GAP, KNOB_SLOT_H, KNOB_SLOT_W, OUTER_MARGIN,
};
use crate::ui::waveform::WaveformVisual;
use crate::ui::widgets::{
    ofv_aspect_resize_handles, ofv_capture_bar, ofv_enum_combo, ofv_freeze_button,
    ofv_grain_envelope_editor, ofv_knob_mod, ofv_knob_readout_mod, ofv_macro_knob,
    ofv_pill_button, ofv_theme_toggle_button, ofv_undo_redo_button, set_ui_mod_ctx,
    set_ui_mod_hovered_source, take_ui_mod_actions,
    MeterVisual, MorphVisual, UiModAction, UiModContext,
};
use nih_plug::prelude::*;
use nih_plug_egui::egui::{self, Color32, Frame, Rect, Sense};
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;

pub struct EditorState {
    pub initialized: bool,
    pub dither_bg: DitherBackground,
    pub dither_surface: DitherSurfacePainter,
    pub waveform_vis: WaveformVisual,
    pub morph_vis: MorphVisual,
    pub meter_vis: MeterVisual,
    pub preset_browser: PresetBrowserState,
    pub ui_lang: UiLang,
    pub reduce_motion: bool,
    pub auto_update: bool,
    pub update_check_kicked: bool,
    pub settings_open: bool,
    pub last_style_key: (bool, u32, [u8; 3]),
    pub last_hover_hint: Option<(String, String)>,
    pub active_tab: UiTab,
    pub last_engine: EngineMode,
    pub engine_switch_time: f64,
    pub current_accent: [f32; 3],
    pub current_post_accent: [f32; 3],
    pub smooth_meter_l: f32,
    pub smooth_meter_r: f32,
    pub smooth_rms_l: f32,
    pub smooth_rms_r: f32,
    pub peak_hold_l: f32,
    pub peak_hold_r: f32,
    pub peak_hold_timer_l: f32,
    pub peak_hold_timer_r: f32,
    pub last_frame_time: f64,
    pub cached_wav_path: Option<PathBuf>,
    pub cached_capture_gen: u64,
    pub drag_status: String,
    pub last_panel_rects: Vec<Rect>,
    pub last_brand_rect: Option<Rect>,
    pub fx_halos: Vec<FxHaloSpec>,
    pub last_pulse_seqs: std::collections::HashMap<u64, u32>,
    pub undo_history: UndoHistory,
    pub marquee_key: String,
    pub marquee_start_time: f64,
    pub prev_redo_chord_down: bool,
    pub mod_drag_source: Option<ModSource>,
    pub mod_learn_source: Option<ModSource>,
    pub mod_hovered_source: Option<ModSource>,
}

impl Default for EditorState {
    fn default() -> Self {
        Self {
            initialized: false,
            dither_bg: DitherBackground::new(),
            dither_surface: DitherSurfacePainter::new(),
            waveform_vis: WaveformVisual::new(),
            morph_vis: MorphVisual::new(),
            meter_vis: MeterVisual::new(),
            preset_browser: PresetBrowserState::default(),
            ui_lang: crate::ui::user_store::load_saved_lang(),
            reduce_motion: crate::ui::user_store::load_saved_reduce_motion(),
            auto_update: crate::ui::user_store::load_saved_auto_update(),
            update_check_kicked: false,
            settings_open: false,
            last_style_key: (false, 0, [0, 0, 0]),
            last_hover_hint: None,
            active_tab: UiTab::Cloud,
            last_engine: EngineMode::Cloud,
            engine_switch_time: -10.0,
            current_accent: UiTab::Cloud.accent_rgb(),
            current_post_accent: UiTab::Cloud.post_accent_rgb(),
            smooth_meter_l: 0.0,
            smooth_meter_r: 0.0,
            smooth_rms_l: 0.0,
            smooth_rms_r: 0.0,
            peak_hold_l: 0.0,
            peak_hold_r: 0.0,
            peak_hold_timer_l: 0.0,
            peak_hold_timer_r: 0.0,
            last_frame_time: -1.0,
            cached_wav_path: None,
            cached_capture_gen: 0,
            drag_status: String::new(),
            last_panel_rects: Vec::with_capacity(9),
            last_brand_rect: None,
            fx_halos: Vec::with_capacity(8),
            last_pulse_seqs: std::collections::HashMap::new(),
            undo_history: UndoHistory::new(),
            marquee_key: String::new(),
            marquee_start_time: 0.0,
            prev_redo_chord_down: false,
            mod_drag_source: None,
            mod_learn_source: None,
            mod_hovered_source: None,
        }
    }
}

fn engine_to_tab(engine: EngineMode) -> UiTab {
    match engine {
        EngineMode::Cloud => UiTab::Cloud,
        EngineMode::Quantic => UiTab::Quantic,
        EngineMode::Stretch => UiTab::Stretch,
    }
}

fn seed_for_tab(tab: UiTab, preset_name: &str) -> u32 {
    let base: u32 = match tab {
        UiTab::Cloud => 133_742,
        UiTab::Quantic => 918_273,
        UiTab::Stretch => 552_211,
    };
    let hash = preset_name
        .bytes()
        .fold(0u32, |acc, b| acc.wrapping_mul(31).wrapping_add(b as u32));
    base.wrapping_add(hash)
}

fn toggle_bool(setter: &ParamSetter, p: &BoolParam) {
    let cur = p.value();
    setter.begin_set_parameter(p);
    setter.set_parameter(p, !cur);
    setter.end_set_parameter(p);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_ui(
    ctx: &egui::Context,
    setter: &ParamSetter,
    params: &Arc<OfvGrainParams>,
    telemetry: &Arc<UiTelemetry>,
    recorder: &Arc<CaptureRecorder>,
    rack_bridge: &Arc<RackBridge>,
    mod_bridge: &Arc<ModMatrixBridge>,
    stretch_buf_bridge: &Arc<StretchBufferBridge>,
    window_state: &Arc<AspectWindowState>,
    state: &mut EditorState,
) {
    if drag_drop::is_drag_in_progress() {
        return;
    }

    // Kick off non-blocking background update check once per UI session (disabled in tests).
    if !state.update_check_kicked {
        state.update_check_kicked = true;
        crate::ui::updater::global_updater().maybe_start_auto_check(state.auto_update);
    }

    // Ensure Stretch ring buffer matches the user-selected 12s..5m length (allocates off audio thread!)
    stretch_buf_bridge.ensure_length(params.stretch_buf_len.value().seconds());

    clear_hover_hint(ctx);
    let lang = state.ui_lang;
    set_ui_lang(ctx, lang);
    set_reduce_motion(ctx, state.reduce_motion);

    // Populate live per-frame universal modulation context for all knobs
    let ui_slots = rack_bridge.snapshot_ui_slots();
    let valid_ids: Vec<u64> = ui_slots.iter().map(|s| s.id).collect();
    mod_bridge.prune_missing_slots(&valid_ids);
    let mut g_norms = vec![0.0_f32; GLOBAL_MOD_COUNT];
    g_norms[GlobalModParam::EngineMorph.index()] = params.engine_morph.value();
    g_norms[GlobalModParam::EngineMorphB.index()] = params.engine_morph_b.value();
    g_norms[GlobalModParam::CloudGain.index()] = ((params.cloud_gain_db.value() + 24.0) / 36.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::QuanticGain.index()] = ((params.quantic_gain_db.value() + 24.0) / 36.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::StretchGain.index()] = ((params.stretch_gain_db.value() + 24.0) / 36.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::GrainMix.index()] = params.grain_mix.value();
    g_norms[GlobalModParam::PostMix.index()] = params.post_mix.value();
    g_norms[GlobalModParam::SoftClip.index()] = params.soft_clip.value();
    g_norms[GlobalModParam::OutputDb.index()] = ((params.output_db.value() + 24.0) / 36.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::CloudGrains.index()] = ((params.cloud_max_grains.value() as f32 - 1.0) / 63.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::CloudSize.index()] = ((params.cloud_size_ms.value() - 8.0) / 492.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::CloudPosition.index()] = params.cloud_position.value();
    g_norms[GlobalModParam::CloudSpray.index()] = params.cloud_spray.value();
    g_norms[GlobalModParam::CloudPitch.index()] = ((params.cloud_pitch.value() + 24.0) / 48.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::CloudPitchSpray.index()] = params.cloud_pitch_spray.value();
    g_norms[GlobalModParam::CloudReverse.index()] = params.cloud_reverse.value();
    g_norms[GlobalModParam::CloudSpread.index()] = params.cloud_spread.value();
    g_norms[GlobalModParam::CloudFeedback.index()] = (params.cloud_feedback.value() / 0.92).clamp(0.0, 1.0);
    g_norms[GlobalModParam::CloudTone.index()] = (params.cloud_tone.value() * 0.5 + 0.5).clamp(0.0, 1.0);
    g_norms[GlobalModParam::QuanticPlayhead.index()] = params.quantic_playhead.value();
    g_norms[GlobalModParam::QuanticSpeed.index()] = ((params.quantic_speed.value() + 2.0) / 4.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::QuanticSize.index()] = ((params.quantic_size_ms.value() - 6.0) / 494.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::QuanticDensity.index()] = ((params.quantic_density.value() - 2.0) / 78.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::QuanticJitter.index()] = params.quantic_jitter.value();
    g_norms[GlobalModParam::QuanticPitch.index()] = ((params.quantic_pitch.value() + 24.0) / 48.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::QuanticPitchJitter.index()] = params.quantic_pitch_jitter.value();
    g_norms[GlobalModParam::QuanticReverse.index()] = params.quantic_reverse.value();
    g_norms[GlobalModParam::QuanticSpread.index()] = params.quantic_spread.value();
    g_norms[GlobalModParam::QuanticTone.index()] = (params.quantic_tone.value() * 0.5 + 0.5).clamp(0.0, 1.0);
    g_norms[GlobalModParam::StretchFactor.index()] = ((params.stretch_factor.value() - 1.0) / 99.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::StretchPosition.index()] = params.stretch_position.value();
    g_norms[GlobalModParam::StretchBlur.index()] = params.stretch_blur.value();
    g_norms[GlobalModParam::StretchShift.index()] = ((params.stretch_shift.value() + 12.0) / 24.0).clamp(0.0, 1.0);
    g_norms[GlobalModParam::StretchShimmer.index()] = (params.stretch_shimmer.value() * 0.5 + 0.5).clamp(0.0, 1.0);
    g_norms[GlobalModParam::StretchGate.index()] = params.stretch_gate.value();
    g_norms[GlobalModParam::StretchTilt.index()] = (params.stretch_tilt.value() * 0.5 + 0.5).clamp(0.0, 1.0);
    g_norms[GlobalModParam::StretchWidth.index()] = params.stretch_width.value();

    let fx_norms: Vec<(u64, f32, [f32; 8])> = ui_slots
        .iter()
        .map(|s| {
            let mut ps = [0.0_f32; 8];
            for k in 0..8 {
                ps[k] = fx_param_get_norm(&s.params, k).unwrap_or(0.0);
            }
            (s.id, s.mix, ps)
        })
        .collect();
    let macro_vals = [
        params.macro_1.value(),
        params.macro_2.value(),
        params.macro_3.value(),
        params.macro_4.value(),
    ];
    let env_val = telemetry.env_follow_val.load(Ordering::Relaxed);
    let soft_clip_act = telemetry.soft_clip_activity.swap(0.0, Ordering::Relaxed);
    set_ui_mod_ctx(
        ctx,
        UiModContext {
            routes: mod_bridge.snapshot_routes(),
            macro_vals,
            env_val,
            global_norms: g_norms,
            fx_norms,
            dragging_source: state.mod_drag_source,
            learn_source: state.mod_learn_source,
            hovered_source: state.mod_hovered_source,
            pending_actions: Vec::new(),
        },
    );

    // Cancel mod drag/learn on Escape
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.mod_drag_source = None;
        state.mod_learn_source = None;
    }

    // Undo / Redo keyboard shortcuts (Ctrl+Z / Cmd+Z, Ctrl+Shift+Z / Cmd+Shift+Z, Ctrl+Y / Cmd+Y)
    let mut trigger_undo = false;
    let mut trigger_redo = false;
    if !ctx.wants_keyboard_input() {
        ctx.input(|i| {
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    pressed: true,
                    repeat: false,
                    modifiers,
                    ..
                } = ev
                {
                    let cmd = modifiers.command || modifiers.ctrl || modifiers.mac_cmd;
                    if cmd && *key == egui::Key::Z {
                        if modifiers.shift {
                            trigger_redo = true;
                        } else {
                            trigger_undo = true;
                        }
                    } else if cmd && *key == egui::Key::Y {
                        trigger_redo = true;
                    }
                }
            }
        });

        // Windows fallback when the host DAW intercepts Ctrl+Shift+Z before egui receives Key::Z
        #[cfg(target_os = "windows")]
        {
            #[link(name = "user32")]
            extern "system" {
                fn GetAsyncKeyState(vkey: i32) -> i16;
            }
            const VK_SHIFT: i32 = 0x10;
            const VK_CONTROL: i32 = 0x11;
            const VK_Y: i32 = 0x59;
            const VK_Z: i32 = 0x5A;
            let hovering_ui = ctx.input(|i| i.pointer.hover_pos().is_some());
            if hovering_ui {
                let (ctrl_d, shift_d, z_d, y_d) = unsafe {
                    (
                        (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0,
                        (GetAsyncKeyState(VK_SHIFT) as u16 & 0x8000) != 0,
                        (GetAsyncKeyState(VK_Z) as u16 & 0x8000) != 0,
                        (GetAsyncKeyState(VK_Y) as u16 & 0x8000) != 0,
                    )
                };
                let redo_chord = (ctrl_d && shift_d && z_d) || (ctrl_d && y_d);
                if redo_chord && !state.prev_redo_chord_down && !trigger_redo {
                    trigger_redo = true;
                }
                state.prev_redo_chord_down = redo_chord;
            } else {
                state.prev_redo_chord_down = false;
            }
        }
    }

    let now = ctx.input(|i| i.time);
    let dt = if state.last_frame_time < 0.0 {
        0.032
    } else {
        (now - state.last_frame_time).clamp(0.004, 0.25) as f32
    };
    state.last_frame_time = now;

    let is_dark = params
        .ui_dark
        .lock()
        .map(|g| *g)
        .unwrap_or(crate::ui::user_store::DEFAULT_UI_DARK);
    let palette = ThemePalette::from_dark(is_dark);

    let active_engine = params.engine.value();
    if active_engine != state.last_engine {
        state.last_engine = active_engine;
        state.engine_switch_time = now;
    }
    state.active_tab = engine_to_tab(active_engine);

    let active_preset_name = params
        .active_preset_name
        .lock()
        .map(|g| g.clone())
        .unwrap_or_else(|_| "Init".to_string());
    let cur_global_idx = ALL_PRESETS
        .iter()
        .position(|p| p.name == active_preset_name)
        .unwrap_or(0);

    state
        .dither_bg
        .morph_to_seed(seed_for_tab(state.active_tab, &active_preset_name));

    let morph_val = params.engine_morph.value().clamp(0.0, 1.0);
    let morph_b_val = params.engine_morph_b.value().clamp(0.0, 1.0);
    let (w_c, w_q, w_s, _, _) = compute_3way_morph_weights(morph_val, morph_b_val);
    let target_rgb = accent_for_theme(state.active_tab.accent_rgb(), is_dark);
    let target_post_rgb = accent_for_theme(state.active_tab.post_accent_rgb(), is_dark);
    let smooth_k = if state.reduce_motion {
        1.0
    } else {
        (dt * 10.0).clamp(0.05, 0.45)
    };
    for c in 0..3 {
        state.current_accent[c] += (target_rgb[c] - state.current_accent[c]) * smooth_k;
        state.current_post_accent[c] +=
            (target_post_rgb[c] - state.current_post_accent[c]) * smooth_k;
    }
    let accent = state.current_accent;
    let post_accent = state.current_post_accent;
    let cloud_acc = accent_for_theme(UiTab::Cloud.accent_rgb(), is_dark);
    let quantic_acc = accent_for_theme(UiTab::Quantic.accent_rgb(), is_dark);
    let stretch_acc = accent_for_theme(UiTab::Stretch.accent_rgb(), is_dark);

    let picker_open = ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::new("ofv_fx_picker_open"))
            .unwrap_or(false)
    });
    let _ = picker_open;
    let closing_active = ctx.data(|d| {
        d.get_temp::<bool>(egui::Id::new("ofv_fx_has_closing"))
            .unwrap_or(false)
    });

    let full_rect = ctx.screen_rect();
    let s = (full_rect.width() / BASE_WIDTH)
        .min(full_rect.height() / BASE_HEIGHT)
        .clamp(0.65, 2.2);

    let style_key = (
        is_dark,
        (s * 1000.0).round() as u32,
        [
            accent[0].round() as u8,
            accent[1].round() as u8,
            accent[2].round() as u8,
        ],
    );
    if style_key != state.last_style_key {
        state.last_style_key = style_key;
        configure_visuals(ctx, &palette, accent, s);
    }

    // Telemetry + true dBFS peak-hold decay
    let bass = telemetry.energy_bass.load(Ordering::Relaxed);
    let mid = telemetry.energy_mid.load(Ordering::Relaxed);
    let treble = telemetry.energy_treble.load(Ordering::Relaxed);
    let raw_l = telemetry.out_peak_l.swap(0.0, Ordering::Relaxed);
    let raw_r = telemetry.out_peak_r.swap(0.0, Ordering::Relaxed);
    let raw_rms_l = telemetry.out_rms_l.load(Ordering::Relaxed);
    let raw_rms_r = telemetry.out_rms_r.load(Ordering::Relaxed);
    let lim_hit = telemetry.limiter_hit.swap(0.0, Ordering::Relaxed);

    let is_interacting = ctx.input(|i| i.pointer.any_down() || i.pointer.delta().length_sq() > 0.1);
    let has_audio = raw_l > 0.001 || raw_r > 0.001 || state.smooth_meter_l > 0.002 || state.smooth_meter_r > 0.002;
    let animating_switch = (now - state.engine_switch_time) < 0.35;
    ctx.request_repaint_after(std::time::Duration::from_millis(
        if is_interacting
            || has_audio
            || animating_switch
            || closing_active
            || ctx.has_requested_repaint()
        {
            16
        } else {
            33
        },
    ));

    let decay = (-dt * 7.5).exp();
    state.smooth_meter_l = (state.smooth_meter_l * decay).max(raw_l);
    state.smooth_meter_r = (state.smooth_meter_r * decay).max(raw_r);
    state.smooth_rms_l = state.smooth_rms_l * 0.72 + raw_rms_l * 0.28;
    state.smooth_rms_r = state.smooth_rms_r * 0.72 + raw_rms_r * 0.28;

    if raw_l >= state.peak_hold_l {
        state.peak_hold_l = raw_l;
        state.peak_hold_timer_l = 1.4;
    } else if state.peak_hold_timer_l > 0.0 {
        state.peak_hold_timer_l -= dt;
    } else {
        state.peak_hold_l *= (-dt * 2.2).exp();
    }

    if raw_r >= state.peak_hold_r {
        state.peak_hold_r = raw_r;
        state.peak_hold_timer_r = 1.4;
    } else if state.peak_hold_timer_r > 0.0 {
        state.peak_hold_timer_r -= dt;
    } else {
        state.peak_hold_r *= (-dt * 2.2).exp();
    }

    let freeze_param = params.freeze_param_for(active_engine);
    let is_frozen = freeze_param.value();
    let is_recording = recorder.state() == CaptureState::Recording;

    let stage_h = BASE_HEIGHT * s;
    let stage_y = full_rect.min.y + ((full_rect.height() - stage_h) * 0.5).max(0.0);
    let stage_rect = Rect::from_min_size(
        egui::pos2(full_rect.center().x - (BASE_WIDTH * s) * 0.5, stage_y),
        egui::vec2(BASE_WIDTH * s, stage_h),
    );
    let margin = OUTER_MARGIN * s;
    let content_rect = stage_rect.shrink(margin);
    let cw = content_rect.width();

    let mut new_panel_rects = Vec::with_capacity(9);
    let mut new_brand_rect: Option<Rect> = None;

    egui::CentralPanel::default()
        .frame(Frame::NONE)
        .show(ctx, |ui| {
            let norm_rect_fn = |r: Rect| -> [f32; 4] {
                let w = full_rect.width().max(1.0);
                let h = full_rect.height().max(1.0);
                [
                    ((r.min.x - full_rect.min.x) / w).clamp(0.0, 1.0),
                    ((r.min.y - full_rect.min.y) / h).clamp(0.0, 1.0),
                    ((r.max.x - full_rect.min.x) / w).clamp(0.0, 1.0),
                    ((r.max.y - full_rect.min.y) / h).clamp(0.0, 1.0),
                ]
            };
            let fx_byp_t = ctx.animate_bool_with_time(
                egui::Id::new("ofv_fx_rack_byp_vis"),
                params.fx_rack_bypass.value(),
                anim_time(ctx, 0.24),
            );
            let mut repel_norms: Vec<[f32; 4]> = state
                .last_panel_rects
                .iter()
                .take(9)
                .map(|r| norm_rect_fn(*r))
                .collect();
            if let Some(br) = state.last_brand_rect {
                repel_norms.push(norm_rect_fn(br));
            }
            let heat_haze_rect = if !state.preset_browser.open && fx_byp_t > 0.01 {
                state
                    .last_panel_rects
                    .get(4)
                    .map(|r| (norm_rect_fn(*r), fx_byp_t))
            } else {
                None
            };

            let bg_painter = ui.painter().with_clip_rect(full_rect);
            state.dither_bg.paint(
                ctx,
                &bg_painter,
                full_rect,
                &palette,
                accent,
                post_accent,
                cloud_acc,
                quantic_acc,
                is_recording,
                state.settings_open,
                state.reduce_motion,
                bass,
                mid,
                treble,
                &state.fx_halos,
                &repel_norms,
                heat_haze_rect,
            );

            // Exact feather-safe vertical budget inside BASE_WIDTH x base_h (Morph Triangle sits inline on Row 3!):
            // 30 + 10 + 128 + 10 + 122 + 14 + rack_h + 12 + 100 + 10 + 34
            let fixed_h = (30.0 + 10.0 + 128.0 + 10.0 + 122.0 + 14.0 + 12.0 + 100.0 + 10.0 + 34.0) * s;
            let rack_h = (content_rect.height() - fixed_h).max(92.0 * s);

            let mut y = content_rect.min.y;
            let x = content_rect.min.x;

            let rect_header = Rect::from_min_size(egui::pos2(x, y), egui::vec2(cw, 30.0 * s));
            y += (30.0 + 10.0) * s;

            let rect_timeline = Rect::from_min_size(egui::pos2(x, y), egui::vec2(cw, 128.0 * s));
            y += (128.0 + 10.0) * s;

            // Dynamic animated Engine Controls + paired 2D Morph Triangle right beside Grain Shape
            let tri_w = 128.0 * s;
            let tri_gap = 10.0 * s;
            let eng_h = 122.0 * s;
            let max_eng_w = (cw - tri_w - tri_gap).max(480.0 * s);
            let target_eng_w = match active_engine {
                EngineMode::Cloud => (936.0 * s).min(max_eng_w),
                EngineMode::Quantic => (856.0 * s).min(max_eng_w),
                EngineMode::Stretch => (586.0 * s).min(max_eng_w),
            };
            let anim_eng_w = ctx
                .animate_value_with_time(
                    egui::Id::new("ofv_eng_panel_w"),
                    target_eng_w,
                    anim_time(ctx, 0.22),
                )
                .clamp(480.0 * s, max_eng_w);
            let row3_w = anim_eng_w + tri_gap + tri_w;
            let eng_x = content_rect.center().x - row3_w * 0.5;
            let rect_engine =
                Rect::from_min_size(egui::pos2(eng_x, y), egui::vec2(anim_eng_w, eng_h));
            let rect_morph_tri = Rect::from_min_size(
                egui::pos2(rect_engine.max.x + tri_gap, y),
                egui::vec2(tri_w, eng_h),
            );
            y += eng_h + 14.0 * s;

            let rect_rack = Rect::from_min_size(egui::pos2(x, y), egui::vec2(cw, rack_h));
            y += rack_h + 12.0 * s;

            // 3-panel Master Row: MACROS LEFT | OUTPUT METER CENTER | MASTER MIX/CLIP/BYPASS RIGHT
            let master_gap = 12.0 * s;
            let macros_w = 278.0 * s;
            let master_right_w = 312.0 * s;
            let meter_w = (cw - macros_w - master_right_w - master_gap * 2.0).max(160.0 * s);
            let rect_macros = Rect::from_min_size(egui::pos2(x, y), egui::vec2(macros_w, 100.0 * s));
            let rect_master_meter = Rect::from_min_size(
                egui::pos2(x + macros_w + master_gap, y),
                egui::vec2(meter_w, 100.0 * s),
            );
            let rect_master_knobs = Rect::from_min_size(
                egui::pos2(x + macros_w + master_gap + meter_w + master_gap, y),
                egui::vec2(master_right_w, 100.0 * s),
            );
            y += (100.0 + 10.0) * s;

            let rect_capture = Rect::from_min_size(egui::pos2(x, y), egui::vec2(cw, 34.0 * s));

            new_panel_rects.extend_from_slice(&[
                rect_header,
                rect_timeline,
                rect_engine,
                rect_morph_tri,
                rect_rack,
                rect_master_meter,
                rect_master_knobs,
                rect_capture,
                rect_macros,
            ]);

            // ===== 1. HEADER (Logo + Engines + Presets + Live Hover Info Strip + Controls) =====
            let mut hdr_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect_header)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            hdr_ui.spacing_mut().item_spacing.x = 6.0 * s;

            // Clickable `granos` brand mark -> opens compact centered Settings modal
            let brand_font = font_brand(s);
            let brand_galley = hdr_ui.painter().layout_no_wrap(
                "granos".to_string(),
                brand_font.clone(),
                palette.text_primary,
            );
            let (brand_rect, brand_resp) = hdr_ui.allocate_exact_size(
                egui::vec2(brand_galley.size().x + 6.0 * s, 26.0 * s),
                Sense::click(),
            );
            if brand_resp.hovered() {
                hdr_ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                set_hover_hint(
                    ctx,
                    "GRANOS",
                    tr(
                        lang,
                        "Open settings (language & reduce animations)",
                        "Abrir configuración (idioma y reducir animaciones)",
                    ),
                );
            }
            let brand_h = ctx.animate_bool_with_time(
                brand_resp.id.with("h"),
                brand_resp.hovered() || state.settings_open,
                anim_time(ctx, 0.14),
            );
            if is_dark {
                // Dynamic breathing white halation drifting with background air (zero glass box)
                let t = now as f32;
                let breath = if state.reduce_motion {
                    0.55
                } else {
                    (0.46
                        + 0.30 * (t * 1.35).sin()
                        + 0.14 * (t * 3.1 + 0.9).sin()
                        + 0.08 * (t * 6.7).sin())
                    .clamp(0.22, 1.0)
                };
                let audio_lift = (bass * 0.28 + mid * 0.16).clamp(0.0, 0.38);
                let (wx, wy) = state.dither_bg.air_wind_offset(now, state.reduce_motion);
                let wind = egui::vec2(wx * 1.5 * s, wy * 1.0 * s);
                let c = brand_rect.center();
                let lp = hdr_ui.painter();
                let inner_a =
                    (11.0 + 16.0 * breath + brand_h * 20.0 + audio_lift * 14.0).clamp(0.0, 74.0) as u8;
                let outer_a =
                    (4.0 + 9.0 * breath + brand_h * 11.0 + audio_lift * 8.0).clamp(0.0, 38.0) as u8;
                let inner_col = Color32::from_rgba_unmultiplied(255, 255, 255, inner_a);
                let outer_col = Color32::from_rgba_unmultiplied(245, 248, 255, outer_a);
                let r1 = (0.72 + 0.36 * breath + brand_h * 0.38) * s;
                let r2 = (1.50 + 0.72 * breath + brand_h * 0.85) * s;
                for k in 0..8 {
                    let ang = k as f32 * std::f32::consts::FRAC_PI_4;
                    let (sa, ca) = ang.sin_cos();
                    lp.text(
                        egui::pos2(c.x + ca * r2 + wind.x, c.y + sa * r2 + wind.y),
                        egui::Align2::CENTER_CENTER,
                        "granos",
                        brand_font.clone(),
                        outer_col,
                    );
                    lp.text(
                        egui::pos2(c.x + ca * r1 + wind.x * 0.45, c.y + sa * r1 + wind.y * 0.45),
                        egui::Align2::CENTER_CENTER,
                        "granos",
                        brand_font.clone(),
                        inner_col,
                    );
                }
                lp.text(
                    c,
                    egui::Align2::CENTER_CENTER,
                    "granos",
                    brand_font,
                    Color32::from_rgb(248, 250, 255),
                );
            } else {
                // Keep Light mode `granos` logo styling unchanged
                let glow_p = if state.reduce_motion {
                    0.5
                } else {
                    0.5 + 0.5 * (now as f32 * 1.6).sin()
                };
                let logo_glow_r = (16.0 + brand_h * 7.0 + glow_p * 2.5) * s;
                let logo_glow_a = (120.0 + brand_h * 60.0 + glow_p * 18.0).clamp(0.0, 235.0) as u8;
                let logo_glow_col = Color32::from_rgba_unmultiplied(255, 255, 255, logo_glow_a);
                let logo_gp = ui.painter();
                paint_square_radial_dither(
                    logo_gp,
                    brand_rect.center() + egui::vec2(-13.0 * s, 0.0),
                    logo_glow_r,
                    logo_glow_col,
                    s,
                );
                paint_square_radial_dither(
                    logo_gp,
                    brand_rect.center() + egui::vec2(13.0 * s, 0.0),
                    logo_glow_r,
                    logo_glow_col,
                    s,
                );
                hdr_ui.painter().text(
                    brand_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    "granos",
                    brand_font,
                    crate::ui::theme::lerp_color(
                        palette.text_primary,
                        accent_color(accent, 255),
                        brand_h * 0.85,
                    ),
                );
            }
            if brand_resp.clicked() {
                state.settings_open = !state.settings_open;
                if state.settings_open {
                    state.preset_browser.open = false;
                }
            }
            hdr_ui.add_space(6.0 * s);

            // Dither-bordered Engine Selector group:
            // - Each tab illuminates strictly by its live Morph weight (0% = gray, 100% = full color).
            // - Unclipped dithered glow scales up behind sounding engines proportional to mix %.
            // - Adjacent active engines (`CLOUD <-> QUANTIC`, `QUANTIC <-> STRETCH`) smoothly merge
            //   into one animated gradient bridge across the gap.
            struct EngineTabDraw<'a> {
                label: &'a str,
                weight: f32,
                wt: f32,
                mode_col: [f32; 3],
                draw_rect: Rect,
                lit_fill: Color32,
                text_col: Color32,
                font: egui::FontId,
            }

            let tab_specs = [
                (
                    EngineMode::Cloud,
                    "CLOUD",
                    tr(
                        lang,
                        "0-ms multi-grain cloud texture engine",
                        "Motor granular en nube de 0 ms",
                    ),
                    w_c,
                ),
                (
                    EngineMode::Quantic,
                    "QUANTIC",
                    tr(
                        lang,
                        "0-ms parked/scrubbable playhead granular engine",
                        "Motor granular de cabezal fijo/arrastrable (0 ms)",
                    ),
                    w_q,
                ),
                (
                    EngineMode::Stretch,
                    "STRETCH",
                    tr(
                        lang,
                        "N=16384 spectral stretch & freeze wash engine",
                        "Estiramiento espectral N=16384 y congelado",
                    ),
                    w_s,
                ),
            ];

            let mut active_tab_rect: Option<Rect> = None;
            let mut tab_items: Vec<EngineTabDraw<'_>> = Vec::with_capacity(3);
            for (mode, label, hint, weight) in tab_specs {
                let active = active_engine == mode;
                let mode_col = accent_for_theme(engine_to_tab(mode).accent_rgb(), is_dark);
                let font = font_control(s);
                let galley = hdr_ui
                    .painter()
                    .layout_no_wrap(label.to_string(), font.clone(), palette.text_primary);
                let width = (galley.size().x + 20.0 * s).max(30.0 * s);
                let (rect, resp) =
                    hdr_ui.allocate_exact_size(egui::vec2(width, 26.0 * s), Sense::click());

                let wt = ctx.animate_value_with_time(
                    resp.id.with("snd_w"),
                    weight.clamp(0.0, 1.0),
                    anim_time(ctx, 0.14),
                );
                let hover_t = ctx.animate_bool_with_time(
                    resp.id.with("h"),
                    resp.hovered(),
                    anim_time(ctx, 0.12),
                );
                let press_t = ctx.animate_bool_with_time(
                    resp.id.with("p"),
                    resp.is_pointer_button_down_on(),
                    anim_time(ctx, 0.06),
                );

                // Completely gray at 0%; unmistakable active color floor above 0%, richer toward 100%
                let color_k = if wt > 0.01 {
                    (0.52 + 0.48 * wt.powf(0.60)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let fill_k = if wt > 0.01 {
                    (0.62 + 0.38 * wt.powf(0.65)).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let lit_rgb = desaturate_accent(mode_col, color_k, is_dark);
                let idle_fill = lerp_color(palette.well_fill, palette.bg_elevated, hover_t * 0.65);
                let lit_fill = lerp_color(idle_fill, accent_color(lit_rgb, 240), fill_k);
                let text_col = if wt > 0.08 {
                    Color32::WHITE
                } else if wt > 0.01 {
                    lerp_color(palette.text_secondary, Color32::WHITE, wt / 0.08)
                } else {
                    lerp_color(
                        palette.text_muted,
                        palette.text_primary,
                        hover_t.max(if active { 0.55 } else { 0.0 }),
                    )
                };

                let draw_rect = rect.translate(egui::vec2(0.0, press_t * 0.9 * s));
                if resp.hovered() {
                    let pct = (weight * 100.0).round() as i32;
                    let w_hint = format!("{hint} ({pct}%)");
                    set_hover_hint(ctx, label, &w_hint);
                }
                if active {
                    active_tab_rect = Some(rect);
                }
                if resp.clicked() {
                    setter.begin_set_parameter(&params.engine);
                    setter.set_parameter(&params.engine, mode);
                    setter.end_set_parameter(&params.engine);
                }
                tab_items.push(EngineTabDraw {
                    label,
                    weight,
                    wt,
                    mode_col,
                    draw_rect,
                    lit_fill,
                    text_col,
                    font,
                });
            }

            let cell_tab = (1.25 * s).round().max(1.0);
            let glow_p = ui.painter();

            // Layer 1: Mix-proportional dithered glow behind active tabs
            for item in &tab_items {
                if item.wt <= 0.01 {
                    continue;
                }
                let pulse = if state.reduce_motion {
                    0.5
                } else {
                    0.5 + 0.5 * (now as f32 * 2.1).sin()
                };
                let gr = (14.0 + item.wt * 14.0 + pulse * 1.5 * item.wt) * s;
                let ga = (item.wt * if is_dark { 108.0 } else { 78.0 } + pulse * 12.0 * item.wt)
                    .clamp(0.0, 210.0) as u8;
                let gcol = accent_color(item.mode_col, ga);
                paint_square_radial_dither(
                    glow_p,
                    egui::pos2(
                        item.draw_rect.min.x + item.draw_rect.width() * 0.30,
                        item.draw_rect.center().y,
                    ),
                    gr,
                    gcol,
                    s,
                );
                paint_square_radial_dither(
                    glow_p,
                    egui::pos2(
                        item.draw_rect.min.x + item.draw_rect.width() * 0.70,
                        item.draw_rect.center().y,
                    ),
                    gr,
                    gcol,
                    s,
                );
            }

            // Layer 2: Dynamic animated merging bridge between adjacent sounding tabs
            let bp = hdr_ui.painter();
            for pair_idx in 0..2 {
                let a = &tab_items[pair_idx];
                let b = &tab_items[pair_idx + 1];
                let target_b = if a.weight > 0.01 && b.weight > 0.01 {
                    (a.weight.min(b.weight) * 2.2).clamp(0.32, 1.0)
                } else {
                    0.0
                };
                let bt = ctx.animate_value_with_time(
                    egui::Id::new(("tab_bridge", pair_idx)),
                    target_b,
                    anim_time(ctx, 0.22),
                );
                if bt <= 0.01 {
                    continue;
                }
                let cy = 0.5 * (a.draw_rect.center().y + b.draw_rect.center().y);
                let bh = a.draw_rect.height() * (0.55 + 0.45 * bt);
                let bridge_rect = Rect::from_min_max(
                    egui::pos2(a.draw_rect.max.x - 5.0 * s, cy - bh * 0.5),
                    egui::pos2(b.draw_rect.min.x + 5.0 * s, cy + bh * 0.5),
                );
                let mid_fill = lerp_color(a.lit_fill, b.lit_fill, 0.5);
                let mid_scaled = Color32::from_rgba_unmultiplied(
                    mid_fill.r(),
                    mid_fill.g(),
                    mid_fill.b(),
                    (mid_fill.a() as f32 * bt).round().clamp(0.0, 255.0) as u8,
                );
                state
                    .dither_surface
                    .paint_pill_surface(ctx, bp, bridge_rect, mid_scaled, cell_tab);

                // Smooth horizontal gradient blend bridging the two tab colors seamlessly
                let grad_rect = bridge_rect.shrink2(egui::vec2(1.0 * s, 3.0 * s));
                if grad_rect.width() > 2.0 && grad_rect.height() > 2.0 {
                    let slices = 8usize;
                    let sw = grad_rect.width() / slices as f32;
                    for si in 0..slices {
                        let t = (si as f32 + 0.5) / slices as f32;
                        let col = lerp_color(a.lit_fill, b.lit_fill, t);
                        let sc = Color32::from_rgba_unmultiplied(
                            col.r(),
                            col.g(),
                            col.b(),
                            (col.a() as f32 * bt * 0.92).round().clamp(0.0, 255.0) as u8,
                        );
                        bp.rect_filled(
                            Rect::from_min_size(
                                egui::pos2(grad_rect.min.x + si as f32 * sw, grad_rect.min.y),
                                egui::vec2(sw + 0.5, grad_rect.height()),
                            ),
                            0.0,
                            sc,
                        );
                    }
                }
            }

            // Layer 3: Dither-bordered tab surfaces + crisp centered label text
            let tp = hdr_ui.painter();
            for item in &tab_items {
                state
                    .dither_surface
                    .paint_pill_surface(ctx, tp, item.draw_rect, item.lit_fill, cell_tab);
                tp.text(
                    item.draw_rect.center(),
                    egui::Align2::CENTER_CENTER,
                    item.label,
                    item.font.clone(),
                    item.text_col,
                );
            }

            if let Some(ar) = active_tab_rect {
                let ux = ctx.animate_value_with_time(
                    egui::Id::new("tab_ul_x"),
                    ar.min.x,
                    anim_time(ctx, 0.18),
                );
                let uw = ctx.animate_value_with_time(
                    egui::Id::new("tab_ul_w"),
                    ar.width(),
                    anim_time(ctx, 0.18),
                );
                hdr_ui.painter().rect_filled(
                    Rect::from_min_size(
                        egui::pos2(ux, ar.max.y + 2.0 * s),
                        egui::vec2(uw, 2.0 * s),
                    ),
                    0.0,
                    accent_color(accent, 255),
                );
            }

            hdr_ui.add_space(6.0 * s);

            let prev_b = ofv_pill_button(&mut hdr_ui, &mut state.dither_surface, "<", false, accent, &palette, 24.0, s, false);
            if prev_b.hovered() {
                set_hover_hint(
                    ctx,
                    tr(lang, "PREV PRESET", "PRESET ANTERIOR"),
                    tr(
                        lang,
                        "Load the previous preset from the 125-preset bank",
                        "Carga el preset anterior del banco de 125 presets",
                    ),
                );
            }
            if prev_b.clicked() {
                let prev = if cur_global_idx == 0 {
                    ALL_PRESETS.len() - 1
                } else {
                    cur_global_idx - 1
                };
                apply_full_preset(prev, params, rack_bridge, setter);
            }

            let bank_tag = match active_engine {
                EngineMode::Cloud => "CLD",
                EngineMode::Quantic => "QNT",
                EngineMode::Stretch => "STR",
            };
            let pb_w = 212.0 * s;
            let (pb_rect, pb_resp) =
                hdr_ui.allocate_exact_size(egui::vec2(pb_w, 24.0 * s), Sense::click());
            if pb_resp.hovered() {
                set_hover_hint(
                    ctx,
                    "PRESETS",
                    tr(
                        lang,
                        "Open full-overlay Preset Browser with filters & save",
                        "Abrir navegador de presets con filtros y guardado",
                    ),
                );
            }
            let pb_h = hdr_ui.ctx().animate_bool_with_time(
                pb_resp.id.with("h"),
                pb_resp.hovered() || state.preset_browser.open,
                anim_time(ctx, 0.12),
            );
            let pb_bg = if state.preset_browser.open {
                accent_color(accent, 220)
            } else {
                crate::ui::theme::lerp_color(palette.well_fill, palette.bg_elevated, pb_h)
            };
            hdr_ui.painter().rect_filled(pb_rect, 2.5 * s, pb_bg);
            hdr_ui.painter().text(
                egui::pos2(pb_rect.min.x + 8.0 * s, pb_rect.center().y),
                egui::Align2::LEFT_CENTER,
                format!("[{bank_tag}] {active_preset_name}"),
                font_control(s),
                if state.preset_browser.open {
                    Color32::WHITE
                } else {
                    palette.text_primary
                },
            );
            hdr_ui.painter().text(
                egui::pos2(pb_rect.max.x - 8.0 * s, pb_rect.center().y),
                egui::Align2::RIGHT_CENTER,
                "v",
                font_micro(s),
                if state.preset_browser.open {
                    Color32::WHITE
                } else {
                    palette.text_muted
                },
            );
            if pb_resp.clicked() {
                state.preset_browser.open = !state.preset_browser.open;
                if state.preset_browser.open {
                    state.settings_open = false;
                }
                state.preset_browser.user_dirty = true;
            }

            let next_b = ofv_pill_button(&mut hdr_ui, &mut state.dither_surface, ">", false, accent, &palette, 24.0, s, false);
            if next_b.hovered() {
                set_hover_hint(
                    ctx,
                    tr(lang, "NEXT PRESET", "SIGUIENTE PRESET"),
                    tr(
                        lang,
                        "Load the next preset from the 125-preset bank",
                        "Carga el siguiente preset del banco de 125 presets",
                    ),
                );
            }
            if next_b.clicked() {
                let next = (cur_global_idx + 1) % ALL_PRESETS.len();
                apply_full_preset(next, params, rack_bridge, setter);
            }

            // Compact vector Undo / Redo buttons (Ctrl+Z / Ctrl+Shift+Z on Win/Linux, Cmd on macOS)
            let can_u = state.undo_history.can_undo();
            let can_r = state.undo_history.can_redo();
            let ub = ofv_undo_redo_button(&mut hdr_ui, &mut state.dither_surface, false, can_u, accent, &palette, 24.0, s);
            if ub.hovered() {
                #[cfg(target_os = "macos")]
                let u_hint = tr(lang, "Undo last change (Cmd+Z)", "Deshace el último cambio (Cmd+Z)");
                #[cfg(not(target_os = "macos"))]
                let u_hint = tr(lang, "Undo last change (Ctrl+Z)", "Deshace el último cambio (Ctrl+Z)");
                set_hover_hint(ctx, tr(lang, "UNDO", "DESHACER"), u_hint);
            }
            if ub.clicked() && can_u {
                trigger_undo = true;
            }
            let rb = ofv_undo_redo_button(&mut hdr_ui, &mut state.dither_surface, true, can_r, accent, &palette, 24.0, s);
            if rb.hovered() {
                #[cfg(target_os = "macos")]
                let r_hint = tr(lang, "Redo change (Cmd+Shift+Z / Cmd+Y)", "Rehace el cambio (Cmd+Shift+Z / Cmd+Y)");
                #[cfg(not(target_os = "macos"))]
                let r_hint = tr(lang, "Redo change (Ctrl+Shift+Z / Ctrl+Y)", "Rehace el cambio (Ctrl+Shift+Z / Ctrl+Y)");
                set_hover_hint(ctx, tr(lang, "REDO", "REHACER"), r_hint);
            }
            if rb.clicked() && can_r {
                trigger_redo = true;
            }

            // Expanded Contextual Hover Info Strip filling all space right up to the update pill / INIT,
            // with smooth 2s-pause ping-pong marquee scrolling whenever descriptions overflow.
            let update_status = crate::ui::updater::global_updater().status();
            let update_pill = match &update_status {
                crate::ui::updater::UpdateStatus::Downloading { version } => {
                    Some((format!("↓ {version}"), false, version.clone()))
                }
                crate::ui::updater::UpdateStatus::ReadyToInstall { version, .. } => {
                    Some((format!("↑ {version}"), true, version.clone()))
                }
                crate::ui::updater::UpdateStatus::ScheduledOnExit { version, .. } => {
                    Some((format!("↑ {version}"), true, version.clone()))
                }
                _ => None,
            };
            let right_cluster_w = if update_pill.is_some() {
                222.0 * s
            } else {
                144.0 * s
            };
            let info_w = (rect_header.max.x - hdr_ui.cursor().left() - right_cluster_w - 8.0 * s)
                .max(40.0 * s);
            if info_w > 70.0 * s {
                let (irect, _) =
                    hdr_ui.allocate_exact_size(egui::vec2(info_w, 24.0 * s), Sense::hover());
                let ip = hdr_ui.painter_at(irect);
                ip.rect_filled(irect, 2.5 * s, palette.well_fill);

                let hint_t = ctx.animate_bool_with_time(
                    egui::Id::new("ofv_hdr_hint_t"),
                    state.last_hover_hint.is_some(),
                    anim_time(ctx, 0.14),
                );
                if let Some((ref title, ref desc)) = state.last_hover_hint {
                    let cur_key = format!("{title}|{desc}");
                    if cur_key != state.marquee_key {
                        state.marquee_key = cur_key;
                        state.marquee_start_time = now;
                    }
                    // Restored high-res square-pixel Bayer 4x4 dissolve + crisp readable title
                    paint_square_h_dither_fade(
                        &ip,
                        Rect::from_min_size(
                            irect.min,
                            egui::vec2(irect.width() * 0.48 * hint_t.max(0.15), irect.height()),
                        ),
                        accent_color(accent, ((if palette.is_dark { 54.0 } else { 42.0 }) * hint_t) as u8),
                        s,
                    );
                    ip.rect_filled(
                        Rect::from_min_size(irect.min, egui::vec2(3.0 * s, irect.height())),
                        0.0,
                        accent_color(accent, (255.0 * hint_t) as u8),
                    );
                    let title_txt = title.to_uppercase();
                    let t_galley = ip.layout_no_wrap(
                        title_txt.clone(),
                        font_control(s),
                        palette.text_primary,
                    );
                    let slide = (1.0 - hint_t) * 5.0 * s;
                    let text_a = (hint_t.clamp(0.0, 1.0) * 255.0) as u8;
                    ip.text(
                        egui::pos2(irect.min.x + 10.0 * s + slide, irect.center().y),
                        egui::Align2::LEFT_CENTER,
                        title_txt,
                        font_control(s),
                        Color32::from_rgba_unmultiplied(
                            palette.text_primary.r(),
                            palette.text_primary.g(),
                            palette.text_primary.b(),
                            text_a,
                        ),
                    );
                    let sep_x = irect.min.x + 16.0 * s + t_galley.size().x + slide;
                    if sep_x + 20.0 * s < irect.max.x {
                        let desc_txt = format!("·  {desc}");
                        let desc_col = Color32::from_rgba_unmultiplied(
                            palette.text_secondary.r(),
                            palette.text_secondary.g(),
                            palette.text_secondary.b(),
                            text_a,
                        );
                        let desc_galley = ip.layout_no_wrap(desc_txt, font_micro(s), desc_col);
                        let clip_rect = Rect::from_min_max(
                            egui::pos2(sep_x, irect.min.y),
                            egui::pos2(irect.max.x - 6.0 * s, irect.max.y),
                        );
                        let scroll_x = if !state.reduce_motion
                            && desc_galley.size().x > clip_rect.width() + 2.0
                        {
                            let overflow = desc_galley.size().x - clip_rect.width();
                            let travel = (overflow / (38.0 * s)).max(0.5);
                            let pause = 2.0_f64;
                            let cycle = pause + travel as f64 + pause + travel as f64;
                            let t = (now - state.marquee_start_time).max(0.0) % cycle;
                            ctx.request_repaint_after(std::time::Duration::from_millis(32));
                            if t < pause {
                                0.0
                            } else if t < pause + travel as f64 {
                                ((t - pause) as f32 / travel) * overflow
                            } else if t < pause + travel as f64 + pause {
                                overflow
                            } else {
                                (1.0 - (t - pause - travel as f64 - pause) as f32 / travel)
                                    * overflow
                            }
                        } else {
                            0.0
                        };
                        let cp = hdr_ui.painter_at(clip_rect);
                        cp.galley(
                            egui::pos2(
                                sep_x - scroll_x,
                                irect.center().y - desc_galley.size().y * 0.5,
                            ),
                            desc_galley,
                            desc_col,
                        );
                    }
                } else {
                    if !state.marquee_key.is_empty() {
                        state.marquee_key.clear();
                    }
                    ip.text(
                        egui::pos2(irect.min.x + 10.0 * s, irect.center().y),
                        egui::Align2::LEFT_CENTER,
                        tr(
                            lang,
                            "Hover any control for live info",
                            "Pasa el mouse sobre un control para ver info",
                        ),
                        font_micro(s),
                        palette.text_muted,
                    );
                }
            }

            hdr_ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0 * s;

                if ofv_theme_toggle_button(ui, is_dark, accent, &palette, 24.0, s).clicked() {
                    let next_dark = !is_dark;
                    if let Ok(mut d) = params.ui_dark.lock() {
                        *d = next_dark;
                    }
                    crate::ui::user_store::save_user_dark(next_dark);
                }

                let cur_pct = (s * 100.0).round() as i32;
                let zoom_lbl = format!("{cur_pct}%");
                let zb = ofv_pill_button(ui, &mut state.dither_surface, &zoom_lbl, false, accent, &palette, 24.0, s, false);
                if zb.hovered() {
                    set_hover_hint(
                        ctx,
                        tr(lang, "UI SCALE", "ESCALA UI"),
                        tr(
                            lang,
                            "Cycle uniform 4:3 window scale (persisted automatically)",
                            "Cambia la escala 4:3 de la ventana (se guarda sola)",
                        ),
                    );
                }
                if zb.clicked() {
                    let next_s = if s < 0.92 {
                        1.0
                    } else if s < 1.15 {
                        1.25
                    } else if s < 1.40 {
                        1.5
                    } else {
                        0.85
                    };
                    window_state.request_and_save_scale(next_s);
                }

                let init_btn = ofv_pill_button(
                    ui,
                    &mut state.dither_surface,
                    "INIT",
                    false,
                    accent,
                    &palette,
                    24.0,
                    s,
                    false,
                );
                if init_btn.hovered() {
                    set_hover_hint(
                        ctx,
                        tr(lang, "INIT RESET", "REINICIAR (INIT)"),
                        tr(
                            lang,
                            "Reset all engines, morph triangle, FX rack, and modulation to default",
                            "Restaura todos los motores, morph, rack FX y modulación a fábrica",
                        ),
                    );
                }
                if init_btn.clicked() {
                    let pre_snap = capture_full_snapshot(params, rack_bridge, mod_bridge);
                    state
                        .undo_history
                        .record_if_changed(&active_preset_name, pre_snap);
                    reset_to_init(params, rack_bridge, mod_bridge, setter);
                    state.waveform_vis.stretch_zoom_reset();
                }

                if let Some((pill_lbl, is_ready, ver)) = update_pill {
                    let upd_btn = ofv_pill_button(
                        ui,
                        &mut state.dither_surface,
                        &pill_lbl,
                        is_ready,
                        accent,
                        &palette,
                        24.0,
                        s,
                        false,
                    );
                    if upd_btn.hovered() {
                        match &update_status {
                            crate::ui::updater::UpdateStatus::ScheduledOnExit { .. } => {
                                let desc = match lang {
                                    UiLang::En => format!("{ver} downloaded · Installs when you close your DAW (click to install now)"),
                                    UiLang::Es => format!("{ver} descargada · Se instalará al cerrar el DAW (clic para instalar ahora)"),
                                };
                                set_hover_hint(
                                    ctx,
                                    tr(lang, "UPDATE READY", "ACTUALIZACIÓN LISTA"),
                                    &desc,
                                );
                            }
                            crate::ui::updater::UpdateStatus::ReadyToInstall { .. } => {
                                let desc = match lang {
                                    UiLang::En => format!("{ver} ready · Click to launch installer"),
                                    UiLang::Es => format!("{ver} lista · Clic para abrir el instalador"),
                                };
                                set_hover_hint(
                                    ctx,
                                    tr(lang, "UPDATE READY", "ACTUALIZACIÓN LISTA"),
                                    &desc,
                                );
                            }
                            _ => {
                                let desc = match lang {
                                    UiLang::En => format!("Downloading update {ver} in background..."),
                                    UiLang::Es => format!("Descargando actualización {ver} en segundo plano..."),
                                };
                                set_hover_hint(
                                    ctx,
                                    tr(lang, "UPDATING", "ACTUALIZANDO"),
                                    &desc,
                                );
                            }
                        }
                    }
                    if upd_btn.clicked() {
                        if is_ready {
                            crate::ui::updater::global_updater().install_now();
                        } else {
                            state.settings_open = true;
                        }
                    }
                }
            });

            new_brand_rect = Some(brand_rect);

            // Transform full canvas body seamlessly into the dither-native Preset Browser stage!
            if state.preset_browser.open {
                state.fx_halos.clear();
                let browser_body = Rect::from_min_max(
                    egui::pos2(x, rect_timeline.min.y),
                    egui::pos2(x + cw, rect_capture.max.y),
                );
                let pb_rects = draw_preset_browser_stage(
                    ui,
                    browser_body,
                    &mut state.preset_browser,
                    params,
                    rack_bridge,
                    mod_bridge,
                    setter,
                    &mut state.dither_surface,
                    accent,
                    &palette,
                    s,
                );
                new_panel_rects.clear();
                new_panel_rects.push(rect_header);
                new_panel_rects.extend(pb_rects);
            } else {
            // ===== 2. TIMELINE ONLY =====
            let cell_px = (1.25 * s).round().max(1.0);
            let p_tl = ui.painter_at(rect_timeline);
            state
                .dither_surface
                .paint_surface(ctx, &p_tl, rect_timeline, palette.surface_fill, cell_px);

            let tl_inner = rect_timeline.shrink2(egui::vec2(14.0 * s, 12.0 * s));
            let mut tl_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(tl_inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            tl_ui.spacing_mut().item_spacing.y = 0.0;
            tl_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0 * s;
                let active_g = telemetry.cloud_active_grains.load(Ordering::Relaxed);
                let max_g = params.cloud_max_grains.value();
                let (tag, subtitle) = match active_engine {
                    EngineMode::Cloud => (
                        format!(
                            "CLOUD · {active_g}/{max_g} {}",
                            tr(lang, "GRAINS", "GRANOS")
                        ),
                        tr(
                            lang,
                            "Drag timeline to move playhead · 0 ms latency",
                            "Arrastra la línea para mover el cabezal · 0 ms",
                        ),
                    ),
                    EngineMode::Quantic => (
                        tr(
                            lang,
                            "QUANTIC · PARKED PLAYHEAD",
                            "QUANTIC · CABEZAL FIJO",
                        )
                        .to_string(),
                        tr(
                            lang,
                            "Independent scrub · 0 ms latency",
                            "Arrastre independiente · 0 ms de latencia",
                        ),
                    ),
                    EngineMode::Stretch => {
                        let buf_secs = params.stretch_buf_len.value().seconds() as f32;
                        let s_lo = params.stretch_start.value();
                        let s_hi = params.stretch_end.value().max((s_lo + 0.02).min(1.0));
                        let len_lbl = params.stretch_buf_len.value().label();
                        (
                            format!(
                                "STRETCH · {len_lbl} {} · {:.1}s–{:.1}s",
                                tr(lang, "BUFFER", "BUFFER"),
                                s_lo * buf_secs,
                                s_hi * buf_secs
                            ),
                            tr(
                                lang,
                                "Drag S/E handles · Wheel zooms",
                                "Arrastra S/E · Rueda hace zoom",
                            ),
                        )
                    }
                };
                ui.label(
                    egui::RichText::new(tag)
                        .font(font_section(s))
                        .color(palette.text_primary),
                );
                ui.label(
                    egui::RichText::new(subtitle)
                        .font(font_micro(s))
                        .color(palette.text_muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0 * s;
                    if ofv_freeze_button(ui, &mut state.dither_surface, is_frozen, accent, &palette, 20.0, s).clicked() {
                        toggle_bool(setter, freeze_param);
                    }
                    if active_engine == EngineMode::Stretch {
                        let zf = state.waveform_vis.stretch_zoom_factor();
                        let z_plus = ofv_pill_button(ui, &mut state.dither_surface, "+", false, accent, &palette, 20.0, s, false);
                        if z_plus.hovered() {
                            set_hover_hint(
                                ctx,
                                tr(lang, "ZOOM IN", "ACERCAR"),
                                tr(lang, "Zoom into Stretch buffer timeline (or scroll wheel)", "Acerca la vista del buffer Stretch (o usa la rueda)"),
                            );
                        }
                        if z_plus.clicked() {
                            state.waveform_vis.stretch_zoom_by(1.6, 0.5);
                        }
                        let z_lbl = if zf < 1.05 {
                            "1x".to_string()
                        } else {
                            format!("{zf:.1}x")
                        };
                        let z_rst = ofv_pill_button(ui, &mut state.dither_surface, &z_lbl, zf >= 1.05, accent, &palette, 20.0, s, false);
                        if z_rst.hovered() {
                            set_hover_hint(
                                ctx,
                                tr(lang, "RESET ZOOM", "QUITAR ZOOM"),
                                tr(lang, "Reset Stretch timeline view to full buffer (1x)", "Restablece la vista del buffer completo (1x)"),
                            );
                        }
                        if z_rst.clicked() {
                            state.waveform_vis.stretch_zoom_reset();
                        }
                        let z_minus = ofv_pill_button(ui, &mut state.dither_surface, "-", false, accent, &palette, 20.0, s, false);
                        if z_minus.hovered() {
                            set_hover_hint(
                                ctx,
                                tr(lang, "ZOOM OUT", "ALEJAR"),
                                tr(lang, "Zoom out Stretch buffer timeline", "Aleja la vista del buffer Stretch"),
                            );
                        }
                        if z_minus.clicked() {
                            state.waveform_vis.stretch_zoom_by(1.0 / 1.6, 0.5);
                        }
                        ui.add_space(4.0 * s);

                        // Selectable Stretch Buffer Length: 12s / 30s / 60s / 2m / 5m (right-to-left order!)
                        let cur_bl = params.stretch_buf_len.value();
                        for &bl in StretchBufLen::ALL.iter().rev() {
                            let active = cur_bl == bl;
                            let bb = ofv_pill_button(ui, &mut state.dither_surface, bl.label(), active, accent, &palette, 20.0, s, false);
                            if bb.hovered() {
                                set_hover_hint(
                                    ctx,
                                    tr(lang, "BUFFER LENGTH", "TAMAÑO BUFFER"),
                                    tr(
                                        lang,
                                        "Set Stretch capture buffer duration (up to 5 minutes)",
                                        "Define la duración del buffer de Stretch (hasta 5 minutos)",
                                    ),
                                );
                            }
                            if bb.clicked() && !active {
                                setter.begin_set_parameter(&params.stretch_buf_len);
                                setter.set_parameter(&params.stretch_buf_len, bl);
                                setter.end_set_parameter(&params.stretch_buf_len);
                                state.waveform_vis.stretch_zoom_reset();
                            }
                        }
                    }
                });
            });
            let wf_rect = Rect::from_min_max(
                egui::pos2(tl_inner.min.x, tl_inner.min.y + 24.0 * s),
                tl_inner.max,
            );
            state.waveform_vis.draw(
                &mut tl_ui,
                wf_rect,
                telemetry,
                state.active_tab,
                (w_c, w_q, w_s),
                accent,
                cloud_acc,
                quantic_acc,
                stretch_acc,
                &palette,
                is_frozen,
                &params.cloud_position,
                &params.quantic_playhead,
                &params.stretch_position,
                &params.stretch_start,
                &params.stretch_end,
                params.quantic_jitter.value(),
                setter,
                s,
            );

            // ===== 3. MAIN GRAIN / STRETCH CONTROLS =====
            let p_eng = ui.painter_at(rect_engine);
            state
                .dither_surface
                .paint_surface(ctx, &p_eng, rect_engine, palette.surface_fill, cell_px);

            let eng_inner = rect_engine.shrink2(egui::vec2(14.0 * s, 12.0 * s));
            let mut eng_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(eng_inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            eng_ui.set_clip_rect(eng_inner);
            // Smooth deck switch shimmer pulse when changing engines
            let sw_t = if state.reduce_motion {
                1.0
            } else {
                (((now - state.engine_switch_time) as f32) / 0.22).clamp(0.0, 1.0)
            };
            if sw_t < 0.99 {
                let fade_a = ((1.0 - sw_t) * if palette.is_dark { 65.0 } else { 48.0 }) as u8;
                paint_square_h_dither_fade(&p_eng, rect_engine, accent_color(accent, fade_a), s);
            }

            match active_engine {
                EngineMode::Cloud => draw_cloud_deck(
                    &mut eng_ui,
                    eng_inner,
                    &mut state.dither_surface,
                    setter,
                    params,
                    telemetry,
                    accent,
                    &palette,
                    s,
                ),
                EngineMode::Quantic => draw_quantic_deck(
                    &mut eng_ui,
                    eng_inner,
                    &mut state.dither_surface,
                    setter,
                    params,
                    accent,
                    &palette,
                    s,
                ),
                EngineMode::Stretch => draw_stretch_deck(
                    &mut eng_ui,
                    eng_inner,
                    &mut state.dither_surface,
                    setter,
                    params,
                    accent,
                    &palette,
                    s,
                ),
            }

            // ===== 4. 2D BAYER 4x4 MORPH TRIANGLE (INLINE RIGHT OF ENGINE CONTROLS) =====
            let p_tri = ui.painter_at(rect_morph_tri);
            state.dither_surface.paint_surface(
                ctx,
                &p_tri,
                rect_morph_tri,
                palette.surface_fill,
                cell_px,
            );
            let tri_inner = rect_morph_tri.shrink(6.0 * s);
            let mut morph_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(tri_inner)
                    .layout(egui::Layout::top_down(egui::Align::Center)),
            );
            state.morph_vis.draw(
                &mut morph_ui,
                &mut state.dither_surface,
                &params.engine_morph,
                &params.engine_morph_b,
                setter,
                cloud_acc,
                quantic_acc,
                stretch_acc,
                bass,
                mid,
                treble,
                &palette,
                s,
            );

            // ===== 5. UNLIMITED DRAG-ANYWHERE FX CARD CHAIN =====
            let mut rack_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect_rack)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            let rack_report = draw_fx_card_rack(
                &mut rack_ui,
                full_rect,
                rack_bridge,
                params,
                setter,
                telemetry,
                &mut state.dither_surface,
                &mut state.last_pulse_seqs,
                rect_rack.height(),
                fx_byp_t,
                post_accent,
                &palette,
                s,
            );
            state.fx_halos = rack_report.halos;
            for sp in rack_report.trigger_pulses {
                state.dither_bg.spawn_card_border_ripple(sp, now);
            }

            // Subtle rising heat-haze distortion strictly over the grayscale FX cards
            // (leaves the FX header row & `FX OFF` re-enable button 100% uncovered!)
            if fx_byp_t > 0.01 {
                let cr = rack_report.cards_rect;
                if cr.width() > 8.0 && cr.height() > 8.0 {
                    let hp = ui.painter_at(cr);
                    // Very subtle neutral veil keeping grayscale cards crisp & readable
                    let veil_col = if is_dark {
                        Color32::from_rgba_unmultiplied(18, 22, 28, (fx_byp_t * 32.0) as u8)
                    } else {
                        Color32::from_rgba_unmultiplied(212, 216, 222, (fx_byp_t * 40.0) as u8)
                    };
                    hp.rect_filled(cr, 3.0 * s, veil_col);

                    // Soft rising sinusoidal heat-shimmer waves drifting upward
                    let t_h = if state.reduce_motion { 0.0 } else { now as f32 };
                    let num_waves = 11usize;
                    let segs = 28usize;
                    for wi in 0..num_waves {
                        let phase_y = ((wi as f32 / num_waves as f32) - t_h * 0.085).rem_euclid(1.0);
                        let wy0 = cr.min.y + phase_y * cr.height();
                        let edge_fade = (phase_y * std::f32::consts::PI).sin().clamp(0.0, 1.0);
                        let mut pts = Vec::with_capacity(segs + 1);
                        let freq = 2.4 + (wi % 3) as f32 * 0.7;
                        let amp = (2.2 + (wi & 1) as f32 * 1.4) * s * fx_byp_t;
                        for si in 0..=segs {
                            let u = si as f32 / segs as f32;
                            let px = cr.min.x + u * cr.width();
                            let py = wy0
                                + (u * std::f32::consts::TAU * freq + t_h * 2.8 + wi as f32 * 1.7)
                                    .sin()
                                    * amp;
                            pts.push(egui::pos2(px, py));
                        }
                        let w_alpha = (edge_fade * fx_byp_t * if (wi & 1) == 0 { 28.0 } else { 18.0 })
                            .clamp(0.0, 38.0) as u8;
                        let w_col = if is_dark {
                            if (wi & 1) == 0 {
                                Color32::from_rgba_unmultiplied(242, 232, 218, w_alpha)
                            } else {
                                Color32::from_rgba_unmultiplied(208, 224, 240, w_alpha)
                            }
                        } else {
                            Color32::from_rgba_unmultiplied(255, 250, 242, (w_alpha as f32 * 1.25).min(48.0) as u8)
                        };
                        hp.add(egui::Shape::line(
                            pts,
                            egui::Stroke::new((1.6 + (wi & 1) as f32 * 1.1) * s, w_col),
                        ));
                    }
                    if !state.reduce_motion {
                        ctx.request_repaint();
                    }
                }
            }

            // ===== 6. 3-PANEL MASTER ROW: MACROS | METER | MASTER MIX + SOFT CLIP + BYPASS =====
            let p_mac = ui.painter_at(rect_macros);
            state
                .dither_surface
                .paint_surface(ctx, &p_mac, rect_macros, palette.surface_fill, cell_px);
            let mac_inner = rect_macros.shrink2(egui::vec2(12.0 * s, 9.0 * s));
            let mut mac_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(mac_inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            mac_ui.spacing_mut().item_spacing.y = 0.0;
            let mut new_hov_src: Option<ModSource> = None;
            mac_ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0 * s;
                ui.label(
                    egui::RichText::new(tr(lang, "MACROS", "MACROS"))
                        .font(font_section(s))
                        .color(palette.text_secondary),
                );
                // Live ENV Follower draggable/clickable pill
                let env_src = ModSource::EnvFollow;
                let env_learn = state.mod_learn_source == Some(env_src);
                let env_rgb = env_src.accent_rgb();
                let (erect, eresp) = ui.allocate_exact_size(
                    egui::vec2(46.0 * s, 16.0 * s),
                    Sense::click_and_drag(),
                );
                if eresp.hovered() {
                    new_hov_src = Some(env_src);
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                    set_hover_hint(
                        ctx,
                        "ENV FOLLOWER",
                        tr(
                            lang,
                            "Drag (or click) onto any knob to modulate it with input audio volume",
                            "Arrastra (o clic) sobre cualquier perilla para modularla con el volumen",
                        ),
                    );
                }
                if eresp.drag_started() {
                    state.mod_drag_source = Some(env_src);
                }
                if eresp.clicked() {
                    state.mod_learn_source = if env_learn { None } else { Some(env_src) };
                }
                let ep = ui.painter();
                let env_fill_rgb = if is_dark { env_rgb } else { [208.0, 138.0, 26.0] };
                ep.rect_filled(
                    erect,
                    2.0 * s,
                    if env_learn {
                        accent_color(env_fill_rgb, 248)
                    } else if is_dark {
                        palette.well_fill
                    } else {
                        accent_color(env_fill_rgb, 208)
                    },
                );
                ep.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(erect.min.x, erect.max.y - 2.0 * s),
                        egui::vec2(erect.width() * env_val.clamp(0.0, 1.0), 2.0 * s),
                    ),
                    0.0,
                    if is_dark {
                        accent_color(env_rgb, 255)
                    } else {
                        Color32::from_rgba_unmultiplied(255, 255, 255, 210)
                    },
                );
                ep.text(
                    erect.center(),
                    egui::Align2::CENTER_CENTER,
                    "ENV ->",
                    font_micro(s * 0.78),
                    if env_learn || !is_dark {
                        Color32::WHITE
                    } else {
                        accent_color(env_rgb, 255)
                    },
                );

                // Quick M1..M4 assign pills (drag or click to learn any knob!)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 2.5 * s;
                    for mi in (0..4u8).rev() {
                        let msrc = ModSource::Macro(mi);
                        let m_rgb = msrc.accent_rgb();
                        let m_learn = state.mod_learn_source == Some(msrc);
                        let (pr, presp) = ui.allocate_exact_size(
                            egui::vec2(22.0 * s, 15.0 * s),
                            Sense::click_and_drag(),
                        );
                        if presp.hovered() {
                            new_hov_src = Some(msrc);
                            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                            set_hover_hint(
                                ctx,
                                &format!("M{} ASSIGN", mi + 1),
                                tr(
                                    lang,
                                    "Drag (or click) onto any knob to assign this Macro",
                                    "Arrastra (o clic) sobre cualquier perilla para asignar este Macro",
                                ),
                            );
                        }
                        if presp.drag_started() {
                            state.mod_drag_source = Some(msrc);
                        }
                        if presp.clicked() {
                            state.mod_learn_source = if m_learn { None } else { Some(msrc) };
                        }
                        let mh = ui.ctx().animate_bool_with_time(
                            presp.id.with("h"),
                            presp.hovered() || m_learn,
                            anim_time(ctx, 0.12),
                        );
                        let m_fill = if is_dark {
                            lerp_color(
                                palette.well_fill,
                                accent_color(m_rgb, 235),
                                mh.max(if m_learn { 1.0 } else { 0.0 }),
                            )
                        } else {
                            let light_m = [
                                (m_rgb[0] * 0.80).clamp(0.0, 255.0),
                                (m_rgb[1] * 0.80).clamp(0.0, 255.0),
                                (m_rgb[2] * 0.80).clamp(0.0, 255.0),
                            ];
                            lerp_color(
                                accent_color(light_m, 198),
                                accent_color(light_m, 252),
                                mh.max(if m_learn { 1.0 } else { 0.0 }),
                            )
                        };
                        ui.painter().rect_filled(pr, 2.0 * s, m_fill);
                        ui.painter().text(
                            pr.center(),
                            egui::Align2::CENTER_CENTER,
                            format!("M{}", mi + 1),
                            font_micro(s * 0.72),
                            if m_learn || mh > 0.5 || !is_dark {
                                Color32::WHITE
                            } else {
                                accent_color(m_rgb, 245)
                            },
                        );
                    }
                });
            });
            mac_ui.add_space(6.0 * s);
            mac_ui.horizontal(|ui| {
                let kgap = ((mac_inner.width() - 4.0 * KNOB_SLOT_W * s) / 3.0).max(2.0 * s);
                ui.spacing_mut().item_spacing.x = kgap;
                for mi in 0..4usize {
                    let msrc = ModSource::Macro(mi as u8);
                    let mcol = msrc.accent_rgb();
                    let lbl = match mi {
                        0 => "M1",
                        1 => "M2",
                        2 => "M3",
                        _ => "M4",
                    };
                    ofv_macro_knob(
                        ui,
                        &mut state.dither_surface,
                        params.macro_param(mi),
                        setter,
                        lbl,
                        tr(
                            lang,
                            "Macro knob (Alt+Click/Drag or drag M pill onto any knob)",
                            "Perilla Macro (Alt+Clic/Arrastrar o arrastra M a cualquier perilla)",
                        ),
                        msrc,
                        mcol,
                        &palette,
                        s,
                    );
                }
            });
            state.mod_hovered_source = new_hov_src;
            set_ui_mod_hovered_source(ctx, new_hov_src);

            let p_mk = ui.painter_at(rect_master_knobs);
            state.dither_surface.paint_surface(
                ctx,
                &p_mk,
                rect_master_knobs,
                palette.surface_fill,
                cell_px,
            );
            let mk_inner = rect_master_knobs.shrink2(egui::vec2(12.0 * s, 9.0 * s));
            let mut mk_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(mk_inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            mk_ui.spacing_mut().item_spacing.y = 0.0;
            mk_ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr(lang, "MASTER MIX & CLIP", "MASTER MIX Y CLIP"))
                        .font(font_section(s))
                        .color(palette.text_secondary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mbyp = params.master_bypass.value();
                    let mlbl = if mbyp {
                        tr(lang, "BYPASS", "BYPASS")
                    } else {
                        tr(lang, "ON", "ACT.")
                    };
                    let mbr = ofv_pill_button(
                        ui,
                        &mut state.dither_surface,
                        mlbl,
                        !mbyp,
                        if mbyp { [228.0, 92.0, 92.0] } else { accent },
                        &palette,
                        16.0,
                        s,
                        false,
                    );
                    if mbr.hovered() {
                        set_hover_hint(
                            ctx,
                            tr(lang, "MASTER BYPASS", "BYPASS GENERAL"),
                            tr(
                                lang,
                                "Click-free global bypass comparing dry input vs entire plugin",
                                "Bypass general sin clics para comparar señal seca vs plugin entero",
                            ),
                        );
                    }
                    if mbr.clicked() {
                        toggle_bool(setter, &params.master_bypass);
                    }
                });
            });
            mk_ui.add_space(6.0 * s);
            mk_ui.horizontal(|ui| {
                let kgap = ((mk_inner.width() - 4.0 * KNOB_SLOT_W * s) / 3.0).max(2.0 * s);
                ui.spacing_mut().item_spacing.x = kgap;
                ofv_knob_mod(ui, &mut state.dither_surface, &params.grain_mix, setter, tr(lang, "Grain Mix", "Mix Gr"), tr(lang, "Independent dry/wet balance for the active granular engine", "Balance dry/wet independiente del motor granular"), ModTarget::Global(GlobalModParam::GrainMix), accent, &palette, s);
                ofv_knob_mod(ui, &mut state.dither_surface, &params.post_mix, setter, tr(lang, "FX Mix", "Mix FX"), tr(lang, "Master dry/wet blend across the entire FX card chain", "Mezcla dry/wet general de toda la cadena FX"), ModTarget::Global(GlobalModParam::PostMix), accent, &palette, s);
                let clip_col = if soft_clip_act > 0.04 {
                    [248.0, 146.0 + soft_clip_act * 60.0, 74.0]
                } else {
                    accent
                };
                ofv_knob_mod(ui, &mut state.dither_surface, &params.soft_clip, setter, tr(lang, "Soft Clip", "Soft Clip"), tr(lang, "Musical C1 hyperbolic soft clipper with gentle loudness compensation", "Soft clipper musical con compensación de volumen suave"), ModTarget::Global(GlobalModParam::SoftClip), clip_col, &palette, s);
                ofv_knob_mod(ui, &mut state.dither_surface, &params.output_db, setter, tr(lang, "Output", "Salida"), tr(lang, "Transparent final output gain in dB", "Ganancia final transparente en dB"), ModTarget::Global(GlobalModParam::OutputDb), accent, &palette, s);
            });

            let p_mm = ui.painter_at(rect_master_meter);
            state.dither_surface.paint_surface(
                ctx,
                &p_mm,
                rect_master_meter,
                palette.surface_fill,
                cell_px,
            );
            let mm_inner = rect_master_meter.shrink2(egui::vec2(14.0 * s, 10.0 * s));
            let mut mm_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(mm_inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            mm_ui.spacing_mut().item_spacing.y = 0.0;
            mm_ui.label(
                egui::RichText::new(tr(lang, "OUTPUT METER (dBFS)", "MEDIDOR DE SALIDA (dBFS)"))
                    .font(font_section(s))
                    .color(palette.text_secondary),
            );
            mm_ui.add_space(8.0 * s);
            let meter_sz = egui::vec2(mm_inner.width(), (mm_inner.height() - 22.0 * s).max(38.0 * s));
            state.meter_vis.draw(
                &mut mm_ui,
                state.smooth_meter_l,
                state.smooth_meter_r,
                state.smooth_rms_l,
                state.smooth_rms_r,
                state.peak_hold_l,
                state.peak_hold_r,
                lim_hit,
                accent,
                &palette,
                meter_sz,
                s,
            );

            // ===== 7. BOTTOM CAPTURE & DRAG-TO-PLAYLIST BAR =====
            let mut cap_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(rect_capture)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            ofv_capture_bar(
                &mut cap_ui,
                &mut state.dither_surface,
                recorder,
                &params.oversampling,
                setter,
                &mut state.cached_wav_path,
                &mut state.cached_capture_gen,
                &mut state.drag_status,
                accent,
                &palette,
                s,
            );
            }
        });

    draw_settings_modal(
        ctx,
        full_rect,
        &mut state.settings_open,
        &mut state.ui_lang,
        &mut state.reduce_motion,
        &mut state.auto_update,
        &mut state.dither_surface,
        accent,
        &palette,
        s,
    );

    // Draw live glowing modulation cable while dragging a Macro, ENV, or Alt+Drag knob!
    if let Some(drag_src) = state.mod_drag_source {
        if let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
            let p_fg = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Tooltip,
                egui::Id::new("ofv_mod_cable"),
            ));
            let mrgb = drag_src.accent_rgb();
            paint_square_radial_dither(&p_fg, pos, 14.0 * s, accent_color(mrgb, 150), s);
            let badge = Rect::from_center_size(
                egui::pos2(pos.x, pos.y - 16.0 * s),
                egui::vec2(40.0 * s, 16.0 * s),
            );
            p_fg.rect_filled(badge, 3.0 * s, accent_color(mrgb, 240));
            p_fg.text(
                badge.center(),
                egui::Align2::CENTER_CENTER,
                format!("{} ->", drag_src.short_tag()),
                font_micro(s * 0.80),
                Color32::WHITE,
            );
        }
    }

    // Flush queued modulation matrix actions from knobs & right-click menus
    let mut mod_dirty = false;
    for act in take_ui_mod_actions(ctx) {
        match act {
            UiModAction::AddRoute(src, dst, d) => {
                if mod_bridge.add_or_update_route(src, dst, d) {
                    mod_dirty = true;
                }
            }
            UiModAction::SetDepth(src, dst, d) => {
                mod_bridge.set_route_depth(src, dst, d);
                mod_dirty = true;
            }
            UiModAction::RemoveRoute(src, dst) => {
                mod_bridge.remove_route(src, dst);
                mod_dirty = true;
            }
            UiModAction::ClearTarget(dst) => {
                mod_bridge.clear_target(dst);
                mod_dirty = true;
            }
            UiModAction::SetDragging(opt) => state.mod_drag_source = opt,
            UiModAction::ToggleLearn(src) => {
                state.mod_learn_source = if state.mod_learn_source == Some(src) {
                    None
                } else {
                    Some(src)
                };
            }
            UiModAction::ClearLearn => state.mod_learn_source = None,
        }
    }
    if mod_dirty {
        if let Ok(mut mj) = params.mod_matrix_json.lock() {
            *mj = mod_bridge.serialize_json();
        }
    }
    if state.mod_drag_source.is_some() && !ctx.input(|i| i.pointer.primary_down()) {
        state.mod_drag_source = None;
    }

    // Execute Undo / Redo (syncing exact post-apply snapshot so Redo stays enabled!)
    if trigger_undo {
        if let Some((pname, snap)) = state.undo_history.undo() {
            apply_full_snapshot(&pname, &snap, params, rack_bridge, mod_bridge, setter);
            let post = capture_full_snapshot(params, rack_bridge, mod_bridge);
            state.undo_history.sync_current_entry(&pname, post);
        }
    } else if trigger_redo {
        if let Some((pname, snap)) = state.undo_history.redo() {
            apply_full_snapshot(&pname, &snap, params, rack_bridge, mod_bridge, setter);
            let post = capture_full_snapshot(params, rack_bridge, mod_bridge);
            state.undo_history.sync_current_entry(&pname, post);
        }
    } else if !ctx.input(|i| i.pointer.any_down()) {
        let snap = capture_full_snapshot(params, rack_bridge, mod_bridge);
        let cur_name = params
            .active_preset_name
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default();
        state.undo_history.record_if_changed(&cur_name, snap);
    }

    ofv_aspect_resize_handles(ctx, window_state, accent, &palette, s);
    state.last_hover_hint = get_hover_hint(ctx);
    state.last_panel_rects = new_panel_rects;
    state.last_brand_rect = new_brand_rect;
}

#[allow(clippy::too_many_arguments)]
fn draw_cloud_deck(
    ui: &mut egui::Ui,
    eng_inner: Rect,
    dither_surface: &mut DitherSurfacePainter,
    setter: &ParamSetter,
    params: &OfvGrainParams,
    telemetry: &UiTelemetry,
    accent: [f32; 3],
    palette: &ThemePalette,
    s: f32,
) {
    let active_g = telemetry.cloud_active_grains.load(Ordering::Relaxed);
    let max_g = params.cloud_max_grains.value();
    let grains_txt = format!("{active_g}/{max_g}");
    let gap = 5.0 * s;
    let knobs_w = 11.0 * KNOB_SLOT_W * s + 10.0 * gap;
    let combo_w = 70.0 * s;
    let env_w = 174.0 * s;
    let col_gap = 10.0 * s;
    let total_w = knobs_w + col_gap + combo_w + col_gap + env_w;
    let start_x = eng_inner.center().x - total_w * 0.5;
    let cy = eng_inner.center().y;

    let knobs_rect = Rect::from_min_size(
        egui::pos2(start_x, cy - (KNOB_SLOT_H * s) * 0.5),
        egui::vec2(knobs_w, KNOB_SLOT_H * s),
    );
    let mut kui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(knobs_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let lang = crate::ui::i18n::ui_lang(ui.ctx());
    kui.spacing_mut().item_spacing.x = gap;
    ofv_knob_readout_mod(&mut kui, dither_surface, &params.cloud_max_grains, setter, tr(lang, "Grains", "Granos"), &grains_txt, tr(lang, "Simultaneous overlapping grains (active/target readout)", "Granos simultáneos superpuestos (activos/objetivo)"), Some(ModTarget::Global(GlobalModParam::CloudGrains)), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_size_ms, setter, tr(lang, "Size", "Tamaño"), tr(lang, "Length of each grain in ms (scales duration in Sync mode too)", "Duración de cada grano en ms (escala la duración también en Sync)"), ModTarget::Global(GlobalModParam::CloudSize), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_position, setter, tr(lang, "Position", "Posición"), tr(lang, "Cloud read position inside the 12s buffer", "Posición de lectura en el buffer de 12s"), ModTarget::Global(GlobalModParam::CloudPosition), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_spray, setter, tr(lang, "Spray", "Dispers."), tr(lang, "Randomize grain start positions around Playhead", "Dispersa el inicio de los granos alrededor del cabezal"), ModTarget::Global(GlobalModParam::CloudSpray), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_pitch, setter, "Pitch", tr(lang, "Transpose Cloud grains in semitones", "Transpone los granos de Cloud en semitonos"), ModTarget::Global(GlobalModParam::CloudPitch), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_pitch_spray, setter, tr(lang, "P.Spray", "Disp.P"), tr(lang, "Random pitch spread snapped to the chosen Scale", "Variación aleatoria de tono cuantizada a la escala"), ModTarget::Global(GlobalModParam::CloudPitchSpray), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_reverse, setter, tr(lang, "Reverse", "Reversa"), tr(lang, "Probability that a spawned grain plays backwards", "Probabilidad de que un grano suene al revés"), ModTarget::Global(GlobalModParam::CloudReverse), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_spread, setter, tr(lang, "Spread", "Amplitud"), tr(lang, "Stereo panning width across active grains", "Apertura estéreo de los granos activos"), ModTarget::Global(GlobalModParam::CloudSpread), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_feedback, setter, "Fdbk", tr(lang, "Recycle Cloud output back into the live ring buffer", "Realimenta la salida al buffer circular"), ModTarget::Global(GlobalModParam::CloudFeedback), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_tone, setter, tr(lang, "Tone", "Brillo"), tr(lang, "Tilt EQ darkening or brightening the grain cloud", "EQ tilt que oscurece o aclara la nube granular"), ModTarget::Global(GlobalModParam::CloudTone), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.cloud_gain_db, setter, "Vol", tr(lang, "Independent Cloud engine output volume in dB", "Volumen independiente del motor Cloud en dB"), ModTarget::Global(GlobalModParam::CloudGain), accent, palette, s);

    let combo_h = 74.0 * s;
    let combo_rect = Rect::from_min_size(
        egui::pos2(start_x + knobs_w + col_gap, cy - combo_h * 0.5),
        egui::vec2(combo_w, combo_h),
    );
    let mut cui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(combo_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    cui.spacing_mut().item_spacing.y = 6.0 * s;
    ofv_enum_combo(&mut cui, "cl_sync", "Sync", tr(lang, "Lock grain duration to host BPM note division", "Sincroniza la duración del grano al BPM"), &params.cloud_sync, setter, 68.0, accent, palette, s);
    ofv_enum_combo(&mut cui, "cl_scale", tr(lang, "Scale", "Escala"), tr(lang, "Musical scale quantizer for Pitch Spray intervals", "Escala musical para la variación de tono"), &params.cloud_scale, setter, 68.0, accent, palette, s);

    let env_h = 74.0 * s;
    let env_rect = Rect::from_min_size(
        egui::pos2(start_x + knobs_w + col_gap + combo_w + col_gap, cy - env_h * 0.5),
        egui::vec2(env_w, env_h),
    );
    let mut eui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(env_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    ofv_grain_envelope_editor(
        &mut eui,
        dither_surface,
        "cl_env_cb",
        &params.grain_env_preset,
        &params.grain_env_attack,
        &params.grain_env_hold,
        &params.grain_env_curve,
        setter,
        accent,
        palette,
        egui::vec2(env_w, 48.0 * s),
        s,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_quantic_deck(
    ui: &mut egui::Ui,
    eng_inner: Rect,
    dither_surface: &mut DitherSurfacePainter,
    setter: &ParamSetter,
    params: &OfvGrainParams,
    accent: [f32; 3],
    palette: &ThemePalette,
    s: f32,
) {
    let gap = 5.0 * s;
    let knobs_w = 11.0 * KNOB_SLOT_W * s + 10.0 * gap;
    let env_w = 174.0 * s;
    let col_gap = 12.0 * s;
    let total_w = knobs_w + col_gap + env_w;
    let start_x = eng_inner.center().x - total_w * 0.5;
    let cy = eng_inner.center().y;

    let knobs_rect = Rect::from_min_size(
        egui::pos2(start_x, cy - (KNOB_SLOT_H * s) * 0.5),
        egui::vec2(knobs_w, KNOB_SLOT_H * s),
    );
    let mut kui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(knobs_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let lang = crate::ui::i18n::ui_lang(ui.ctx());
    kui.spacing_mut().item_spacing.x = gap;
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_playhead, setter, tr(lang, "Playhead", "Cabezal"), tr(lang, "Independent parked playhead position in buffer", "Posición fija independiente en el buffer"), ModTarget::Global(GlobalModParam::QuanticPlayhead), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_speed, setter, tr(lang, "Speed", "Veloc."), tr(lang, "Drift speed of Quantic playhead (0 = locked hold)", "Velocidad de deriva del cabezal (0 = fijo)"), ModTarget::Global(GlobalModParam::QuanticSpeed), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_size_ms, setter, tr(lang, "Size", "Tamaño"), tr(lang, "Duration of each Quantic grain in ms", "Duración de cada grano Quantic en ms"), ModTarget::Global(GlobalModParam::QuanticSize), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_density, setter, tr(lang, "Density", "Densidad"), tr(lang, "Grain spawn rate in Hz", "Frecuencia de disparo de granos en Hz"), ModTarget::Global(GlobalModParam::QuanticDensity), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_jitter, setter, tr(lang, "Jitter", "Jitter"), tr(lang, "Spatial spread around the parked playhead", "Dispersión espacial alrededor del cabezal fijo"), ModTarget::Global(GlobalModParam::QuanticJitter), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_pitch, setter, "Pitch", tr(lang, "Transpose Quantic grains in semitones", "Transpone los granos Quantic en semitonos"), ModTarget::Global(GlobalModParam::QuanticPitch), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_pitch_jitter, setter, tr(lang, "P.Jitter", "Jit.P"), tr(lang, "Subtle random pitch detune per grain", "Desafinación aleatoria sutil por grano"), ModTarget::Global(GlobalModParam::QuanticPitchJitter), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_reverse, setter, tr(lang, "Reverse", "Reversa"), tr(lang, "Probability of reversed Quantic grains", "Probabilidad de granos invertidos"), ModTarget::Global(GlobalModParam::QuanticReverse), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_spread, setter, tr(lang, "Spread", "Amplitud"), tr(lang, "Stereo panning dispersion", "Dispersión panorámica estéreo"), ModTarget::Global(GlobalModParam::QuanticSpread), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_tone, setter, tr(lang, "Tone", "Brillo"), tr(lang, "Tilt EQ shaping Quantic brightness", "EQ tilt que moldea el brillo"), ModTarget::Global(GlobalModParam::QuanticTone), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.quantic_gain_db, setter, "Vol", tr(lang, "Independent Quantic engine output volume in dB", "Volumen independiente del motor Quantic en dB"), ModTarget::Global(GlobalModParam::QuanticGain), accent, palette, s);

    let env_h = 74.0 * s;
    let env_rect = Rect::from_min_size(
        egui::pos2(start_x + knobs_w + col_gap, cy - env_h * 0.5),
        egui::vec2(env_w, env_h),
    );
    let mut eui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(env_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    ofv_grain_envelope_editor(
        &mut eui,
        dither_surface,
        "qn_env_cb",
        &params.quantic_env_preset,
        &params.quantic_env_attack,
        &params.quantic_env_hold,
        &params.quantic_env_curve,
        setter,
        accent,
        palette,
        egui::vec2(env_w, 48.0 * s),
        s,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_stretch_deck(
    ui: &mut egui::Ui,
    eng_inner: Rect,
    dither_surface: &mut DitherSurfacePainter,
    setter: &ParamSetter,
    params: &OfvGrainParams,
    accent: [f32; 3],
    palette: &ThemePalette,
    s: f32,
) {
    let gap = ENGINE_KNOB_GAP * s;
    let knobs_w = 9.0 * KNOB_SLOT_W * s + 8.0 * gap;
    let start_x = eng_inner.center().x - knobs_w * 0.5;
    let cy = eng_inner.center().y;

    let knobs_rect = Rect::from_min_size(
        egui::pos2(start_x, cy - (KNOB_SLOT_H * s) * 0.5),
        egui::vec2(knobs_w, KNOB_SLOT_H * s),
    );
    let mut kui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(knobs_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    let lang = crate::ui::i18n::ui_lang(ui.ctx());
    kui.spacing_mut().item_spacing.x = gap;
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_factor, setter, tr(lang, "Stretch", "Estirar"), tr(lang, "Spectral time-stretch factor (MAX = infinite freeze)", "Factor de estiramiento (MÁX = congelado infinito)"), ModTarget::Global(GlobalModParam::StretchFactor), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_position, setter, tr(lang, "Position", "Posición"), tr(lang, "Independent scrub position inside active buffer", "Posición independiente en el buffer activo"), ModTarget::Global(GlobalModParam::StretchPosition), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_blur, setter, tr(lang, "Freq Blur", "Difumin."), tr(lang, "Smooth neighboring FFT bins for silky wash", "Suaviza los bins FFT vecinos para textura sedosa"), ModTarget::Global(GlobalModParam::StretchBlur), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_shift, setter, "Pitch", tr(lang, "Spectral bin pitch shift in semitones", "Cambio de tono espectral en semitonos"), ModTarget::Global(GlobalModParam::StretchShift), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_shimmer, setter, tr(lang, "Sub/Shim", "Sub/Bril"), tr(lang, "Blend octave-down sub (-) or octave-up shimmer (+)", "Mezcla sub-octava (-) u octava brillante (+)"), ModTarget::Global(GlobalModParam::StretchShimmer), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_gate, setter, "Gate", tr(lang, "Spectral noise gate silencing quiet FFT bins", "Puerta espectral que silencia bins bajos"), ModTarget::Global(GlobalModParam::StretchGate), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_tilt, setter, tr(lang, "Tilt", "Balance"), tr(lang, "Spectral brightness balance across frequency bins", "Balance de brillo en el espectro"), ModTarget::Global(GlobalModParam::StretchTilt), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_width, setter, tr(lang, "Width", "Anchura"), tr(lang, "Stereo phase decorrelation width", "Apertura estéreo por decorrelación de fase"), ModTarget::Global(GlobalModParam::StretchWidth), accent, palette, s);
    ofv_knob_mod(&mut kui, dither_surface, &params.stretch_gain_db, setter, "Vol", tr(lang, "Independent Stretch engine output volume in dB", "Volumen independiente del motor Stretch en dB"), ModTarget::Global(GlobalModParam::StretchGain), accent, palette, s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dsp::rack::{FxKind, RackEngine};
    use crate::fx_presets::fx_factory_presets;
    use crate::params::{EngineMode, OfvGrainParams};
    use crate::presets::{PresetInstrument, PresetPurpose};
    use crate::telemetry::UiTelemetry;
    use crate::ui::theme::setup_fonts;
    use nih_plug::context::PluginApi;
    use nih_plug::prelude::{GuiContext, ParamPtr, PluginState};
    use std::collections::BTreeMap;

    struct DummyGuiContext;

    impl GuiContext for DummyGuiContext {
        fn plugin_api(&self) -> PluginApi {
            PluginApi::Vst3
        }
        fn request_resize(&self) -> bool {
            false
        }
        unsafe fn raw_begin_set_parameter(&self, _param: ParamPtr) {}
        unsafe fn raw_set_parameter_normalized(&self, _param: ParamPtr, _normalized: f32) {}
        unsafe fn raw_end_set_parameter(&self, _param: ParamPtr) {}
        fn get_state(&self) -> PluginState {
            PluginState {
                version: "0.3.1".to_string(),
                params: BTreeMap::new(),
                fields: BTreeMap::new(),
            }
        }
        fn set_state(&self, _state: PluginState) {}
    }

    #[allow(clippy::too_many_arguments)]
    fn render_size(
        ctx: &egui::Context,
        setter: &ParamSetter,
        params: &Arc<OfvGrainParams>,
        telemetry: &Arc<UiTelemetry>,
        recorder: &Arc<CaptureRecorder>,
        rack_bridge: &Arc<RackBridge>,
        window_state: &Arc<AspectWindowState>,
        state: &mut EditorState,
        w: f32,
        h: f32,
        time: f64,
    ) -> egui::FullOutput {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::pos2(0.0, 0.0),
                egui::vec2(w, h),
            )),
            time: Some(time),
            ..Default::default()
        };
        let mod_bridge = Arc::new(ModMatrixBridge::new());
        let stretch_buf_bridge = Arc::new(StretchBufferBridge::new(44100.0, 12));
        ctx.run(input, |egui_ctx| {
            draw_ui(
                egui_ctx,
                setter,
                params,
                telemetry,
                recorder,
                rack_bridge,
                &mod_bridge,
                &stretch_buf_bridge,
                window_state,
                state,
            );
        })
    }

    #[test]
    fn fx_rack_reorder_target_math_is_exact() {
        use crate::ui::rack_ui::compute_reorder_target;
        // [A(0), B(1), C(2)]
        assert_eq!(compute_reorder_target(0, 0, 3), None);
        assert_eq!(compute_reorder_target(0, 1, 3), None);
        assert_eq!(compute_reorder_target(0, 2, 3), Some(1));
        assert_eq!(compute_reorder_target(0, 3, 3), Some(2));

        assert_eq!(compute_reorder_target(2, 0, 3), Some(0));
        assert_eq!(compute_reorder_target(2, 1, 3), Some(1));
        assert_eq!(compute_reorder_target(2, 2, 3), None);
        assert_eq!(compute_reorder_target(2, 3, 3), None);

        assert_eq!(compute_reorder_target(1, 0, 3), Some(0));
        assert_eq!(compute_reorder_target(1, 1, 3), None);
        assert_eq!(compute_reorder_target(1, 2, 3), None);
        assert_eq!(compute_reorder_target(1, 3, 3), Some(2));

        assert_eq!(compute_reorder_target(0, 0, 1), None);
        assert_eq!(compute_reorder_target(0, 1, 0), None);
        assert_eq!(compute_reorder_target(5, 0, 3), None);
    }

    #[test]
    fn hover_hint_roundtrip() {
        let ctx = egui::Context::default();
        clear_hover_hint(&ctx);
        assert!(get_hover_hint(&ctx).is_none());
        set_hover_hint(&ctx, "Density", "Grain spawn rate");
        assert_eq!(
            get_hover_hint(&ctx),
            Some(("Density".to_string(), "Grain spawn rate".to_string()))
        );
        clear_hover_hint(&ctx);
        assert!(get_hover_hint(&ctx).is_none());
    }

    #[test]
    fn preset_library_has_134_full_presets_and_305_fx_presets() {
        assert_eq!(ALL_PRESETS.len(), 134, "Expected 134 full presets, got {}", ALL_PRESETS.len());
        for p in ALL_PRESETS {
            assert_ne!(
                p.purpose,
                PresetPurpose::Init,
                "Init preset should be removed from ALL_PRESETS: {}",
                p.name
            );
            assert!(
                !p.name
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w.eq_ignore_ascii_case("init")),
                "Init preset should be removed from ALL_PRESETS: {}",
                p.name
            );
        }
        for inst in PresetInstrument::ALL {
            assert!(ALL_PRESETS.iter().any(|p| p.instrument == inst));
        }
        for purp in PresetPurpose::ALL {
            assert!(ALL_PRESETS.iter().any(|p| p.purpose == purp));
        }

        let sr = 44100.0;
        let tel = UiTelemetry::new();
        let midi = crate::dsp::midi::MidiState::default();
        let mut total_fx = 0usize;
        for kind in FxKind::ALL {
            let list = fx_factory_presets(kind);
            assert!(list.len() >= 25, "Expected >= 25 presets for {kind:?}, got {}", list.len());
            total_fx += list.len();
            for fp in list {
                let bridge = RackBridge::new(sr);
                let mut engine = RackEngine::new(sr);
                let mut s = bridge.add_slot(kind, true);
                s.mix = fp.mix;
                s.params = (fp.build)();
                bridge.update_slot(&s);
                engine.sync_commands(&bridge);
                let aux = [(0.0, 0.0); 4];
                let (l, r) = engine.process_sample(0.25, -0.25, &aux, 120.0, Some(0), &midi, &tel);
                assert!(l.is_finite() && r.is_finite());
            }
        }
        assert_eq!(total_fx, 309, "Expected 309 per-FX presets total, got {total_fx}");
    }

    #[test]
    fn aspect_window_state_defaults_to_125_and_locks_4_to_3() {
        assert_eq!(crate::ui::user_store::DEFAULT_UI_SCALE, 1.25);
        let ws = AspectWindowState::from_scale(1.25);
        assert_eq!(ws.size(), (1400, 1170));
        assert!((ws.current_scale() - 1.25).abs() < 1e-4);
        assert!((ws.base_height() - BASE_HEIGHT).abs() < 1.0);

        // Legacy compact size migrates cleanly to full aspect ratio at the same scale
        let legacy = AspectWindowState::from_size(1400, 813);
        assert_eq!(legacy.size(), (1400, 1170));

        for target_s in [0.75_f32, 1.0, 1.25, 1.5] {
            let (w, h) = crate::ui::editor::size_for_scale(target_s);
            let ratio = w as f32 / h as f32;
            assert!((ratio - (BASE_WIDTH / BASE_HEIGHT)).abs() < 0.01);
        }
    }

    #[test]
    fn headless_ui_v8_dither_morph_hints_and_restyled_browser() {
        let ctx = egui::Context::default();
        setup_fonts(&ctx);

        let gui = DummyGuiContext;
        let setter = ParamSetter::new(&gui);
        let params = Arc::new(OfvGrainParams::default());
        let telemetry = Arc::new(UiTelemetry::new());
        let recorder = Arc::new(CaptureRecorder::new(44100.0));
        let rack_bridge = Arc::new(RackBridge::new(44100.0));
        let window_state = params.editor_state.clone();
        let mut state = EditorState::default();
        state.initialized = true;
        state.last_hover_hint = Some(("Density".to_string(), "Grain spawn rate in Hz".to_string()));

        // 1. Empty rack (0 FX cards) at full locked size — verify zero panel overlap & swapped Master row
        let out_cmp = render_size(
            &ctx,
            &setter,
            &params,
            &telemetry,
            &recorder,
            &rack_bridge,
            &window_state,
            &mut state,
            1400.0,
            1170.0,
            0.05,
        );
        assert!(ctx.tessellate(out_cmp.shapes, 1.0).len() >= 3);
        let crects = &state.last_panel_rects;
        assert_eq!(crects.len(), 9);
        // Output Meter (index 5) must be strictly LEFT of Master Mix & Output (index 6)
        assert!(crects[5].max.x <= crects[6].min.x);
        // Macros (index 8) must be strictly LEFT of Output Meter (index 5)
        assert!(crects[8].max.x <= crects[5].min.x);
        for i in 0..crects.len() {
            for j in (i + 1)..crects.len() {
                assert!(!crects[i].intersects(crects[j]));
            }
        }

        // 2. Expanded mode (all 7 FX cards + inside visuals + EQ5 + halos + swapped Master)
        for kind in FxKind::ALL {
            rack_bridge.add_slot(kind, true);
        }

        for (idx, (w, h, dark)) in [
            (840.0, 702.0, true),
            (1400.0, 1170.0, true),
            (1680.0, 1404.0, false),
        ]
        .into_iter()
        .enumerate()
        {
            if let Ok(mut d) = params.ui_dark.lock() {
                *d = dark;
            }
            for mode in [EngineMode::Cloud, EngineMode::Quantic, EngineMode::Stretch] {
                let mut mp = OfvGrainParams::default();
                mp.engine = EnumParam::new("Engine", mode);
                if let Ok(mut d) = mp.ui_dark.lock() {
                    *d = dark;
                }
                let mp = Arc::new(mp);
                let out = render_size(
                    &ctx,
                    &setter,
                    &mp,
                    &telemetry,
                    &recorder,
                    &rack_bridge,
                    &window_state,
                    &mut state,
                    w,
                    h,
                    (idx + 1) as f64 * 0.1,
                );
                assert!(ctx.tessellate(out.shapes, 1.0).len() >= 3);

                let rects = &state.last_panel_rects;
                assert!(rects[5].max.x <= rects[6].min.x);
                for i in 0..rects.len() {
                    for j in (i + 1)..rects.len() {
                        assert!(!rects[i].intersects(rects[j]));
                    }
                }
            }
        }
        assert_eq!(state.fx_halos.len(), FxKind::ALL.len());

        state.preset_browser.open = true;
        let out_pb = render_size(
            &ctx,
            &setter,
            &params,
            &telemetry,
            &recorder,
            &rack_bridge,
            &window_state,
            &mut state,
            1400.0,
            1170.0,
            0.5,
        );
        assert!(ctx.tessellate(out_pb.shapes, 1.0).len() >= 4);

        // Simulate close + reopen with fresh context & verify all cached textures recover
        let ctx2 = egui::Context::default();
        setup_fonts(&ctx2);
        state.dither_bg.invalidate_texture();
        state.dither_surface.invalidate_texture();
        state.waveform_vis.invalidate_texture();
        state.morph_vis.invalidate_texture();
        state.meter_vis.invalidate_texture();
        state.preset_browser.open = false;
        let out2 = render_size(
            &ctx2,
            &setter,
            &params,
            &telemetry,
            &recorder,
            &rack_bridge,
            &window_state,
            &mut state,
            1400.0,
            1170.0,
            0.6,
        );
        assert!(ctx2.tessellate(out2.shapes, 1.0).len() >= 3);
    }

    #[test]
    fn user_prefs_default_is_light_and_deserializes_legacy_json() {
        assert!(!crate::ui::user_store::DEFAULT_UI_DARK);
        let def = crate::ui::user_store::UserPrefs::default();
        assert!(!def.ui_dark);
        assert_eq!(def.ui_scale, 1.25);
        assert_eq!(def.ui_lang, UiLang::En);
        assert!(!def.reduce_motion);
        assert!(def.auto_update);
        assert_eq!(def.last_update_check_unix, 0);

        let legacy: crate::ui::user_store::UserPrefs =
            serde_json::from_str(r#"{"ui_scale": 1.5}"#).expect("legacy prefs parse");
        assert!(!legacy.ui_dark);
        assert_eq!(legacy.ui_scale, 1.5);
        assert_eq!(legacy.ui_lang, UiLang::En);
        assert!(!legacy.reduce_motion);
        assert!(legacy.auto_update);

        let full: crate::ui::user_store::UserPrefs = serde_json::from_str(
            r#"{"ui_scale": 1.25, "ui_dark": true, "ui_lang": "Es", "reduce_motion": true, "auto_update": false}"#,
        )
        .expect("full prefs parse");
        assert!(full.ui_dark);
        assert_eq!(full.ui_lang, UiLang::Es);
        assert!(full.reduce_motion);
        assert!(!full.auto_update);
    }

    #[test]
    fn settings_modal_and_spanish_ui_render_cleanly() {
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let gui = DummyGuiContext;
        let setter = ParamSetter::new(&gui);
        let params = Arc::new(OfvGrainParams::default());
        let telemetry = Arc::new(UiTelemetry::new());
        let recorder = Arc::new(CaptureRecorder::new(44100.0));
        let rack_bridge = Arc::new(RackBridge::new(44100.0));
        let window_state = params.editor_state.clone();
        let mut state = EditorState::default();
        state.initialized = true;
        state.ui_lang = UiLang::Es;
        state.reduce_motion = true;
        state.settings_open = true;

        for (idx, dark) in [false, true].into_iter().enumerate() {
            if let Ok(mut d) = params.ui_dark.lock() {
                *d = dark;
            }
            let out = render_size(
                &ctx,
                &setter,
                &params,
                &telemetry,
                &recorder,
                &rack_bridge,
                &window_state,
                &mut state,
                1400.0,
                1050.0,
                0.2 + idx as f64 * 0.1,
            );
            assert!(ctx.tessellate(out.shapes, 1.0).len() >= 4);
            assert_eq!(anim_time(&ctx, 0.2), 0.0);

            let rects = &state.last_panel_rects;
            for i in 0..rects.len() {
                for j in (i + 1)..rects.len() {
                    assert!(!rects[i].intersects(rects[j]));
                }
            }
        }
    }

    #[test]
    fn fx_rack_grip_drag_reorders_cards_across_frames() {
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let gui = DummyGuiContext;
        let setter = ParamSetter::new(&gui);
        let params = Arc::new(OfvGrainParams::default());
        let telemetry = Arc::new(UiTelemetry::new());
        let recorder = Arc::new(CaptureRecorder::new(44100.0));
        let rack_bridge = Arc::new(RackBridge::new(44100.0));
        let window_state = params.editor_state.clone();
        let mut state = EditorState::default();
        state.initialized = true;

        let s0 = rack_bridge.add_slot(FxKind::Databend, true);
        let s1 = rack_bridge.add_slot(FxKind::Furnace, true);
        assert_eq!(
            rack_bridge
                .snapshot_ui_slots()
                .iter()
                .map(|s| s.id)
                .collect::<Vec<_>>(),
            vec![s0.id, s1.id]
        );

        let mod_bridge = Arc::new(ModMatrixBridge::new());
        let run_ptr = |events: Vec<egui::Event>, time: f64, state: &mut EditorState| {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(
                    egui::pos2(0.0, 0.0),
                    egui::vec2(1400.0, 1170.0),
                )),
                time: Some(time),
                events,
                ..Default::default()
            };
            let stretch_buf_bridge = Arc::new(StretchBufferBridge::new(44100.0, 12));
            let _ = ctx.run(input, |egui_ctx| {
                draw_ui(
                    egui_ctx,
                    &setter,
                    &params,
                    &telemetry,
                    &recorder,
                    &rack_bridge,
                    &mod_bridge,
                    &stretch_buf_bridge,
                    &window_state,
                    state,
                );
            });
        };

        // Warm up spawn animation so card rects settle at full width
        for i in 0..25 {
            run_ptr(vec![], 0.1 + i as f64 * 0.03, &mut state);
        }

        let s = 1.25_f32;
        let rack_rect = state.last_panel_rects[4];
        // Exact grip center of card 0 inside rack:
        // LED (10*s) + item_spacing (5*s) + half grip (9*s) = 24*s from inner_rect.min.x
        let grip_pos = egui::pos2(
            rack_rect.min.x + (14.0 + 10.0 + 5.0 + 9.0) * s,
            rack_rect.min.y + (24.0 + 12.0 + 9.0) * s,
        );
        // Drop well past card 1's center (card 0 width = 282*s, gap = 14*s, card 1 width = 248*s)
        let drop_pos = egui::pos2(
            rack_rect.min.x + (282.0 + 14.0 + 190.0) * s,
            grip_pos.y,
        );

        run_ptr(
            vec![
                egui::Event::PointerMoved(grip_pos),
                egui::Event::PointerButton {
                    pos: grip_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            1.0,
            &mut state,
        );
        // Drag past egui threshold toward drop target
        let mid_pos = egui::pos2(grip_pos.x + 24.0 * s, grip_pos.y);
        run_ptr(vec![egui::Event::PointerMoved(mid_pos)], 1.05, &mut state);
        run_ptr(vec![egui::Event::PointerMoved(drop_pos)], 1.10, &mut state);
        // Release pointer
        run_ptr(
            vec![egui::Event::PointerButton {
                pos: drop_pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            1.15,
            &mut state,
        );

        let after_ids: Vec<u64> = rack_bridge
            .snapshot_ui_slots()
            .iter()
            .map(|s| s.id)
            .collect();
        assert_eq!(after_ids, vec![s1.id, s0.id]);
    }

    #[test]
    fn dynamic_engine_panel_width_shrinks_and_stays_centered() {
        let ctx = egui::Context::default();
        setup_fonts(&ctx);
        let gui = DummyGuiContext;
        let setter = ParamSetter::new(&gui);
        let params = Arc::new(OfvGrainParams::default());
        let telemetry = Arc::new(UiTelemetry::new());
        let recorder = Arc::new(CaptureRecorder::new(44100.0));
        let rack_bridge = Arc::new(RackBridge::new(44100.0));
        let window_state = params.editor_state.clone();
        let mut state = EditorState::default();
        state.initialized = true;

        let mut measure = |mode: EngineMode, base_t: f64| -> (Rect, Rect) {
            let mut p = OfvGrainParams::default();
            p.engine = EnumParam::new("Engine", mode);
            let p = Arc::new(p);
            for step in 0..30 {
                let _ = render_size(
                    &ctx,
                    &setter,
                    &p,
                    &telemetry,
                    &recorder,
                    &rack_bridge,
                    &window_state,
                    &mut state,
                    1400.0,
                    1050.0,
                    base_t + step as f64 * 0.05,
                );
            }
            (state.last_panel_rects[2], state.last_panel_rects[3])
        };

        let (r_cloud, t_cloud) = measure(EngineMode::Cloud, 0.1);
        let (r_quantic, t_quantic) = measure(EngineMode::Quantic, 2.0);
        let (r_stretch, t_stretch) = measure(EngineMode::Stretch, 4.0);

        assert!(r_cloud.width() > r_quantic.width() + 70.0);
        assert!(r_quantic.width() > r_stretch.width() + 240.0);

        for (re, rt) in [(r_cloud, t_cloud), (r_quantic, t_quantic), (r_stretch, t_stretch)] {
            assert!(rt.min.x > re.max.x, "Morph triangle must sit strictly right of engine panel");
            let pair_cx = 0.5 * (re.min.x + rt.max.x);
            assert!((pair_cx - 700.0).abs() < 2.0, "Engine+Morph row center drifted: {pair_cx}");
        }

        // Preset browser open with saving_mode active in both dark & light
        state.preset_browser.open = true;
        state.preset_browser.saving_mode = true;
        state.preset_browser.search = "pad".to_string();
        for (idx, dark) in [true, false].into_iter().enumerate() {
            if let Ok(mut d) = params.ui_dark.lock() {
                *d = dark;
            }
            let out = render_size(
                &ctx,
                &setter,
                &params,
                &telemetry,
                &recorder,
                &rack_bridge,
                &window_state,
                &mut state,
                1400.0,
                1050.0,
                6.0 + idx as f64 * 0.1,
            );
            assert!(ctx.tessellate(out.shapes, 1.0).len() >= 4);
        }
    }
}
