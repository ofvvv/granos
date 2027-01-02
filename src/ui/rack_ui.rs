use crate::dsp::mod_matrix::ModTarget;
use crate::dsp::rack::{
    sync_rack_to_host_params, FxKind, FxSlotConfig, FxSlotParams, RackBridge,
};
use crate::fx_presets::fx_factory_presets;
use crate::params::{
    DynamicsMode, FurnaceBand, FurnaceMode, ModMode, MorphFilterType, OfvGrainParams,
    PitchFreqMode, ResonatorChord, ResonatorMode, ShaperRate, ShaperTarget, SyncDiv, VocoderCarSrc,
    VocoderCarrier, VocoderDist, VocoderModSrc, VocoderOrder,
};
use crate::telemetry::UiTelemetry;
use crate::ui::dither_bg::{CardRippleSpawn, FxHaloSpec};
use crate::ui::fx_visuals::{
    draw_delay_visual, draw_dynamics_visual, draw_furnace_visual, draw_grain_delay_visual,
    draw_mod_space_visual, draw_morph_filter_visual, draw_pitch_freq_visual,
    draw_resonator_visual, draw_reverb_visual, draw_shaper_unified_editor, draw_vocoder_visual,
    ofv_delay_time_slider, ofv_fx_eq5_editor,
};
use crate::ui::i18n::{anim_time, is_reduce_motion, tr_ctx};
use crate::ui::surface::{paint_square_radial_dither, DitherSurfacePainter};
use crate::ui::theme::{
    accent_color, accent_for_theme, desaturate_accent, font_control, font_micro, font_section,
    lerp_color, set_hover_hint, ThemePalette, KNOB_SLOT_W,
};
use crate::ui::user_store::{
    delete_fx_user_preset, load_fx_user_presets, save_fx_user_preset, FxUserPreset,
};
use crate::ui::widgets::{
    ofv_float_knob_mod, ofv_pill_button, ofv_raw_enum_combo, ofv_spectral_paint_canvas,
};
use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{self, Color32, CursorIcon, Rect, Sense};
use std::collections::HashMap;
use std::f32::consts::PI;
use std::sync::atomic::Ordering;

#[derive(Clone)]
struct ClosingCard {
    kind: FxKind,
    insert_idx: usize,
    accent_rgb: [f32; 3],
    start_w: f32,
    start_time: f64,
    duration: f32,
}

fn paint_closing_card(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    cc: &ClosingCard,
    now: f64,
    card_h: f32,
    feather_cell: f32,
    palette: &ThemePalette,
    scale: f32,
) {
    let t = (((now - cc.start_time) as f32) / cc.duration.max(0.01)).clamp(0.0, 1.0);
    let rem = 1.0 - t * t * (3.0 - 2.0 * t);
    let cw = (cc.start_w * scale * rem).max(0.0);
    let (slot_rect, _) = ui.allocate_exact_size(egui::vec2(cw, card_h), Sense::hover());
    if cw < 2.0 {
        return;
    }
    let ch = card_h * (0.84 + 0.16 * rem);
    let card_rect = Rect::from_center_size(slot_rect.center(), egui::vec2(cw, ch));
    let alpha_scale = rem.powf(1.4);
    let fill = Color32::from_rgba_unmultiplied(
        palette.card_bg.r(),
        palette.card_bg.g(),
        palette.card_bg.b(),
        (palette.card_bg.a() as f32 * alpha_scale) as u8,
    );
    let p = ui.painter_at(slot_rect.expand(18.0 * scale));
    dither_surface.paint_surface(ui.ctx(), &p, card_rect, fill, feather_cell);

    let bar_alpha = (220.0 * alpha_scale).clamp(0.0, 255.0) as u8;
    let inset = (14.0 * scale).min(card_rect.width() * 0.25);
    p.rect_filled(
        Rect::from_min_size(
            egui::pos2(card_rect.min.x + inset, card_rect.min.y + 4.0 * scale),
            egui::vec2((card_rect.width() - inset * 2.0).max(2.0), 2.5 * scale),
        ),
        scale,
        accent_color(cc.accent_rgb, bar_alpha),
    );

    if rem > 0.25 {
        let txt_alpha = (((rem - 0.25) / 0.75).clamp(0.0, 1.0) * 255.0) as u8;
        p.text(
            card_rect.center(),
            egui::Align2::CENTER_CENTER,
            cc.kind.display_name(),
            font_control(scale),
            Color32::from_rgba_unmultiplied(
                palette.text_primary.r(),
                palette.text_primary.g(),
                palette.text_primary.b(),
                txt_alpha,
            ),
        );
    }

    let burst = (t * PI).sin();
    if burst > 0.02 {
        paint_square_radial_dither(
            &p,
            card_rect.center(),
            (26.0 + t * 52.0) * scale,
            accent_color(cc.accent_rgb, (burst * 145.0) as u8),
            scale,
        );
    }
}

fn fmt_pct(v: f32) -> String {
    format!("{:.0}%", v * 100.0)
}
fn fmt_spct(v: f32) -> String {
    format!("{:+.0}%", v * 100.0)
}
fn fmt_st(v: f32) -> String {
    format!("{:+.0}st", v)
}
fn fmt_ms(v: f32) -> String {
    format!("{:.0}ms", v)
}
fn fmt_hz(v: f32) -> String {
    format!("{:.2}Hz", v)
}
fn fmt_hz_int(v: f32) -> String {
    format!("{:.0}Hz", v)
}
fn fmt_hz_short(v: f32) -> String {
    if v >= 1000.0 {
        format!("{:.1}k", v / 1000.0)
    } else {
        format!("{:.0}Hz", v)
    }
}
fn fmt_db(v: f32) -> String {
    format!("{:+.1}dB", v)
}
fn fmt_note(v: f32) -> String {
    const NAMES: [&str; 12] = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];
    let n = v.round().clamp(0.0, 127.0) as i32;
    let oct = n / 12 - 1;
    format!("{}{oct}", NAMES[(n % 12) as usize])
}
fn fmt_int(v: f32) -> String {
    format!("{:.0}", v.round())
}

pub struct RackFrameReport {
    pub halos: Vec<FxHaloSpec>,
    pub trigger_pulses: Vec<CardRippleSpawn>,
    pub cards_rect: Rect,
}

fn card_width(kind: FxKind, scale: f32) -> f32 {
    let base = match kind {
        FxKind::Databend => 282.0,
        FxKind::Furnace => 248.0,
        FxKind::Shaper => 340.0,
        FxKind::Reverb => 248.0,
        FxKind::Delay => 248.0,
        FxKind::GrainDelay => 248.0,
        FxKind::ModSpace => 248.0,
        FxKind::Resonator => 276.0,
        FxKind::MorphFilter => 264.0,
        FxKind::Vocoder => 312.0,
        FxKind::Dynamics => 296.0,
        FxKind::PitchFreq => 296.0,
    };
    base * scale
}

/// Inline explicit `MIX  50%` drag control matching the exact control font across the plugin.
fn ofv_card_mix_control(
    ui: &mut egui::Ui,
    id: egui::Id,
    mix: &mut f32,
    live_accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> bool {
    let w = 72.0 * scale;
    let h = 18.0 * scale;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click_and_drag());
    let mut changed = false;

    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        set_hover_hint(
            ui.ctx(),
            "FX MIX",
            tr_ctx(
                ui.ctx(),
                "0% = dry, 50% = 50/50, 100% = full wet. Controls card color & background halo.",
                "0% = seco, 50% = 50/50, 100% = 100% wet. Controla color y halo del fondo.",
            ),
        );
    }
    if resp.dragged() {
        let dy = resp.drag_delta().y;
        if dy.abs() > 0.0 {
            let fine = ui.input(|i| i.modifiers.shift);
            let sens = if fine { 0.002 } else { 0.007 };
            *mix = (*mix - dy * sens).clamp(0.0, 1.0);
            changed = true;
        }
    }
    if resp.double_clicked() {
        *mix = 1.0;
        changed = true;
    }
    if resp.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            *mix = (*mix + scroll * 0.002).clamp(0.0, 1.0);
            changed = true;
        }
    }

    let hover_t = ui.ctx().animate_bool_with_time(
        id.with("h"),
        resp.hovered() || resp.dragged(),
        anim_time(ui.ctx(), 0.12),
    );
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        2.0 * scale,
        lerp_color(palette.well_fill, palette.bg_elevated, hover_t),
    );
    let anim_mix = ui
        .ctx()
        .animate_value_with_time(id.with("mv"), mix.clamp(0.0, 1.0), anim_time(ui.ctx(), 0.08));
    let bar_h = 2.0 * scale;
    let bar_w = rect.width() * anim_mix;
    if bar_w > 0.5 {
        painter.rect_filled(
            Rect::from_min_size(
                egui::pos2(rect.min.x, rect.max.y - bar_h),
                egui::vec2(bar_w, bar_h),
            ),
            0.0,
            accent_color(live_accent, 235),
        );
    }
    let pct = (*mix * 100.0).round() as i32;
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("MIX {pct:>3}%"),
        font_control(scale),
        if *mix <= 0.005 {
            palette.text_muted
        } else {
            palette.text_primary
        },
    );
    changed
}

/// Compute the final `move_slot(from, to)` index from a gap insertion index
/// `insert_pos ∈ 0..=len`. Returns `None` when the drop is a no-op or invalid.
pub fn compute_reorder_target(from: usize, insert_pos: usize, len: usize) -> Option<usize> {
    if len <= 1 || from >= len {
        return None;
    }
    let clamped = insert_pos.min(len);
    let to = if clamped > from { clamped - 1 } else { clamped };
    if to == from || to >= len {
        None
    } else {
        Some(to)
    }
}

