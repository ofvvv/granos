use crate::dsp::rack::{FxKind, FxSlotConfig, FxSlotParams, RackBridge};
use crate::fx_presets::fx_factory_presets;
use crate::params::{
    DynamicsMode, FurnaceBand, FurnaceMode, ModMode, MorphFilterType, PitchFreqMode,
    ResonatorChord, ResonatorMode, ShaperRate, ShaperTarget, SyncDiv, VocoderCarrier,
    VocoderDist, VocoderOrder,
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
    ofv_float_knob, ofv_pill_button, ofv_raw_enum_combo, ofv_spectral_paint_canvas,
};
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
    pub want_expanded: bool,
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
        *mix = 0.50;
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
            .unwrap_or_else(|| "Presets...".to_string())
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
                        .hint_text("Preset name...")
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
                    set_hover_hint(ui.ctx(), "FX PRESETS", "Load factory or saved user presets for this effect");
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
            p.mode as u8 as f32 / 11.0,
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
    fx_rack_json: &std::sync::Mutex<String>,
    telemetry: &UiTelemetry,
    dither_surface: &mut DitherSurfacePainter,
    last_pulse_seqs: &mut HashMap<u64, u32>,
    rack_height: f32,
    fallback_accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> RackFrameReport {
    rack_bridge.drain_garbage();

    let mut slots = rack_bridge.snapshot_ui_slots();
    let drag_id_key = egui::Id::new("ofv_fx_drag_slot_id");
    let picker_open_key = egui::Id::new("ofv_fx_picker_open");
    let closing_key = egui::Id::new("ofv_fx_closing_cards");
    let has_closing_key = egui::Id::new("ofv_fx_has_closing");
    let now = ui.input(|i| i.time);

    let mut closing_cards: Vec<ClosingCard> =
        ui.data(|d| d.get_temp(closing_key).unwrap_or_default());
    closing_cards.retain(|cc| ((now - cc.start_time) as f32) < cc.duration);
    if !closing_cards.is_empty() {
        ui.ctx().request_repaint();
    }

    let mut dragging_slot_id: Option<u64> = ui.data(|d| d.get_temp::<u64>(drag_id_key));
    let mut picker_open: bool = ui.data(|d| d.get_temp(picker_open_key).unwrap_or(false));
    let want_expanded = !slots.is_empty() || picker_open || !closing_cards.is_empty();

    let mut dirty_persist = false;
    let mut pending_remove: Option<(u64, usize, FxKind, [f32; 3], f32)> = None;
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
                "Click + to add effects (window expands automatically)",
                "Pulsa + para añadir efectos (la ventana se agranda sola)",
            )
        } else {
            tr_ctx(
                ui.ctx(),
                "Drag 4-dot grip to reorder · Mix controls dry/wet & halo · EQ scroll = Q",
                "Arrastra los 4 cuadritos para reordenar · Mix controla wet y halo · EQ rueda = Q",
            )
        };
        ui.label(
            egui::RichText::new(hint)
                .font(font_micro(scale))
                .color(palette.text_muted),
        );
    });
    ui.add_space(6.0 * scale);

    let feather_cell = 1.25 * scale;
    let scroll_h = (rack_height - 24.0 * scale).max(72.0 * scale);

    // Compact horizontal "+ ADD FX" strip when rack is empty and picker is closed
    if slots.is_empty() && !picker_open && closing_cards.is_empty() {
        ui.data_mut(|d| {
            d.insert_temp(closing_key, Vec::<ClosingCard>::new());
            d.insert_temp(has_closing_key, false);
        });
        let strip_h = (scroll_h - 6.0 * scale).clamp(64.0 * scale, 82.0 * scale);
        let strip_w = ui.available_width().max(240.0 * scale);
        let (add_rect, add_resp) =
            ui.allocate_exact_size(egui::vec2(strip_w, strip_h), Sense::click());
        if add_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            set_hover_hint(
                ui.ctx(),
                "ADD FX",
                tr_ctx(
                    ui.ctx(),
                    "Add your first effect card to the serial FX chain",
                    "Añade tu primer efecto a la cadena serial",
                ),
            );
        }
        let ah = ui.ctx().animate_bool_with_time(
            egui::Id::new("fx_empty_add_h"),
            add_resp.hovered(),
            anim_time(ui.ctx(), 0.14),
        );
        let fill = lerp_color(palette.surface_fill, palette.bg_elevated, ah * 0.65);
        let p = ui.painter_at(add_rect);
        dither_surface.paint_surface(ui.ctx(), &p, add_rect, fill, feather_cell);
        if ah > 0.03 {
            paint_square_radial_dither(
                &p,
                add_rect.center(),
                48.0 * scale,
                accent_color(fallback_accent, (ah * 65.0) as u8),
                scale,
            );
        }
        let plus_col = lerp_color(palette.text_secondary, accent_color(fallback_accent, 255), ah);
        p.text(
            add_rect.center(),
            egui::Align2::CENTER_CENTER,
            format!("+  {}", tr_ctx(ui.ctx(), "ADD FX", "AÑADIR FX")),
            font_section(scale),
            plus_col,
        );
        if add_resp.clicked() {
            ui.data_mut(|d| d.insert_temp(picker_open_key, true));
        }

        return RackFrameReport {
            halos,
            trigger_pulses,
            want_expanded: add_resp.clicked(),
        };
    }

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
                    let live_accent = desaturate_accent(full_accent, color_mix, palette.is_dark);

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
                                set_hover_hint(ui.ctx(), "BYPASS", "Toggle this effect card on or off");
                            }
                            if led_resp.clicked() {
                                slot.enabled = !slot.enabled;
                                slot_changed = true;
                            }
                            ui.painter().rect_filled(
                                Rect::from_center_size(
                                    led_rect.center(),
                                    egui::vec2(7.5 * scale, 7.5 * scale),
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
                                    "REORDER FX",
                                    "Drag this 4-dot grip left or right to reorder the FX chain",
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

                            ui.label(
                                egui::RichText::new(slot.kind.display_name())
                                    .font(font_control(scale))
                                    .color(if slot.enabled && slot.mix > 0.01 {
                                        palette.text_primary
                                    } else {
                                        palette.text_muted
                                    }),
                            );

                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 4.0 * scale;
                                let (xrect, xresp) = ui.allocate_exact_size(
                                    egui::vec2(16.0 * scale, 18.0 * scale),
                                    Sense::click(),
                                );
                                if xresp.hovered() {
                                    set_hover_hint(ui.ctx(), "REMOVE FX", "Remove this effect card from the chain");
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

                    // 3. CARD BODY (inside visual window + effect parameters)
                    let id_base = egui::Id::new(("fx_card_body", slot.id));
                    let vis_mix = if slot.enabled { slot.mix } else { 0.0 };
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
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pamt"), &mut p.paint_amt, 0.0, 1.0, 0.72, "Paint", "Blend of the 12-band tempo-swept spectral paint matrix", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("tel"), &mut p.telecom_amt, 0.0, 1.0, 0.25, "Tel", "Band-limited telephone/radio codec coloration", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("loss"), &mut p.telecom_loss, 0.0, 1.0, 0.10, "Loss", "Random packet dropout glitches inside the telecom stage", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dec"), &mut p.decimate, 0.0, 1.0, 0.18, "Dec", "Sample-rate decimation for crisp aliasing grit", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("bc"), &mut p.bitcrush, 0.0, 1.0, 0.18, "Crush", "Bit-depth quantization for raw digital crunch", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("fut"), &mut p.futility, 0.0, 1.0, 0.14, "Futil", "Dynamic envelope-driven bitcrush collapse", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rot"), &mut p.bitrot, 0.0, 1.0, 0.12, "Rot", "Random buffer skips & corrupted cassette dropouts", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pit"), &mut p.pitch_st, -12.0, 12.0, 0.0, "Pitch", "Shift pitch inside Databend in semitones", fmt_st, live_accent, palette, scale);
                            });
                            card_ui.add_space(28.0 * scale);
                        }
                        FxSlotParams::Furnace(p) => {
                            let lvl = telemetry.furnace_in_level.load(Ordering::Relaxed);
                            draw_furnace_visual(
                                &mut card_ui,
                                p.mode,
                                p.drive,
                                p.bias,
                                lvl,
                                vis_mix,
                                live_accent,
                                palette,
                                egui::vec2(inner_w, 56.0 * scale),
                                scale,
                            );
                            card_ui.add_space(10.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<FurnaceMode>(ui, id_base.with("fm"), &mut p.mode, 128.0, "MODE", "Select waveshaping algorithm (tube, tape, fuzz, fold, warp)", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<FurnaceBand>(ui, id_base.with("fb"), &mut p.band, 82.0, "BAND", "Target full signal, lows, mids, or highs for saturation", live_accent, palette, scale);
                            });
                            card_ui.add_space(18.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("drv"), &mut p.drive, 0.0, 1.0, 0.42, "Drive", "Push input level into the waveshaper for richer harmonics", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("bias"), &mut p.bias, -1.0, 1.0, 0.0, "Bias", "Asymmetric DC offset adding even-order tube harmonics", fmt_spct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("ffbk"), &mut p.feedback, 0.0, 0.72, 0.0, "Fdbk", "Resonant distortion feedback loop for aggressive growl", fmt_pct, live_accent, palette, scale);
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
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dfb"), &mut p.feedback, 0.0, 0.94, 0.48, "Fdbk", "Amount of delayed signal fed back for more repeats", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dpp"), &mut p.pingpong, 0.0, 1.0, 0.65, "Ping-Pong", "Cross-feed echoes alternately between Left and Right", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("ddm"), &mut p.damp, 0.0, 1.0, 0.38, "Damp", "Darken successive echoes with a warm low-pass filter", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side_pad = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side_pad);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dww"), &mut p.wow, 0.0, 1.0, 0.25, "Wow", "Analog tape pitch wobble applied to echoes", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("ddk"), &mut p.duck, 0.0, 1.0, 0.20, "Duck", "Automatically lower echoes while dry audio plays", fmt_pct, live_accent, palette, scale);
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
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("gdz"), &mut p.size_ms, 15.0, 280.0, 90.0, "Size", "Duration of each delayed grain slice", fmt_ms, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("gdp"), &mut p.pitch, -24.0, 24.0, 12.0, "Pitch", "Transpose delayed grains in semitones", fmt_st, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("gdf"), &mut p.feedback, 0.0, 0.86, 0.36, "Fdbk", "Recycle pitched grains back into the delay buffer", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side_pad = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side_pad);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("gsc"), &mut p.scatter, 0.0, 1.0, 0.55, "Scat", "Randomize grain timing scatter for lush diffusion", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("grv"), &mut p.reverse, 0.0, 1.0, 0.25, "Rev", "Chance each delayed grain plays backwards", fmt_pct, live_accent, palette, scale);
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
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rsz"), &mut p.size, 0.1, 1.0, 0.68, "Size", "Virtual room scale of the 8-line FDN reverb", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rdc"), &mut p.decay, 0.1, 1.0, 0.62, "Decay", "Length of the reverberant tail", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rdm"), &mut p.damp, 0.0, 1.0, 0.42, "Damp", "High-frequency absorption inside the reverb tank", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rsh"), &mut p.shimmer, 0.0, 1.0, 0.22, "Shim", "Blend crystalline pitch-shifted shimmer into the tail", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rmd"), &mut p.modulation, 0.0, 1.0, 0.35, "Mod", "Chorus-like delay-line modulation to avoid metallic ring", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rpr"), &mut p.predelay_ms, 0.0, 120.0, 18.0, "Pre", "Delay before reverb onset to preserve dry transient clarity", fmt_ms, live_accent, palette, scale);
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
                                    egui::RichText::new("MODE")
                                        .font(font_micro(scale))
                                        .color(palette.text_muted),
                                );
                                slot_changed |= ofv_raw_enum_combo::<ModMode>(ui, id_base.with("mm"), &mut p.mode, 152.0, "MODE", "Choose Chorus, Ensemble, Flanger, Phaser, or Haas Wide", live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 3.0 * KNOB_SLOT_W * scale) / 2.0).max(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mr"), &mut p.rate, 0.05, 8.0, 0.75, "Rate", "LFO modulation speed in Hz", fmt_hz, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("md"), &mut p.depth, 0.0, 1.0, 0.52, "Depth", "Sweep range of the modulation effect", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mf"), &mut p.feedback, 0.0, 0.85, 0.28, "Fdbk", "Resonance feedback for jet flanging & deep phasing", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side_pad = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side_pad);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mt"), &mut p.tone, -1.0, 1.0, 0.08, "Tone", "Tilt EQ shaping the brightness of the modulated signal", fmt_spct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mw"), &mut p.width, 0.0, 2.0, 1.25, "Width", "Mid/side stereo spread multiplier", fmt_pct, live_accent, palette, scale);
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
                                slot_changed |= ofv_raw_enum_combo::<ShaperRate>(ui, id_base.with("sr"), &mut p.rate, 76.0, "RATE", "Tempo-synced loop length for curves & 16-step sequencer", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<ShaperTarget>(ui, id_base.with("st"), &mut p.target, 128.0, "MODE", "Secondary modulation mode (Vol, Half-Time, Filter, Pan, Width, etc.)", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<FurnaceBand>(ui, id_base.with("sb"), &mut p.band, 90.0, "BAND", "Multiband target (Full, Highs, Mids, Lows)", live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                            let kgap = ((inner_w - 5.0 * KNOB_SLOT_W * scale) / 4.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("std"), &mut p.time_depth, 0.0, 1.0, 0.85, "Time", "Amount of continuous time-warp curve", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("svd"), &mut p.vol_depth, 0.0, 1.0, 0.0, "Vol", "Amount of simultaneous volume/gate curve", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("ssm"), &mut p.smooth, 0.0, 1.0, 0.22, "Smooth", "Crossfade & curve smoothing across steps", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("srtg"), &mut p.retrig_rate, 0.0, 1.0, 0.50, "Retrig", "Stutter repeat rate, scratch speed & crush decimation", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("str"), &mut p.res_tone, 0.0, 1.0, 0.25, "Tone", "Filter resonance, tape curve & step crush grit", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(12.0 * scale);
                        }
                        FxSlotParams::Resonator(p) => {
                            let midi_on = telemetry.midi_active_voices.load(Ordering::Relaxed) > 0;
                            draw_resonator_visual(&mut card_ui, p, vis_mix, midi_on, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale);
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<ResonatorMode>(ui, id_base.with("rm"), &mut p.mode, 132.0, "MODE", "Comb Chord, Modal Bank, Disperser-only, or Hybrid Comb+Disperser", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<ResonatorChord>(ui, id_base.with("rc"), &mut p.chord, 108.0, "CHORD", "Tuning intervals for the 4 resonant voices (overridden by live MIDI)", live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rnt"), &mut p.note, 24.0, 84.0, 48.0, "Note", "Root pitch note for chord resonator", fmt_note, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rdc"), &mut p.decay, 0.05, 0.96, 0.72, "Decay", "Resonator ring-out length / Q", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rdm"), &mut p.damp, 0.0, 0.95, 0.32, "Damp", "High-frequency damping inside comb feedback", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rsp"), &mut p.spread, 0.0, 1.0, 0.65, "Spread", "Stereo panning spread across resonator voices", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side = ((inner_w - 3.0 * KNOB_SLOT_W * scale - 2.0 * 14.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.spacing_mut().item_spacing.x = 14.0 * scale;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rdf"), &mut p.disp_freq, 40.0, 8000.0, 320.0, "D.Freq", "Center frequency of the 32-stage all-pass phase disperser", fmt_hz_int, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rda"), &mut p.disp_amt, 0.0, 1.0, 0.55, "Disp", "Number of cascaded all-pass dispersion stages (0–32)", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("rdp"), &mut p.disp_pinch, 0.0, 1.0, 0.45, "Pinch", "All-pass Q sharpness concentrating group delay at D.Freq", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                        FxSlotParams::MorphFilter(p) => {
                            let fc_u = telemetry.load_slot_mod_phase(idx);
                            draw_morph_filter_visual(&mut card_ui, p, fc_u, vis_mix, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale);
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<MorphFilterType>(ui, id_base.with("mft"), &mut p.mode, 134.0, "MODE", "Select LP-BP-HP, Notch, Vocal Formant, Comb, or Dual Peak", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<SyncDiv>(ui, id_base.with("mfl"), &mut p.lfo_rate, 94.0, "LFO", "BPM-synced sine LFO rate modulating cutoff", live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mfc"), &mut p.cutoff, 40.0, 18000.0, 1200.0, "Cutoff", "Base filter cutoff frequency in Hz", fmt_hz_int, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mfm"), &mut p.morph, 0.0, 1.0, 0.35, "Morph", "Continuously morph between filter shapes or vowel formants", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mfr"), &mut p.resonance, 0.0, 0.93, 0.42, "Reso", "Filter resonance peak intensity", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mfd"), &mut p.drive, 0.0, 1.0, 0.22, "Drive", "Warm pre-filter analog saturation", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mfe"), &mut p.env_amt, -1.0, 1.0, 0.35, "Env", "Envelope follower modulation depth (-/+)", fmt_spct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("mfld"), &mut p.lfo_depth, 0.0, 1.0, 0.25, "LFO", "Synced LFO cutoff sweep depth", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                        FxSlotParams::Vocoder(p) => {
                            if draw_vocoder_visual(&mut card_ui, id_base.with("voc_vis"), p, telemetry, vis_mix, live_accent, palette, egui::vec2(inner_w, 64.0 * scale), scale) {
                                slot_changed = true;
                            }
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                slot_changed |= ofv_raw_enum_combo::<VocoderCarrier>(ui, id_base.with("vc"), &mut p.carrier, 124.0, "MODE", "Spectral (self-colorizer), Whisper (airy noise), or Self-Robot — combine with SC/MD toggle for external synth or MIDI!", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<VocoderOrder>(ui, id_base.with("vo"), &mut p.order, 82.0, "ORDER", "Filterbank slope steepness (1x Soft, 2x Crisp, 3x Sharp)", live_accent, palette, scale);
                                slot_changed |= ofv_raw_enum_combo::<VocoderDist>(ui, id_base.with("vd"), &mut p.dist, 64.0, "DIST", "Frequency band distribution (Log, Vocal/Mel, or Linear metallic)", live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vb"), &mut p.bands, 8.0, 40.0, 32.0, "Bands", "Active parallel analysis/synthesis bands (8–40)", fmt_int, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vbw"), &mut p.bandwidth, 0.15, 1.0, 0.50, "Width", "Band filter width / resonance sharpness", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vf"), &mut p.formant, -12.0, 12.0, 0.0, "Formant", "Shift synthesis band frequencies up/down in semitones", fmt_st, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vh"), &mut p.hold, 0.0, 1.0, 0.15, "Hold", "Keep each frequency band open after peaks before releasing", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(4.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vrl"), &mut p.release, 0.0, 1.0, 0.26, "Rel", "Envelope follower release time per band", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vuv"), &mut p.unvoiced, 0.0, 1.0, 0.38, "Unv", "High-frequency unvoiced sibilance pass-through", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vun"), &mut p.unison, 0.0, 1.0, 0.35, "Unison", "Stereo carrier unison shimmer & harmonic sheen", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("vst"), &mut p.stereo_width, 0.0, 1.0, 0.72, "Stereo", "Alternating L/R panning spread across frequency bands", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(4.0 * scale);
                        }
                        FxSlotParams::Dynamics(p) => {
                            draw_dynamics_visual(&mut card_ui, telemetry, vis_mix, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale);
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                ui.label(egui::RichText::new("MODE").font(font_micro(scale)).color(palette.text_muted));
                                slot_changed |= ofv_raw_enum_combo::<DynamicsMode>(ui, id_base.with("dym"), &mut p.mode, 168.0, "MODE", "Over-Top (dual up/down), Clean 3B, Transient shaper, or Glue bus", live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dyd"), &mut p.depth, 0.0, 1.0, 0.75, "Depth", "Global blend of 3-band dynamics engine", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dyt"), &mut p.time, 0.0, 1.0, 0.45, "Time", "Global attack/release ballistics scaling", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dyu"), &mut p.upward, 0.0, 1.0, 0.75, "Upward", "Gated upward lift bringing quiet micro-detail forward", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dydn"), &mut p.downward, 0.0, 1.0, 0.75, "Down", "Downward peak control above band threshold", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dylg"), &mut p.low_gain, -12.0, 12.0, 1.5, "Low", "Low band (< 88.3 Hz) makeup gain in dB", fmt_db, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dymg"), &mut p.mid_gain, -12.0, 12.0, 0.0, "Mid", "Mid band (88.3–2.5 kHz) makeup gain in dB", fmt_db, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dyhg"), &mut p.high_gain, -12.0, 12.0, 2.5, "High", "High band (> 2.5 kHz) air makeup gain in dB", fmt_db, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("dypn"), &mut p.punch, -1.0, 1.0, 0.0, "Punch", "Per-band transient attack boost (+) or softening (-)", fmt_spct, live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                        FxSlotParams::PitchFreq(p) => {
                            let midi_on = telemetry.midi_active_voices.load(Ordering::Relaxed) > 0;
                            if draw_pitch_freq_visual(&mut card_ui, id_base.with("pf_vis"), p, midi_on, vis_mix, live_accent, palette, egui::vec2(inner_w, 54.0 * scale), scale) {
                                slot_changed = true;
                            }
                            card_ui.add_space(6.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0 * scale;
                                ui.label(egui::RichText::new("MODE").font(font_micro(scale)).color(palette.text_muted));
                                slot_changed |= ofv_raw_enum_combo::<PitchFreqMode>(ui, id_base.with("pfm"), &mut p.mode, 178.0, "MODE", "Transpose, Hard Tune, Robot (MIDI), Freq Shift (SSB), Ring Mod, or Hybrid", live_accent, palette, scale);
                            });
                            card_ui.add_space(8.0 * scale);
                            let kgap = ((inner_w - 4.0 * KNOB_SLOT_W * scale) / 3.0).max(2.0 * scale);
                            card_ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = kgap;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pfp"), &mut p.pitch_st, -12.0, 12.0, 0.0, "Pitch", "Pitch transposition in semitones (±12 st)", fmt_st, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pff"), &mut p.formant_st, -12.0, 12.0, 0.0, "Formant", "Independent vocal tract formant shift (bypassed when LINK is on)", fmt_st, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pfhz"), &mut p.freq_hz, -500.0, 500.0, 0.0, "Freq Hz", "Linear Hilbert SSB shift or Ring Mod carrier frequency in Hz", fmt_hz_int, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pfr"), &mut p.ring_amt, 0.0, 1.0, 0.0, "Ring", "Ring modulation blend (tracks MIDI note when held)", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(6.0 * scale);
                            let side = ((inner_w - 2.0 * KNOB_SLOT_W * scale - 24.0 * scale) * 0.5).max(0.0);
                            card_ui.horizontal(|ui| {
                                ui.add_space(side);
                                ui.spacing_mut().item_spacing.x = 24.0 * scale;
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pfdr"), &mut p.drive, 0.0, 1.0, 0.25, "Drive", "Warm asymmetric analog tube saturation", fmt_pct, live_accent, palette, scale);
                                slot_changed |= ofv_float_knob(ui, dither_surface, id_base.with("pfst"), &mut p.stereo_shift, 0.0, 1.0, 0.35, "Stereo", "Opposite-direction barberpole offset for L/R channels", fmt_pct, live_accent, palette, scale);
                            });
                            card_ui.add_space(10.0 * scale);
                        }
                    }

                    // 4. INTERACTIVE 5-BAND PARAMETRIC EQ (HPF, 3 Peaks, LPF; Scroll = Q)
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
                    slot_changed |= eq_ch;
                    any_eq_wheel |= eq_wh;

                    if slot_changed {
                        updated_slots.push(slot.clone());
                        dirty_persist = true;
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

                // ===== TRAILING `+ ADD FX` FEATHERED CARD =====
                let target_add_w = (if picker_open {
                    268.0
                } else {
                    88.0
                }) * scale;
                let add_w = ui.ctx().animate_value_with_time(
                    egui::Id::new("fx_add_w"),
                    target_add_w,
                    anim_time(ui.ctx(), 0.18),
                );
                let (add_rect, add_resp) = ui.allocate_exact_size(
                    egui::vec2(add_w, card_h),
                    if picker_open {
                        Sense::hover()
                    } else {
                        Sense::click()
                    },
                );
                if add_resp.hovered() && !picker_open {
                    set_hover_hint(ui.ctx(), "ADD FX", "Append a new effect card to the serial chain");
                }
                let ah = ui.ctx().animate_bool_with_time(
                    egui::Id::new("fx_add_hover"),
                    add_resp.hovered(),
                    anim_time(ui.ctx(), 0.12),
                );
                let add_fill = lerp_color(palette.surface_fill, palette.bg_elevated, ah * 0.65);
                let p = ui.painter_at(add_rect);
                dither_surface.paint_surface(ui.ctx(), &p, add_rect, add_fill, feather_cell);

                if !picker_open {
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
                    p.text(
                        egui::pos2(c.x, c.y + 18.0 * scale),
                        egui::Align2::CENTER_CENTER,
                        tr_ctx(ui.ctx(), "ADD FX", "AÑADIR FX"),
                        font_control(scale),
                        lerp_color(palette.text_muted, palette.text_primary, ah),
                    );
                    if add_resp.clicked() {
                        picker_open = true;
                        ui.data_mut(|d| d.insert_temp(picker_open_key, true));
                    }
                } else {
                    let mut pk_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(add_rect.shrink2(egui::vec2(14.0 * scale, 12.0 * scale)))
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    pk_ui.spacing_mut().item_spacing.y = 6.0 * scale;
                    pk_ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(tr_ctx(ui.ctx(), "ADD EFFECT", "AÑADIR FX"))
                                .font(font_section(scale))
                                .color(palette.text_primary),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let (xr, xresp) = ui.allocate_exact_size(
                                egui::vec2(18.0 * scale, 18.0 * scale),
                                Sense::click(),
                            );
                            ui.painter().text(
                                xr.center(),
                                egui::Align2::CENTER_CENTER,
                                "x",
                                font_control(scale),
                                palette.text_secondary,
                            );
                            if xresp.clicked() {
                                picker_open = false;
                                ui.data_mut(|d| d.insert_temp(picker_open_key, false));
                            }
                        });
                    });
                    let inner_pk_w = (add_rect.width() - 28.0 * scale).max(100.0 * scale);
                    let col_w = ((inner_pk_w - 6.0 * scale) * 0.5).max(48.0 * scale);
                    for row in FxKind::ALL.chunks(2) {
                        pk_ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0 * scale;
                            for &kind in row {
                                let ka = accent_for_theme(kind.accent_rgb(), palette.is_dark);
                                let resp = ui.allocate_ui(egui::vec2(col_w, 28.0 * scale), |ui| {
                                    ofv_pill_button(
                                        ui,
                                        dither_surface,
                                        kind.display_name(),
                                        false,
                                        ka,
                                        palette,
                                        26.0,
                                        scale,
                                        false,
                                    )
                                });
                                if resp.inner.clicked() {
                                    pending_add = Some(kind);
                                    picker_open = false;
                                    ui.data_mut(|d| d.insert_temp(picker_open_key, false));
                                }
                            }
                        });
                    }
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

    for s in updated_slots {
        rack_bridge.update_slot(&s);
    }
    if let Some((from, to)) = pending_move {
        rack_bridge.move_slot(from, to);
        dirty_persist = true;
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
    }
    let has_closing = !closing_cards.is_empty();
    ui.data_mut(|d| {
        d.insert_temp(closing_key, closing_cards);
        d.insert_temp(has_closing_key, has_closing);
    });
    if let Some(kind) = pending_add {
        rack_bridge.add_slot(kind, true);
        dirty_persist = true;
    }
    if dirty_persist {
        if let Ok(mut j) = fx_rack_json.lock() {
            *j = rack_bridge.serialize_json();
        }
    }

    RackFrameReport {
        halos,
        trigger_pulses,
        want_expanded: want_expanded || pending_add.is_some() || picker_open || has_closing,
    }
}