/// Compact per-FX preset dropdown + inline user-preset save bar (`20 * scale` tall).
fn draw_fx_preset_bar(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    slot: &mut FxSlotConfig,
    live_accent: [f32; 3],
    palette: &ThemePalette,
    inner_w: f32,
    scale: f32,
) -> bool {
    let mut changed = false;
    let saving_key = egui::Id::new(("fx_save_mode", slot.id));
    let name_key = egui::Id::new(("fx_save_name", slot.id));
    let label_key = egui::Id::new(("fx_cur_preset_lbl", slot.id));
    let cache_key = egui::Id::new(("fx_user_cache", slot.kind as u8));
    let dirty_key = egui::Id::new(("fx_user_dirty", slot.kind as u8));

    let mut saving: bool = ui.data(|d| d.get_temp(saving_key).unwrap_or(false));
    let mut save_name: String = ui.data(|d| d.get_temp(name_key).unwrap_or_default());
    let mut cur_lbl: String = ui.data(|d| {
        d.get_temp(label_key)
            .unwrap_or_else(|| tr_ctx(ui.ctx(), "Presets...", "Presets...").to_string())
    });

    let dirty: bool = ui.data(|d| d.get_temp(dirty_key).unwrap_or(true));
    let mut user_presets: Vec<FxUserPreset> = if dirty {
        let loaded = load_fx_user_presets(slot.kind);
        ui.data_mut(|d| {
            d.insert_temp(cache_key, loaded.clone());
            d.insert_temp(dirty_key, false);
        });
        loaded
    } else {
        ui.data(|d| d.get_temp(cache_key).unwrap_or_default())
    };

    ui.allocate_ui_with_layout(
        egui::vec2(inner_w, 20.0 * scale),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 4.0 * scale;
            if saving {
                let tw = (inner_w - 60.0 * scale).max(60.0 * scale);
                let resp = ui.add_sized(
                    egui::vec2(tw, 18.0 * scale),
                    egui::TextEdit::singleline(&mut save_name)
                        .hint_text(tr_ctx(ui.ctx(), "Preset name...", "Nombre del preset..."))
                        .font(font_micro(scale)),
                );
                let commit = (ui.input(|i| i.key_pressed(egui::Key::Enter)) && resp.has_focus())
                    || ofv_pill_button(
                        ui,
                        dither_surface,
                        "OK",
                        true,
                        live_accent,
                        palette,
                        18.0,
                        scale,
                        false,
                    )
                    .clicked();
                if commit && !save_name.trim().is_empty() {
                    save_fx_user_preset(
                        slot.kind,
                        FxUserPreset {
                            name: save_name.trim().to_string(),
                            mix: slot.mix,
                            params: slot.params.clone(),
                            eq: slot.eq,
                        },
                    );
                    cur_lbl = save_name.trim().to_string();
                    save_name.clear();
                    saving = false;
                    ui.data_mut(|d| d.insert_temp(dirty_key, true));
                }
                if ofv_pill_button(ui, dither_surface, "x", false, live_accent, palette, 18.0, scale, false)
                    .clicked()
                {
                    saving = false;
                }
            } else {
                let save_btn_w = 48.0 * scale;
                let cb_w = (inner_w - save_btn_w - 4.0 * scale).max(76.0 * scale);
                let factory = fx_factory_presets(slot.kind);
                let mut to_delete: Option<String> = None;

                let cb = egui::ComboBox::from_id_salt(("fx_pre_cb", slot.id))
                    .selected_text(
                        egui::RichText::new(cur_lbl.clone())
                            .font(font_micro(scale))
                            .color(palette.text_secondary),
                    )
                    .width(cb_w)
                    .height(220.0 * scale)
                    .show_ui(ui, |ui| {
                        ui.label(
                            egui::RichText::new(tr_ctx(ui.ctx(), "FACTORY", "FÁBRICA"))
                                .font(font_micro(scale))
                                .color(palette.text_muted),
                        );
                        for fp in factory {
                            if ui
                                .selectable_label(
                                    cur_lbl == fp.name,
                                    egui::RichText::new(fp.name)
                                        .font(font_micro(scale))
                                        .color(palette.text_primary),
                                )
                                .clicked()
                            {
                                slot.params = (fp.build)();
                                slot.mix = fp.mix;
                                cur_lbl = fp.name.to_string();
                                changed = true;
                            }
                        }
                        if !user_presets.is_empty() {
                            ui.add_space(4.0 * scale);
                            ui.label(
                                egui::RichText::new(tr_ctx(ui.ctx(), "USER", "USUARIO"))
                                    .font(font_micro(scale))
                                    .color(accent_color(live_accent, 255)),
                            );
                            for up in &user_presets {
                                ui.horizontal(|ui| {
                                    if ui
                                        .selectable_label(
                                            cur_lbl == up.name,
                                            egui::RichText::new(&up.name)
                                                .font(font_micro(scale))
                                                .color(palette.text_primary),
                                        )
                                        .clicked()
                                    {
                                        slot.params = up.params.clone();
                                        slot.mix = up.mix;
                                        slot.eq = up.eq;
                                        cur_lbl = up.name.clone();
                                        changed = true;
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("x")
                                                    .font(font_micro(scale))
                                                    .color(palette.text_muted),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        to_delete = Some(up.name.clone());
                                    }
                                });
                            }
                        }
                    });
                if cb.response.hovered() {
                    set_hover_hint(
                        ui.ctx(),
                        tr_ctx(ui.ctx(), "FX PRESETS", "PRESETS FX"),
                        tr_ctx(
                            ui.ctx(),
                            "Load factory or saved user presets for this effect",
                            "Carga presets de fábrica o de usuario para este efecto",
                        ),
                    );
                }

                if let Some(del_name) = to_delete {
                    delete_fx_user_preset(slot.kind, &del_name);
                    user_presets.retain(|p| p.name != del_name);
                    ui.data_mut(|d| {
                        d.insert_temp(cache_key, user_presets.clone());
                        d.insert_temp(dirty_key, true);
                    });
                }

                let sb = ofv_pill_button(
                    ui,
                    dither_surface,
                    tr_ctx(ui.ctx(), "SAVE", "GUARDAR"),
                    false,
                    live_accent,
                    palette,
                    18.0,
                    scale,
                    false,
                );
                if sb.hovered() {
                    set_hover_hint(
                        ui.ctx(),
                        tr_ctx(ui.ctx(), "SAVE FX", "GUARDAR FX"),
                        tr_ctx(
                            ui.ctx(),
                            "Save this card's current settings & EQ as a user preset",
                            "Guarda este ajuste y EQ como preset de usuario",
                        ),
                    );
                }
                if sb.clicked() {
                    saving = true;
                    save_name.clear();
                }
            }
        },
    );

    ui.data_mut(|d| {
        d.insert_temp(saving_key, saving);
        d.insert_temp(name_key, save_name);
        d.insert_temp(label_key, cur_lbl);
    });
    changed
}

fn rect_to_norm(r: Rect, full_rect: Rect) -> [f32; 4] {
    let w = full_rect.width().max(1.0);
    let h = full_rect.height().max(1.0);
    [
        ((r.min.x - full_rect.min.x) / w).clamp(0.0, 1.0),
        ((r.min.y - full_rect.min.y) / h).clamp(0.0, 1.0),
        ((r.max.x - full_rect.min.x) / w).clamp(0.0, 1.0),
        ((r.max.y - full_rect.min.y) / h).clamp(0.0, 1.0),
    ]
}

fn build_halo_spec(
    slot: &FxSlotConfig,
    idx: usize,
    outer_rect: Rect,
    full_rect: Rect,
    live_accent: [f32; 3],
    telemetry: &UiTelemetry,
) -> FxHaloSpec {
    let eff_mix = if slot.enabled {
        slot.mix.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let rn = rect_to_norm(outer_rect, full_rect);
    let (p1, p2, p3, p4, p5, p6, p7, phase) = match &slot.params {
        FxSlotParams::Furnace(p) => (
            p.drive,
            p.bias,
            p.feedback,
            p.mode as u8 as f32 / 13.0,
            telemetry.furnace_in_level.load(Ordering::Relaxed),
            0.0,
            0.0,
            0.0,
        ),
        FxSlotParams::Databend(p) => (
            p.paint_amt,
            p.telecom_amt,
            p.telecom_loss,
            p.decimate,
            (p.bitcrush + p.futility * 0.5).clamp(0.0, 1.0),
            p.bitrot,
            (p.pitch_st / 12.0).clamp(-1.0, 1.0),
            telemetry.paint_col_phase.load(Ordering::Relaxed),
        ),
        FxSlotParams::Delay(p) => (
            (telemetry.load_slot_delay_sec(idx) / 1.5).clamp(0.0, 1.0),
            p.feedback,
            p.pingpong,
            p.wow,
            p.damp,
            telemetry.load_slot_level(idx),
            0.0,
            0.0,
        ),
        FxSlotParams::GrainDelay(p) => (
            (telemetry.load_slot_delay_sec(idx) / 1.5).clamp(0.0, 1.0),
            p.feedback,
            p.scatter,
            (p.pitch / 24.0).clamp(-1.0, 1.0),
            p.reverse,
            ((p.size_ms - 15.0) / 265.0).clamp(0.0, 1.0),
            0.0,
            0.0,
        ),
        FxSlotParams::Reverb(p) => (
            p.size,
            p.decay,
            p.damp,
            p.shimmer,
            (p.predelay_ms / 120.0).clamp(0.0, 1.0),
            p.modulation,
            0.0,
            0.0,
        ),
        FxSlotParams::ModSpace(p) => (
            (p.rate / 8.0).clamp(0.0, 1.0),
            p.depth,
            p.feedback,
            p.width,
            p.mode as u8 as f32 / 4.0,
            0.0,
            0.0,
            telemetry.load_slot_mod_phase(idx),
        ),
        FxSlotParams::Shaper(p) => {
            let phase = telemetry.load_slot_mod_phase(idx);
            let step_idx = ((phase.clamp(0.0, 0.9999) * 16.0) as usize).min(15);
            let step_on = if p.steps[step_idx] != 0 { 1.0 } else { 0.0 };
            (p.time_depth, p.vol_depth, step_on, p.retrig_rate, 0.0, 0.0, 0.0, phase)
        }
        FxSlotParams::Resonator(p) => (p.decay, p.disp_amt, p.disp_pinch, p.damp, p.spread, 0.0, 0.0, 0.0),
        FxSlotParams::MorphFilter(p) => {
            let fc_u = telemetry.load_slot_mod_phase(idx);
            (p.morph, p.resonance, p.drive, p.lfo_depth, 0.0, 0.0, 0.0, fc_u)
        }
        FxSlotParams::Vocoder(p) => (
            (p.bands / 40.0).clamp(0.0, 1.0),
            p.unvoiced,
            p.stereo_width,
            p.bandwidth,
            0.0,
            0.0,
            0.0,
            0.0,
        ),
        FxSlotParams::Dynamics(p) => (
            p.depth,
            telemetry.load_dyn_band_gr(0),
            telemetry.load_dyn_band_gr(1),
            telemetry.load_dyn_band_gr(2),
            0.0,
            0.0,
            0.0,
            0.0,
        ),
        FxSlotParams::PitchFreq(p) => (
            p.ring_amt.max(p.drive),
            (p.freq_hz / 500.0).clamp(-1.0, 1.0),
            (p.pitch_st / 12.0).clamp(-1.0, 1.0),
            (p.formant_st / 12.0).clamp(-1.0, 1.0),
            0.0,
            0.0,
            0.0,
            0.0,
        ),
    };

    FxHaloSpec {
        slot_id: slot.id,
        kind: slot.kind,
        rect_norm: rn,
        accent_rgb: live_accent,
        mix: eff_mix,
        p1,
        p2,
        p3,
        p4,
        p5,
        p6,
        p7,
        phase,
    }
}

/// Renders the dynamic FX card rack:
/// - **Compact mode** (`0` FX cards & picker closed): sleek horizontal `+ ADD FX` bar.
/// - **Expanded mode** (`>= 1` card OR picker open): full cards with inside visuals,
///   Delay Sync/Hz slider, interactive 5-band EQ, 4-dot grip reorder, and live background halos.
#[allow(clippy::too_many_arguments)]
pub fn draw_fx_card_rack(
    ui: &mut egui::Ui,
    full_rect: Rect,
    rack_bridge: &RackBridge,
    params: &OfvGrainParams,
    setter: &ParamSetter,
    telemetry: &UiTelemetry,
    dither_surface: &mut DitherSurfacePainter,
    last_pulse_seqs: &mut HashMap<u64, u32>,
    rack_height: f32,
    rack_bypass_t: f32,
    fallback_accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> RackFrameReport {
    rack_bridge.drain_garbage();

    // Pull ONLY genuine per-slot masked DAW host automation updates into the UI mirror.
    // Initialize baseline from current telemetry on editor open so reopening UI never resets cards!
    let pointer_down = ui.input(|i| i.pointer.any_down());
    let live_rev_key = egui::Id::new("ofv_fx_live_rev_arr");
    let cur_revs: [u32; 8] = std::array::from_fn(|s| telemetry.fx_live_rev[s].load(Ordering::Acquire));
    let prev_revs_opt: Option<[u32; 8]> = ui.data(|d| d.get_temp(live_rev_key));
    let mut prev_revs = match prev_revs_opt {
        Some(arr) => arr,
        None => {
            ui.data_mut(|d| d.insert_temp(live_rev_key, cur_revs));
            cur_revs
        }
    };
    if !pointer_down {
        let mut any_mirrored = false;
        for s in 0..8 {
            if cur_revs[s] != prev_revs[s] {
                let mask = telemetry.fx_live_dirty_mask[s].swap(0, Ordering::AcqRel);
                let mut norms = [0.0_f32; 10];
                for j in 0..10 {
                    norms[j] = telemetry.fx_live_norm[s][j].load(Ordering::Relaxed);
                }
                if rack_bridge.mirror_ui_from_host_masked(s, &norms, mask) {
                    any_mirrored = true;
                }
                prev_revs[s] = cur_revs[s];
            }
        }
        ui.data_mut(|d| d.insert_temp(live_rev_key, prev_revs));
        if any_mirrored {
            if let Ok(mut j) = params.fx_rack_json.lock() {
                *j = rack_bridge.serialize_json();
            }
        }
    }

    let mut slots = rack_bridge.snapshot_ui_slots();
    let drag_id_key = egui::Id::new("ofv_fx_drag_slot_id");
    let picker_open_key = egui::Id::new("ofv_fx_picker_open");
    let closing_key = egui::Id::new("ofv_fx_closing_cards");
    let has_closing_key = egui::Id::new("ofv_fx_has_closing");
    let clip_key = egui::Id::new("ofv_fx_clipboard");
    let now = ui.input(|i| i.time);

    let mut closing_cards: Vec<ClosingCard> =
        ui.data(|d| d.get_temp(closing_key).unwrap_or_default());
    closing_cards.retain(|cc| ((now - cc.start_time) as f32) < cc.duration);
    if !closing_cards.is_empty() {
        ui.ctx().request_repaint();
    }

    let mut dragging_slot_id: Option<u64> = ui.data(|d| d.get_temp::<u64>(drag_id_key));
    let mut picker_open: bool = ui.data(|d| d.get_temp(picker_open_key).unwrap_or(false));
    let clipboard_slot: Option<FxSlotConfig> = ui.data(|d| d.get_temp(clip_key));

    let mut dirty_persist = false;
    let mut dirty_host_mirror = false;
    let mut add_btn_screen_rect: Option<Rect> = None;
    let mut pending_remove: Option<(u64, usize, FxKind, [f32; 3], f32)> = None;
    let mut pending_dup: Option<u64> = None;
    let mut pending_copy: Option<FxSlotConfig> = None;
    let mut pending_paste_after: Option<Option<u64>> = None;
    let mut pending_add: Option<FxKind> = None;
    let mut pending_move: Option<(usize, usize)> = None;
    let mut updated_slots: Vec<FxSlotConfig> = Vec::new();
    let mut halos: Vec<FxHaloSpec> = Vec::with_capacity(slots.len());
    let mut trigger_pulses: Vec<CardRippleSpawn> = Vec::new();
    let mut any_eq_wheel = false;
    let sr = telemetry.sample_rate.load(Ordering::Relaxed).max(8000.0);

    ui.spacing_mut().item_spacing.y = 0.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0 * scale;
        let lbl = if slots.is_empty() {
            tr_ctx(ui.ctx(), "FX CHAIN · 0 EFFECTS", "CADENA FX · 0 EFECTOS").to_string()
        } else if slots.len() == 1 {
            tr_ctx(ui.ctx(), "FX CHAIN · 1 EFFECT", "CADENA FX · 1 EFECTO").to_string()
        } else {
            format!(
                "{} · {} {}",
                tr_ctx(ui.ctx(), "FX CHAIN", "CADENA FX"),
                slots.len(),
                tr_ctx(ui.ctx(), "EFFECTS", "EFECTOS")
            )
        };
        ui.label(
            egui::RichText::new(lbl)
                .font(font_section(scale))
                .color(accent_color(fallback_accent, 255)),
        );
        let hint = if slots.is_empty() {
            tr_ctx(
                ui.ctx(),
                "Click + to add effects to the serial chain",
                "Pulsa + para añadir efectos a la cadena serial",
            )
        } else {
            tr_ctx(
                ui.ctx(),
                "Drag 4-dot grip to reorder · ⧉ duplicate · Right-click knob = mod · EQ wheel = Q",
                "4 cuadritos = reordenar · ⧉ duplicar · Clic der. perilla = mod · EQ rueda = Q",
            )
        };
        ui.label(
            egui::RichText::new(hint)
                .font(font_micro(scale))
                .color(palette.text_muted),
        );

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0 * scale;
            let rack_byp = params.fx_rack_bypass.value();
            let b_lbl = if rack_byp {
                tr_ctx(ui.ctx(), "FX OFF", "FX APAG.")
            } else {
                tr_ctx(ui.ctx(), "FX ON", "FX ACT.")
            };
            let br = ofv_pill_button(
                ui,
                dither_surface,
                b_lbl,
                !rack_byp,
                if rack_byp { [160.0, 166.0, 178.0] } else { fallback_accent },
                palette,
                18.0,
                scale,
                false,
            );
            if br.hovered() {
                set_hover_hint(
                    ui.ctx(),
                    tr_ctx(ui.ctx(), "RACK BYPASS", "BYPASS DEL RACK"),
                    tr_ctx(
                        ui.ctx(),
                        "Click-free bypass of the entire serial FX chain (granular stays active)",
                        "Bypass sin clics de toda la cadena FX (el motor granular sigue sonando)",
                    ),
                );
            }
            if br.clicked() {
                setter.begin_set_parameter(&params.fx_rack_bypass);
                setter.set_parameter(&params.fx_rack_bypass, !rack_byp);
                setter.end_set_parameter(&params.fx_rack_bypass);
            }

            if clipboard_slot.is_some() {
                let pr = ofv_pill_button(
                    ui,
                    dither_surface,
                    tr_ctx(ui.ctx(), "PASTE FX", "PEGAR FX"),
                    false,
                    fallback_accent,
                    palette,
                    18.0,
                    scale,
                    false,
                );
                if pr.hovered() {
                    set_hover_hint(
                        ui.ctx(),
                        tr_ctx(ui.ctx(), "PASTE FX", "PEGAR FX"),
                        tr_ctx(
                            ui.ctx(),
                            "Paste copied effect card at the end of the rack",
                            "Pega la tarjeta de efecto copiada al final del rack",
                        ),
                    );
                }
                if pr.clicked() {
                    pending_paste_after = Some(None);
                }
            }
        });
    });
    ui.add_space(6.0 * scale);

    let feather_cell = 1.25 * scale;
    let scroll_h = (rack_height - 24.0 * scale).max(72.0 * scale);

    let mut card_rects: Vec<Rect> = Vec::with_capacity(slots.len());
    let wheel_y_raw = ui.input(|i| i.smooth_scroll_delta.y);
    let scroll_out = egui::ScrollArea::horizontal()
        .id_salt("ofv_fx_card_scroll")
        .drag_to_scroll(false)
        .auto_shrink([false, false])
        .max_height(scroll_h)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0 * scale;
                let card_h = (scroll_h - 14.0 * scale).clamp(320.0 * scale, 356.0 * scale);
                let num_slots = slots.len();

                for (idx, slot) in slots.iter_mut().enumerate() {
                    for cc in closing_cards.iter().filter(|c| c.insert_idx == idx) {
                        paint_closing_card(
                            ui,
                            dither_surface,
                            cc,
                            now,
                            card_h,
                            feather_cell,
                            palette,
                            scale,
                        );
                    }
                    let cw = card_width(slot.kind, scale);
                    let full_accent = accent_for_theme(slot.kind.accent_rgb(), palette.is_dark);
                    let is_dragged = dragging_slot_id == Some(slot.id);
                    let act = telemetry.load_slot_level(idx);

                    let spawn_t = ui.ctx().animate_bool_with_time(
                        egui::Id::new(("fx_spawn", slot.id)),
                        true,
                        anim_time(ui.ctx(), 0.22),
                    );
                    let on_t = ui.ctx().animate_bool_with_time(
                        egui::Id::new(("fx_on", slot.id)),
                        slot.enabled,
                        anim_time(ui.ctx(), 0.15),
                    );

                    let raw_color_mix = if slot.enabled {
                        slot.mix.clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    let color_mix = ui.ctx().animate_value_with_time(
                        egui::Id::new(("fx_cmix", slot.id)),
                        raw_color_mix,
                        anim_time(ui.ctx(), 0.16),
                    );
                    let eff_cmix = color_mix * (1.0 - rack_bypass_t.clamp(0.0, 1.0) * 0.96);
                    let live_accent = desaturate_accent(full_accent, eff_cmix, palette.is_dark);

                    let (outer_rect, _card_resp) = ui.allocate_exact_size(
                        egui::vec2(cw * (0.4 + 0.6 * spawn_t), card_h),
                        Sense::hover(),
                    );
                    card_rects.push(outer_rect);

                    // Collect live halo spec + audio-synced border ripple pulses
                    halos.push(build_halo_spec(
                        slot,
                        idx,
                        outer_rect,
                        full_rect,
                        live_accent,
                        telemetry,
                    ));
                    if slot.enabled
                        && slot.mix > 0.02
                        && matches!(slot.kind, FxKind::Delay | FxKind::GrainDelay | FxKind::Shaper)
                    {
                        let (seq, amp) = telemetry.load_slot_pulse(idx);
                        let prev_seq = last_pulse_seqs.get(&slot.id).copied().unwrap_or(seq);
                        if seq != prev_seq {
                            let (is_gran, scatter, feedback, pingpong) = match &slot.params {
                                FxSlotParams::Delay(p) => (false, 0.0, p.feedback, p.pingpong),
                                FxSlotParams::GrainDelay(p) => (true, p.scatter, p.feedback, p.spread),
                                FxSlotParams::Shaper(p) => (true, p.retrig_rate * 0.5, 0.35, 0.5),
                                _ => (false, 0.0, 0.4, 0.5),
                            };
                            trigger_pulses.push(CardRippleSpawn {
                                rect_norm: rect_to_norm(outer_rect, full_rect),
                                accent_rgb: live_accent,
                                power: (amp * (0.35 + slot.mix * 0.65)).clamp(0.18, 1.0),
                                is_granular: is_gran,
                                scatter,
                                feedback,
                                pingpong,
                                seed: (seq as f32 * 0.137).fract(),
                            });
                        }
                        last_pulse_seqs.insert(slot.id, seq);
                    }

                    if is_dragged {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    }

                    let alpha_scale = if is_dragged { 0.52 } else { 1.0 };
                    let fill = Color32::from_rgba_unmultiplied(
                        palette.card_bg.r(),
                        palette.card_bg.g(),
                        palette.card_bg.b(),
                        (palette.card_bg.a() as f32 * alpha_scale * spawn_t) as u8,
                    );
                    let painter = ui.painter_at(outer_rect);
                    dither_surface.paint_surface(ui.ctx(), &painter, outer_rect, fill, feather_cell);

                    let bar_alpha = ((58.0 + color_mix * 170.0 + act * 27.0) * alpha_scale)
                        .min(255.0) as u8;
                    let inset = 14.0 * scale;
                    painter.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(outer_rect.min.x + inset, outer_rect.min.y + 4.0 * scale),
                            egui::vec2((outer_rect.width() - inset * 2.0).max(8.0), 2.5 * scale),
                        ),
                        scale,
                        accent_color(live_accent, bar_alpha),
                    );

                    if idx + 1 < num_slots {
                        let ax = outer_rect.max.x + 7.0 * scale;
                        let ay = outer_rect.center().y;
                        let d = 3.5 * scale;
                        let fp = ui.painter();
                        fp.line_segment(
                            [egui::pos2(ax - d * 0.5, ay - d), egui::pos2(ax + d * 0.6, ay)],
                            egui::Stroke::new(1.2 * scale, palette.text_muted),
                        );
                        fp.line_segment(
                            [egui::pos2(ax + d * 0.6, ay), egui::pos2(ax - d * 0.5, ay + d)],
                            egui::Stroke::new(1.2 * scale, palette.text_muted),
                        );
                    }

                    let inner_rect = Rect::from_min_max(
                        egui::pos2(outer_rect.min.x + 14.0 * scale, outer_rect.min.y + 12.0 * scale),
                        egui::pos2(outer_rect.max.x - 14.0 * scale, outer_rect.max.y - 12.0 * scale),
                    );
                    let mut card_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner_rect)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    card_ui.spacing_mut().item_spacing.y = 0.0;

                    let mut slot_changed = false;
                    let mut host_changed = false;

                    // 1. CARD HEADER (18*s) — drag ONLY from dedicated 4-square grip handle
                    let inner_w = inner_rect.width();
                    card_ui.allocate_ui_with_layout(
                        egui::vec2(inner_w, 18.0 * scale),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 5.0 * scale;
                            let (led_rect, led_resp) = ui.allocate_exact_size(
                                egui::vec2(10.0 * scale, 18.0 * scale),
                                Sense::click(),
                            );
                            if led_resp.hovered() {
                                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                set_hover_hint(
                                    ui.ctx(),
                                    tr_ctx(ui.ctx(), "BYPASS", "ACTIVAR / BYPASS"),
                                    tr_ctx(
                                        ui.ctx(),
                                        "Toggle this effect card on or off",
                                        "Activa o desactiva esta tarjeta de efecto",
                                    ),
                                );
                            }
                            if led_resp.clicked() {
                                slot.enabled = !slot.enabled;
                                slot_changed = true;
                            }
                            let led_h = ui.ctx().animate_bool_with_time(
                                egui::Id::new(("fx_led_h", slot.id)),
                                led_resp.hovered(),
                                anim_time(ui.ctx(), 0.12),
                            );
                            if led_h > 0.04 || on_t > 0.5 {
                                paint_square_radial_dither(
                                    ui.painter(),
                                    led_rect.center(),
                                    (5.5 + led_h * 3.5) * scale,
                                    accent_color(live_accent, ((led_h * 110.0) + on_t * 55.0) as u8),
                                    scale,
                                );
                            }
                            ui.painter().rect_filled(
                                Rect::from_center_size(
                                    led_rect.center(),
                                    egui::vec2((7.5 + led_h * 1.2) * scale, (7.5 + led_h * 1.2) * scale),
                                ),
                                1.5 * scale,
                                lerp_color(
                                    palette.border_strong,
                                    accent_color(live_accent, 255),
                                    on_t,
                                ),
                            );

                            let (grip_rect, grip_resp) = ui.allocate_exact_size(
                                egui::vec2(18.0 * scale, 18.0 * scale),
                                Sense::drag(),
                            );
                            if grip_resp.hovered() && dragging_slot_id.is_none() {
                                ui.ctx().set_cursor_icon(CursorIcon::Grab);
                                set_hover_hint(
                                    ui.ctx(),
                                    tr_ctx(ui.ctx(), "REORDER FX", "REORDENAR FX"),
                                    tr_ctx(
                                        ui.ctx(),
                                        "Drag this 4-dot grip left or right to reorder the FX chain",
                                        "Arrastra los 4 cuadritos a izquierda o derecha para reordenar",
                                    ),
                                );
                            }
                            if grip_resp.drag_started()
                                || (grip_resp.dragged() && dragging_slot_id.is_none())
                            {
                                dragging_slot_id = Some(slot.id);
                                ui.data_mut(|d| d.insert_temp::<u64>(drag_id_key, slot.id));
                            }
                            if is_dragged || grip_resp.dragged() {
                                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                            }

                            let gp = ui.painter_at(grip_rect);
                            let g_ht = ui.ctx().animate_bool_with_time(
                                egui::Id::new(("fx_grip_h", slot.id)),
                                grip_resp.hovered() || is_dragged,
                                0.1,
                            );
                            if g_ht > 0.02 {
                                gp.rect_filled(
                                    grip_rect,
                                    2.5 * scale,
                                    lerp_color(palette.well_fill, palette.bg_elevated, g_ht),
                                );
                            }
                            let grip_col = lerp_color(
                                palette.text_muted,
                                accent_color(live_accent, 255),
                                g_ht,
                            );
                            let sq = (2.6 * scale).round().max(2.0);
                            for gr in 0..2 {
                                for gc in 0..2 {
                                    gp.rect_filled(
                                        Rect::from_center_size(
                                            egui::pos2(
                                                grip_rect.center().x + (gc as f32 - 0.5) * 5.0 * scale,
                                                grip_rect.center().y + (gr as f32 - 0.5) * 5.0 * scale,
                                            ),
                                            egui::vec2(sq, sq),
                                        ),
                                        0.0,
                                        grip_col,
                                    );
                                }
                            }

                            let title_resp = ui.add(
                                egui::Label::new(
                                    egui::RichText::new(slot.kind.display_name())
                                        .font(font_control(scale))
                                        .color(if slot.enabled && slot.mix > 0.01 {
                                            palette.text_primary
                                        } else {
                                            palette.text_muted
                                        }),
                                )
                                .sense(Sense::hover()),
                            );
                            if title_resp.hovered() {
                                let es = crate::ui::i18n::ui_lang(ui.ctx()) == crate::ui::i18n::UiLang::Es;
                                set_hover_hint(
                                    ui.ctx(),
                                    slot.kind.display_name(),
                                    slot.kind.description(es),
                                );
                            }

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0 * scale;
                                let (xrect, xresp) = ui.allocate_exact_size(
                                    egui::vec2(16.0 * scale, 18.0 * scale),
                                    Sense::click(),
                                );
                                if xresp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    set_hover_hint(
                                        ui.ctx(),
                                        tr_ctx(ui.ctx(), "REMOVE FX", "ELIMINAR FX"),
                                        tr_ctx(
                                            ui.ctx(),
                                            "Remove this effect card from the chain",
                                            "Elimina esta tarjeta de efecto de la cadena",
                                        ),
                                    );
                                }
                                let xh = ui
                                    .ctx()
                                    .animate_bool_with_time(xresp.id.with("h"), xresp.hovered(), 0.1);
                                if xh > 0.02 {
                                    ui.painter().rect_filled(
                                        xrect.shrink(1.0 * scale),
                                        2.5 * scale,
                                        Color32::from_rgba_unmultiplied(
                                            228,
                                            86,
                                            86,
                                            (xh * 180.0) as u8,
                                        ),
                                    );
                                }
                                ui.painter().text(
                                    xrect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "x",
                                    font_control(scale),
                                    lerp_color(palette.text_muted, Color32::WHITE, xh),
                                );
                                if xresp.clicked() {
                                    pending_remove =
                                        Some((slot.id, idx, slot.kind, live_accent, cw / scale));
                                }
                                // Duplicate FX card button (crisp geometric overlapping squares)
                                let (drect, dresp) = ui.allocate_exact_size(
                                    egui::vec2(16.0 * scale, 18.0 * scale),
                                    Sense::click(),
                                );
                                if dresp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    set_hover_hint(
                                        ui.ctx(),
                                        tr_ctx(ui.ctx(), "DUPLICATE FX", "DUPLICAR FX"),
                                        tr_ctx(
                                            ui.ctx(),
                                            "Clone this card (right-click for Copy / Paste)",
                                            "Clona esta tarjeta (clic derecho para Copiar / Pegar)",
                                        ),
                                    );
                                }
                                let dh = ui
                                    .ctx()
                                    .animate_bool_with_time(dresp.id.with("h"), dresp.hovered(), 0.1);
                                let dp = ui.painter();
                                let dcol = lerp_color(palette.text_muted, accent_color(live_accent, 255), dh);
                                let dc = drect.center();
                                dp.rect_stroke(
                                    Rect::from_center_size(
                                        egui::pos2(dc.x - 1.5 * scale, dc.y - 1.5 * scale),
                                        egui::vec2(6.5 * scale, 6.5 * scale),
                                    ),
                                    1.0 * scale,
                                    egui::Stroke::new(1.1 * scale, dcol),
                                    egui::StrokeKind::Inside,
                                );
                                dp.rect_stroke(
                                    Rect::from_center_size(
                                        egui::pos2(dc.x + 1.8 * scale, dc.y + 1.8 * scale),
                                        egui::vec2(6.5 * scale, 6.5 * scale),
                                    ),
                                    1.0 * scale,
                                    egui::Stroke::new(1.1 * scale, dcol),
                                    egui::StrokeKind::Inside,
                                );
                                if dresp.clicked() {
                                    pending_dup = Some(slot.id);
                                }
                                dresp.context_menu(|ui| {
                                    if ui.button(tr_ctx(ui.ctx(), "Duplicate", "Duplicar")).clicked() {
                                        pending_dup = Some(slot.id);
                                        ui.close_menu();
                                    }
                                    if ui.button(tr_ctx(ui.ctx(), "Copy", "Copiar")).clicked() {
                                        pending_copy = Some(slot.clone());
                                        ui.close_menu();
                                    }
                                    if clipboard_slot.is_some()
                                        && ui.button(tr_ctx(ui.ctx(), "Paste after", "Pegar después")).clicked()
                                    {
                                        pending_paste_after = Some(Some(slot.id));
                                        ui.close_menu();
                                    }
                                });
                                slot_changed |= ofv_card_mix_control(
                                    ui,
                                    egui::Id::new(("fx_mix", slot.id)),
                                    &mut slot.mix,
                                    live_accent,
                                    palette,
                                    scale,
                                );
                            });
                        },
                    );
                    card_ui.add_space(4.0 * scale);

                    // 2. PER-FX PRESET + USER SAVE BAR (20*s)
                    slot_changed |= draw_fx_preset_bar(
                        &mut card_ui,
                        dither_surface,
                        slot,
                        live_accent,
                        palette,
                        inner_w,
                        scale,
                    );
                    card_ui.add_space(5.0 * scale);

                    // 3. CARD BODY (inside visual window + mod-aware effect parameters)
                    let id_base = egui::Id::new(("fx_card_body", slot.id));
                    let vis_mix = if slot.enabled { slot.mix } else { 0.0 };
                    let sid = slot.id;
                    let mt = |k: u8| Some(ModTarget::FxParam { slot_id: sid, param_idx: k });
                    match &mut slot.params {
                        FxSlotParams::Databend(p) => {
                            let phase = telemetry.paint_col_phase.load(Ordering::Relaxed);
                            if ofv_spectral_paint_canvas(
                                &mut card_ui,
                                dither_surface,
                                id_base.with("paint"),
                                &mut p.paint_grid,
                                phase,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 42.0 * scale),
                                scale,
                            ) {
                                slot_changed = true;
                            }
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pamt"), &mut p.paint_amt, 0.0, 1.0, 0.72, "Paint", tr_ctx(ui.ctx(), "Blend of the 12-band tempo-swept spectral paint matrix", "Mezcla de la matriz espectral de 12 bandas barrida a tempo"), fmt_pct, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("tel"), &mut p.telecom_amt, 0.0, 1.0, 0.25, "Tel", tr_ctx(ui.ctx(), "Band-limited telephone/radio codec coloration", "Coloración de códec telefónico/radio de banda limitada"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("loss"), &mut p.telecom_loss, 0.0, 1.0, 0.10, "Loss", tr_ctx(ui.ctx(), "Random packet dropout glitches inside the telecom stage", "Cortes aleatorios tipo pérdida de paquetes"), fmt_pct, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dec"), &mut p.decimate, 0.0, 1.0, 0.18, "Dec", tr_ctx(ui.ctx(), "Sample-rate decimation for crisp aliasing grit", "Reducción de frecuencia de muestreo para aliasing crudo"), fmt_pct, mt(3), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("bc"), &mut p.bitcrush, 0.0, 1.0, 0.18, "Crush", tr_ctx(ui.ctx(), "Bit-depth quantization for raw digital crunch", "Cuantización de bits para textura digital agresiva"), fmt_pct, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("fut"), &mut p.futility, 0.0, 1.0, 0.14, "Futil", tr_ctx(ui.ctx(), "Dynamic envelope-driven bitcrush collapse", "Colapso dinámico de bits guiado por envolvente"), fmt_pct, mt(5), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rot"), &mut p.bitrot, 0.0, 1.0, 0.12, "Rot", tr_ctx(ui.ctx(), "Random buffer skips & corrupted cassette dropouts", "Saltos aleatorios de buffer y fallas tipo cinta dañada"), fmt_pct, mt(6), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pit"), &mut p.pitch_st, -12.0, 12.0, 0.0, "Pitch", tr_ctx(ui.ctx(), "Shift pitch inside Databend in semitones", "Desplaza el tono dentro de Databend en semitonos"), fmt_st, mt(7), live_accent, palette, scale);
                            });
                            card_ui.add_space(28.0 * scale);
                        }
                        FxSlotParams::Furnace(p) => {
                            let lvl = telemetry.furnace_in_level.load(Ordering::Relaxed);
                            let is_ero = matches!(
                                p.mode,
                                FurnaceMode::ErosionSine | FurnaceMode::ErosionNoise
                            );
                            if draw_furnace_visual(
                                &mut card_ui,
                                id_base.with("fvis"),
                                p.mode,
                                &mut p.drive,
                                p.bias,
                                &mut p.erosion_freq,
                                lvl,
                                vis_mix,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 56.0 * scale),
                                scale,
                            ) {
                                slot_changed = true;
                            }
                            card_ui.add_space(10.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<FurnaceMode>(ui, id_base.with("fm"), &mut p.mode, 128.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Select saturation or Erosion (Sine / Noise) phase modulation", "Elige saturación o modulación de fase Erosion (Seno / Ruido)"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<FurnaceBand>(ui, id_base.with("fb"), &mut p.band, 82.0, tr_ctx(ui.ctx(), "BAND", "BANDA"), tr_ctx(ui.ctx(), "Target full signal, lows, mids, or highs", "Aplica a toda la señal, graves, medios o agudos"), live_accent, palette, scale);
                            });
                            card_ui.add_space(18.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("drv"), &mut p.drive, 0.0, 1.0, 0.10, "Drive", tr_ctx(ui.ctx(), "Saturation intensity or Erosion modulation depth", "Intensidad de saturación o profundidad de modulación Erosion"), fmt_pct, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(
                                    ui,
                                    dither_surface,
                                    id_base.with("bias"),
                                    &mut p.bias,
                                    -1.0,
                                    1.0,
                                    0.0,
                                    if is_ero { tr_ctx(ui.ctx(), "Width", "Ancho") } else { "Bias" },
                                    if is_ero {
                                        tr_ctx(ui.ctx(), "Stereo phase offset (Sine) or bandpass resonance Q (Noise)", "Desfase estéreo (Seno) o resonancia Q (Ruido)")
                                    } else {
                                        tr_ctx(ui.ctx(), "Asymmetric DC offset adding even-order tube harmonics", "Desplazamiento DC asimétrico para armónicos pares de tubo")
                                    },
                                    fmt_spct,
                                    mt(1),
                                    live_accent,
                                    palette,
                                    scale,
                                );
                                if is_ero {
                                    slot_changed |= ofv_float_knob_mod(
                                        ui,
                                        dither_surface,
                                        id_base.with("efrq"),
                                        &mut p.erosion_freq,
                                        200.0,
                                        18000.0,
                                        2800.0,
                                        "Freq",
                                        tr_ctx(ui.ctx(), "Center frequency of the Erosion sine or filtered noise carrier (200 Hz–18 kHz)", "Frecuencia central del portador Erosion seno o ruido filtrado (200 Hz–18 kHz)"),
                                        fmt_hz_short,
                                        mt(2),
                                        live_accent,
                                        palette,
                                        scale,
                                    );
                                } else {
                                    slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("ffbk"), &mut p.feedback, 0.0, 0.72, 0.0, "Fdbk", tr_ctx(ui.ctx(), "Resonant distortion feedback loop for aggressive growl", "Realimentación resonante para distorsión más agresiva"), fmt_pct, mt(2), live_accent, palette, scale);
                                }
                            });
                            card_ui.add_space(54.0 * scale);
                        }
                        FxSlotParams::Delay(p) => {
                            let dsec = telemetry.load_slot_delay_sec(idx);
                            draw_delay_visual(
                                &mut card_ui,
                                p,
                                dsec,
                                vis_mix,
                                act,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 54.0 * scale),
                                scale,
                            );
                            card_ui.add_space(6.0 * scale);
                            if ofv_delay_time_slider(
                                &mut card_ui,
                                id_base.with("dsl"),
                                &mut p.sync,
                                &mut p.hz_mode,
                                &mut p.rate_hz,
                                inner_w,
                                live_accent,
                                palette,
                                scale,
                            ) {
                                slot_changed = true;
                            }
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dfb"), &mut p.feedback, 0.0, 0.94, 0.48, "Fdbk", tr_ctx(ui.ctx(), "Amount of delayed signal fed back for more repeats", "Cantidad de señal realimentada para más repeticiones"), fmt_pct, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dpp"), &mut p.pingpong, 0.0, 1.0, 0.65, "Ping-Pong", tr_ctx(ui.ctx(), "Cross-feed echoes alternately between Left and Right", "Alterna los ecos entre izquierda y derecha"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("ddm"), &mut p.damp, 0.0, 1.0, 0.38, "Damp", tr_ctx(ui.ctx(), "Darken successive echoes with a warm low-pass filter", "Oscurece los ecos sucesivos con un filtro pasa-bajos"), fmt_pct, mt(2), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side_pad = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side_pad);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dww"), &mut p.wow, 0.0, 1.0, 0.25, "Wow", tr_ctx(ui.ctx(), "Analog tape pitch wobble applied to echoes", "Oscilación de tono analógica tipo cinta en los ecos"), fmt_pct, mt(3), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("ddk"), &mut p.duck, 0.0, 1.0, 0.20, "Duck", tr_ctx(ui.ctx(), "Automatically lower echoes while dry audio plays", "Atenúa los ecos automáticamente mientras suena el audio seco"), fmt_pct, mt(4), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                        }
                        FxSlotParams::GrainDelay(p) => {
                            let dsec = telemetry.load_slot_delay_sec(idx);
                            draw_grain_delay_visual(
                                &mut card_ui,
                                p,
                                dsec,
                                vis_mix,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 54.0 * scale),
                                scale,
                            );
                            card_ui.add_space(6.0 * scale);
                            if ofv_delay_time_slider(
                                &mut card_ui,
                                id_base.with("gdsl"),
                                &mut p.sync,
                                &mut p.hz_mode,
                                &mut p.rate_hz,
                                inner_w,
                                live_accent,
                                palette,
                                scale,
                            ) {
                                slot_changed = true;
                            }
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("gdz"), &mut p.size_ms, 15.0, 280.0, 90.0, tr_ctx(ui.ctx(), "Size", "Tamaño"), tr_ctx(ui.ctx(), "Duration of each delayed grain slice", "Duración de cada grano retardado"), fmt_ms, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("gdp"), &mut p.pitch, -24.0, 24.0, 12.0, "Pitch", tr_ctx(ui.ctx(), "Transpose delayed grains in semitones", "Transpone los granos retardados en semitonos"), fmt_st, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("gdf"), &mut p.feedback, 0.0, 0.86, 0.36, "Fdbk", tr_ctx(ui.ctx(), "Recycle pitched grains back into the delay buffer", "Recicla granos con tono dentro del buffer de delay"), fmt_pct, mt(2), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side_pad = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side_pad);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("gsc"), &mut p.scatter, 0.0, 1.0, 0.55, tr_ctx(ui.ctx(), "Scat", "Dispers."), tr_ctx(ui.ctx(), "Randomize grain timing scatter for lush diffusion", "Dispersión aleatoria de tiempo para difusión exuberante"), fmt_pct, mt(3), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("grv"), &mut p.reverse, 0.0, 1.0, 0.25, tr_ctx(ui.ctx(), "Rev", "Reversa"), tr_ctx(ui.ctx(), "Chance each delayed grain plays backwards", "Probabilidad de que cada grano suene al revés"), fmt_pct, mt(4), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                        }
                        FxSlotParams::Reverb(p) => {
                            draw_reverb_visual(
                                &mut card_ui,
                                p,
                                vis_mix,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 56.0 * scale),
                                scale,
                            );
                            card_ui.add_space(12.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rsz"), &mut p.size, 0.1, 1.0, 0.68, tr_ctx(ui.ctx(), "Size", "Tamaño"), tr_ctx(ui.ctx(), "Virtual room scale of the 8-line FDN reverb", "Tamaño de sala virtual del reverb FDN de 8 líneas"), fmt_pct, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rdc"), &mut p.decay, 0.1, 1.0, 0.62, tr_ctx(ui.ctx(), "Decay", "Cola"), tr_ctx(ui.ctx(), "Length of the reverberant tail", "Duración de la cola reverberante"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rdm"), &mut p.damp, 0.0, 1.0, 0.42, "Damp", tr_ctx(ui.ctx(), "High-frequency absorption inside the reverb tank", "Absorción de agudos dentro del tanque de reverb"), fmt_pct, mt(2), live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rsh"), &mut p.shimmer, 0.0, 1.0, 0.22, tr_ctx(ui.ctx(), "Shim", "Brillo"), tr_ctx(ui.ctx(), "Blend crystalline pitch-shifted shimmer into the tail", "Mezcla brillo agudo octavado dentro de la cola"), fmt_pct, mt(3), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rmd"), &mut p.modulation, 0.0, 1.0, 0.35, "Mod", tr_ctx(ui.ctx(), "Chorus-like delay-line modulation to avoid metallic ring", "Modulación suave tipo chorus para evitar ring metálico"), fmt_pct, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rpr"), &mut p.predelay_ms, 0.0, 120.0, 18.0, "Pre", tr_ctx(ui.ctx(), "Delay before reverb onset to preserve dry transient clarity", "Retardo previo al reverb para conservar transitorios secos"), fmt_ms, mt(5), live_accent, palette, scale);
                            });
                            card_ui.add_space(26.0 * scale);
                        }
                        FxSlotParams::ModSpace(p) => {
                            let mod_phase = telemetry.load_slot_mod_phase(idx);
                            draw_mod_space_visual(
                                &mut card_ui,
                                p,
                                mod_phase,
                                vis_mix,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 54.0 * scale),
                                scale,
                            );
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                ui.label(
                                    egui::RichText::new(tr_ctx(ui.ctx(), "MODE", "MODO"))
                                        .font(font_micro(scale))
                                        .color(palette.text_muted),
                                );
                                slot_changed |= ofv_raw_enum_combo::<ModMode>(ui, id_base.with("mm"), &mut p.mode, 152.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Choose Chorus, Ensemble, Flanger, Phaser, or Haas Wide", "Elige Chorus, Ensemble, Flanger, Phaser o Haas Wide"), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mr"), &mut p.rate, 0.05, 8.0, 0.75, tr_ctx(ui.ctx(), "Rate", "Veloc."), tr_ctx(ui.ctx(), "LFO modulation speed in Hz", "Velocidad de modulación LFO en Hz"), fmt_hz, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("md"), &mut p.depth, 0.0, 1.0, 0.52, tr_ctx(ui.ctx(), "Depth", "Prof."), tr_ctx(ui.ctx(), "Sweep range of the modulation effect", "Rango de barrido del efecto de modulación"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mf"), &mut p.feedback, 0.0, 0.85, 0.28, "Fdbk", tr_ctx(ui.ctx(), "Resonance feedback for jet flanging & deep phasing", "Realimentación resonante para flanger y phaser profundos"), fmt_pct, mt(2), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side_pad = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side_pad);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mt"), &mut p.tone, -1.0, 1.0, 0.08, tr_ctx(ui.ctx(), "Tone", "Tono"), tr_ctx(ui.ctx(), "Tilt EQ shaping the brightness of the modulated signal", "EQ tilt para moldear el brillo de la señal modulada"), fmt_spct, mt(3), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mw"), &mut p.width, 0.0, 2.0, 1.25, tr_ctx(ui.ctx(), "Width", "Anchura"), tr_ctx(ui.ctx(), "Mid/side stereo spread multiplier", "Multiplicador de apertura estéreo mid/side"), fmt_pct, mt(4), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                        }
                        FxSlotParams::Shaper(p) => {
                            let phase = telemetry.load_slot_mod_phase(idx);
                            if draw_shaper_unified_editor(
                                &mut card_ui,
                                id_base.with("sh_uni"),
                                p,
                                phase,
                                vis_mix,
                                live_accent,
                                palette,
                                inner_w,
                                scale,
                            ) {
                                slot_changed = true;
                            }
                            card_ui.add_space(8.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<ShaperRate>(ui, id_base.with("sr"), &mut p.rate, 76.0, tr_ctx(ui.ctx(), "RATE", "TIEMPO"), tr_ctx(ui.ctx(), "Tempo-synced loop length for curves & 16-step sequencer", "Duración del ciclo a tempo para curvas y secuenciador de 16 pasos"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<ShaperTarget>(ui, id_base.with("st"), &mut p.target, 128.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Secondary modulation mode (Vol, Half-Time, Filter, Pan, Width, etc.)", "Modo secundario de modulación (Vol, Half-Time, Filtro, Pan, etc.)"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<FurnaceBand>(ui, id_base.with("sb"), &mut p.band, 90.0, tr_ctx(ui.ctx(), "BAND", "BANDA"), tr_ctx(ui.ctx(), "Multiband target (Full, Highs, Mids, Lows)", "Banda objetivo (Full, Agudos, Medios, Graves)"), live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                            let kgap = ((inner_w - 5.0 * KNOB_SLOT_W * scale) / 4.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("std"), &mut p.time_depth, 0.0, 1.0, 0.85, tr_ctx(ui.ctx(), "Time", "Tiempo"), tr_ctx(ui.ctx(), "Amount of continuous time-warp curve", "Cantidad de modulación continua de tiempo"), fmt_pct, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("svd"), &mut p.vol_depth, 0.0, 1.0, 0.0, "Vol", tr_ctx(ui.ctx(), "Amount of simultaneous volume/gate curve", "Cantidad de curva simultánea de volumen/gate"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("ssm"), &mut p.smooth, 0.0, 1.0, 0.22, tr_ctx(ui.ctx(), "Smooth", "Suave"), tr_ctx(ui.ctx(), "Crossfade & curve smoothing across steps", "Suavizado y crossfade entre pasos"), fmt_pct, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("srtg"), &mut p.retrig_rate, 0.0, 1.0, 0.50, "Retrig", tr_ctx(ui.ctx(), "Stutter repeat rate, scratch speed & crush decimation", "Velocidad de stutter, scratch y reducción crush"), fmt_pct, mt(3), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("str"), &mut p.res_tone, 0.0, 1.0, 0.25, tr_ctx(ui.ctx(), "Tone", "Tono"), tr_ctx(ui.ctx(), "Filter resonance, tape curve & step crush grit", "Resonancia de filtro, curva tape y aspereza crush"), fmt_pct, mt(4), live_accent, palette, scale);
                            });
                            card_ui.add_space(12.0 * scale);
                        }
                        FxSlotParams::Resonator(p) => {
                            let midi_on = telemetry.midi_active_voices.load(Ordering::Relaxed) > 0;
                            draw_resonator_visual(&mut card_ui, p, vis_mix, midi_on, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale);
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<ResonatorMode>(ui, id_base.with("rm"), &mut p.mode, 132.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Comb Chord, Modal Bank, Disperser-only, or Hybrid Comb+Disperser", "Acorde Comb, Banco Modal, solo Dispersor o Híbrido Comb+Dispersor"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<ResonatorChord>(ui, id_base.with("rc"), &mut p.chord, 108.0, tr_ctx(ui.ctx(), "CHORD", "ACORDE"), tr_ctx(ui.ctx(), "Tuning intervals for the 4 resonant voices (overridden by live MIDI)", "Intervalos de las 4 voces resonantes (prioriza MIDI en vivo)"), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rnt"), &mut p.note, 24.0, 84.0, 48.0, tr_ctx(ui.ctx(), "Note", "Nota"), tr_ctx(ui.ctx(), "Root pitch note for chord resonator", "Nota raíz del acorde resonador"), fmt_note, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rdc"), &mut p.decay, 0.05, 0.96, 0.72, tr_ctx(ui.ctx(), "Decay", "Cola"), tr_ctx(ui.ctx(), "Resonator ring-out length / Q", "Duración de resonancia / Q"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rdm"), &mut p.damp, 0.0, 0.95, 0.32, "Damp", tr_ctx(ui.ctx(), "High-frequency damping inside comb feedback", "Amortiguación de agudos dentro del comb"), fmt_pct, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rsp"), &mut p.spread, 0.0, 1.0, 0.65, tr_ctx(ui.ctx(), "Spread", "Amplitud"), tr_ctx(ui.ctx(), "Stereo panning spread across resonator voices", "Apertura estéreo de las voces resonadoras"), fmt_pct, mt(3), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side = ((inner_w - 3.0 * KNOB_SLOT_W * scale - 2.0 * 14.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.spacing_mut().item_spacing.x = 14.0 * scale;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rdf"), &mut p.disp_freq, 40.0, 8000.0, 320.0, "D.Freq", tr_ctx(ui.ctx(), "Center frequency of the 32-stage all-pass phase disperser", "Frecuencia central del dispersor de fase de 32 etapas"), fmt_hz_int, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rda"), &mut p.disp_amt, 0.0, 1.0, 0.55, "Disp", tr_ctx(ui.ctx(), "Number of cascaded all-pass dispersion stages (0–32)", "Cantidad de etapas all-pass en cascada (0–32)"), fmt_pct, mt(5), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("rdp"), &mut p.disp_pinch, 0.0, 1.0, 0.45, "Pinch", tr_ctx(ui.ctx(), "All-pass Q sharpness concentrating group delay at D.Freq", "Estrechamiento Q que concentra el retardo de fase en D.Freq"), fmt_pct, mt(6), live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                        FxSlotParams::MorphFilter(p) => {
                            let fc_u = telemetry.load_slot_mod_phase(idx);
                            draw_morph_filter_visual(&mut card_ui, p, fc_u, vis_mix, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale);
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<MorphFilterType>(ui, id_base.with("mft"), &mut p.mode, 134.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Select LP-BP-HP, Notch, Vocal Formant, Comb, or Dual Peak", "Elige LP-BP-HP, Notch, Formante Vocal, Comb o Doble Pico"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<SyncDiv>(ui, id_base.with("mfl"), &mut p.lfo_rate, 94.0, "LFO", tr_ctx(ui.ctx(), "BPM-synced sine LFO rate modulating cutoff", "Velocidad LFO senoidal sincronizada al BPM"), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mfc"), &mut p.cutoff, 40.0, 18000.0, 1200.0, tr_ctx(ui.ctx(), "Cutoff", "Corte"), tr_ctx(ui.ctx(), "Base filter cutoff frequency in Hz", "Frecuencia base de corte del filtro en Hz"), fmt_hz_int, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mfm"), &mut p.morph, 0.0, 1.0, 0.35, "Morph", tr_ctx(ui.ctx(), "Continuously morph between filter shapes or vowel formants", "Transición continua entre formas de filtro o vocales"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mfr"), &mut p.resonance, 0.0, 0.93, 0.42, "Reso", tr_ctx(ui.ctx(), "Filter resonance peak intensity", "Intensidad del pico de resonancia"), fmt_pct, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mfd"), &mut p.drive, 0.0, 1.0, 0.22, "Drive", tr_ctx(ui.ctx(), "Warm pre-filter analog saturation", "Saturación analógica cálida previa al filtro"), fmt_pct, mt(3), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mfe"), &mut p.env_amt, -1.0, 1.0, 0.35, "Env", tr_ctx(ui.ctx(), "Envelope follower modulation depth (-/+)", "Profundidad de modulación por seguidor de envolvente (-/+)"), fmt_spct, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("mfld"), &mut p.lfo_depth, 0.0, 1.0, 0.25, "LFO", tr_ctx(ui.ctx(), "Synced LFO cutoff sweep depth", "Profundidad del barrido LFO sincronizado"), fmt_pct, mt(5), live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                        FxSlotParams::Vocoder(p) => {
                            if draw_vocoder_visual(&mut card_ui, id_base.with("voc_vis"), p, telemetry, vis_mix, live_accent, palette, egui::vec2(inner_w, 50.0 * scale), scale) {
                                slot_changed = true;
                            }
                            card_ui.add_space(3.0 * scale);
                            // Compact MOD / Swap / CAR bus selector row with live signal LEDs
                            let main_on = telemetry.main_in_active.load(Ordering::Relaxed);
                            let aux_mask = telemetry.aux_active_mask.load(Ordering::Relaxed);
                            let midi_on = telemetry.midi_active_voices.load(Ordering::Relaxed) > 0;
                            let mod_lit = match p.mod_src {
                                VocoderModSrc::Main => main_on,
                                VocoderModSrc::Aux1 => (aux_mask & 1) != 0,
                                VocoderModSrc::Aux2 => (aux_mask & 2) != 0,
                                VocoderModSrc::Aux3 => (aux_mask & 4) != 0,
                                VocoderModSrc::Aux4 => (aux_mask & 8) != 0,
                            };
                            let car_lit = match p.car_src {
                                VocoderCarSrc::Internal => p.ext_carrier && (midi_on || (aux_mask & 1) != 0),
                                VocoderCarSrc::Main => main_on,
                                VocoderCarSrc::Aux1 => (aux_mask & 1) != 0,
                                VocoderCarSrc::Aux2 => (aux_mask & 2) != 0,
                                VocoderCarSrc::Aux3 => (aux_mask & 4) != 0,
                                VocoderCarSrc::Aux4 => (aux_mask & 8) != 0,
                            };
                            card_ui.horizontal(|ui| {
                                ui.set_height(18.0 * scale);
                                ui.spacing_mut().item_spacing.x = 4.0 * scale;
                                let (mled_r, _) = ui.allocate_exact_size(egui::vec2(7.0 * scale, 14.0 * scale), Sense::hover());
                                let mod_lt = ui.ctx().animate_bool_with_time(id_base.with("vml"), mod_lit, anim_time(ui.ctx(), 0.12));
                                if mod_lt > 0.08 {
                                    paint_square_radial_dither(ui.painter(), mled_r.center(), 5.5 * scale, accent_color([92.0, 224.0, 146.0], (mod_lt * 130.0) as u8), scale);
                                }
                                ui.painter().circle_filled(mled_r.center(), 2.6 * scale, lerp_color(palette.border_strong, Color32::from_rgb(92, 224, 146), mod_lt));
                                ui.label(egui::RichText::new("MOD").font(font_micro(scale * 0.80)).color(palette.text_muted));
                                slot_changed |= ofv_raw_enum_combo::<VocoderModSrc>(ui, id_base.with("vms"), &mut p.mod_src, 68.0, "MOD", tr_ctx(ui.ctx(), "Choose Modulator input bus (voice/drums that sculpt the sound)", "Elige el bus Modulador (voz/batería que moldea el sonido)"), live_accent, palette, scale);

                                // Swap MOD <-> CAR button
                                let (sw_r, sw_resp) = ui.allocate_exact_size(egui::vec2(22.0 * scale, 16.0 * scale), Sense::click());
                                if sw_resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    set_hover_hint(
                                        ui.ctx(),
                                        tr_ctx(ui.ctx(), "SWAP MOD / CAR", "INTERCAMBIAR MOD / CAR"),
                                        tr_ctx(ui.ctx(), "Swap which connected input modulates and which gets modulated", "Intercambia qué entrada modula y cuál es modulada"),
                                    );
                                }
                                let sw_h = ui.ctx().animate_bool_with_time(id_base.with("vsw_h"), sw_resp.hovered(), anim_time(ui.ctx(), 0.12));
                                let sw_p = ui.ctx().animate_bool_with_time(id_base.with("vsw_p"), sw_resp.is_pointer_button_down_on(), anim_time(ui.ctx(), 0.06));
                                ui.painter().rect_filled(sw_r.translate(egui::vec2(0.0, sw_p * 0.8 * scale)), 2.0 * scale, lerp_color(palette.well_fill, accent_color(live_accent, 210), sw_h));
                                let sw_fg = lerp_color(palette.text_secondary, Color32::WHITE, sw_h);
                                let sc = sw_r.center();
                                let sw_p = ui.painter();
                                let st = egui::Stroke::new(1.25 * scale, sw_fg);
                                // Upper arrow pointing right (->)
                                let y1 = sc.y - 2.6 * scale;
                                sw_p.line_segment([egui::pos2(sc.x - 5.2 * scale, y1), egui::pos2(sc.x + 3.4 * scale, y1)], st);
                                sw_p.add(egui::Shape::convex_polygon(
                                    vec![
                                        egui::pos2(sc.x + 5.6 * scale, y1),
                                        egui::pos2(sc.x + 2.4 * scale, y1 - 2.2 * scale),
                                        egui::pos2(sc.x + 2.4 * scale, y1 + 2.2 * scale),
                                    ],
                                    sw_fg,
                                    egui::Stroke::NONE,
                                ));
                                // Lower arrow pointing left (<-)
                                let y2 = sc.y + 2.6 * scale;
                                sw_p.line_segment([egui::pos2(sc.x + 5.2 * scale, y2), egui::pos2(sc.x - 3.4 * scale, y2)], st);
                                sw_p.add(egui::Shape::convex_polygon(
                                    vec![
                                        egui::pos2(sc.x - 5.6 * scale, y2),
                                        egui::pos2(sc.x - 2.4 * scale, y2 - 2.2 * scale),
                                        egui::pos2(sc.x - 2.4 * scale, y2 + 2.2 * scale),
                                    ],
                                    sw_fg,
                                    egui::Stroke::NONE,
                                ));
                                if sw_resp.clicked() {
                                    let prev_mod = p.mod_src;
                                    let prev_car = p.car_src;
                                    match prev_car {
                                        VocoderCarSrc::Internal => {
                                            p.mod_src = VocoderModSrc::Aux1;
                                            p.car_src = match prev_mod {
                                                VocoderModSrc::Main => VocoderCarSrc::Main,
                                                VocoderModSrc::Aux1 => VocoderCarSrc::Aux1,
                                                VocoderModSrc::Aux2 => VocoderCarSrc::Aux2,
                                                VocoderModSrc::Aux3 => VocoderCarSrc::Aux3,
                                                VocoderModSrc::Aux4 => VocoderCarSrc::Aux4,
                                            };
                                        }
                                        VocoderCarSrc::Main | VocoderCarSrc::Aux1 | VocoderCarSrc::Aux2 | VocoderCarSrc::Aux3 | VocoderCarSrc::Aux4 => {
                                            p.mod_src = match prev_car {
                                                VocoderCarSrc::Main => VocoderModSrc::Main,
                                                VocoderCarSrc::Aux1 => VocoderModSrc::Aux1,
                                                VocoderCarSrc::Aux2 => VocoderModSrc::Aux2,
                                                VocoderCarSrc::Aux3 => VocoderModSrc::Aux3,
                                                VocoderCarSrc::Aux4 => VocoderModSrc::Aux4,
                                                VocoderCarSrc::Internal => VocoderModSrc::Main,
                                            };
                                            p.car_src = match prev_mod {
                                                VocoderModSrc::Main => VocoderCarSrc::Main,
                                                VocoderModSrc::Aux1 => VocoderCarSrc::Aux1,
                                                VocoderModSrc::Aux2 => VocoderCarSrc::Aux2,
                                                VocoderModSrc::Aux3 => VocoderCarSrc::Aux3,
                                                VocoderModSrc::Aux4 => VocoderCarSrc::Aux4,
                                            };
                                        }
                                    }
                                    slot_changed = true;
                                }

                                let (cled_r, _) = ui.allocate_exact_size(egui::vec2(7.0 * scale, 14.0 * scale), Sense::hover());
                                let car_lt = ui.ctx().animate_bool_with_time(id_base.with("vcl"), car_lit, anim_time(ui.ctx(), 0.12));
                                if car_lt > 0.08 {
                                    paint_square_radial_dither(ui.painter(), cled_r.center(), 5.5 * scale, accent_color(live_accent, (car_lt * 135.0) as u8), scale);
                                }
                                ui.painter().circle_filled(cled_r.center(), 2.6 * scale, lerp_color(palette.border_strong, accent_color(live_accent, 255), car_lt));
                                ui.label(egui::RichText::new("CAR").font(font_micro(scale * 0.80)).color(palette.text_muted));
                                slot_changed |= ofv_raw_enum_combo::<VocoderCarSrc>(ui, id_base.with("vcs"), &mut p.car_src, 78.0, "CAR", tr_ctx(ui.ctx(), "Choose Carrier synth/audio bus that gets sculpted by MOD", "Elige el synth/bus Portador que será moldeado por MOD"), live_accent, palette, scale);
                            });
                            card_ui.add_space(3.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<VocoderCarrier>(ui, id_base.with("vc"), &mut p.carrier, 124.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Spectral (colorizer), Whisper (noise), or Self-Robot — pair with CAR or MIDI in ANY mode", "Spectral (colorizador), Whisper (aire) o Self-Robot — combínalo con CAR o MIDI en CUALQUIER modo"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<VocoderOrder>(ui, id_base.with("vo"), &mut p.order, 82.0, tr_ctx(ui.ctx(), "ORDER", "ORDEN"), tr_ctx(ui.ctx(), "Filterbank slope steepness (1x Soft, 2x Crisp, 3x Sharp)", "Pendiente del banco de filtros (1x Suave, 2x Nítido, 3x Filoso)"), live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<VocoderDist>(ui, id_base.with("vd"), &mut p.dist, 64.0, tr_ctx(ui.ctx(), "DIST", "DIST"), tr_ctx(ui.ctx(), "Frequency band distribution (Log, Vocal/Mel, or Linear metallic)", "Distribución de bandas (Log, Vocal/Mel o Lineal metálico)"), live_accent, palette, scale);
                            });
                            card_ui.add_space(4.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vb"), &mut p.bands, 8.0, 40.0, 24.0, tr_ctx(ui.ctx(), "Bands", "Bandas"), tr_ctx(ui.ctx(), "Active parallel analysis/synthesis bands (8–40)", "Bandas paralelas activas de análisis y síntesis (8–40)"), fmt_int, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vbw"), &mut p.bandwidth, 0.15, 1.0, 0.55, tr_ctx(ui.ctx(), "Width", "Anchura"), tr_ctx(ui.ctx(), "Band filter width / resonance sharpness", "Ancho de filtro y resonancia por banda"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vf"), &mut p.formant, -12.0, 12.0, 2.5, tr_ctx(ui.ctx(), "Formant", "Formante"), tr_ctx(ui.ctx(), "Shift synthesis band frequencies up/down in semitones", "Desplaza frecuencias de síntesis en semitonos"), fmt_st, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vh"), &mut p.hold, 0.0, 1.0, 0.12, "Hold", tr_ctx(ui.ctx(), "Keep each frequency band open after peaks before releasing", "Sostiene cada banda tras un pico antes de caer"), fmt_pct, mt(3), live_accent, palette, scale);
                            });
                            card_ui.add_space(3.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vrl"), &mut p.release, 0.0, 1.0, 0.24, "Rel", tr_ctx(ui.ctx(), "Envelope follower release time per band", "Tiempo de caída del seguidor de envolvente por banda"), fmt_pct, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vuv"), &mut p.unvoiced, 0.0, 1.0, 0.35, tr_ctx(ui.ctx(), "Unv", "Sibil."), tr_ctx(ui.ctx(), "High-frequency unvoiced sibilance pass-through", "Paso de sibilancia aguda (consonantes sin tono)"), fmt_pct, mt(5), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vun"), &mut p.unison, 0.0, 1.0, 0.55, "Unison", tr_ctx(ui.ctx(), "Stereo carrier unison shimmer & harmonic sheen", "Unísono estéreo y brillo armónico del portador"), fmt_pct, mt(6), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("vst"), &mut p.stereo_width, 0.0, 1.0, 0.85, "Stereo", tr_ctx(ui.ctx(), "Alternating L/R panning spread across frequency bands", "Panorama alternado L/R entre bandas de frecuencia"), fmt_pct, mt(7), live_accent, palette, scale);
                            });
                            card_ui.add_space(2.0 * scale);
                        }
                        FxSlotParams::Dynamics(p) => {
                            let (dyn_ch, dyn_gain_ch) = draw_dynamics_visual(
                                &mut card_ui,
                                id_base.with("dyn_v"),
                                p,
                                telemetry,
                                vis_mix,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 58.0 * scale),
                                scale,
                            );
                            if dyn_ch {
                                slot_changed = true;
                            }
                            if dyn_gain_ch {
                                host_changed = true;
                            }
                            card_ui.add_space(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                ui.label(egui::RichText::new(tr_ctx(ui.ctx(), "MODE", "MODO")).font(font_micro(scale)).color(palette.text_muted));
                                slot_changed |= ofv_raw_enum_combo::<DynamicsMode>(ui, id_base.with("dym"), &mut p.mode, 168.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Over-Top (dual up/down), Opto (smooth optical), Glue bus, Clean 3B, or Transient", "Over-Top (arriba/abajo), Opto (óptico suave), Glue, Clean 3B o Transitorios"), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dyd"), &mut p.depth, 0.0, 1.0, 0.80, tr_ctx(ui.ctx(), "Depth", "Prof."), tr_ctx(ui.ctx(), "Global blend of 3-band dynamics engine", "Mezcla global del motor de dinámica de 3 bandas"), fmt_pct, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dyt"), &mut p.time, 0.0, 1.0, 0.35, tr_ctx(ui.ctx(), "Time", "Tiempo"), tr_ctx(ui.ctx(), "Global attack/release ballistics scaling", "Escala global de ataque y liberación"), fmt_pct, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dyu"), &mut p.upward, 0.0, 1.0, 0.72, tr_ctx(ui.ctx(), "Upward", "Subida"), tr_ctx(ui.ctx(), "Gated upward lift bringing quiet micro-detail forward", "Elevación ascendente con puerta para destacar micro-detalles"), fmt_pct, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dydn"), &mut p.downward, 0.0, 1.0, 0.78, tr_ctx(ui.ctx(), "Down", "Bajada"), tr_ctx(ui.ctx(), "Downward peak control above band threshold", "Control descendente de picos sobre el umbral"), fmt_pct, mt(3), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dylg"), &mut p.low_gain, -12.0, 12.0, 2.0, tr_ctx(ui.ctx(), "Low", "Graves"), tr_ctx(ui.ctx(), "Low band (< 88.3 Hz) makeup gain in dB", "Ganancia de banda grave (< 88.3 Hz) en dB"), fmt_db, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dymg"), &mut p.mid_gain, -12.0, 12.0, 1.5, tr_ctx(ui.ctx(), "Mid", "Medios"), tr_ctx(ui.ctx(), "Mid band (88.3–2.5 kHz) makeup gain in dB", "Ganancia de banda media (88.3–2.5 kHz) en dB"), fmt_db, mt(5), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dyhg"), &mut p.high_gain, -12.0, 12.0, 2.5, tr_ctx(ui.ctx(), "High", "Agudos"), tr_ctx(ui.ctx(), "High band (> 2.5 kHz) air makeup gain in dB", "Ganancia de banda aguda (> 2.5 kHz) en dB"), fmt_db, mt(6), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("dypn"), &mut p.punch, -1.0, 1.0, 0.0, "Punch", tr_ctx(ui.ctx(), "Per-band transient attack boost (+) or softening (-)", "Realce (+) o suavizado (-) de transitorios por banda"), fmt_spct, mt(7), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                        }
                        FxSlotParams::PitchFreq(p) => {
                            let midi_on = telemetry.midi_active_voices.load(Ordering::Relaxed) > 0;
                            if draw_pitch_freq_visual(&mut card_ui, id_base.with("pf_vis"), p, midi_on, vis_mix, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale) {
                                slot_changed = true;
                            }
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                ui.label(egui::RichText::new(tr_ctx(ui.ctx(), "MODE", "MODO")).font(font_micro(scale)).color(palette.text_muted));
                                slot_changed |= ofv_raw_enum_combo::<PitchFreqMode>(ui, id_base.with("pfm"), &mut p.mode, 178.0, tr_ctx(ui.ctx(), "MODE", "MODO"), tr_ctx(ui.ctx(), "Transpose, Hard Tune, Robot (MIDI), Freq Shift (SSB), Ring Mod, or Hybrid", "Transpose, Hard Tune, Robot (MIDI), Freq Shift (SSB), Ring Mod o Híbrido"), live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pfp"), &mut p.pitch_st, -12.0, 12.0, 0.0, "Pitch", tr_ctx(ui.ctx(), "Pitch transposition in semitones (±12 st)", "Transposición de tono en semitonos (±12 st)"), fmt_st, mt(0), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pff"), &mut p.formant_st, -12.0, 12.0, -3.5, tr_ctx(ui.ctx(), "Formant", "Formante"), tr_ctx(ui.ctx(), "Independent vocal tract formant shift (bypassed when LINK is on)", "Desplazamiento independiente del formante vocal (ignorado con LINK)"), fmt_st, mt(1), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pfhz"), &mut p.freq_hz, -500.0, 500.0, 14.0, "Freq Hz", tr_ctx(ui.ctx(), "Linear Hilbert SSB shift or Ring Mod carrier frequency in Hz", "Desplazamiento lineal Hilbert SSB o portador Ring Mod en Hz"), fmt_hz_int, mt(2), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pfr"), &mut p.ring_amt, 0.0, 1.0, 0.0, "Ring", tr_ctx(ui.ctx(), "Ring modulation blend (tracks MIDI note when held)", "Mezcla de modulación en anillo (sigue notas MIDI)"), fmt_pct, mt(3), live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pfdr"), &mut p.drive, 0.0, 1.0, 0.28, "Drive", tr_ctx(ui.ctx(), "Warm asymmetric analog tube saturation", "Saturación analógica cálida asimétrica"), fmt_pct, mt(4), live_accent, palette, scale);
                                slot_changed |= ofv_float_knob_mod(ui, dither_surface, id_base.with("pfst"), &mut p.stereo_shift, 0.0, 1.0, 0.55, "Stereo", tr_ctx(ui.ctx(), "Opposite-direction barberpole offset for L/R channels", "Desfase estéreo opuesto entre canales L/R"), fmt_pct, mt(5), live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                    }

                    // 4. INTERACTIVE 5-BAND PARAMETRIC EQ (HPF, 3 Peaks, LPF; Scroll = Q)
                    // IMPORTANT: EQ changes MUST NOT trigger `sync_rack_to_host_params`!
                    let (eq_ch, eq_wh) = ofv_fx_eq5_editor(
                        &mut card_ui,
                        id_base.with("eq5"),
                        &mut slot.eq,
                        sr,
                        live_accent,
                        palette,
                        inner_w,
                        scale,
                    );
                    any_eq_wheel |= eq_wh;

                    if slot_changed {
                        host_changed = true;
                    }
                    if slot_changed || eq_ch {
                        updated_slots.push(slot.clone());
                        dirty_persist = true;
                    }
                    if host_changed {
                        dirty_host_mirror = true;
                    }
                }

                for cc in closing_cards.iter().filter(|c| c.insert_idx >= num_slots) {
                    paint_closing_card(
                        ui,
                        dither_surface,
                        cc,
                        now,
                        card_h,
                        feather_cell,
                        palette,
                        scale,
                    );
                }

                // ===== TRAILING `+ ADD FX` SLIM TRIGGER (opens floating clamped popover) =====
                let add_w = 88.0 * scale;
                let (add_rect, add_resp) =
                    ui.allocate_exact_size(egui::vec2(add_w, card_h), Sense::click());
                add_btn_screen_rect = Some(add_rect);
                if add_resp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    set_hover_hint(
                        ui.ctx(),
                        tr_ctx(ui.ctx(), "ADD FX", "AÑADIR FX"),
                        tr_ctx(
                            ui.ctx(),
                            "Open the effect picker to append a card to the serial chain",
                            "Abre el selector de efectos para añadir una tarjeta a la cadena",
                        ),
                    );
                }
                let ah = ui.ctx().animate_bool_with_time(
                    egui::Id::new("fx_add_hover"),
                    add_resp.hovered() || picker_open,
                    anim_time(ui.ctx(), 0.12),
                );
                let add_fill = lerp_color(palette.surface_fill, palette.bg_elevated, ah * 0.65);
                let p = ui.painter_at(add_rect);
                dither_surface.paint_surface(ui.ctx(), &p, add_rect, add_fill, feather_cell);

                let plus_col = lerp_color(
                    palette.text_secondary,
                    accent_color(fallback_accent, 255),
                    ah,
                );
                let c = add_rect.center();
                if ah > 0.03 {
                    paint_square_radial_dither(
                        &p,
                        egui::pos2(c.x, c.y - 10.0 * scale),
                        28.0 * scale,
                        accent_color(fallback_accent, (ah * 85.0) as u8),
                        scale,
                    );
                }
                let arm = 10.0 * scale;
                let stroke = egui::Stroke::new(2.2 * scale, plus_col);
                p.line_segment(
                    [
                        egui::pos2(c.x - arm, c.y - 10.0 * scale),
                        egui::pos2(c.x + arm, c.y - 10.0 * scale),
                    ],
                    stroke,
                );
                p.line_segment(
                    [
                        egui::pos2(c.x, c.y - 10.0 * scale - arm),
                        egui::pos2(c.x, c.y - 10.0 * scale + arm),
                    ],
                    stroke,
                );
                let lbl_col = lerp_color(palette.text_muted, palette.text_primary, ah);
                p.text(
                    egui::pos2(c.x, c.y + 18.0 * scale),
                    egui::Align2::CENTER_CENTER,
                    tr_ctx(ui.ctx(), "ADD FX", "AÑADIR FX"),
                    font_control(scale),
                    lbl_col,
                );
                if add_resp.clicked() {
                    picker_open = !picker_open;
                    ui.data_mut(|d| d.insert_temp(picker_open_key, picker_open));
                }
            });

            // Only pan rack horizontally on mouse wheel when user is NOT adjusting an EQ band's Q!
            if !any_eq_wheel && wheel_y_raw.abs() > 0.5 && ui.rect_contains_pointer(ui.max_rect()) {
                ui.scroll_with_delta(egui::vec2(wheel_y_raw * 1.35, 0.0));
            }
        });

    if let Some(drag_id) = dragging_slot_id {
        let from_opt = slots.iter().position(|s| s.id == drag_id);
        let pointer_pos = ui.input(|i| i.pointer.latest_pos());
        let pointer_down = ui.input(|i| i.pointer.primary_down());
        if let (Some(from), Some(pos)) = (from_opt, pointer_pos) {
            let mut insert_pos = card_rects.len();
            let mut line_x = card_rects
                .last()
                .map(|r| r.max.x + 7.0 * scale)
                .unwrap_or(scroll_out.inner_rect.min.x);
            for (i, r) in card_rects.iter().enumerate() {
                if pos.x < r.center().x {
                    insert_pos = i;
                    line_x = r.min.x - 7.0 * scale;
                    break;
                }
            }
            let anim_line_x = ui.ctx().animate_value_with_time(
                egui::Id::new("fx_drop_x"),
                line_x,
                anim_time(ui.ctx(), 0.07),
            );
            let painter = ui.painter();
            let bar_y0 = scroll_out.inner_rect.min.y + 8.0 * scale;
            let bar_y1 = scroll_out.inner_rect.max.y - 8.0 * scale;
            let bar_col = accent_color(fallback_accent, 255);
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(anim_line_x - 1.5 * scale, bar_y0),
                    egui::pos2(anim_line_x + 1.5 * scale, bar_y1),
                ),
                scale,
                bar_col,
            );
            let cap = (5.0 * scale).round().max(4.0);
            painter.rect_filled(
                Rect::from_center_size(egui::pos2(anim_line_x, bar_y0), egui::vec2(cap, cap)),
                0.0,
                bar_col,
            );
            painter.rect_filled(
                Rect::from_center_size(egui::pos2(anim_line_x, bar_y1), egui::vec2(cap, cap)),
                0.0,
                bar_col,
            );

            let ghost_w = card_rects.get(from).map(|r| r.width()).unwrap_or(248.0 * scale);
            let gx = pos.x.clamp(
                scroll_out.inner_rect.min.x + ghost_w * 0.25,
                scroll_out.inner_rect.max.x - ghost_w * 0.25,
            );
            let ghost_rect = Rect::from_min_max(
                egui::pos2(gx - ghost_w * 0.5, bar_y0 + 4.0 * scale),
                egui::pos2(gx + ghost_w * 0.5, bar_y1 - 4.0 * scale),
            );
            dither_surface.paint_surface(
                ui.ctx(),
                painter,
                ghost_rect,
                accent_color(fallback_accent, 34),
                (1.5 * scale).round().max(1.0),
            );

            if !pointer_down {
                if let Some(to) = compute_reorder_target(from, insert_pos, slots.len()) {
                    pending_move = Some((from, to));
                }
                ui.data_mut(|d| d.remove::<u64>(drag_id_key));
            }
        } else if !pointer_down || from_opt.is_none() {
            ui.data_mut(|d| d.remove::<u64>(drag_id_key));
        }
    }

    // ===== FLOATING CLAMPED `+ ADD FX` POPOVER (never clipped off-screen!) =====
    if picker_open {
        let pop_w = 276.0 * scale;
        let pop_h = 248.0 * scale;
        let bounds = full_rect.shrink(14.0 * scale);
        let anchor = add_btn_screen_rect.unwrap_or_else(|| {
            Rect::from_center_size(bounds.center(), egui::vec2(88.0 * scale, 120.0 * scale))
        });
        let pref_x = if anchor.max.x + pop_w + 8.0 * scale <= bounds.max.x {
            anchor.max.x + 8.0 * scale
        } else {
            anchor.min.x - pop_w - 8.0 * scale
        };
        let px = pref_x.clamp(bounds.min.x, (bounds.max.x - pop_w).max(bounds.min.x));
        let py = (anchor.center().y - pop_h * 0.5)
            .clamp(bounds.min.y, (bounds.max.y - pop_h).max(bounds.min.y));
        let pop_pos = egui::pos2(px, py);

        let area_resp = egui::Area::new(egui::Id::new("ofv_add_fx_popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(pop_pos)
            .show(ui.ctx(), |ui| {
                let (pop_rect, _) = ui.allocate_exact_size(egui::vec2(pop_w, pop_h), Sense::click());
                let pop_p = ui.painter_at(pop_rect.expand(16.0 * scale));
                dither_surface.paint_surface(
                    ui.ctx(),
                    &pop_p,
                    pop_rect,
                    palette.bg_elevated,
                    feather_cell,
                );
                pop_p.rect_stroke(
                    pop_rect,
                    4.0 * scale,
                    egui::Stroke::new(scale.max(1.0), palette.border_strong),
                    egui::StrokeKind::Inside,
                );
                let mut pk_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(pop_rect.shrink2(egui::vec2(14.0 * scale, 12.0 * scale)))
                        .layout(egui::Layout::top_down(egui::Align::LEFT)),
                );
                pk_ui.spacing_mut().item_spacing.y = 6.0 * scale;
                pk_ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(tr_ctx(ui.ctx(), "ADD EFFECT", "AÑADIR EFECTO"))
                            .font(font_section(scale))
                            .color(palette.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (xr, xresp) = ui.allocate_exact_size(
                            egui::vec2(18.0 * scale, 18.0 * scale),
                            Sense::click(),
                        );
                        let pxh = ui.ctx().animate_bool_with_time(
                            egui::Id::new("fx_pk_xh"),
                            xresp.hovered(),
                            anim_time(ui.ctx(), 0.12),
                        );
                        if pxh > 0.02 {
                            ui.painter().rect_filled(
                                xr.shrink(1.0 * scale),
                                2.0 * scale,
                                Color32::from_rgba_unmultiplied(228, 86, 86, (pxh * 180.0) as u8),
                            );
                        }
                        ui.painter().text(
                            xr.center(),
                            egui::Align2::CENTER_CENTER,
                            "x",
                            font_control(scale),
                            lerp_color(palette.text_secondary, Color32::WHITE, pxh),
                        );
                        if xresp.clicked() {
                            picker_open = false;
                            ui.data_mut(|d| d.insert_temp(picker_open_key, false));
                        }
                    });
                });
                let inner_pk_w = (pop_rect.width() - 28.0 * scale).max(120.0 * scale);
                let col_w = ((inner_pk_w - 6.0 * scale) * 0.5).max(52.0 * scale);
                let es = crate::ui::i18n::ui_lang(ui.ctx()) == crate::ui::i18n::UiLang::Es;
                for row in FxKind::ALL.chunks(2) {
                    pk_ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0 * scale;
                        for &kind in row {
                            let ka = accent_for_theme(kind.accent_rgb(), palette.is_dark);
                            let resp = ui.allocate_ui(egui::vec2(col_w, 29.0 * scale), |ui| {
                                ofv_pill_button(
                                    ui,
                                    dither_surface,
                                    kind.display_name(),
                                    false,
                                    ka,
                                    palette,
                                    27.0,
                                    scale,
                                    false,
                                )
                            });
                            if resp.inner.hovered() {
                                set_hover_hint(ui.ctx(), kind.display_name(), kind.description(es));
                            }
                            if resp.inner.clicked() {
                                pending_add = Some(kind);
                                picker_open = false;
                                ui.data_mut(|d| d.insert_temp(picker_open_key, false));
                            }
                        }
                    });
                }
            });

        let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
        let click_outside = ui.input(|i| {
            i.pointer.primary_clicked()
                && i.pointer
                    .interact_pos()
                    .map(|p| !area_resp.response.rect.contains(p) && !anchor.contains(p))
                    .unwrap_or(false)
        });
        if esc || click_outside {
            ui.data_mut(|d| d.insert_temp(picker_open_key, false));
        }
    }

    for s in updated_slots {
        rack_bridge.update_slot(&s);
    }
    if let Some(cp) = pending_copy {
        ui.data_mut(|d| d.insert_temp(clip_key, cp));
    }
    if let Some(dup_id) = pending_dup {
        rack_bridge.duplicate_slot(dup_id);
        dirty_persist = true;
        dirty_host_mirror = true;
    }
    if let Some(after_id) = pending_paste_after {
        if let Some(ref tpl) = clipboard_slot {
            rack_bridge.paste_slot_after(after_id, tpl);
            dirty_persist = true;
            dirty_host_mirror = true;
        }
    }
    if let Some((from, to)) = pending_move {
        rack_bridge.move_slot(from, to);
        dirty_persist = true;
        dirty_host_mirror = true;
    }
    if let Some((id, rm_idx, kind, live_accent, start_w)) = pending_remove {
        rack_bridge.remove_slot(id);
        last_pulse_seqs.remove(&id);
        if !is_reduce_motion(ui.ctx()) {
            for cc in &mut closing_cards {
                if cc.insert_idx > rm_idx {
                    cc.insert_idx -= 1;
                }
            }
            closing_cards.push(ClosingCard {
                kind,
                insert_idx: rm_idx,
                accent_rgb: live_accent,
                start_w,
                start_time: now,
                duration: 0.22,
            });
            ui.ctx().request_repaint();
        }
        dirty_persist = true;
        dirty_host_mirror = true;
    }
    let has_closing = !closing_cards.is_empty();
    ui.data_mut(|d| {
        d.insert_temp(closing_key, closing_cards);
        d.insert_temp(has_closing_key, has_closing);
    });
    if let Some(kind) = pending_add {
        rack_bridge.add_slot(kind, true);
        dirty_persist = true;
        dirty_host_mirror = true;
    }
    if dirty_host_mirror {
        sync_rack_to_host_params(rack_bridge, params, setter);
    }
    if dirty_persist {
        if let Ok(mut j) = params.fx_rack_json.lock() {
            *j = rack_bridge.serialize_json();
        }
    }

    RackFrameReport {
        halos,
        trigger_pulses,
        cards_rect: scroll_out.inner_rect,
    }
}
