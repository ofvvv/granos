use crate::dsp::databend::{
    paint_grid_bands, paint_grid_checker, paint_grid_diag, paint_grid_full, paint_grid_wave,
    PaintGrid,
};
use crate::dsp::mod_matrix::{
    read_source_value, ModRoute, ModSource, ModTarget, GLOBAL_MOD_COUNT,
};
use crate::dsp::post::eval_furnace_curve;
use crate::dsp::recorder::{captures_dir, CaptureRecorder, CaptureState, CAPTURE_PEAKS};
use crate::dsp::{eval_grain_envelope, grain_env_preset_values};
use crate::params::{compute_3way_morph_weights, FurnaceMode, GrainEnvPreset, OversamplingMode};
use crate::presets::{
    SHAPER_CHOP, SHAPER_DUCK, SHAPER_GATE, SHAPER_HALF, SHAPER_SAW, SHAPER_SWELL,
};
use crate::telemetry::{PAINT_COLS, PAINT_ROWS, SHAPER_POINTS};
use crate::ui::drag_drop;
use crate::ui::editor::AspectWindowState;
use crate::ui::i18n::{anim_time, is_reduce_motion, tr_ctx};
use crate::ui::surface::{
    paint_proximity_knob_dither, paint_square_h_dither_fade, paint_square_radial_dither,
    push_solid_quad, DitherSurfacePainter,
};
use crate::ui::theme::{
    accent_color, font_control, font_knob_label, font_knob_value, font_micro, font_section,
    lerp_color, set_hover_hint, ThemePalette, KNOB_DIAMETER, KNOB_SLOT_H, KNOB_SLOT_W,
};
use nih_plug::prelude::*;
use nih_plug_egui::egui::{
    self, Color32, ColorImage, CursorIcon, Rect, Sense, Stroke, TextureFilter, TextureHandle,
    TextureOptions, TextureWrapMode,
};
use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

const BAYER_2X2: [[u8; 2]; 2] = [[0, 2], [3, 1]];
const BAYER_4X4: [f32; 16] = [
    0.5 / 16.0, 8.5 / 16.0, 2.5 / 16.0, 10.5 / 16.0,
    12.5 / 16.0, 4.5 / 16.0, 14.5 / 16.0, 6.5 / 16.0,
    3.5 / 16.0, 11.5 / 16.0, 1.5 / 16.0, 9.5 / 16.0,
    15.5 / 16.0, 7.5 / 16.0, 13.5 / 16.0, 5.5 / 16.0,
];

/// Draw a Bayer-dithered filled rectangle (solid core tapering into checkerboard edge).
pub fn paint_bayer_bar(
    painter: &egui::Painter,
    rect: Rect,
    color: Color32,
    cell: f32,
    fade_top: bool,
) {
    let cell = cell.max(1.0);
    let cols = (rect.width() / cell).ceil().max(1.0) as usize;
    let rows = (rect.height() / cell).ceil().max(1.0) as usize;
    for r in 0..rows {
        let fy = if fade_top {
            r as f32 / rows.max(1) as f32
        } else {
            1.0
        };
        let py = rect.min.y + r as f32 * cell;
        let h = cell.min(rect.max.y - py).max(0.5);
        for c in 0..cols {
            let px = rect.min.x + c as f32 * cell;
            let w = cell.min(rect.max.x - px).max(0.5);
            let thresh = BAYER_2X2[r & 1][c & 1] as f32 / 4.0;
            if fy > thresh * 0.65 || r >= 2 {
                painter.rect_filled(
                    Rect::from_min_size(egui::pos2(px, py), egui::vec2(w, h)),
                    0.0,
                    color,
                );
            }
        }
    }
}

/// Convert linear amplitude to dBFS (clamped cleanly to [-60, +6]).
#[inline]
pub fn linear_to_db(amp: f32) -> f32 {
    if amp <= 0.00001 {
        -60.0
    } else {
        (20.0 * amp.log10()).clamp(-60.0, 6.0)
    }
}

/// Map dBFS in [-60, +3] to normalized meter position in [0.0, 1.0] (IEC-inspired curve).
#[inline]
pub fn db_to_meter_norm(db: f32) -> f32 {
    let d = db.clamp(-60.0, 3.0);
    if d >= 0.0 {
        0.92 + (d / 3.0) * 0.08
    } else if d >= -12.0 {
        0.64 + ((d + 12.0) / 12.0) * 0.28
    } else if d >= -24.0 {
        0.40 + ((d + 24.0) / 12.0) * 0.24
    } else {
        ((d + 60.0) / 36.0) * 0.40
    }
}

/// Parse user-typed numeric knob text (supports `+`, `-`, decimals, `%`, `st`, `dB`, `ms`, `Hz`, `kHz`/`k`, `x`/`×`).
pub fn parse_knob_numeric_input(text: &str) -> Option<f32> {
    let mut s = text.trim().to_ascii_lowercase();
    if s.is_empty() {
        return None;
    }
    if s == "hold" {
        return Some(0.0);
    }
    let mut mult = 1.0_f32;
    for suffix in ["semitones", "semi", "st", "db", "ms", "%", "×", "x"] {
        if let Some(stripped) = s.strip_suffix(suffix) {
            s = stripped.trim().to_string();
            break;
        }
    }
    if let Some(stripped) = s.strip_suffix("khz").or_else(|| s.strip_suffix('k')) {
        s = stripped.trim().to_string();
        mult = 1000.0;
    } else if let Some(stripped) = s.strip_suffix("hz") {
        s = stripped.trim().to_string();
    }
    s.replace(',', ".").parse::<f32>().ok().map(|v| v * mult)
}

/// Tactile magnetic detent pulling semitone Pitch/Formant knobs cleanly to integer values
/// within `±snap_zone`, while smoothly allowing fractional/decimal values outside the zone.
#[inline]
pub fn apply_magnetic_int_snap(raw_val: f32, snap_zone: f32) -> f32 {
    let z = snap_zone.clamp(0.0, 0.45);
    if z <= 0.0001 {
        return raw_val;
    }
    let nearest = raw_val.round();
    let d = raw_val - nearest;
    let ad = d.abs();
    if ad <= z {
        nearest
    } else {
        let t = ((ad - z) / (0.5 - z).max(1e-4)).clamp(0.0, 1.0);
        nearest + d.signum() * t * 0.5
    }
}

/// Tactile magnetic detent pulling knobs cleanly to an arbitrary list of target values
/// (e.g. Quantic Speed `0, ±0.25, ±0.5, ±1.0, ±1.5, ±2.0`) within `±snap_zone`.
#[inline]
pub fn apply_magnetic_targets_snap(raw_val: f32, targets: &[f32], snap_zone: f32) -> f32 {
    let mut best = raw_val;
    let mut best_d = snap_zone;
    for &t in targets {
        let d = (raw_val - t).abs();
        if d <= best_d {
            best_d = d;
            best = t;
        }
    }
    best
}

#[inline]
fn is_pitch_knob_label(label: &str) -> bool {
    matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "pitch" | "formant" | "formante" | "tono"
    )
}

#[inline]
fn is_speed_knob_label(label: &str) -> bool {
    matches!(
        label.trim().to_ascii_lowercase().as_str(),
        "speed" | "veloc." | "velocidad"
    )
}

const KNOB_EDIT_ID_KEY: &str = "ofv_knob_edit_id";
const KNOB_EDIT_TXT_KEY: &str = "ofv_knob_edit_txt";
const KNOB_EDIT_FOCUS_KEY: &str = "ofv_knob_edit_focus";

fn open_knob_editor(ctx: &egui::Context, id: egui::Id, initial_text: String) {
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new(KNOB_EDIT_ID_KEY), Some(id));
        d.insert_temp(egui::Id::new(KNOB_EDIT_TXT_KEY), initial_text);
        d.insert_temp(egui::Id::new(KNOB_EDIT_FOCUS_KEY), true);
    });
}

fn close_knob_editor(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.insert_temp::<Option<egui::Id>>(egui::Id::new(KNOB_EDIT_ID_KEY), None);
        d.insert_temp(egui::Id::new(KNOB_EDIT_FOCUS_KEY), false);
    });
}

/// Inline keyboard numeric entry popup rendered directly over a double-clicked knob.
/// Returns `Some(Ok(text))` on Enter commit, `Some(Err(()))` on cancel, `None` while editing.
fn draw_inline_knob_editor(
    ui: &mut egui::Ui,
    id: egui::Id,
    rect: Rect,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> Option<Result<String, ()>> {
    let active_id: Option<egui::Id> =
        ui.ctx().data(|d| d.get_temp(egui::Id::new(KNOB_EDIT_ID_KEY)).flatten());
    if active_id != Some(id) {
        return None;
    }

    let mut text: String = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::new(KNOB_EDIT_TXT_KEY)).unwrap_or_default());
    let need_focus: bool = ui
        .ctx()
        .data(|d| d.get_temp(egui::Id::new(KNOB_EDIT_FOCUS_KEY)).unwrap_or(false));

    let edit_w = (rect.width().max(52.0 * scale)).min(74.0 * scale);
    let edit_h = 18.0 * scale;
    let edit_rect = Rect::from_center_size(
        egui::pos2(rect.center().x, rect.min.y + 49.0 * scale),
        egui::vec2(edit_w, edit_h),
    );
    let te_id = id.with("inline_te");
    let mut result: Option<Result<String, ()>> = None;

    egui::Area::new(id.with("inline_edit_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(edit_rect.min)
        .interactable(true)
        .show(ui.ctx(), |ui| {
            let te_resp = ui.add_sized(
                edit_rect.size(),
                egui::TextEdit::singleline(&mut text)
                    .id(te_id)
                    .font(font_knob_value(scale))
                    .horizontal_align(egui::Align::Center)
                    .margin(egui::Margin::symmetric(2, 1))
                    .text_color(palette.text_primary)
                    .frame(true),
            );
            ui.painter().rect_stroke(
                te_resp.rect,
                2.0 * scale,
                Stroke::new(1.2 * scale, accent_color(accent, 255)),
                egui::StrokeKind::Inside,
            );
            if need_focus {
                te_resp.request_focus();
                if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), te_id) {
                    let end = egui::text::CCursor::new(text.chars().count());
                    state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(0),
                            end,
                        )));
                    state.store(ui.ctx(), te_id);
                }
                ui.ctx()
                    .data_mut(|d| d.insert_temp(egui::Id::new(KNOB_EDIT_FOCUS_KEY), false));
            }
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
            if enter {
                result = Some(Ok(text.clone()));
            } else if esc {
                result = Some(Err(()));
            } else if te_resp.lost_focus() && !need_focus {
                result = Some(Ok(text.clone()));
            }
        });

    if result.is_some() {
        close_knob_editor(ui.ctx());
    } else {
        ui.ctx()
            .data_mut(|d| d.insert_temp(egui::Id::new(KNOB_EDIT_TXT_KEY), text));
    }
    result
}

/// Draw a vector curved undo/redo arrow icon inside a Bayer-feathered pill button (never uses missing Unicode glyphs).
#[allow(clippy::too_many_arguments)]
pub fn ofv_undo_redo_button(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    is_redo: bool,
    enabled: bool,
    accent: [f32; 3],
    palette: &ThemePalette,
    height: f32,
    scale: f32,
) -> egui::Response {
    let h = height * scale;
    let w = 26.0 * scale;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let hover_t = ui.ctx().animate_bool_with_time(
        resp.id.with("h"),
        resp.hovered() && enabled,
        anim_time(ui.ctx(), 0.12),
    );
    let press_t = ui.ctx().animate_bool_with_time(
        resp.id.with("p"),
        resp.is_pointer_button_down_on() && enabled,
        anim_time(ui.ctx(), 0.06),
    );
    let base_fill = if enabled {
        lerp_color(palette.well_fill, palette.bg_elevated, hover_t)
    } else {
        palette.well_fill
    };
    let fg = if enabled {
        lerp_color(palette.text_primary, accent_color(accent, 255), hover_t * 0.85)
    } else {
        Color32::from_rgba_unmultiplied(
            palette.text_muted.r(),
            palette.text_muted.g(),
            palette.text_muted.b(),
            120,
        )
    };
    let dr = rect.translate(egui::vec2(0.0, press_t * 0.8 * scale));
    let cell = (1.25 * scale).round().max(1.0);
    let p = ui.painter();
    dither_surface.paint_pill_surface(ui.ctx(), p, dr, base_fill, cell);

    // Clean continuous curved-U arrow shaft (no disconnected line or arrowhead overlap)
    let c = dr.center();
    let dir = if is_redo { 1.0_f32 } else { -1.0_f32 };
    let stroke = Stroke::new(1.55 * scale, fg);
    // Curve on the opposite side of `dir`, arm extending toward `dir` into arrowhead base
    let arc_cx = c.x - dir * 1.4 * scale;
    let arc_cy = c.y + 0.6 * scale;
    let r = 3.3 * scale;
    let mut pts = Vec::with_capacity(14);
    pts.push(egui::pos2(c.x + dir * 1.6 * scale, arc_cy + r));
    for i in 0..=10 {
        let t = i as f32 / 10.0;
        let ang = std::f32::consts::FRAC_PI_2 - t * std::f32::consts::PI;
        pts.push(egui::pos2(
            arc_cx - dir * ang.cos() * r,
            arc_cy + ang.sin() * r,
        ));
    }
    let head_base_x = c.x + dir * 2.1 * scale;
    let head_y = arc_cy - r;
    pts.push(egui::pos2(head_base_x, head_y));
    p.add(egui::Shape::line(pts, stroke));

    let tip = egui::pos2(c.x + dir * 5.6 * scale, head_y);
    let ah = 2.8 * scale;
    p.add(egui::Shape::convex_polygon(
        vec![
            tip,
            egui::pos2(head_base_x, head_y - ah),
            egui::pos2(head_base_x, head_y + ah),
        ],
        fg,
        Stroke::NONE,
    ));
    resp
}

const KNOB_CLIPBOARD_KEY: &str = "ofv_knob_clipboard";

fn knob_clipboard_set(ctx: &egui::Context, norm: f32, preview: String) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(KNOB_CLIPBOARD_KEY),
            (norm.clamp(0.0, 1.0), preview),
        );
    });
}

fn knob_clipboard_get(ctx: &egui::Context) -> Option<(f32, String)> {
    ctx.data(|d| d.get_temp::<(f32, String)>(egui::Id::new(KNOB_CLIPBOARD_KEY)))
}

fn ctx_chip(
    ui: &mut egui::Ui,
    id: egui::Id,
    text: &str,
    accent: [f32; 3],
    enabled: bool,
    palette: &ThemePalette,
    scale: f32,
) -> egui::Response {
    let font = font_micro(scale * 0.82);
    let gw = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), palette.text_primary)
        .size()
        .x;
    let (rect, resp) = ui.allocate_exact_size(
        egui::vec2((gw + 10.0 * scale).max(30.0 * scale), 18.0 * scale),
        if enabled { Sense::click() } else { Sense::hover() },
    );
    if resp.hovered() && enabled {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    let h = ui.ctx().animate_bool_with_time(
        id.with("h"),
        resp.hovered() && enabled,
        anim_time(ui.ctx(), 0.10),
    );
    let fill = lerp_color(palette.well_fill, accent_color(accent, 230), h);
    let fg = if !enabled {
        Color32::from_rgba_unmultiplied(palette.text_muted.r(), palette.text_muted.g(), palette.text_muted.b(), 110)
    } else if h > 0.45 {
        Color32::WHITE
    } else {
        palette.text_primary
    };
    ui.painter().rect_filled(rect, 2.0 * scale, fill);
    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, text, font, fg);
    resp
}

#[allow(clippy::too_many_arguments)]
fn draw_bipolar_mod_bar(
    ui: &mut egui::Ui,
    _id: egui::Id,
    depth: &mut f32,
    src_rgb: [f32; 3],
    palette: &ThemePalette,
    width: f32,
    scale: f32,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 14.0 * scale), Sense::click_and_drag());
    let mut changed = false;
    if resp.dragged() || resp.clicked() {
        if let Some(pos) = resp.interact_pointer_pos() {
            let n = ((pos.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
            *depth = (n * 2.0 - 1.0).clamp(-1.0, 1.0);
            changed = true;
        }
    }
    if resp.double_clicked() {
        *depth = 0.0;
        changed = true;
    }
    let p = ui.painter();
    p.rect_filled(rect, 2.0 * scale, palette.well_fill);
    let mid_x = rect.center().x;
    let vx = rect.min.x + (depth.clamp(-1.0, 1.0) * 0.5 + 0.5) * rect.width();
    let x0 = mid_x.min(vx);
    let x1 = mid_x.max(vx);
    if x1 - x0 > 0.5 {
        p.rect_filled(
            Rect::from_min_max(egui::pos2(x0, rect.min.y + 1.5 * scale), egui::pos2(x1, rect.max.y - 1.5 * scale)),
            1.0 * scale,
            accent_color(src_rgb, 235),
        );
    }
    p.rect_filled(
        Rect::from_center_size(egui::pos2(mid_x, rect.center().y), egui::vec2(scale.max(1.0), rect.height())),
        0.0,
        palette.border_strong,
    );
    p.rect_filled(
        Rect::from_center_size(egui::pos2(vx, rect.center().y), egui::vec2(2.6 * scale, rect.height() - 1.0 * scale)),
        0.5 * scale,
        palette.text_primary,
    );
    changed
}

enum KnobCtxAction {
    None,
    Reset,
    Paste(f32),
    TypeValue,
    Randomize(f32),
}

#[allow(clippy::too_many_arguments)]
fn draw_knob_context_menu(
    response: &egui::Response,
    menu_id: egui::Id,
    label: &str,
    readout: &str,
    cur_norm: f32,
    mod_target: Option<ModTarget>,
    assigned: &[ModRoute],
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> KnobCtxAction {
    let mut action = KnobCtxAction::None;
    let clip = knob_clipboard_get(&response.ctx);
    response.context_menu(|ui| {
        ui.set_min_width(214.0 * scale);
        ui.spacing_mut().item_spacing = egui::vec2(4.0 * scale, 5.0 * scale);

        // Styled Bayer header strip matching granos aesthetic
        let hdr_w = 214.0 * scale;
        let (hrect, _) = ui.allocate_exact_size(egui::vec2(hdr_w, 22.0 * scale), Sense::hover());
        let hp = ui.painter_at(hrect);
        hp.rect_filled(hrect, 2.0 * scale, palette.well_fill);
        paint_square_h_dither_fade(
            &hp,
            Rect::from_min_size(hrect.min, egui::vec2(hdr_w * 0.52, hrect.height())),
            accent_color(accent, if palette.is_dark { 58 } else { 42 }),
            scale,
        );
        hp.rect_filled(
            Rect::from_min_size(hrect.min, egui::vec2(3.0 * scale, hrect.height())),
            0.0,
            accent_color(accent, 255),
        );
        hp.text(
            egui::pos2(hrect.min.x + 9.0 * scale, hrect.center().y),
            egui::Align2::LEFT_CENTER,
            label.to_uppercase(),
            font_control(scale),
            palette.text_primary,
        );
        hp.text(
            egui::pos2(hrect.max.x - 7.0 * scale, hrect.center().y),
            egui::Align2::RIGHT_CENTER,
            readout,
            font_knob_value(scale),
            accent_color(accent, 255),
        );

        // Compact action chips: COPY / PASTE / RESET / TYPE / RND
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.5 * scale;
            if ctx_chip(ui, menu_id.with("cp"), tr_ctx(ui.ctx(), "COPY", "COPIAR"), accent, true, palette, scale).clicked() {
                knob_clipboard_set(ui.ctx(), cur_norm, readout.to_string());
                ui.close_menu();
            }
            let paste_lbl = tr_ctx(ui.ctx(), "PASTE", "PEGAR");
            let pb = ctx_chip(ui, menu_id.with("ps"), paste_lbl, accent, clip.is_some(), palette, scale);
            if let Some((_, ref prev)) = clip {
                if pb.hovered() {
                    set_hover_hint(ui.ctx(), paste_lbl, prev);
                }
            }
            if pb.clicked() {
                if let Some((cn, _)) = clip {
                    action = KnobCtxAction::Paste(cn);
                    ui.close_menu();
                }
            }
            if ctx_chip(ui, menu_id.with("rs"), tr_ctx(ui.ctx(), "RESET", "REINIC."), accent, true, palette, scale).clicked() {
                action = KnobCtxAction::Reset;
                ui.close_menu();
            }
            if ctx_chip(ui, menu_id.with("ty"), tr_ctx(ui.ctx(), "TYPE", "VALOR"), accent, true, palette, scale).clicked() {
                action = KnobCtxAction::TypeValue;
                ui.close_menu();
            }
            if ctx_chip(ui, menu_id.with("rn"), tr_ctx(ui.ctx(), "RND", "AZAR"), accent, true, palette, scale).clicked() {
                let seed = (ui.input(|i| i.time) * 10000.0) as u64 ^ menu_id.value();
                let mix = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let u = ((mix >> 32) as u32) as f32 / u32::MAX as f32;
                action = KnobCtxAction::Randomize(0.08 + u * 0.84);
                ui.close_menu();
            }
        });

        if let Some(target) = mod_target {
            let sep_r = ui.allocate_exact_size(egui::vec2(hdr_w, 4.0 * scale), Sense::hover()).0;
            ui.painter().line_segment(
                [egui::pos2(sep_r.min.x, sep_r.center().y), egui::pos2(sep_r.max.x, sep_r.center().y)],
                Stroke::new(scale.max(0.8), palette.border),
            );
            ui.label(
                egui::RichText::new(tr_ctx(ui.ctx(), "MODULATION", "MODULACIÓN"))
                    .font(font_micro(scale * 0.82))
                    .color(palette.text_muted),
            );

            if !assigned.is_empty() {
                for r in assigned {
                    let mut d = r.depth;
                    let srgb = r.source.accent_rgb();
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0 * scale;
                        let (trect, _) = ui.allocate_exact_size(egui::vec2(26.0 * scale, 14.0 * scale), Sense::hover());
                        ui.painter().rect_filled(trect, 2.0 * scale, accent_color(srgb, 230));
                        ui.painter().text(trect.center(), egui::Align2::CENTER_CENTER, r.source.short_tag(), font_micro(scale * 0.74), Color32::WHITE);
                        if draw_bipolar_mod_bar(ui, menu_id.with(("mb", r.source.short_tag())), &mut d, srgb, palette, 114.0 * scale, scale) {
                            push_ui_mod_action(ui.ctx(), UiModAction::SetDepth(r.source, target, d));
                        }
                        let (vrect, _) = ui.allocate_exact_size(egui::vec2(38.0 * scale, 14.0 * scale), Sense::hover());
                        ui.painter().text(vrect.center(), egui::Align2::CENTER_CENTER, format!("{:+.0}%", d * 100.0), font_micro(scale * 0.78), palette.text_secondary);
                        if ctx_chip(ui, menu_id.with(("rm", r.source.short_tag())), "x", [228.0, 86.0, 98.0], true, palette, scale * 0.88).clicked() {
                            push_ui_mod_action(ui.ctx(), UiModAction::RemoveRoute(r.source, target));
                        }
                    });
                }
                if ctx_chip(ui, menu_id.with("clr"), tr_ctx(ui.ctx(), "CLEAR MODS", "QUITAR MODS"), [228.0, 86.0, 98.0], true, palette, scale).clicked() {
                    push_ui_mod_action(ui.ctx(), UiModAction::ClearTarget(target));
                    ui.close_menu();
                }
            }

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.5 * scale;
                for src in [
                    ModSource::Macro(0),
                    ModSource::Macro(1),
                    ModSource::Macro(2),
                    ModSource::Macro(3),
                    ModSource::EnvFollow,
                ] {
                    let srgb = src.accent_rgb();
                    if ctx_chip(ui, menu_id.with(("as", src.short_tag())), &src.short_tag(), srgb, true, palette, scale).clicked() {
                        push_ui_mod_action(ui.ctx(), UiModAction::AddRoute(src, target, 0.35));
                        ui.close_menu();
                    }
                }
            });
        }

        ui.label(
            egui::RichText::new(tr_ctx(
                ui.ctx(),
                "Dbl-click: type · Ctrl+Click: reset · Alt+Click/Drag: mod",
                "Doble clic: escribir · Ctrl+Clic: reset · Alt+Clic/Arr.: mod",
            ))
            .font(font_micro(scale * 0.74))
            .color(palette.text_muted),
        );
    });
    action
}

const MOD_CTX_KEY: &str = "ofv_ui_mod_ctx";

#[derive(Clone, Debug)]
pub enum UiModAction {
    AddRoute(ModSource, ModTarget, f32),
    SetDepth(ModSource, ModTarget, f32),
    RemoveRoute(ModSource, ModTarget),
    ClearTarget(ModTarget),
    SetDragging(Option<ModSource>),
    ToggleLearn(ModSource),
    ClearLearn,
}

#[derive(Clone, Default)]
pub struct UiModContext {
    pub routes: Vec<ModRoute>,
    pub macro_vals: [f32; 4],
    pub env_val: f32,
    pub global_norms: Vec<f32>,
    pub fx_norms: Vec<(u64, f32, [f32; 8])>,
    pub dragging_source: Option<ModSource>,
    pub learn_source: Option<ModSource>,
    pub hovered_source: Option<ModSource>,
    pub pending_actions: Vec<UiModAction>,
}

pub fn set_ui_mod_ctx(ctx: &egui::Context, m: UiModContext) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(MOD_CTX_KEY), m));
}

pub fn get_ui_mod_ctx(ctx: &egui::Context) -> UiModContext {
    ctx.data(|d| d.get_temp::<UiModContext>(egui::Id::new(MOD_CTX_KEY)))
        .unwrap_or_default()
}

pub fn push_ui_mod_action(ctx: &egui::Context, action: UiModAction) {
    ctx.data_mut(|d| {
        let mut mc = d
            .get_temp::<UiModContext>(egui::Id::new(MOD_CTX_KEY))
            .unwrap_or_default();
        mc.pending_actions.push(action);
        d.insert_temp(egui::Id::new(MOD_CTX_KEY), mc);
    });
}

pub fn set_ui_mod_hovered_source(ctx: &egui::Context, src: Option<ModSource>) {
    ctx.data_mut(|d| {
        let mut mc = d
            .get_temp::<UiModContext>(egui::Id::new(MOD_CTX_KEY))
            .unwrap_or_default();
        mc.hovered_source = src;
        d.insert_temp(egui::Id::new(MOD_CTX_KEY), mc);
    });
}

pub fn take_ui_mod_actions(ctx: &egui::Context) -> Vec<UiModAction> {
    ctx.data_mut(|d| {
        let mut mc = d
            .get_temp::<UiModContext>(egui::Id::new(MOD_CTX_KEY))
            .unwrap_or_default();
        let out = std::mem::take(&mut mc.pending_actions);
        d.insert_temp(egui::Id::new(MOD_CTX_KEY), mc);
        out
    })
}

/// Draw colored outer modulation arcs, source badges, drop-target glow, Alt+Drag source,
/// and right-click modulation context menu for any knob matching `target`.
#[allow(clippy::too_many_arguments)]
fn handle_knob_modulation_overlay(
    ui: &mut egui::Ui,
    response: &egui::Response,
    rect: Rect,
    center: egui::Pos2,
    radius: f32,
    base_norm: f32,
    target: ModTarget,
    label: &str,
    hint: &str,
    _palette: &ThemePalette,
    scale: f32,
) {
    let mctx = get_ui_mod_ctx(ui.ctx());
    let mut g_arr = [0.0_f32; GLOBAL_MOD_COUNT];
    for (i, &v) in mctx.global_norms.iter().take(GLOBAL_MOD_COUNT).enumerate() {
        g_arr[i] = v;
    }

    // Check Alt+Drag or Alt+Click from THIS knob to initiate universal knob-to-knob modulation
    if response.drag_started() && ui.input(|i| i.modifiers.alt) {
        push_ui_mod_action(ui.ctx(), UiModAction::SetDragging(Some(ModSource::Param(target))));
    } else if response.clicked() && ui.input(|i| i.modifiers.alt) {
        push_ui_mod_action(ui.ctx(), UiModAction::ToggleLearn(ModSource::Param(target)));
    }

    let assign_src = mctx.dragging_source.or(mctx.learn_source);
    let pointer_down = ui.input(|i| i.pointer.primary_down());
    let ptr_pos = ui.input(|i| i.pointer.latest_pos());
    let is_hover_drop = ptr_pos.map_or(false, |p| rect.expand(4.0 * scale).contains(p));

    // Handle drop when dragging a modulation source onto this knob
    if let Some(src) = mctx.dragging_source {
        if src != ModSource::Param(target) && is_hover_drop {
            if !pointer_down {
                push_ui_mod_action(ui.ctx(), UiModAction::AddRoute(src, target, 0.35));
                push_ui_mod_action(ui.ctx(), UiModAction::SetDragging(None));
            }
        }
    }
    // Handle click when learn mode is active on a Macro/ENV pill
    if let Some(src) = mctx.learn_source {
        if response.clicked() && src != ModSource::Param(target) {
            push_ui_mod_action(ui.ctx(), UiModAction::AddRoute(src, target, 0.35));
            push_ui_mod_action(ui.ctx(), UiModAction::ClearLearn);
        }
    }

    let assigned: Vec<ModRoute> = mctx
        .routes
        .iter()
        .copied()
        .filter(|r| r.target == target)
        .collect();

    let painter = ui.painter();
    let start_ang = 0.75 * PI;
    let sweep = 1.50 * PI;

    // Highlight knob if a compatible modulation source is being dragged/learned or its source is hovered
    let source_hl = mctx.hovered_source.and_then(|hs| {
        if assigned.iter().any(|r| r.source == hs) {
            Some(hs.accent_rgb())
        } else {
            None
        }
    });
    if let Some(rgb) = source_hl.or_else(|| {
        assign_src
            .filter(|&s| s != ModSource::Param(target) && (is_hover_drop || mctx.learn_source.is_some()))
            .map(|s| s.accent_rgb())
    }) {
        paint_square_radial_dither(
            painter,
            center,
            radius + 8.5 * scale,
            accent_color(rgb, if is_hover_drop { 155 } else { 88 }),
            scale,
        );
    }

    // Draw outer modulation ring(s) showing exact live effective range
    if !assigned.is_empty() {
        let mut cur_norm = base_norm;
        for (ri, r) in assigned.iter().take(3).enumerate() {
            let src_val = read_source_value(r.source, &mctx.macro_vals, mctx.env_val, &g_arr, &mctx.fx_norms);
            let next_norm = (cur_norm + src_val * r.depth).clamp(0.0, 1.0);
            let a0 = start_ang + sweep * cur_norm;
            let a1 = start_ang + sweep * next_norm;
            let ring_r = radius + (3.2 + ri as f32 * 1.4) * scale;
            let rgb = r.source.accent_rgb();
            // Subtle ghost track showing max possible reach
            let max_norm = (cur_norm + r.depth).clamp(0.0, 1.0);
            draw_arc(
                painter,
                center,
                ring_r,
                start_ang + sweep * cur_norm.min(max_norm),
                start_ang + sweep * cur_norm.max(max_norm),
                Stroke::new(1.1 * scale, accent_color(rgb, 85)),
                16,
            );
            // Crisp bright live modulated span
            draw_arc(
                painter,
                center,
                ring_r,
                a0.min(a1),
                a0.max(a1),
                Stroke::new(2.0 * scale, accent_color(rgb, 250)),
                16,
            );
            cur_norm = next_norm;
        }

        // Top-right colored source badge pill
        let first = assigned[0];
        let tag = if assigned.len() == 1 {
            first.source.short_tag()
        } else {
            format!("+{}", assigned.len())
        };
        let b_pos = egui::pos2(rect.max.x - 2.0 * scale, rect.min.y + 1.0 * scale);
        let b_rect = Rect::from_center_size(
            egui::pos2(b_pos.x - 8.0 * scale, b_pos.y + 5.0 * scale),
            egui::vec2(17.0 * scale, 10.0 * scale),
        );
        painter.rect_filled(b_rect, 2.0 * scale, accent_color(first.source.accent_rgb(), 238));
        painter.text(
            b_rect.center(),
            egui::Align2::CENTER_CENTER,
            tag,
            font_micro(scale * 0.64),
            Color32::WHITE,
        );

        // Append active modulation info to top Hover Info Strip
        if response.hovered() || response.dragged() {
            let summary = assigned
                .iter()
                .map(|r| format!("{} {:+.0}%", r.source.short_tag(), r.depth * 100.0))
                .collect::<Vec<_>>()
                .join(", ");
            let msg = if hint.is_empty() {
                format!("Mod: {summary}")
            } else {
                format!("{hint} · [{summary}]")
            };
            set_hover_hint(ui.ctx(), label, &msg);
        }
    }
}

/// Uniform rotary arc knob visual: solid clean dial at rest + real-time
/// world-grid-aligned 1:1 square-pixel Bayer 4x4 proximity dither overlay.
#[allow(clippy::too_many_arguments)]
fn paint_animated_knob_visual(
    ui: &egui::Ui,
    rect: Rect,
    id: egui::Id,
    norm: f32,
    label: &str,
    readout: &str,
    hovered: bool,
    dragging: bool,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> (egui::Pos2, f32) {
    let diameter = KNOB_DIAMETER * scale;
    let active = hovered || dragging;
    let reduce = is_reduce_motion(ui.ctx());
    let hover_t = ui.ctx().animate_bool_with_time(id.with("h"), active, anim_time(ui.ctx(), 0.14));
    let drag_t = ui.ctx().animate_bool_with_time(id.with("d"), dragging, anim_time(ui.ctx(), 0.10));
    let anim_norm = ui
        .ctx()
        .animate_value_with_time(id.with("v"), norm.clamp(0.0, 1.0), anim_time(ui.ctx(), 0.06));
    let time = ui.input(|i| i.time) as f32;

    let painter = ui.painter();
    let center = egui::pos2(rect.center().x, rect.min.y + diameter * 0.5 + 1.0 * scale);
    let radius = diameter * 0.43;

    // Clean solid dial body at rest (no baked static micro-dots)
    let body_col = lerp_color(palette.well_fill, palette.bg_elevated, hover_t * 0.55);
    painter.circle_filled(center, radius - 2.0 * scale, body_col);

    let start_ang = 0.75 * PI;
    let sweep = 1.50 * PI;
    draw_arc(
        painter,
        center,
        radius,
        start_ang,
        start_ang + sweep,
        Stroke::new(2.3 * scale, palette.border_strong),
        22,
    );

    let val_end = start_ang + sweep * anim_norm;
    draw_arc(
        painter,
        center,
        radius,
        start_ang,
        val_end,
        Stroke::new((2.5 + hover_t * 0.8 + drag_t * 0.5) * scale, accent_color(accent, 255)),
        24,
    );

    // Circular knob handle dot with smooth hover/drag lift
    let dot_pulse = if reduce { 0.0 } else { 0.16 * (time * 9.0).sin().abs() };
    let dot_r = (2.1 + hover_t * 0.65 + drag_t * (0.45 + dot_pulse)) * scale;
    let dot_pos = egui::pos2(
        center.x + val_end.cos() * (radius - 5.8 * scale),
        center.y + val_end.sin() * (radius - 5.8 * scale),
    );
    painter.circle_filled(
        dot_pos,
        dot_r,
        lerp_color(accent_color(accent, 255), palette.text_primary, (hover_t * 0.75 + drag_t * 0.25).min(1.0)),
    );

    // Real-time square-pixel Bayer 4x4 proximity overlay rendered OVER & around the knob
    let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
    paint_proximity_knob_dither(painter, center, radius, pointer_pos, dragging, accent, scale);

    // Crisp unified JetBrains Mono label & tabular readout
    painter.text(
        egui::pos2(rect.center().x, rect.min.y + 40.5 * scale),
        egui::Align2::CENTER_CENTER,
        label,
        font_knob_label(scale),
        lerp_color(palette.text_secondary, palette.text_primary, hover_t),
    );

    painter.text(
        egui::pos2(rect.center().x, rect.min.y + 51.0 * scale),
        egui::Align2::CENTER_CENTER,
        readout,
        font_knob_value(scale),
        lerp_color(palette.text_muted, accent_color(accent, 255), hover_t * 0.65),
    );
    (center, radius)
}

#[allow(clippy::too_many_arguments)]
pub fn ofv_knob<P: Param>(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    param: &P,
    setter: &ParamSetter,
    label: &str,
    hint: &str,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let readout = param.to_string();
    ofv_knob_readout_mod(
        ui,
        _dither_surface,
        param,
        setter,
        label,
        &readout,
        hint,
        None,
        accent,
        palette,
        scale,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn ofv_knob_mod<P: Param>(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    param: &P,
    setter: &ParamSetter,
    label: &str,
    hint: &str,
    mod_target: ModTarget,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let readout = param.to_string();
    ofv_knob_readout_mod(
        ui,
        _dither_surface,
        param,
        setter,
        label,
        &readout,
        hint,
        Some(mod_target),
        accent,
        palette,
        scale,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn ofv_knob_readout<P: Param>(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    param: &P,
    setter: &ParamSetter,
    label: &str,
    readout: &str,
    hint: &str,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    ofv_knob_readout_mod(
        ui,
        _dither_surface,
        param,
        setter,
        label,
        readout,
        hint,
        None,
        accent,
        palette,
        scale,
    );
}

/// Macro knob supporting normal drag/type/reset PLUS `Alt+Click` (learn) & `Alt+Drag` (cable).
#[allow(clippy::too_many_arguments)]
pub fn ofv_macro_knob<P: Param>(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    param: &P,
    setter: &ParamSetter,
    label: &str,
    hint: &str,
    macro_source: ModSource,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let readout = param.to_string();
    ofv_knob_readout_mod_inner(
        ui,
        dither_surface,
        param,
        setter,
        label,
        &readout,
        hint,
        None,
        Some(macro_source),
        accent,
        palette,
        scale,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn ofv_knob_readout_mod<P: Param>(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    param: &P,
    setter: &ParamSetter,
    label: &str,
    readout: &str,
    hint: &str,
    mod_target: Option<ModTarget>,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    ofv_knob_readout_mod_inner(
        ui,
        _dither_surface,
        param,
        setter,
        label,
        readout,
        hint,
        mod_target,
        None,
        accent,
        palette,
        scale,
    );
}

#[allow(clippy::too_many_arguments)]
fn ofv_knob_readout_mod_inner<P: Param>(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    param: &P,
    setter: &ParamSetter,
    label: &str,
    readout: &str,
    hint: &str,
    mod_target: Option<ModTarget>,
    source_only: Option<ModSource>,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let total_w = KNOB_SLOT_W * scale;
    let total_h = KNOB_SLOT_H * scale;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(total_w, total_h), Sense::click_and_drag());

    let norm = param.modulated_normalized_value();
    let default_norm = param.default_normalized_value();
    let alt_down = ui.input(|i| i.modifiers.alt);
    let ctrl_down = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
    let mctx_drag = get_ui_mod_ctx(ui.ctx()).dragging_source.is_some();
    let pitch_snap = is_pitch_knob_label(label);
    let speed_snap = is_speed_knob_label(label);
    let raw_drag_key = response.id.with("raw_drag_n");

    if !alt_down && !mctx_drag {
        if response.drag_started() {
            setter.begin_set_parameter(param);
            ui.ctx().data_mut(|d| d.insert_temp(raw_drag_key, norm));
        }
        if response.dragged() {
            let delta_y = response.drag_delta().y;
            if delta_y.abs() > 0.0 {
                let fine = ui.input(|i| i.modifiers.shift);
                let sens = if fine { 0.0016 } else { 0.0055 };
                let prev_raw: f32 = ui
                    .ctx()
                    .data(|d| d.get_temp(raw_drag_key).unwrap_or(norm));
                let next_raw = (prev_raw - delta_y * sens).clamp(0.0, 1.0);
                ui.ctx().data_mut(|d| d.insert_temp(raw_drag_key, next_raw));
                let next = if speed_snap && !fine {
                    const SPEED_TARGETS: &[f32] =
                        &[-2.0, -1.5, -1.0, -0.5, -0.25, 0.0, 0.25, 0.5, 1.0, 1.5, 2.0];
                    let raw_spd = -2.0 + next_raw * 4.0;
                    let snapped = apply_magnetic_targets_snap(raw_spd, SPEED_TARGETS, 0.065);
                    ((snapped + 2.0) / 4.0).clamp(0.0, 1.0)
                } else if pitch_snap && !fine {
                    let hi_st = parse_knob_numeric_input(&param.normalized_value_to_string(1.0, false))
                        .unwrap_or(24.0)
                        .abs();
                    let span_st = if hi_st > 18.0 { 48.0 } else { 24.0 };
                    let min_st = -0.5 * span_st;
                    let raw_st = min_st + next_raw * span_st;
                    let snapped = apply_magnetic_int_snap(raw_st, 0.22);
                    ((snapped - min_st) / span_st).clamp(0.0, 1.0)
                } else {
                    next_raw
                };
                setter.set_parameter_normalized(param, next);
            }
        }
        if response.drag_stopped() {
            setter.end_set_parameter(param);
        }
    }
    if response.clicked() && ctrl_down {
        setter.begin_set_parameter(param);
        setter.set_parameter_normalized(param, default_norm);
        setter.end_set_parameter(param);
    } else if response.double_clicked() {
        let clicked_text = response
            .interact_pointer_pos()
            .map(|p| p.y >= rect.min.y + (KNOB_DIAMETER + 1.0) * scale)
            .unwrap_or(false);
        if clicked_text {
            open_knob_editor(ui.ctx(), response.id, readout.trim().to_string());
        } else {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, default_norm);
            setter.end_set_parameter(param);
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            setter.begin_set_parameter(param);
            let next = (norm + scroll * 0.0018).clamp(0.0, 1.0);
            setter.set_parameter_normalized(param, next);
            setter.end_set_parameter(param);
        }
    }

    if let Some(Ok(txt)) = draw_inline_knob_editor(ui, response.id, rect, accent, palette, scale) {
        let next_norm = param.string_to_normalized_value(&txt).or_else(|| {
            parse_knob_numeric_input(&txt).and_then(|v| {
                param
                    .string_to_normalized_value(&format!("{v}"))
                    .or_else(|| {
                        let min_s = param.normalized_value_to_string(0.0, false);
                        let max_s = param.normalized_value_to_string(1.0, false);
                        let min_v = parse_knob_numeric_input(&min_s)?;
                        let max_v = parse_knob_numeric_input(&max_s)?;
                        if (max_v - min_v).abs() > 1e-5 {
                            Some(((v - min_v) / (max_v - min_v)).clamp(0.0, 1.0))
                        } else {
                            None
                        }
                    })
            })
        });
        if let Some(nn) = next_norm {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, nn.clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
    }

    let hovered = response.hovered();
    let dragging = response.dragged() && !alt_down;
    if (hovered || dragging) && !hint.is_empty() {
        set_hover_hint(ui.ctx(), label, hint);
    }

    // Macro knobs support Alt+Drag (cable) and Alt+Click (learn mode) directly!
    if let Some(msrc) = source_only {
        if response.drag_started() && alt_down {
            push_ui_mod_action(ui.ctx(), UiModAction::SetDragging(Some(msrc)));
        } else if response.clicked() && alt_down {
            push_ui_mod_action(ui.ctx(), UiModAction::ToggleLearn(msrc));
        }
    }

    let assigned_for_menu: Vec<ModRoute> = mod_target
        .map(|t| {
            get_ui_mod_ctx(ui.ctx())
                .routes
                .into_iter()
                .filter(|r| r.target == t)
                .collect()
        })
        .unwrap_or_default();
    match draw_knob_context_menu(
        &response,
        response.id,
        label,
        readout,
        norm,
        mod_target,
        &assigned_for_menu,
        accent,
        palette,
        scale,
    ) {
        KnobCtxAction::Reset => {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, default_norm);
            setter.end_set_parameter(param);
        }
        KnobCtxAction::Paste(nn) | KnobCtxAction::Randomize(nn) => {
            setter.begin_set_parameter(param);
            setter.set_parameter_normalized(param, nn.clamp(0.0, 1.0));
            setter.end_set_parameter(param);
        }
        KnobCtxAction::TypeValue => {
            open_knob_editor(ui.ctx(), response.id, readout.trim().to_string());
        }
        KnobCtxAction::None => {}
    }

    let (center, radius) = paint_animated_knob_visual(
        ui,
        rect,
        response.id,
        norm,
        label,
        readout,
        hovered,
        dragging,
        accent,
        palette,
        scale,
    );
    if let Some(target) = mod_target {
        handle_knob_modulation_overlay(
            ui,
            &response,
            rect,
            center,
            radius,
            norm,
            target,
            label,
            hint,
            palette,
            scale,
        );
    }
}

/// Uniform rotary arc knob for dynamic FX card raw `f32` values. Returns `true` when changed.
#[allow(clippy::too_many_arguments)]
pub fn ofv_float_knob(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    id: egui::Id,
    value: &mut f32,
    min: f32,
    max: f32,
    default: f32,
    label: &str,
    hint: &str,
    fmt: fn(f32) -> String,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> bool {
    ofv_float_knob_mod(
        ui,
        _dither_surface,
        id,
        value,
        min,
        max,
        default,
        label,
        hint,
        fmt,
        None,
        accent,
        palette,
        scale,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn ofv_float_knob_mod(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    id: egui::Id,
    value: &mut f32,
    min: f32,
    max: f32,
    default: f32,
    label: &str,
    hint: &str,
    fmt: fn(f32) -> String,
    mod_target: Option<ModTarget>,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> bool {
    let total_w = KNOB_SLOT_W * scale;
    let total_h = KNOB_SLOT_H * scale;
    let (rect, response) =
        ui.allocate_exact_size(egui::vec2(total_w, total_h), Sense::click_and_drag());

    let span = (max - min).max(1e-5);
    let norm = ((*value - min) / span).clamp(0.0, 1.0);
    let mut changed = false;
    let alt_down = ui.input(|i| i.modifiers.alt);
    let ctrl_down = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
    let mctx_drag = get_ui_mod_ctx(ui.ctx()).dragging_source.is_some();
    let pitch_snap = is_pitch_knob_label(label) && span >= 12.0 && span <= 48.0;
    let raw_drag_key = id.with("raw_drag_f");

    if !alt_down && !mctx_drag {
        if response.drag_started() {
            ui.ctx().data_mut(|d| d.insert_temp(raw_drag_key, *value));
        }
        if response.dragged() {
            let dy = response.drag_delta().y;
            if dy.abs() > 0.0 {
                let fine = ui.input(|i| i.modifiers.shift);
                let sens = if fine { 0.0016 } else { 0.006 };
                let prev_raw: f32 = ui
                    .ctx()
                    .data(|d| d.get_temp(raw_drag_key).unwrap_or(*value));
                let next_raw = (prev_raw - dy * sens * span).clamp(min, max);
                ui.ctx().data_mut(|d| d.insert_temp(raw_drag_key, next_raw));
                let next_v = if pitch_snap && !fine {
                    apply_magnetic_int_snap(next_raw, 0.22).clamp(min, max)
                } else {
                    next_raw
                };
                if (next_v - *value).abs() > 1e-6 {
                    *value = next_v;
                    changed = true;
                }
            }
        }
    }
    if response.clicked() && ctrl_down {
        *value = default.clamp(min, max);
        changed = true;
    } else if response.double_clicked() {
        let clicked_text = response
            .interact_pointer_pos()
            .map(|p| p.y >= rect.min.y + (KNOB_DIAMETER + 1.0) * scale)
            .unwrap_or(false);
        if clicked_text {
            open_knob_editor(ui.ctx(), id, fmt(*value).trim().to_string());
        } else {
            *value = default.clamp(min, max);
            changed = true;
        }
    }
    if response.hovered() {
        let scroll = ui.input(|i| i.smooth_scroll_delta.y);
        if scroll.abs() > 0.1 {
            let next_n = (norm + scroll * 0.0018).clamp(0.0, 1.0);
            *value = min + next_n * span;
            changed = true;
        }
    }

    if let Some(Ok(txt)) = draw_inline_knob_editor(ui, id, rect, accent, palette, scale) {
        if let Some(mut v) = parse_knob_numeric_input(&txt) {
            let is_pct = fmt(0.5).contains('%') && max <= 2.5;
            if is_pct && (txt.contains('%') || v.abs() > max + 1e-3 || v.abs() <= 100.0 && max <= 1.01) {
                // Convert human percentage input (e.g. "50" or "50%") into 0..1 when knob range is percentage
                if txt.contains('%') || v > 1.0001 || (min < 0.0 && v < -1.0001) {
                    v /= 100.0;
                }
            }
            *value = v.clamp(min, max);
            changed = true;
        }
    }

    let hovered = response.hovered();
    let dragging = response.dragged() && !alt_down;
    if (hovered || dragging) && !hint.is_empty() {
        set_hover_hint(ui.ctx(), label, hint);
    }

    let cur_norm_f = ((*value - min) / span).clamp(0.0, 1.0);
    let cur_readout_f = fmt(*value);
    let assigned_for_menu: Vec<ModRoute> = mod_target
        .map(|t| {
            get_ui_mod_ctx(ui.ctx())
                .routes
                .into_iter()
                .filter(|r| r.target == t)
                .collect()
        })
        .unwrap_or_default();
    match draw_knob_context_menu(
        &response,
        id,
        label,
        &cur_readout_f,
        cur_norm_f,
        mod_target,
        &assigned_for_menu,
        accent,
        palette,
        scale,
    ) {
        KnobCtxAction::Reset => {
            *value = default.clamp(min, max);
            changed = true;
        }
        KnobCtxAction::Paste(nn) | KnobCtxAction::Randomize(nn) => {
            *value = (min + nn.clamp(0.0, 1.0) * span).clamp(min, max);
            changed = true;
        }
        KnobCtxAction::TypeValue => {
            open_knob_editor(ui.ctx(), id, cur_readout_f.trim().to_string());
        }
        KnobCtxAction::None => {}
    }

    let final_val = *value;
    let final_norm = ((final_val - min) / span).clamp(0.0, 1.0);
    let readout = fmt(final_val);
    let (center, radius) = paint_animated_knob_visual(
        ui,
        rect,
        id,
        final_norm,
        label,
        &readout,
        hovered,
        dragging,
        accent,
        palette,
        scale,
    );
    if let Some(target) = mod_target {
        handle_knob_modulation_overlay(
            ui,
            &response,
            rect,
            center,
            radius,
            final_norm,
            target,
            label,
            hint,
            palette,
            scale,
        );
    }
    changed
}

fn draw_arc(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    start: f32,
    end: f32,
    stroke: Stroke,
    max_segs: usize,
) {
    let span = end - start;
    if span.abs() < 0.01 {
        return;
    }
    let segs = ((span.abs() / (1.5 * PI) * max_segs as f32).ceil() as usize).max(2);
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let a = start + span * (i as f32 / segs as f32);
        pts.push(egui::pos2(center.x + a.cos() * radius, center.y + a.sin() * radius));
    }
    painter.add(egui::Shape::line(pts, stroke));
}

/// Pill button using Bayer-feathered dissolve (`!bordered`) or crisp 1px stroke (`bordered`).
#[allow(clippy::too_many_arguments)]
pub fn ofv_pill_button(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    text: &str,
    active: bool,
    accent: [f32; 3],
    palette: &ThemePalette,
    height: f32,
    scale: f32,
    bordered: bool,
) -> egui::Response {
    let font = font_control(scale);
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), font.clone(), palette.text_primary);
    let pad_x = if bordered { 16.0 } else { 20.0 };
    let min_w = if bordered { 26.0 } else { 30.0 };
    let width = (galley.size().x + pad_x * scale).max(min_w * scale);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height * scale), Sense::click());

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), anim_time(ui.ctx(), 0.12));
    let active_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("a"), active, anim_time(ui.ctx(), 0.16));
    let press_t = ui.ctx().animate_bool_with_time(
        resp.id.with("p"),
        resp.is_pointer_button_down_on(),
        anim_time(ui.ctx(), 0.06),
    );

    let idle_fill = lerp_color(palette.well_fill, palette.bg_elevated, hover_t);
    let fill = lerp_color(idle_fill, accent_color(accent, 238), active_t);
    let text_col = lerp_color(
        lerp_color(palette.text_secondary, palette.text_primary, hover_t),
        Color32::WHITE,
        active_t,
    );

    let draw_rect = rect.translate(egui::vec2(0.0, press_t * 0.9 * scale));
    let painter = ui.painter();
    if bordered {
        let rounding = 2.5 * scale;
        painter.rect_filled(draw_rect, rounding, fill);
        let stroke_col = if active_t > 0.05 {
            accent_color(accent, 255)
        } else {
            lerp_color(palette.border_strong, accent_color(accent, 190), hover_t)
        };
        painter.rect_stroke(
            draw_rect,
            rounding,
            Stroke::new(1.0 * scale, stroke_col),
            egui::StrokeKind::Inside,
        );
    } else {
        let cell = (1.25 * scale).round().max(1.0);
        dither_surface.paint_pill_surface(ui.ctx(), painter, draw_rect, fill, cell);
    }
    painter.text(draw_rect.center(), egui::Align2::CENTER_CENTER, text, font, text_col);
    resp
}

/// Crisp geometric vector theme toggle button (sun / moon).
pub fn ofv_theme_toggle_button(
    ui: &mut egui::Ui,
    is_dark: bool,
    accent: [f32; 3],
    palette: &ThemePalette,
    height: f32,
    scale: f32,
) -> egui::Response {
    let sz = height * scale;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(sz + 4.0 * scale, sz), Sense::click());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            tr_ctx(ui.ctx(), "THEME", "TEMA"),
            tr_ctx(
                ui.ctx(),
                "Switch between Dark and Light modes",
                "Alterna entre modo claro y oscuro",
            ),
        );
    }
    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), anim_time(ui.ctx(), 0.12));
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        2.5 * scale,
        lerp_color(palette.well_fill, palette.bg_elevated, hover_t),
    );
    let col = lerp_color(palette.text_secondary, accent_color(accent, 255), hover_t);
    let c = rect.center();
    if is_dark {
        painter.circle_filled(c, 3.6 * scale, col);
        for i in 0..8 {
            let ang = i as f32 * PI * 0.25;
            let p0 = egui::pos2(c.x + ang.cos() * 5.2 * scale, c.y + ang.sin() * 5.2 * scale);
            let p1 = egui::pos2(c.x + ang.cos() * 7.2 * scale, c.y + ang.sin() * 7.2 * scale);
            painter.line_segment([p0, p1], Stroke::new(1.3 * scale, col));
        }
    } else {
        painter.circle_filled(c, 5.4 * scale, col);
        painter.circle_filled(
            egui::pos2(c.x + 2.4 * scale, c.y - 1.8 * scale),
            4.5 * scale,
            lerp_color(palette.well_fill, palette.bg_elevated, hover_t),
        );
    }
    resp
}

/// Borderless Bayer-feathered Freeze toggle button with crisp vector diamond indicator.
pub fn ofv_freeze_button(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    is_frozen: bool,
    accent: [f32; 3],
    palette: &ThemePalette,
    height: f32,
    scale: f32,
) -> egui::Response {
    let label = if is_frozen {
        tr_ctx(ui.ctx(), "FROZEN", "CONGELADO")
    } else {
        tr_ctx(ui.ctx(), "FREEZE", "CONGELAR")
    };
    let font = font_control(scale);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font.clone(), palette.text_primary);
    let w = galley.size().x + 32.0 * scale;
    let h = height * scale;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            tr_ctx(ui.ctx(), "FREEZE", "CONGELAR"),
            tr_ctx(
                ui.ctx(),
                "Lock the 12s buffer so incoming audio won't overwrite it",
                "Bloquea el buffer de 12s para que no se sobrescriba",
            ),
        );
    }

    let hover_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("h"), resp.hovered(), anim_time(ui.ctx(), 0.12));
    let active_t = ui
        .ctx()
        .animate_bool_with_time(resp.id.with("a"), is_frozen, anim_time(ui.ctx(), 0.16));
    let press_t = ui.ctx().animate_bool_with_time(
        resp.id.with("p"),
        resp.is_pointer_button_down_on(),
        anim_time(ui.ctx(), 0.06),
    );
    let fill = lerp_color(
        lerp_color(palette.well_fill, palette.bg_elevated, hover_t),
        accent_color(accent, 238),
        active_t,
    );
    let fg = lerp_color(
        lerp_color(palette.text_secondary, palette.text_primary, hover_t),
        Color32::WHITE,
        active_t,
    );

    let draw_rect = rect.translate(egui::vec2(0.0, press_t * 0.9 * scale));
    let painter = ui.painter();
    let cell = (1.25 * scale).round().max(1.0);
    dither_surface.paint_pill_surface(ui.ctx(), painter, draw_rect, fill, cell);

    let dc = egui::pos2(draw_rect.min.x + 13.0 * scale, draw_rect.center().y);
    let d = 3.8 * scale;
    painter.add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(dc.x, dc.y - d),
            egui::pos2(dc.x + d, dc.y),
            egui::pos2(dc.x, dc.y + d),
            egui::pos2(dc.x - d, dc.y),
        ],
        if is_frozen {
            Color32::WHITE
        } else {
            accent_color(accent, 220)
        },
        Stroke::NONE,
    ));

    painter.text(
        egui::pos2(draw_rect.min.x + 22.0 * scale, draw_rect.center().y),
        egui::Align2::LEFT_CENTER,
        label,
        font,
        fg,
    );
    resp
}

/// Project any 2D point `(px, py)` onto the triangle `(vc, vq, vs)` and return
/// exact normalized barycentric weights `(w_cloud, w_quantic, w_stretch)` summing to `1.0`.
/// Points outside the triangle clamp cleanly to the nearest point on its perimeter,
/// and a subtle vertex magnet makes pure `100%` corners effortless to hit.
pub fn project_point_to_triangle_barycentric(
    px: f32,
    py: f32,
    vc: egui::Pos2,
    vq: egui::Pos2,
    vs: egui::Pos2,
) -> (f32, f32, f32) {
    let raw_bary = |x: f32, y: f32| -> (f32, f32, f32) {
        let det = (vq.y - vs.y) * (vc.x - vs.x) + (vs.x - vq.x) * (vc.y - vs.y);
        if det.abs() < 1e-6 {
            return (1.0, 0.0, 0.0);
        }
        let inv = 1.0 / det;
        let bc = ((vq.y - vs.y) * (x - vs.x) + (vs.x - vq.x) * (y - vs.y)) * inv;
        let bq = ((vs.y - vc.y) * (x - vs.x) + (vc.x - vs.x) * (y - vs.y)) * inv;
        let bs = 1.0 - bc - bq;
        (bc, bq, bs)
    };

    let (mut bc, mut bq, mut bs) = raw_bary(px, py);
    if bc < 0.0 || bq < 0.0 || bs < 0.0 {
        let p = egui::pos2(px, py);
        let closest_on_seg = |a: egui::Pos2, b: egui::Pos2| -> egui::Pos2 {
            let ab = b - a;
            let len_sq = ab.length_sq();
            if len_sq < 1e-6 {
                return a;
            }
            let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
            a + ab * t
        };
        let c0 = closest_on_seg(vc, vq);
        let c1 = closest_on_seg(vq, vs);
        let c2 = closest_on_seg(vs, vc);
        let d0 = (p - c0).length_sq();
        let d1 = (p - c1).length_sq();
        let d2 = (p - c2).length_sq();
        let best = if d0 <= d1 && d0 <= d2 {
            c0
        } else if d1 <= d2 {
            c1
        } else {
            c2
        };
        let (nb_c, nb_q, nb_s) = raw_bary(best.x, best.y);
        bc = nb_c.max(0.0);
        bq = nb_q.max(0.0);
        bs = nb_s.max(0.0);
    }

    let sum = (bc + bq + bs).max(1e-6);
    bc /= sum;
    bq /= sum;
    bs /= sum;

    if bc > 0.965 {
        return (1.0, 0.0, 0.0);
    }
    if bq > 0.965 {
        return (0.0, 1.0, 0.0);
    }
    if bs > 0.965 {
        return (0.0, 0.0, 1.0);
    }
    (bc, bq, bs)
}

/// Compact 2D audio-reactive 1:1 square-pixel 4x4 Bayer ordered-dither Morph Triangle
/// mixing CLOUD (top, blue), QUANTIC (bottom-left, purple), and STRETCH (bottom-right, red)
/// simultaneously at 0 ms PDC. Active modes glow and blend; distant/unused modes dissolve
/// via Bayer dither into neutral gray.
pub struct MorphVisual {
    texture: Option<TextureHandle>,
    pixels: Vec<Color32>,
    last_size: [usize; 2],
    last_wc: f32,
    last_wq: f32,
    last_ws: f32,
    last_dark: bool,
    last_time: f64,
}

impl Default for MorphVisual {
    fn default() -> Self {
        Self::new()
    }
}

impl MorphVisual {
    pub fn new() -> Self {
        Self {
            texture: None,
            pixels: Vec::new(),
            last_size: [0, 0],
            last_wc: -1.0,
            last_wq: -1.0,
            last_ws: -1.0,
            last_dark: true,
            last_time: -1.0,
        }
    }

    pub fn invalidate_texture(&mut self) {
        self.texture = None;
        self.last_size = [0, 0];
        self.last_wc = -1.0;
        self.last_wq = -1.0;
        self.last_ws = -1.0;
        self.last_time = -1.0;
    }

    #[inline]
    fn write_weights(
        morph_param: &FloatParam,
        morph_b_param: &FloatParam,
        setter: &ParamSetter,
        wc: f32,
        ws: f32,
    ) {
        let m_a = (1.0 - wc.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        let m_b = (1.0 - ws.clamp(0.0, 1.0)).clamp(0.0, 1.0);
        setter.set_parameter_normalized(morph_param, m_a);
        setter.set_parameter_normalized(morph_b_param, m_b);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        _dither_surface: &mut DitherSurfacePainter,
        morph_param: &FloatParam,
        morph_b_param: &FloatParam,
        setter: &ParamSetter,
        cloud_rgb: [f32; 3],
        quantic_rgb: [f32; 3],
        stretch_rgb: [f32; 3],
        audio_bass: f32,
        audio_mid: f32,
        audio_treble: f32,
        palette: &ThemePalette,
        scale: f32,
    ) {
        let raw_a = morph_param.modulated_normalized_value().clamp(0.0, 1.0);
        let raw_b = morph_b_param.modulated_normalized_value().clamp(0.0, 1.0);
        let (w_c, w_q, w_s, _, _) = compute_3way_morph_weights(raw_a, raw_b);
        let energy = (audio_bass * 0.45 + audio_mid * 0.35 + audio_treble * 0.25).clamp(0.0, 1.0);
        let time = ui.input(|i| i.time);
        let reduce = is_reduce_motion(ui.ctx());

        let gray_rgb = if palette.is_dark {
            [110.0_f32, 118.0, 134.0]
        } else {
            [134.0_f32, 142.0, 158.0]
        };

        let area = ui.max_rect();
        let cx = area.center().x;
        let tri_top = area.min.y + 18.0 * scale;
        let tri_h = (area.height() - 34.0 * scale).clamp(48.0 * scale, 74.0 * scale);
        let tri_hw = ((area.width() - 20.0 * scale) * 0.5).clamp(32.0 * scale, 44.0 * scale);
        let vc = egui::pos2(cx, tri_top);
        let vq = egui::pos2(cx - tri_hw, tri_top + tri_h);
        let vs = egui::pos2(cx + tri_hw, tri_top + tri_h);

        let lbl_c_rect = Rect::from_center_size(
            egui::pos2(cx, area.min.y + 7.5 * scale),
            egui::vec2(52.0 * scale, 14.0 * scale),
        );
        let lbl_q_rect = Rect::from_min_max(
            egui::pos2(area.min.x, tri_top + tri_h + 2.0 * scale),
            egui::pos2(cx - 2.0 * scale, area.max.y),
        );
        let lbl_s_rect = Rect::from_min_max(
            egui::pos2(cx + 2.0 * scale, tri_top + tri_h + 2.0 * scale),
            egui::pos2(area.max.x, area.max.y),
        );

        let resp_c = ui.interact(lbl_c_rect, egui::Id::new("morph_tri_lbl_c"), Sense::click());
        let resp_q = ui.interact(lbl_q_rect, egui::Id::new("morph_tri_lbl_q"), Sense::click());
        let resp_s = ui.interact(lbl_s_rect, egui::Id::new("morph_tri_lbl_s"), Sense::click());

        let tri_hit_rect = Rect::from_min_max(
            egui::pos2(vq.x - 6.0 * scale, vc.y - 4.0 * scale),
            egui::pos2(vs.x + 6.0 * scale, vq.y + 4.0 * scale),
        );
        let resp = ui.interact(
            tri_hit_rect,
            egui::Id::new("morph_tri_pad"),
            Sense::click_and_drag(),
        );

        let snap_target = if resp_c.clicked() {
            Some((1.0, 0.0))
        } else if resp_q.clicked() {
            Some((0.0, 0.0))
        } else if resp_s.clicked() {
            Some((0.0, 1.0))
        } else {
            None
        };
        if let Some((tc, ts)) = snap_target {
            setter.begin_set_parameter(morph_param);
            setter.begin_set_parameter(morph_b_param);
            Self::write_weights(morph_param, morph_b_param, setter, tc, ts);
            setter.end_set_parameter(morph_param);
            setter.end_set_parameter(morph_b_param);
        }

        if resp.drag_started() {
            setter.begin_set_parameter(morph_param);
            setter.begin_set_parameter(morph_b_param);
        }
        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let (nc, _nq, ns) = project_point_to_triangle_barycentric(pos.x, pos.y, vc, vq, vs);
                Self::write_weights(morph_param, morph_b_param, setter, nc, ns);
            }
        }
        if resp.drag_stopped() {
            setter.end_set_parameter(morph_param);
            setter.end_set_parameter(morph_b_param);
        }
        if resp.double_clicked() {
            setter.begin_set_parameter(morph_param);
            setter.begin_set_parameter(morph_b_param);
            Self::write_weights(morph_param, morph_b_param, setter, 1.0 / 3.0, 1.0 / 3.0);
            setter.end_set_parameter(morph_param);
            setter.end_set_parameter(morph_b_param);
        } else if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let (nc, _nq, ns) = project_point_to_triangle_barycentric(pos.x, pos.y, vc, vq, vs);
                setter.begin_set_parameter(morph_param);
                setter.begin_set_parameter(morph_b_param);
                Self::write_weights(morph_param, morph_b_param, setter, nc, ns);
                setter.end_set_parameter(morph_param);
                setter.end_set_parameter(morph_b_param);
            }
        }

        let hovered = resp.hovered() || resp.dragged();
        if hovered || resp_c.hovered() || resp_q.hovered() || resp_s.hovered() {
            ui.ctx().set_cursor_icon(if hovered {
                CursorIcon::Grab
            } else {
                CursorIcon::PointingHand
            });
            let pc = (w_c * 100.0).round() as i32;
            let ps = (w_s * 100.0).round() as i32;
            let pq = (100 - pc - ps).max(0);
            let hint = if tr_ctx(ui.ctx(), "EN", "ES") == "ES" {
                format!("CLOUD {pc}% · QUANTIC {pq}% · STRETCH {ps}% (doble clic = 33/34/33)")
            } else {
                format!("CLOUD {pc}% · QUANTIC {pq}% · STRETCH {ps}% (dbl-click = 33/34/33)")
            };
            set_hover_hint(ui.ctx(), "MORPH", &hint);
        }

        let tex_rect = Rect::from_min_max(egui::pos2(vq.x, vc.y), egui::pos2(vs.x, vq.y));
        let cell = (2.0 * scale).round().max(2.0);
        let tex_w = ((tex_rect.width() / cell).round() as usize).clamp(24, 160);
        let tex_h = ((tex_rect.height() / cell).round() as usize).clamp(20, 140);
        let size_changed = self.last_size != [tex_w, tex_h];
        let anim_due = !reduce
            && (energy > 0.015 || resp.dragged())
            && (self.last_time < 0.0 || (time - self.last_time) >= 0.032);

        if self.texture.is_none()
            || size_changed
            || (w_c - self.last_wc).abs() > 0.002
            || (w_q - self.last_wq).abs() > 0.002
            || (w_s - self.last_ws).abs() > 0.002
            || palette.is_dark != self.last_dark
            || anim_due
        {
            if size_changed {
                self.last_size = [tex_w, tex_h];
                self.pixels.resize(tex_w * tex_h, Color32::TRANSPARENT);
            }
            self.last_wc = w_c;
            self.last_wq = w_q;
            self.last_ws = w_s;
            self.last_dark = palette.is_dark;
            self.last_time = time;

            let lvc = egui::pos2(0.5, 0.0);
            let lvq = egui::pos2(0.0, 1.0);
            let lvs = egui::pos2(1.0, 1.0);
            let lpuck = egui::pos2(
                w_c * lvc.x + w_q * lvq.x + w_s * lvs.x,
                w_c * lvc.y + w_q * lvq.y + w_s * lvs.y,
            );
            let det = (lvq.y - lvs.y) * (lvc.x - lvs.x) + (lvs.x - lvq.x) * (lvc.y - lvs.y);
            let inv_det = 1.0 / det;
            let t32 = time as f32;

            for y in 0..tex_h {
                let uy = (y as f32 + 0.5) / tex_h as f32;
                for x in 0..tex_w {
                    let ux = (x as f32 + 0.5) / tex_w as f32;
                    let bc =
                        ((lvq.y - lvs.y) * (ux - lvs.x) + (lvs.x - lvq.x) * (uy - lvs.y)) * inv_det;
                    let bq =
                        ((lvs.y - lvc.y) * (ux - lvs.x) + (lvc.x - lvs.x) * (uy - lvs.y)) * inv_det;
                    let bs = 1.0 - bc - bq;
                    let edge_min = bc.min(bq).min(bs);
                    if edge_min < -0.015 {
                        self.pixels[y * tex_w + x] = Color32::TRANSPARENT;
                        continue;
                    }

                    let bc_c = bc.max(0.0);
                    let bq_c = bq.max(0.0);
                    let bs_c = bs.max(0.0);
                    let bsum = (bc_c + bq_c + bs_c).max(1e-5);
                    let nc = bc_c / bsum;
                    let nq = bq_c / bsum;
                    let ns = bs_c / bsum;

                    let spatial_rgb = [
                        nc * cloud_rgb[0] + nq * quantic_rgb[0] + ns * stretch_rgb[0],
                        nc * cloud_rgb[1] + nq * quantic_rgb[1] + ns * stretch_rgb[1],
                        nc * cloud_rgb[2] + nq * quantic_rgb[2] + ns * stretch_rgb[2],
                    ];

                    let dx = ux - lpuck.x;
                    let dy = uy - lpuck.y;
                    let dist = (dx * dx + dy * dy).sqrt();
                    let prox = (1.0 - dist / 0.78).clamp(0.0, 1.0).powf(1.25);
                    let active_w = (nc * w_c + nq * w_q + ns * w_s).clamp(0.0, 1.0);
                    let ripple = if reduce {
                        0.0
                    } else {
                        ((dist * 16.0 - t32 * (3.2 + energy * 7.5)).sin() * 0.5 + 0.5)
                            * energy
                            * 0.22
                    };
                    let color_str = (prox * 0.72 + active_w.sqrt() * 0.36 + ripple).clamp(0.0, 1.0);
                    let thr = BAYER_4X4[((y & 3) << 2) + (x & 3)];

                    let edge_cov = ((edge_min + 0.015) / 0.085).clamp(0.0, 1.0);
                    let fill_cov = (0.34 + color_str * 0.66) * edge_cov;
                    if fill_cov <= thr {
                        self.pixels[y * tex_w + x] = Color32::TRANSPARENT;
                    } else {
                        let use_color = color_str > thr * 0.90;
                        let rgb = if use_color {
                            let sat = 0.24 + 0.76 * color_str;
                            [
                                gray_rgb[0] + (spatial_rgb[0] - gray_rgb[0]) * sat,
                                gray_rgb[1] + (spatial_rgb[1] - gray_rgb[1]) * sat,
                                gray_rgb[2] + (spatial_rgb[2] - gray_rgb[2]) * sat,
                            ]
                        } else {
                            gray_rgb
                        };
                        let alpha = if use_color {
                            (130.0 + color_str * 125.0).clamp(80.0, 255.0) as u8
                        } else {
                            (58.0 + (1.0 - dist).clamp(0.0, 1.0) * 62.0).clamp(42.0, 140.0) as u8
                        };
                        self.pixels[y * tex_w + x] = accent_color(rgb, alpha);
                    }
                }
            }
            let img = ColorImage {
                size: [tex_w, tex_h],
                pixels: self.pixels.clone(),
            };
            let opts = TextureOptions {
                magnification: TextureFilter::Nearest,
                minification: TextureFilter::Nearest,
                wrap_mode: TextureWrapMode::ClampToEdge,
                ..Default::default()
            };
            if size_changed || self.texture.is_none() {
                self.texture = Some(ui.ctx().load_texture("ofv_morph_dither", img, opts));
            } else if let Some(tex) = &mut self.texture {
                tex.set(img, opts);
            }
        }

        let painter = ui.painter();
        painter.add(egui::Shape::convex_polygon(
            vec![vc, vq, vs],
            palette.well_fill,
            Stroke::NONE,
        ));
        if let Some(tex) = &self.texture {
            painter.image(
                tex.id(),
                tex_rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        let edge_stroke = |rgb_a: [f32; 3], rgb_b: [f32; 3], wa: f32, wb: f32| {
            let act = (wa + wb).clamp(0.0, 1.0);
            let mix = [
                (rgb_a[0] * (wa + 0.05) + rgb_b[0] * (wb + 0.05)) / (wa + wb + 0.10),
                (rgb_a[1] * (wa + 0.05) + rgb_b[1] * (wb + 0.05)) / (wa + wb + 0.10),
                (rgb_a[2] * (wa + 0.05) + rgb_b[2] * (wb + 0.05)) / (wa + wb + 0.10),
            ];
            let col = lerp_color(palette.border_strong, accent_color(mix, 210), act * 0.75);
            Stroke::new(1.0 * scale, col)
        };
        painter.line_segment([vc, vq], edge_stroke(cloud_rgb, quantic_rgb, w_c, w_q));
        painter.line_segment([vq, vs], edge_stroke(quantic_rgb, stretch_rgb, w_q, w_s));
        painter.line_segment([vs, vc], edge_stroke(stretch_rgb, cloud_rgb, w_s, w_c));

        for (vpos, vrgb, vw) in [
            (vc, cloud_rgb, w_c),
            (vq, quantic_rgb, w_q),
            (vs, stretch_rgb, w_s),
        ] {
            let col = lerp_color(
                accent_color(gray_rgb, 180),
                accent_color(vrgb, 255),
                vw.powf(0.55),
            );
            painter.circle_filled(vpos, (2.2 + vw * 1.1) * scale, col);
        }

        let anim_wc = ui.ctx().animate_value_with_time(
            resp.id.with("wc"),
            w_c,
            if resp.dragged() { 0.0 } else { anim_time(ui.ctx(), 0.08) },
        );
        let anim_wq = ui.ctx().animate_value_with_time(
            resp.id.with("wq"),
            w_q,
            if resp.dragged() { 0.0 } else { anim_time(ui.ctx(), 0.08) },
        );
        let anim_ws = (1.0 - anim_wc - anim_wq).clamp(0.0, 1.0);
        let puck = egui::pos2(
            anim_wc * vc.x + anim_wq * vq.x + anim_ws * vs.x,
            anim_wc * vc.y + anim_wq * vq.y + anim_ws * vs.y,
        );
        let puck_rgb = [
            w_c * cloud_rgb[0] + w_q * quantic_rgb[0] + w_s * stretch_rgb[0],
            w_c * cloud_rgb[1] + w_q * quantic_rgb[1] + w_s * stretch_rgb[1],
            w_c * cloud_rgb[2] + w_q * quantic_rgb[2] + w_s * stretch_rgb[2],
        ];
        let hover_t = ui.ctx().animate_bool_with_time(
            resp.id.with("h"),
            hovered,
            anim_time(ui.ctx(), 0.14),
        );
        paint_square_radial_dither(
            painter,
            puck,
            (9.5 + hover_t * 4.5 + energy * 2.5) * scale,
            accent_color(puck_rgb, (105.0 + hover_t * 90.0) as u8),
            scale,
        );
        let puck_r = (4.2 + hover_t * 1.1) * scale;
        painter.circle_filled(puck, puck_r, accent_color(puck_rgb, 255));
        painter.circle_stroke(puck, puck_r, Stroke::new(1.35 * scale, palette.text_primary));

        let lbl_col = |vrgb: [f32; 3], vw: f32, hov: bool| {
            let k = (vw.powf(0.55) + if hov { 0.35 } else { 0.0 }).clamp(0.0, 1.0);
            lerp_color(palette.text_muted, accent_color(vrgb, 255), k)
        };
        let lbl_font = font_micro(scale * 0.86);
        painter.text(
            lbl_c_rect.center(),
            egui::Align2::CENTER_CENTER,
            "CLOUD",
            lbl_font.clone(),
            lbl_col(cloud_rgb, w_c, resp_c.hovered()),
        );
        painter.text(
            egui::pos2(lbl_q_rect.min.x + 1.0 * scale, lbl_q_rect.center().y),
            egui::Align2::LEFT_CENTER,
            "QUANTIC",
            lbl_font.clone(),
            lbl_col(quantic_rgb, w_q, resp_q.hovered()),
        );
        painter.text(
            egui::pos2(lbl_s_rect.max.x - 1.0 * scale, lbl_s_rect.center().y),
            egui::Align2::RIGHT_CENTER,
            "STRETCH",
            lbl_font,
            lbl_col(stretch_rgb, w_s, resp_s.hovered()),
        );
    }
}

/// Compact borderless dropdown selector for `EnumParam`s.
#[allow(clippy::too_many_arguments)]
pub fn ofv_enum_combo<T: Enum + PartialEq + 'static>(
    ui: &mut egui::Ui,
    id: &str,
    label: &str,
    hint: &str,
    param: &EnumParam<T>,
    setter: &ParamSetter,
    width: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let current = param.value();
    let idx = current.to_index();
    let variants = T::variants();
    let cur_name = variants.get(idx).copied().unwrap_or("-");

    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0 * scale;
        if !label.is_empty() {
            ui.label(
                egui::RichText::new(label)
                    .font(font_knob_label(scale))
                    .color(palette.text_muted),
            );
        }
        let cb = egui::ComboBox::from_id_salt(id)
            .selected_text(
                egui::RichText::new(cur_name)
                    .font(font_control(scale))
                    .color(palette.text_primary),
            )
            .width(width * scale)
            .height(220.0 * scale)
            .show_ui(ui, |ui| {
                for (vi, &vname) in variants.iter().enumerate() {
                    let selected = vi == idx;
                    let text = egui::RichText::new(vname)
                        .font(font_control(scale))
                        .color(if selected {
                            accent_color(accent, 255)
                        } else {
                            palette.text_primary
                        });
                    if ui.selectable_label(selected, text).clicked() {
                        setter.begin_set_parameter(param);
                        setter.set_parameter(param, T::from_index(vi));
                        setter.end_set_parameter(param);
                    }
                }
            });
        if cb.response.hovered() && !hint.is_empty() {
            set_hover_hint(ui.ctx(), label, hint);
        }
        let ch = ui.ctx().animate_bool_with_time(
            cb.response.id.with("cb_h"),
            cb.response.hovered(),
            anim_time(ui.ctx(), 0.12),
        );
        if ch > 0.02 {
            let r = cb.response.rect;
            ui.painter().rect_filled(
                Rect::from_center_size(
                    egui::pos2(r.center().x, r.max.y - 0.8 * scale),
                    egui::vec2((r.width() - 4.0 * scale) * ch, 1.5 * scale),
                ),
                0.0,
                accent_color(accent, (ch * 220.0) as u8),
            );
        }
    });
}

/// Compact borderless dropdown selector for raw enum values inside FX cards.
#[allow(clippy::too_many_arguments)]
pub fn ofv_raw_enum_combo<T: Enum + PartialEq + Copy + 'static>(
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut T,
    width: f32,
    hint_title: &str,
    hint: &str,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> bool {
    let idx = value.to_index();
    let variants = T::variants();
    let cur_name = variants.get(idx).copied().unwrap_or("-");
    let mut changed = false;
    let cb = egui::ComboBox::from_id_salt(id)
        .selected_text(
            egui::RichText::new(cur_name)
                .font(font_control(scale))
                .color(palette.text_primary),
        )
        .width(width * scale)
        .height(220.0 * scale)
        .show_ui(ui, |ui| {
            for (vi, &vname) in variants.iter().enumerate() {
                let selected = vi == idx;
                let text = egui::RichText::new(vname)
                    .font(font_control(scale))
                    .color(if selected {
                        accent_color(accent, 255)
                    } else {
                        palette.text_primary
                    });
                if ui.selectable_label(selected, text).clicked() {
                    *value = T::from_index(vi);
                    changed = true;
                }
            }
        });
    if cb.response.hovered() && !hint.is_empty() {
        set_hover_hint(ui.ctx(), hint_title, hint);
    }
    let ch = ui.ctx().animate_bool_with_time(
        id.with("rcb_h"),
        cb.response.hovered(),
        anim_time(ui.ctx(), 0.12),
    );
    if ch > 0.02 {
        let r = cb.response.rect;
        ui.painter().rect_filled(
            Rect::from_center_size(
                egui::pos2(r.center().x, r.max.y - 0.8 * scale),
                egui::vec2((r.width() - 4.0 * scale) * ch, 1.5 * scale),
            ),
            0.0,
            accent_color(accent, (ch * 220.0) as u8),
        );
    }
    changed
}

/// Fill beneath a curve using dense 4x4 Bayer ordered dithering (batched into 1 Mesh).
fn paint_bayer_curve_fill(
    painter: &egui::Painter,
    rect: Rect,
    eval_y: impl Fn(f32) -> f32,
    accent: [f32; 3],
    scale: f32,
    base_alpha: f32,
) {
    let cell = (2.2 * scale).round().max(2.0);
    let cols = ((rect.width() / cell).floor() as usize).max(2);
    let bot = rect.max.y;
    let sz = egui::vec2(cell, cell);
    let mut mesh = egui::Mesh::default();
    for c in 0..cols {
        let t = c as f32 / (cols - 1) as f32;
        let x = rect.min.x + c as f32 * cell;
        let top_y = eval_y(t).clamp(rect.min.y, bot);
        let span = (bot - top_y).max(1.0);
        let rows = (span / cell).floor() as usize;
        for r in 0..rows {
            let y = top_y + r as f32 * cell;
            let f = 1.0 - (r as f32 / rows.max(1) as f32);
            let cov = 0.14 + f * f * 0.86;
            let thr = BAYER_4X4[((r & 3) << 2) + (c & 3)];
            if cov > thr {
                let alpha = (base_alpha * (0.35 + f * 0.65)).clamp(16.0, 220.0) as u8;
                push_solid_quad(
                    &mut mesh,
                    Rect::from_min_size(egui::pos2(x, y), sz),
                    accent_color(accent, alpha),
                );
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// Borderless interactive graphical Grain Envelope editor with dense Bayer 4x4 dithered fill.
#[allow(clippy::too_many_arguments)]
pub fn ofv_grain_envelope_editor(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    id_salt: &str,
    preset_param: &EnumParam<GrainEnvPreset>,
    attack_param: &FloatParam,
    hold_param: &FloatParam,
    curve_param: &FloatParam,
    setter: &ParamSetter,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0 * scale;
            ui.label(
                egui::RichText::new(tr_ctx(ui.ctx(), "GRAIN SHAPE", "FORMA GRANO"))
                    .font(font_section(scale))
                    .color(palette.text_secondary),
            );
            let cur_preset = preset_param.value();
            let cur_idx = cur_preset.to_index();
            let variants = GrainEnvPreset::variants();
            let cur_name = variants.get(cur_idx).copied().unwrap_or("Hann");
            egui::ComboBox::from_id_salt(id_salt)
                .selected_text(
                    egui::RichText::new(cur_name)
                        .font(font_control(scale))
                        .color(palette.text_primary),
                )
                .width(66.0 * scale)
                .height(190.0 * scale)
                .show_ui(ui, |ui| {
                    for (vi, &vname) in variants.iter().enumerate() {
                        let p = GrainEnvPreset::from_index(vi);
                        if ui
                            .selectable_label(
                                vi == cur_idx,
                                egui::RichText::new(vname).font(font_control(scale)),
                            )
                            .clicked()
                        {
                            setter.begin_set_parameter(preset_param);
                            setter.set_parameter(preset_param, p);
                            setter.end_set_parameter(preset_param);
                            if p != GrainEnvPreset::Custom {
                                let (a, h, c) = grain_env_preset_values(p);
                                setter.begin_set_parameter(attack_param);
                                setter.set_parameter(attack_param, a);
                                setter.end_set_parameter(attack_param);
                                setter.begin_set_parameter(hold_param);
                                setter.set_parameter(hold_param, h);
                                setter.end_set_parameter(hold_param);
                                setter.begin_set_parameter(curve_param);
                                setter.set_parameter(curve_param, c);
                                setter.end_set_parameter(curve_param);
                            }
                        }
                    }
                });
        });
        ui.add_space(4.0 * scale);

        let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
        let mut atk = attack_param.value();
        let mut hold = hold_param.value();
        let mut curve = curve_param.value();

        if resp.hovered() || resp.dragged() {
            set_hover_hint(
                ui.ctx(),
                tr_ctx(ui.ctx(), "GRAIN SHAPE", "FORMA DEL GRANO"),
                tr_ctx(
                    ui.ctx(),
                    "Drag handles/canvas to sculpt grain attack, hold plateau, and slope curve",
                    "Arrastra los nodos para moldear ataque, sostén y curva del grano",
                ),
            );
        }

        if resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let nx = ((pos.x - rect.min.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
                let ny = (1.0 - (pos.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
                if ny > 0.68 {
                    let avail = (1.0 - hold).max(0.06);
                    let a_end = atk * avail;
                    if (nx - (a_end + hold)).abs() < (nx - a_end).abs() && nx > a_end {
                        hold = (nx - a_end).clamp(0.0, 0.90);
                    } else {
                        atk = (nx / avail).clamp(0.02, 0.95);
                    }
                } else {
                    atk =
                        (atk + resp.drag_delta().x / rect.width().max(1.0) * 1.4).clamp(0.02, 0.95);
                    curve = (curve - resp.drag_delta().y / rect.height().max(1.0) * 2.2)
                        .clamp(-1.0, 1.0);
                }

                setter.begin_set_parameter(preset_param);
                setter.set_parameter(preset_param, GrainEnvPreset::Custom);
                setter.end_set_parameter(preset_param);
                setter.begin_set_parameter(attack_param);
                setter.set_parameter(attack_param, atk);
                setter.end_set_parameter(attack_param);
                setter.begin_set_parameter(hold_param);
                setter.set_parameter(hold_param, hold);
                setter.end_set_parameter(hold_param);
                setter.begin_set_parameter(curve_param);
                setter.set_parameter(curve_param, curve);
                setter.end_set_parameter(curve_param);
            }
        }

        let hover_t = ui.ctx().animate_bool_with_time(
            resp.id.with("h"),
            resp.hovered() || resp.dragged(),
            anim_time(ui.ctx(), 0.14),
        );
        let env_t = if resp.dragged() {
            0.0
        } else {
            anim_time(ui.ctx(), 0.18)
        };
        let d_atk = ui.ctx().animate_value_with_time(resp.id.with("da"), atk, env_t);
        let d_hold = ui.ctx().animate_value_with_time(resp.id.with("dh"), hold, env_t);
        let d_curve = ui.ctx().animate_value_with_time(resp.id.with("dc"), curve, env_t);
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

        let pad = 5.0 * scale;
        let inner = rect.shrink2(egui::vec2(pad, pad));
        paint_bayer_curve_fill(
            &painter,
            inner,
            |t| {
                let v = eval_grain_envelope(t, d_atk, d_hold, d_curve);
                inner.max.y - v * inner.height()
            },
            accent,
            scale,
            115.0 + hover_t * 50.0,
        );

        let segs = 36usize;
        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let t = i as f32 / segs as f32;
            let v = eval_grain_envelope(t, d_atk, d_hold, d_curve);
            pts.push(egui::pos2(
                inner.min.x + t * inner.width(),
                inner.max.y - v * inner.height(),
            ));
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(2.0 * scale, accent_color(accent, 255)),
        ));

        let avail = (1.0 - d_hold).max(0.04);
        let a_end = (d_atk * avail).clamp(0.01, avail - 0.01);
        let d_start = (a_end + d_hold).clamp(a_end, 0.99);
        let p1 = egui::pos2(inner.min.x + a_end * inner.width(), inner.min.y);
        let p2 = egui::pos2(inner.min.x + d_start * inner.width(), inner.min.y);
        let h_sz = (5.5 + hover_t * 1.4) * scale;
        if hover_t > 0.02 {
            paint_square_radial_dither(
                &painter,
                p1,
                9.0 * scale,
                accent_color(accent, (hover_t * 115.0) as u8),
                scale,
            );
            if d_hold > 0.02 {
                paint_square_radial_dither(
                    &painter,
                    p2,
                    9.0 * scale,
                    accent_color(accent, (hover_t * 115.0) as u8),
                    scale,
                );
            }
        }
        painter.rect_filled(
            Rect::from_center_size(p1, egui::vec2(h_sz, h_sz)),
            0.0,
            palette.text_primary,
        );
        if d_hold > 0.02 {
            painter.rect_filled(
                Rect::from_center_size(p2, egui::vec2(h_sz, h_sz)),
                0.0,
                palette.text_primary,
            );
        }
    });
}

/// Borderless 2D pixel-art Spectral Paint Canvas (`24x12`) with concise non-clipping tool row.
#[allow(clippy::too_many_arguments)]
pub fn ofv_spectral_paint_canvas(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    id: egui::Id,
    grid: &mut PaintGrid,
    scan_phase: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) -> bool {
    let mut changed = false;
    let erase_id = id.with("erase_tool");
    let mut erase_mode = ui.data_mut(|d| d.get_temp::<bool>(erase_id).unwrap_or(false));

    ui.allocate_ui(egui::vec2(size.x, size.y + 19.0 * scale), |ui| {
        ui.set_width(size.x);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0 * scale;
                let bw = ((size.x - 18.0 * scale) / 7.0).max(24.0 * scale);
                let bh = 16.0 * scale;
                let tools: [(&str, bool, Option<fn() -> PaintGrid>, Option<[f32; 3]>); 7] = [
                    ("DRW", !erase_mode, None, None),
                    ("ERS", erase_mode, None, Some([226.0, 86.0, 96.0])),
                    ("WV", false, Some(paint_grid_wave), None),
                    ("DG", false, Some(paint_grid_diag), None),
                    ("CK", false, Some(paint_grid_checker), None),
                    ("FL", false, Some(paint_grid_full), None),
                    ("CL", false, None, None),
                ];
                let _ = paint_grid_bands;
                for (ti, (lbl, act, gen, custom_acc)) in tools.into_iter().enumerate() {
                    let (brect, bresp) =
                        ui.allocate_exact_size(egui::vec2(bw, bh), Sense::click());
                    let ht = ui.ctx().animate_bool_with_time(
                        bresp.id.with("h"),
                        bresp.hovered(),
                        anim_time(ui.ctx(), 0.12),
                    );
                    let a_rgb = custom_acc.unwrap_or(accent);
                    let fill = if act {
                        accent_color(a_rgb, 232)
                    } else {
                        lerp_color(palette.well_fill, palette.bg_elevated, ht)
                    };
                    let fg = if act {
                        Color32::WHITE
                    } else {
                        lerp_color(palette.text_secondary, palette.text_primary, ht)
                    };
                    ui.painter().rect_filled(brect, 2.0 * scale, fill);
                    ui.painter().text(
                        brect.center(),
                        egui::Align2::CENTER_CENTER,
                        lbl,
                        font_micro(scale),
                        fg,
                    );
                    if bresp.hovered() {
                        let (title, desc) = match ti {
                            0 => (
                                tr_ctx(ui.ctx(), "DRAW TOOL", "DIBUJAR"),
                                tr_ctx(ui.ctx(), "Paint active frequency bands onto the spectral matrix", "Pinta bandas de frecuencia activas en la matriz espectral"),
                            ),
                            1 => (
                                tr_ctx(ui.ctx(), "ERASE TOOL", "BORRAR"),
                                tr_ctx(ui.ctx(), "Erase cells from the spectral paint matrix", "Borra celdas de la matriz de pintura espectral"),
                            ),
                            2 => (
                                tr_ctx(ui.ctx(), "WAVE PATTERN", "PATRÓN ONDA"),
                                tr_ctx(ui.ctx(), "Stamp a smooth sine-wave spectral mask", "Aplica una máscara espectral en forma de onda"),
                            ),
                            3 => (
                                tr_ctx(ui.ctx(), "DIAGONAL PATTERN", "PATRÓN DIAGONAL"),
                                tr_ctx(ui.ctx(), "Stamp a rising diagonal spectral sweep", "Aplica un barrido espectral diagonal ascendente"),
                            ),
                            4 => (
                                tr_ctx(ui.ctx(), "CHECKER PATTERN", "PATRÓN TABLERO"),
                                tr_ctx(ui.ctx(), "Stamp an alternating glitch checkerboard mask", "Aplica una máscara glitch en tablero alternado"),
                            ),
                            5 => (
                                tr_ctx(ui.ctx(), "FILL ALL", "LLENAR TODO"),
                                tr_ctx(ui.ctx(), "Enable every cell in the spectral paint matrix", "Activa todas las celdas de la matriz espectral"),
                            ),
                            _ => (
                                tr_ctx(ui.ctx(), "CLEAR ALL", "LIMPIAR TODO"),
                                tr_ctx(ui.ctx(), "Clear every cell in the spectral paint matrix", "Limpia todas las celdas de la matriz espectral"),
                            ),
                        };
                        set_hover_hint(ui.ctx(), title, desc);
                    }
                    if bresp.clicked() {
                        match ti {
                            0 => erase_mode = false,
                            1 => erase_mode = true,
                            6 => {
                                *grid = [[false; PAINT_COLS]; PAINT_ROWS];
                                changed = true;
                            }
                            _ => {
                                if let Some(f) = gen {
                                    *grid = f();
                                    changed = true;
                                }
                            }
                        }
                    }
                }
            });
            ui.add_space(3.0 * scale);

            let (rect, resp) = ui.allocate_exact_size(size, Sense::click_and_drag());
            if resp.hovered() || resp.dragged() {
                set_hover_hint(
                    ui.ctx(),
                    tr_ctx(ui.ctx(), "SPECTRAL PAINT", "PINTURA ESPECTRAL"),
                    tr_ctx(
                        ui.ctx(),
                        "Left-drag to paint active frequency bands, right-drag to erase",
                        "Arrastra izq. para pintar bandas de frecuencia, der. para borrar",
                    ),
                );
            }
            let cw = rect.width() / PAINT_COLS as f32;
            let rh = rect.height() / PAINT_ROWS as f32;

            let right_down = ui.input(|i| i.pointer.secondary_down());
            if resp.clicked() || resp.dragged() || (resp.hovered() && right_down) {
                if let Some(pos) = resp
                    .interact_pointer_pos()
                    .or_else(|| ui.input(|i| i.pointer.latest_pos()))
                {
                    let c = (((pos.x - rect.min.x) / cw) as isize)
                        .clamp(0, PAINT_COLS as isize - 1) as usize;
                    let r = (((pos.y - rect.min.y) / rh) as isize)
                        .clamp(0, PAINT_ROWS as isize - 1) as usize;
                    let next = !(erase_mode || right_down);
                    if grid[r][c] != next {
                        grid[r][c] = next;
                        changed = true;
                    }
                }
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 2.5 * scale, palette.well_fill);

            // Recessed background checkerboard strictly on 1:1 square pixels (1 textured quad!)
            dither_surface.paint_square_checkerboard(
                ui.ctx(),
                &painter,
                rect,
                Color32::from_rgba_unmultiplied(128, 136, 152, 22),
                (3.0 * scale).round().max(2.0),
            );

            let active_col = ((scan_phase.clamp(0.0, 0.9999) * PAINT_COLS as f32) as usize)
                .min(PAINT_COLS - 1);

            // Subtle scanhead column tint
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(rect.min.x + active_col as f32 * cw, rect.min.y),
                    egui::vec2(cw, rect.height()),
                ),
                0.0,
                accent_color(accent, 42),
            );

            let mut cells_mesh = egui::Mesh::default();
            for r in 0..PAINT_ROWS {
                for c in 0..PAINT_COLS {
                    if !grid[r][c] {
                        continue;
                    }
                    let cell = Rect::from_min_size(
                        egui::pos2(
                            rect.min.x + c as f32 * cw + 0.5 * scale,
                            rect.min.y + r as f32 * rh + 0.5 * scale,
                        ),
                        egui::vec2((cw - scale).max(1.0), (rh - scale).max(1.0)),
                    );
                    let is_head = c == active_col;
                    let col = if is_head {
                        palette.text_primary
                    } else {
                        let bright = 175.0 + (1.0 - r as f32 / PAINT_ROWS as f32) * 80.0;
                        accent_color(accent, bright as u8)
                    };
                    push_solid_quad(&mut cells_mesh, cell, col);
                }
            }
            if !cells_mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(cells_mesh));
            }
        });
    });

    ui.data_mut(|d| d.insert_temp(erase_id, erase_mode));
    changed
}

/// Borderless live waveshaper transfer curve visualizer with Bayer 4x4 fill & radial signal glow.
#[allow(clippy::too_many_arguments)]
pub fn ofv_furnace_curve_preview(
    ui: &mut egui::Ui,
    _dither_surface: &mut DitherSurfacePainter,
    mode: FurnaceMode,
    drive: f32,
    bias: f32,
    in_level: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            tr_ctx(ui.ctx(), "TRANSFER CURVE", "CURVA DE DISTORSIÓN"),
            tr_ctx(
                ui.ctx(),
                "Live waveshaper curve showing input-to-output harmonic distortion",
                "Curva de distorsión en vivo mostrando la respuesta armónica",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

    let c = rect.center();
    let pad = 6.0 * scale;
    let inner = rect.shrink2(egui::vec2(pad, pad));
    let iw = inner.width();
    let ih = inner.height() * 0.48;

    // Dense Bayer 4x4 shaded area between curve and center axis (batched into 1 Mesh)
    let cell = (2.2 * scale).round().max(2.0);
    let cols = ((iw / cell).floor() as usize).max(2);
    let sz = egui::vec2(cell, cell);
    let shade_col = accent_color(accent, 96);
    let mut mesh = egui::Mesh::default();
    for col in 0..cols {
        let u = col as f32 / (cols - 1) as f32;
        let x = -1.0 + 2.0 * u;
        let yv = eval_furnace_curve(x, mode, drive, bias).clamp(-1.05, 1.05);
        let px = inner.min.x + col as f32 * cell;
        let py = c.y - yv * ih;
        let (y0, y1) = if py < c.y { (py, c.y) } else { (c.y, py) };
        let rows = ((y1 - y0) / cell).floor() as usize;
        for r in 0..rows {
            let yy = y0 + r as f32 * cell;
            let dist_curve = (yy - py).abs() / (y1 - y0).max(1.0);
            let cov = (0.12 + (1.0 - dist_curve) * 0.65).clamp(0.0, 0.85);
            if cov > BAYER_4X4[((r & 3) << 2) + (col & 3)] {
                push_solid_quad(&mut mesh, Rect::from_min_size(egui::pos2(px, yy), sz), shade_col);
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }

    painter.line_segment(
        [egui::pos2(inner.min.x, c.y), egui::pos2(inner.max.x, c.y)],
        Stroke::new(scale.max(0.8), palette.border),
    );
    painter.line_segment(
        [egui::pos2(c.x, inner.min.y), egui::pos2(c.x, inner.max.y)],
        Stroke::new(scale.max(0.8), palette.border),
    );

    let segs = 48usize;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let x = -1.0 + 2.0 * (i as f32 / segs as f32);
        let y = eval_furnace_curve(x, mode, drive, bias).clamp(-1.05, 1.05);
        pts.push(egui::pos2(inner.min.x + (x * 0.5 + 0.5) * iw, c.y - y * ih));
    }
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(2.0 * scale, accent_color(accent, 255)),
    ));

    let sx = in_level.clamp(0.0, 1.0);
    let sy = eval_furnace_curve(sx, mode, drive, bias).clamp(-1.05, 1.05);
    let dot = egui::pos2(inner.min.x + (sx * 0.5 + 0.5) * iw, c.y - sy * ih);
    paint_square_radial_dither(
        &painter,
        dot,
        12.0 * scale,
        accent_color(accent, 165),
        scale,
    );
    painter.circle_filled(dot, 3.2 * scale, palette.text_primary);
}

/// Borderless interactive 16-point curve editor with dense Bayer 4x4 fill & dithered scanhead wake.
#[allow(clippy::too_many_arguments)]
pub fn ofv_shaper_curve_editor(
    ui: &mut egui::Ui,
    curve: &mut [f32; SHAPER_POINTS],
    phase: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) -> bool {
    let mut changed = false;
    ui.allocate_ui(egui::vec2(size.x, size.y + 19.0 * scale), |ui| {
        ui.set_width(size.x);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0 * scale;
                let bw = ((size.x - 15.0 * scale) / 6.0).max(22.0 * scale);
                let bh = 16.0 * scale;
                for (name, preset) in [
                    ("CHP", SHAPER_CHOP),
                    ("SWL", SHAPER_SWELL),
                    ("SAW", SHAPER_SAW),
                    ("GTE", SHAPER_GATE),
                    ("DCK", SHAPER_DUCK),
                    ("1/2", SHAPER_HALF),
                ] {
                    let (brect, bresp) =
                        ui.allocate_exact_size(egui::vec2(bw, bh), Sense::click());
                    let ht = ui
                        .ctx()
                        .animate_bool_with_time(bresp.id.with("h"), bresp.hovered(), 0.12);
                    ui.painter().rect_filled(
                        brect,
                        2.0 * scale,
                        lerp_color(palette.well_fill, palette.bg_elevated, ht),
                    );
                    ui.painter().text(
                        brect.center(),
                        egui::Align2::CENTER_CENTER,
                        name,
                        font_micro(scale),
                        lerp_color(palette.text_secondary, palette.text_primary, ht),
                    );
                    if bresp.hovered() {
                        set_hover_hint(
                            ui.ctx(),
                            tr_ctx(ui.ctx(), "SHAPER PRESET", "PRESET SHAPER"),
                            tr_ctx(
                                ui.ctx(),
                                "Load Chop, Swell, Saw, Gate, Sidechain Duck, or flat 1/2 Half-Time curve",
                                "Carga Chop, Swell, Saw, Gate, Duck o curva plana 1/2 Half-Time",
                            ),
                        );
                    }
                    if bresp.clicked() {
                        *curve = preset;
                        changed = true;
                    }
                }
            });
            ui.add_space(3.0 * scale);

            let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
            if response.hovered() || response.dragged() {
                set_hover_hint(
                    ui.ctx(),
                    tr_ctx(ui.ctx(), "SHAPER CURVE", "CURVA SHAPER"),
                    tr_ctx(
                        ui.ctx(),
                        "Click or drag across the 16 steps to draw tempo-synced modulation",
                        "Clic o arrastra sobre los 16 pasos para dibujar modulación a tempo",
                    ),
                );
            }
            if response.dragged() || response.clicked() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let idx = (((pos.x - rect.min.x) / rect.width().max(1.0)
                        * SHAPER_POINTS as f32) as isize)
                        .clamp(0, SHAPER_POINTS as isize - 1) as usize;
                    let val = (1.0 - (pos.y - rect.min.y) / rect.height().max(1.0)).clamp(0.0, 1.0);
                    curve[idx] = val;
                    changed = true;
                }
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

            let inner = rect.shrink2(egui::vec2(2.0 * scale, 4.0 * scale));
            let eval_v = |t: f32| -> f32 {
                let scaled = t.clamp(0.0, 0.9999) * SHAPER_POINTS as f32;
                let i0 = (scaled as usize).min(SHAPER_POINTS - 1);
                let i1 = (i0 + 1) % SHAPER_POINTS;
                let f = scaled - i0 as f32;
                let ease = 0.5 - 0.5 * (f * PI).cos();
                curve[i0] + (curve[i1] - curve[i0]) * ease
            };

            paint_bayer_curve_fill(
                &painter,
                inner,
                |t| inner.max.y - eval_v(t) * inner.height(),
                accent,
                scale,
                122.0,
            );

            // Soft Bayer-dithered trailing wake behind moving playhead (batched into 1 Mesh)
            let ph = phase.clamp(0.0, 1.0);
            let wake_w = 22.0 * scale;
            let hx = rect.min.x + ph * rect.width();
            let cell = (2.5 * scale).round().max(2.0);
            let wcols = (wake_w / cell).floor() as usize;
            let wrows = (rect.height() / cell).floor() as usize;
            let wsz = egui::vec2(cell, cell);
            let mut wake_mesh = egui::Mesh::default();
            for c in 0..wcols {
                let f = 1.0 - (c as f32 / wcols.max(1) as f32);
                let x = hx - (c + 1) as f32 * cell;
                if x < rect.min.x {
                    break;
                }
                let col = accent_color(accent, (f * 95.0) as u8);
                for r in 0..wrows {
                    if f * 0.65 > BAYER_4X4[((r & 3) << 2) + (c & 3)] {
                        push_solid_quad(
                            &mut wake_mesh,
                            Rect::from_min_size(egui::pos2(x, rect.min.y + r as f32 * cell), wsz),
                            col,
                        );
                    }
                }
            }
            if !wake_mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(wake_mesh));
            }

            let segs = 36usize;
            let mut pts = Vec::with_capacity(segs + 1);
            for i in 0..=segs {
                let t = i as f32 / segs as f32;
                let v = eval_v(t);
                pts.push(egui::pos2(
                    inner.min.x + t * inner.width(),
                    inner.max.y - v * inner.height(),
                ));
            }
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(2.0 * scale, accent_color(accent, 255)),
            ));

            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(hx - scale, rect.min.y + 2.0 * scale),
                    egui::vec2(2.0 * scale, rect.height() - 4.0 * scale),
                ),
                0.0,
                palette.text_primary,
            );
        });
    });
    changed
}

/// Cached dynamic 1:1 square-pixel Bayer 4x4 stereo dBFS meter.
/// Uses the exact same `BAYER_4X4` ordered-dither halftone algorithm as Waveform, Morph,
/// and surfaces — rendering each channel in 1 single textured quad instead of ~1,000 rects.
pub struct MeterVisual {
    tex_l: Option<TextureHandle>,
    tex_r: Option<TextureHandle>,
    pixels_l: Vec<Color32>,
    pixels_r: Vec<Color32>,
    tex_size: [usize; 2],
    last_key: [i32; 8],
}

impl Default for MeterVisual {
    fn default() -> Self {
        Self::new()
    }
}

impl MeterVisual {
    pub fn new() -> Self {
        Self {
            tex_l: None,
            tex_r: None,
            pixels_l: Vec::new(),
            pixels_r: Vec::new(),
            tex_size: [0, 0],
            last_key: [-1; 8],
        }
    }

    pub fn invalidate_texture(&mut self) {
        self.tex_l = None;
        self.tex_r = None;
        self.tex_size = [0, 0];
        self.last_key = [-1; 8];
    }

    fn fill_channel_bayer(
        pixels: &mut [Color32],
        tex_w: usize,
        tex_h: usize,
        pk_norm: f32,
        rms_norm: f32,
        accent: [f32; 3],
    ) {
        let amber = [244.0_f32, 186.0, 74.0];
        let red = [242.0_f32, 74.0, 82.0];
        let mid = (tex_h as f32 - 1.0) * 0.5;
        let inv_mid = if mid > 0.0 { 1.0 / mid } else { 0.0 };
        let aura_end = (pk_norm + 0.025).min(1.0);
        let peak_span = (pk_norm - rms_norm).max(0.01);

        for y in 0..tex_h {
            let yd = (y as f32 - mid).abs() * inv_mid;
            let y_cov = 1.0 - 0.25 * yd * yd;
            let b_row = (y & 3) << 2;
            let row_off = y * tex_w;
            for x in 0..tex_w {
                let frac = (x as f32 + 0.5) / tex_w as f32;
                if frac > aura_end || pk_norm <= 0.005 {
                    pixels[row_off + x] = Color32::TRANSPARENT;
                    continue;
                }
                let rgb = if frac > 0.90 {
                    red
                } else if frac > 0.78 {
                    amber
                } else {
                    accent
                };
                let thr = BAYER_4X4[b_row + (x & 3)];
                pixels[row_off + x] = if frac <= rms_norm {
                    let cov = 0.92 * y_cov;
                    if cov > thr {
                        accent_color(rgb, 242)
                    } else {
                        accent_color(rgb, 130)
                    }
                } else if frac <= pk_norm {
                    let t = (frac - rms_norm) / peak_span;
                    let cov = (0.78 - 0.62 * t) * y_cov;
                    if cov > thr {
                        accent_color(rgb, (220.0 - 65.0 * t) as u8)
                    } else {
                        Color32::TRANSPARENT
                    }
                } else {
                    let t = (frac - pk_norm) / 0.025;
                    let cov = (1.0 - t) * 0.28 * y_cov;
                    if cov > thr {
                        accent_color(rgb, 115)
                    } else {
                        Color32::TRANSPARENT
                    }
                };
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        peak_l: f32,
        peak_r: f32,
        rms_l: f32,
        rms_r: f32,
        hold_l: f32,
        hold_r: f32,
        limiter_hit: f32,
        accent: [f32; 3],
        palette: &ThemePalette,
        size: egui::Vec2,
        scale: f32,
    ) {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
        if resp.hovered() {
            set_hover_hint(
                ui.ctx(),
                tr_ctx(ui.ctx(), "OUTPUT METER", "MEDIDOR DE SALIDA"),
                tr_ctx(
                    ui.ctx(),
                    "True stereo dBFS meter: Bayer 4x4 RMS body, halftone peak & peak-hold",
                    "Medidor estéreo dBFS real: RMS, pico halftone Bayer y retención",
                ),
            );
        }

        let readout_w = 56.0 * scale;
        let label_w = 14.0 * scale;
        let track_x0 = rect.min.x + label_w;
        let track_x1 = (rect.max.x - readout_w - 6.0 * scale).max(track_x0 + 40.0 * scale);
        let track_w = (track_x1 - track_x0).max(40.0 * scale);
        let ruler_h = 14.0 * scale;
        let bars_h = (rect.height() - ruler_h - 4.0 * scale).max(16.0 * scale);
        let gap = 4.0 * scale;
        let bar_h = ((bars_h - gap) * 0.5).max(6.0 * scale);

        let pk_nl = db_to_meter_norm(linear_to_db(peak_l));
        let pk_nr = db_to_meter_norm(linear_to_db(peak_r));
        let rms_nl = db_to_meter_norm(linear_to_db(rms_l));
        let rms_nr = db_to_meter_norm(linear_to_db(rms_r));
        let hold_nl = db_to_meter_norm(linear_to_db(hold_l));
        let hold_nr = db_to_meter_norm(linear_to_db(hold_r));

        let cell = (2.0 * scale).round().max(2.0);
        let tex_w = ((track_w / cell).round() as usize).clamp(32, 480);
        let tex_h = ((bar_h / cell).round() as usize).clamp(4, 20);
        let size_changed = self.tex_size != [tex_w, tex_h];

        let key = [
            (pk_nl * 255.0).round() as i32,
            (pk_nr * 255.0).round() as i32,
            (rms_nl * 255.0).round() as i32,
            (rms_nr * 255.0).round() as i32,
            accent[0].round() as i32,
            accent[1].round() as i32,
            accent[2].round() as i32,
            if palette.is_dark { 1 } else { 0 },
        ];

        if self.tex_l.is_none() || self.tex_r.is_none() || size_changed || key != self.last_key {
            self.last_key = key;
            if size_changed {
                self.tex_size = [tex_w, tex_h];
                self.pixels_l.resize(tex_w * tex_h, Color32::TRANSPARENT);
                self.pixels_r.resize(tex_w * tex_h, Color32::TRANSPARENT);
            }
            Self::fill_channel_bayer(&mut self.pixels_l, tex_w, tex_h, pk_nl, rms_nl, accent);
            Self::fill_channel_bayer(&mut self.pixels_r, tex_w, tex_h, pk_nr, rms_nr, accent);

            let opts = TextureOptions {
                magnification: TextureFilter::Nearest,
                minification: TextureFilter::Nearest,
                wrap_mode: TextureWrapMode::ClampToEdge,
                ..Default::default()
            };
            let img_l = ColorImage {
                size: [tex_w, tex_h],
                pixels: self.pixels_l.clone(),
            };
            let img_r = ColorImage {
                size: [tex_w, tex_h],
                pixels: self.pixels_r.clone(),
            };
            if size_changed || self.tex_l.is_none() || self.tex_r.is_none() {
                self.tex_l = Some(ui.ctx().load_texture("ofv_meter_l", img_l, opts));
                self.tex_r = Some(ui.ctx().load_texture("ofv_meter_r", img_r, opts));
            } else {
                if let Some(t) = &mut self.tex_l {
                    t.set(img_l, opts);
                }
                if let Some(t) = &mut self.tex_r {
                    t.set(img_r, opts);
                }
            }
        }

        let painter = ui.painter_at(rect);
        let red = [242.0_f32, 74.0, 82.0];
        let uv_full = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));

        for (ch, (ch_lbl, hold_norm, tex_opt)) in [
            ("L", hold_nl, &self.tex_l),
            ("R", hold_nr, &self.tex_r),
        ]
        .into_iter()
        .enumerate()
        {
            let by = rect.min.y + ch as f32 * (bar_h + gap);
            let bar_rect =
                Rect::from_min_size(egui::pos2(track_x0, by), egui::vec2(track_w, bar_h));
            painter.rect_filled(bar_rect, 2.0 * scale, palette.well_fill);
            painter.text(
                egui::pos2(rect.min.x + 2.0 * scale, bar_rect.center().y),
                egui::Align2::LEFT_CENTER,
                ch_lbl,
                font_micro(scale),
                palette.text_muted,
            );
            if let Some(tex) = tex_opt {
                painter.image(tex.id(), bar_rect, uv_full, Color32::WHITE);
            }
            if hold_norm > 0.02 {
                let hx = track_x0 + hold_norm * track_w;
                let hcol = if hold_norm > 0.91 || limiter_hit > 0.08 {
                    accent_color(red, 255)
                } else {
                    palette.text_primary
                };
                painter.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(hx - scale, by),
                        egui::vec2(2.2 * scale, bar_h),
                    ),
                    0.0,
                    hcol,
                );
            }
        }

        let ruler_y = rect.min.y + bars_h + 2.0 * scale;
        for &(db, lbl) in &[
            (-48.0_f32, "-48"),
            (-36.0, "-36"),
            (-24.0, "-24"),
            (-12.0, "-12"),
            (-6.0, "-6"),
            (-3.0, "-3"),
            (0.0, "0"),
        ] {
            let n = db_to_meter_norm(db);
            let tx = track_x0 + n * track_w;
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(tx, rect.min.y),
                    egui::vec2(scale.max(0.8), bars_h),
                ),
                0.0,
                palette.border,
            );
            painter.text(
                egui::pos2(tx, ruler_y + ruler_h * 0.5),
                egui::Align2::CENTER_CENTER,
                lbl,
                font_micro(scale),
                if db == 0.0 {
                    Color32::from_rgb(244, 92, 92)
                } else {
                    palette.text_muted
                },
            );
        }

        let max_db = linear_to_db(hold_l.max(hold_r));
        let txt = if limiter_hit > 0.08 || max_db >= -0.05 {
            "CLIP".to_string()
        } else if max_db <= -59.5 {
            "-inf dB".to_string()
        } else {
            format!("{max_db:+.1} dB")
        };
        let txt_col = if limiter_hit > 0.08 || max_db >= -0.05 {
            Color32::from_rgb(248, 86, 86)
        } else {
            palette.text_primary
        };
        painter.text(
            egui::pos2(rect.max.x - 2.0 * scale, rect.min.y + bars_h * 0.5),
            egui::Align2::RIGHT_CENTER,
            txt,
            font_control(scale),
            txt_col,
        );
    }
}

/// Bottom Capture & Drag-to-Playlist WAV export bar (bordered exception #2).
#[allow(clippy::too_many_arguments)]
pub fn ofv_capture_bar(
    ui: &mut egui::Ui,
    dither_surface: &mut DitherSurfacePainter,
    recorder: &CaptureRecorder,
    oversampling: &EnumParam<OversamplingMode>,
    setter: &ParamSetter,
    cached_wav_path: &mut Option<PathBuf>,
    cached_capture_gen: &mut u64,
    drag_status: &mut String,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    recorder.drain_into_storage();
    let time = ui.input(|i| i.time) as f32;
    let cap_state = recorder.state();
    let rec_rgb = [238.0_f32, 72.0, 84.0];
    let cur_gen = recorder.capture_gen();

    if *cached_capture_gen != cur_gen {
        *cached_capture_gen = cur_gen;
        *cached_wav_path = None;
        drag_status.clear();
    }

    if cap_state == CaptureState::Ready && cached_wav_path.is_none() {
        match recorder.export_wav() {
            Ok(p) => {
                *cached_wav_path = Some(p);
                drag_status.clear();
            }
            Err(e) => {
                *drag_status = e;
            }
        }
    }

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0 * scale;

        let is_rec = cap_state == CaptureState::Recording;
        let rec_lbl = if is_rec {
            tr_ctx(ui.ctx(), "STOP", "PARAR")
        } else {
            tr_ctx(ui.ctx(), "REC", "GRAB")
        };
        let (rec_rect, rec_resp) =
            ui.allocate_exact_size(egui::vec2(64.0 * scale, 26.0 * scale), Sense::click());
        if rec_resp.hovered() {
            set_hover_hint(
                ui.ctx(),
                tr_ctx(ui.ctx(), "REC / STOP", "GRABAR / PARAR"),
                tr_ctx(
                    ui.ctx(),
                    "Capture plugin output to a 24-bit WAV file for instant drag-and-drop",
                    "Graba la salida en WAV 24-bit para arrastrarla al playlist",
                ),
            );
        }
        let r_ht = ui.ctx().animate_bool_with_time(
            rec_resp.id.with("h"),
            rec_resp.hovered(),
            anim_time(ui.ctx(), 0.12),
        );
        let r_at = ui.ctx().animate_bool_with_time(
            rec_resp.id.with("a"),
            is_rec,
            anim_time(ui.ctx(), 0.16),
        );
        let r_fill = lerp_color(
            lerp_color(palette.well_fill, palette.bg_elevated, r_ht),
            accent_color(rec_rgb, 236),
            r_at,
        );
        let r_border = lerp_color(palette.border_strong, accent_color(rec_rgb, 255), r_at.max(r_ht));
        let rp = ui.painter();
        rp.rect_filled(rec_rect, 2.5 * scale, r_fill);
        rp.rect_stroke(
            rec_rect,
            2.5 * scale,
            Stroke::new(scale, r_border),
            egui::StrokeKind::Inside,
        );
        let ic = egui::pos2(rec_rect.min.x + 13.0 * scale, rec_rect.center().y);
        if is_rec {
            let p_halo = 0.5 + 0.5 * (time * 6.5).sin();
            if !is_reduce_motion(ui.ctx()) {
                paint_square_radial_dither(
                    rp,
                    ic,
                    (7.0 + p_halo * 4.5) * scale,
                    Color32::from_rgba_unmultiplied(255, 255, 255, (55.0 + p_halo * 80.0) as u8),
                    scale,
                );
            }
            rp.rect_filled(
                Rect::from_center_size(ic, egui::vec2(7.0 * scale, 7.0 * scale)),
                scale,
                Color32::WHITE,
            );
        } else {
            rp.circle_filled(ic, 3.8 * scale, accent_color(rec_rgb, 255));
        }
        rp.text(
            egui::pos2(rec_rect.min.x + 24.0 * scale, rec_rect.center().y),
            egui::Align2::LEFT_CENTER,
            rec_lbl,
            font_control(scale),
            if is_rec {
                Color32::WHITE
            } else {
                palette.text_primary
            },
        );
        if rec_resp.clicked() {
            if is_rec {
                recorder.stop_recording();
            } else {
                recorder.start_recording();
            }
        }

        let right_controls_w = 278.0 * scale;
        let wf_w = (ui.available_width() - right_controls_w).max(120.0 * scale);
        let (wf_rect, _) = ui.allocate_exact_size(egui::vec2(wf_w, 26.0 * scale), Sense::hover());
        let painter = ui.painter_at(wf_rect);
        painter.rect_filled(wf_rect, 2.5 * scale, palette.well_fill);
        painter.rect_stroke(
            wf_rect,
            2.5 * scale,
            Stroke::new(scale, palette.border_strong),
            egui::StrokeKind::Inside,
        );

        let rec_secs = recorder.recorded_seconds();
        let has_audio = recorder.recorded_frames() > 0;
        let inner = wf_rect.shrink2(egui::vec2(4.0 * scale, 3.0 * scale));
        let mid_y = inner.center().y;
        painter.line_segment(
            [egui::pos2(inner.min.x, mid_y), egui::pos2(inner.max.x, mid_y)],
            Stroke::new((0.8 * scale).max(0.6), palette.border),
        );

        // High-resolution auto-normalized waveform (loudest peaks always fill full height)
        // with fine Morph-Triangle-resolution Bayer 4x4 halftone dither overlay.
        let wf_rgb = if is_rec { rec_rgb } else { accent };
        let max_half = (inner.height() * 0.48).max(2.5);
        let col_fill = accent_color(wf_rgb, 148);
        let col_crest = accent_color(wf_rgb, 245);
        let col_dither_hi = Color32::from_rgba_unmultiplied(
            255,
            255,
            255,
            if is_rec { 92 } else { 72 },
        );
        let col_dither_shadow = accent_color(wf_rgb, 210);

        if has_audio {
            let max_peak = (0..CAPTURE_PEAKS)
                .map(|i| recorder.peaks[i].load(Ordering::Relaxed))
                .fold(0.0_f32, f32::max);
            let inv_peak = 1.0 / max_peak.max(0.008);
            let reduce = is_reduce_motion(ui.ctx());
            let step = (1.25 * scale).max(1.0);
            let cols = ((inner.width() / step).ceil() as usize).max(1);
            let mut body_mesh = egui::Mesh::default();
            let mut crest_mesh = egui::Mesh::default();
            let crest_h = (1.25 * scale).max(1.0);

            for cx in 0..cols {
                let px_x = inner.min.x + cx as f32 * step;
                if px_x >= inner.max.x {
                    break;
                }
                let u = ((px_x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0);
                let f = u * (CAPTURE_PEAKS - 1) as f32;
                let i0 = (f as usize).min(CAPTURE_PEAKS - 1);
                let i1 = (i0 + 1).min(CAPTURE_PEAKS - 1);
                let frac = f - i0 as f32;
                let a0 = recorder.peaks[i0].load(Ordering::Relaxed);
                let a1 = recorder.peaks[i1].load(Ordering::Relaxed);
                let raw_amp = (a0 + (a1 - a0) * frac).clamp(0.0, 1.0);
                if raw_amp < 0.0005 {
                    continue;
                }
                let amp = (raw_amp * inv_peak).clamp(0.0, 1.0);
                let half_h = (amp * max_half).max(0.8);
                let w_col = step.min(inner.max.x - px_x);
                push_solid_quad(
                    &mut body_mesh,
                    Rect::from_min_size(
                        egui::pos2(px_x, mid_y - half_h),
                        egui::vec2(w_col, half_h * 2.0),
                    ),
                    col_fill,
                );
                push_solid_quad(
                    &mut crest_mesh,
                    Rect::from_min_size(
                        egui::pos2(px_x, mid_y - half_h),
                        egui::vec2(w_col, crest_h.min(half_h * 2.0)),
                    ),
                    col_crest,
                );
                if half_h > crest_h {
                    push_solid_quad(
                        &mut crest_mesh,
                        Rect::from_min_size(
                            egui::pos2(px_x, mid_y + half_h - crest_h),
                            egui::vec2(w_col, crest_h),
                        ),
                        col_crest,
                    );
                }
            }
            if !body_mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(body_mesh));
            }
            if !crest_mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(crest_mesh));
            }

            // Fine Morph-Triangle-resolution Bayer 4x4 halftone shader pass over the waveform
            let dcell = (1.5 * scale).round().max(1.5);
            let dcols = ((inner.width() / dcell).floor() as usize).max(1);
            let drows = ((inner.height() / dcell).floor() as usize).max(1);
            let dmid_row = (drows - 1) as f32 * 0.5;
            let dmax_half = (dmid_row - 0.1).max(1.5);
            let mut dither_mesh = egui::Mesh::default();
            for cx in 0..dcols {
                let u = cx as f32 / (dcols - 1).max(1) as f32;
                let f = u * (CAPTURE_PEAKS - 1) as f32;
                let i0 = (f as usize).min(CAPTURE_PEAKS - 1);
                let i1 = (i0 + 1).min(CAPTURE_PEAKS - 1);
                let frac = f - i0 as f32;
                let raw_amp = (recorder.peaks[i0].load(Ordering::Relaxed)
                    + (recorder.peaks[i1].load(Ordering::Relaxed)
                        - recorder.peaks[i0].load(Ordering::Relaxed))
                        * frac)
                    .clamp(0.0, 1.0);
                if raw_amp < 0.001 {
                    continue;
                }
                let amp = (raw_amp * inv_peak).clamp(0.0, 1.0);
                let half_h = (amp * dmax_half).max(0.8);
                let shimmer = if is_rec && !reduce {
                    0.08 * (cx as f32 * 0.16 - time * 5.2).sin()
                } else {
                    0.0
                };
                let gx_world = (inner.min.x / dcell).floor() as i32 + cx as i32;
                let px_x = inner.min.x + cx as f32 * dcell;
                for ry in 0..drows {
                    let dist = (ry as f32 - dmid_row).abs();
                    if dist > half_h {
                        continue;
                    }
                    let gy_world = (inner.min.y / dcell).floor() as i32 + ry as i32;
                    let thr = BAYER_4X4[((gy_world.rem_euclid(4) as usize) << 2)
                        + (gx_world.rem_euclid(4) as usize)];
                    let edge_t = (dist / half_h.max(0.5)).clamp(0.0, 1.0);
                    let cov = (0.14 + edge_t * 0.56 + shimmer).clamp(0.0, 0.92);
                    if cov > thr {
                        let py_y = inner.min.y + ry as f32 * dcell;
                        let px_col = if edge_t > 0.62 {
                            col_dither_hi
                        } else {
                            col_dither_shadow
                        };
                        push_solid_quad(
                            &mut dither_mesh,
                            Rect::from_min_size(egui::pos2(px_x, py_y), egui::vec2(dcell, dcell)),
                            px_col,
                        );
                    }
                }
            }
            if !dither_mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(dither_mesh));
            }
        }

        // Pulsing right-edge recording head while expanding live
        if is_rec {
            let p_head = 0.55 + 0.45 * (time * 6.0).sin();
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(inner.max.x - 2.0 * scale, inner.min.y),
                    egui::vec2(2.0 * scale, inner.height()),
                ),
                0.0,
                accent_color(rec_rgb, (150.0 + p_head * 105.0) as u8),
            );
        }

        let fmt_time = |secs: f32| -> String {
            let m = (secs / 60.0).floor() as u32;
            let s = secs - m as f32 * 60.0;
            format!("{m}:{s:04.1}")
        };
        let status_txt = if !drag_status.is_empty() {
            drag_status.clone()
        } else {
            match cap_state {
                CaptureState::Idle => format!(
                    "{} · {}",
                    tr_ctx(ui.ctx(), "IDLE", "LISTO PARA GRABAR"),
                    tr_ctx(ui.ctx(), "REC UP TO 5:00", "HASTA 5:00")
                ),
                CaptureState::Recording => format!("REC {} / 5:00", fmt_time(rec_secs)),
                CaptureState::Ready => format!(
                    "{} · {} WAV",
                    tr_ctx(ui.ctx(), "READY", "LISTO"),
                    fmt_time(rec_secs)
                ),
            }
        };
        let pill_bg = Color32::from_rgba_unmultiplied(
            palette.well_fill.r(),
            palette.well_fill.g(),
            palette.well_fill.b(),
            if has_audio { 196 } else { 0 },
        );
        let text_galley =
            painter.layout_no_wrap(status_txt, font_control(scale), palette.text_primary);
        let text_rect = Rect::from_center_size(
            wf_rect.center(),
            text_galley.size() + egui::vec2(10.0 * scale, 2.0 * scale),
        );
        if has_audio {
            painter.rect_filled(text_rect, 2.0 * scale, pill_bg);
        }
        painter.galley(
            egui::pos2(
                wf_rect.center().x - text_galley.size().x * 0.5,
                wf_rect.center().y - text_galley.size().y * 0.5,
            ),
            text_galley,
            palette.text_primary,
        );

        let ready = cap_state == CaptureState::Ready && cached_wav_path.is_some();
        let drag_w = 186.0 * scale;
        let (drag_rect, drag_resp) = ui.allocate_exact_size(
            egui::vec2(drag_w, 26.0 * scale),
            if ready { Sense::drag() } else { Sense::hover() },
        );
        if drag_resp.hovered() {
            set_hover_hint(
                ui.ctx(),
                tr_ctx(ui.ctx(), "DRAG TO PLAYLIST", "ARRASTRA AL PLAYLIST"),
                tr_ctx(
                    ui.ctx(),
                    "Drag captured 24-bit WAV directly onto your DAW playlist",
                    "Arrastra el WAV 24-bit capturado directo al playlist del DAW",
                ),
            );
        }
        let hover_t = ui.ctx().animate_bool_with_time(
            drag_resp.id.with("h"),
            ready && drag_resp.hovered(),
            anim_time(ui.ctx(), 0.12),
        );
        let drag_fill = if ready {
            lerp_color(accent_color(accent, 215), accent_color(accent, 255), hover_t)
        } else {
            palette.well_fill
        };
        let p = ui.painter();
        p.rect_filled(drag_rect, 2.5 * scale, drag_fill);
        if ready && !is_reduce_motion(ui.ctx()) {
            let shimmer = 0.5 + 0.5 * (time * 3.4).sin();
            paint_square_h_dither_fade(
                p,
                Rect::from_min_size(
                    drag_rect.min,
                    egui::vec2(drag_rect.width() * (0.45 + 0.35 * shimmer), drag_rect.height()),
                ),
                Color32::from_rgba_unmultiplied(255, 255, 255, (28.0 + shimmer * 32.0) as u8),
                scale,
            );
        }
        p.rect_stroke(
            drag_rect,
            2.5 * scale,
            Stroke::new(
                scale,
                if ready {
                    palette.text_primary
                } else {
                    palette.border_strong
                },
            ),
            egui::StrokeKind::Inside,
        );

        let grip_col = if ready {
            Color32::WHITE
        } else {
            palette.text_muted
        };
        for row in 0..3 {
            for col in 0..2 {
                let gx = drag_rect.min.x + (14.0 + col as f32 * 4.5) * scale;
                let gy = drag_rect.center().y + (row as f32 - 1.0) * 4.2 * scale;
                p.rect_filled(
                    Rect::from_center_size(
                        egui::pos2(gx, gy),
                        egui::vec2(2.2 * scale, 2.2 * scale),
                    ),
                    0.0,
                    grip_col,
                );
            }
        }
        p.text(
            egui::pos2(drag_rect.center().x + 8.0 * scale, drag_rect.center().y),
            egui::Align2::CENTER_CENTER,
            if ready {
                tr_ctx(ui.ctx(), "DRAG TO PLAYLIST", "ARRASTRA AL PLAYLIST")
            } else {
                tr_ctx(ui.ctx(), "RECORD FIRST", "GRABA PRIMERO")
            },
            font_control(scale),
            grip_col,
        );

        if ready && drag_resp.drag_started() {
            if let Some(wav_path) = cached_wav_path.as_ref() {
                if let Err(e) = drag_drop::start_wav_file_drag(wav_path) {
                    *drag_status = format!("DRAG ERR: {e}");
                }
            }
        }

        let dir_b = ofv_pill_button(ui, dither_surface, "DIR", false, accent, palette, 26.0, scale, true);
        if dir_b.hovered() {
            set_hover_hint(
                ui.ctx(),
                "DIR",
                tr_ctx(
                    ui.ctx(),
                    "Open the captured WAV files folder",
                    "Abrir la carpeta de archivos WAV capturados",
                ),
            );
        }
        if dir_b.clicked() {
            drag_drop::open_folder(&captures_dir());
        }
        let os_mode = oversampling.value();
        let (os_lbl, os_active) = match os_mode {
            OversamplingMode::Off1x => ("1x", false),
            OversamplingMode::X2 => ("2x", true),
            OversamplingMode::X4 => ("4x", true),
        };
        let os_b = ofv_pill_button(
            ui,
            dither_surface,
            os_lbl,
            os_active,
            accent,
            palette,
            26.0,
            scale,
            true,
        );
        if os_b.hovered() {
            set_hover_hint(
                ui.ctx(),
                "OVERSAMPLING",
                tr_ctx(
                    ui.ctx(),
                    "Zero-latency 1x / 2x / 4x halfband oversampling for Furnace, Voice/Freq & Soft Clip",
                    "Oversampling 1x / 2x / 4x sin latencia para Furnace, Voice/Freq y Soft Clip",
                ),
            );
        }
        if os_b.clicked() {
            let next_os = match os_mode {
                OversamplingMode::Off1x => OversamplingMode::X2,
                OversamplingMode::X2 => OversamplingMode::X4,
                OversamplingMode::X4 => OversamplingMode::Off1x,
            };
            setter.begin_set_parameter(oversampling);
            setter.set_parameter(oversampling, next_os);
            setter.end_set_parameter(oversampling);
        }
    });
}

/// Strictly 4:3 aspect-ratio-locked resize handles on right edge, bottom edge, and bottom-right corner.
pub fn ofv_aspect_resize_handles(
    ctx: &egui::Context,
    window_state: &AspectWindowState,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    use crate::ui::editor::BASE_WIDTH;
    let base_h = window_state.base_height();

    let screen = ctx.screen_rect();
    let edge = 10.0 * scale;
    let corner = 24.0 * scale;

    egui::Area::new(egui::Id::new("ofv_aspect_resize_handles"))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .interactable(true)
        .show(ctx, |ui| {
            let r_rect = Rect::from_min_max(
                egui::pos2(screen.max.x - edge, screen.min.y + edge),
                egui::pos2(screen.max.x, screen.max.y - corner),
            );
            let r_resp = ui.interact(r_rect, egui::Id::new("rsz_right"), Sense::drag());
            if r_resp.hovered() || r_resp.dragged() {
                ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if r_resp.dragged() {
                if let Some(pos) = r_resp.interact_pointer_pos() {
                    window_state.request_scale((pos.x - screen.min.x) / BASE_WIDTH);
                }
            }
            if r_resp.drag_stopped() {
                window_state.save_current_scale();
            }

            let b_rect = Rect::from_min_max(
                egui::pos2(screen.min.x + edge, screen.max.y - edge),
                egui::pos2(screen.max.x - corner, screen.max.y),
            );
            let b_resp = ui.interact(b_rect, egui::Id::new("rsz_bottom"), Sense::drag());
            if b_resp.hovered() || b_resp.dragged() {
                ctx.set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if b_resp.dragged() {
                if let Some(pos) = b_resp.interact_pointer_pos() {
                    window_state.request_scale((pos.y - screen.min.y) / base_h);
                }
            }
            if b_resp.drag_stopped() {
                window_state.save_current_scale();
            }

            let c_rect = Rect::from_min_max(
                egui::pos2(screen.max.x - corner, screen.max.y - corner),
                screen.max,
            );
            let c_resp = ui.interact(c_rect, egui::Id::new("rsz_corner"), Sense::drag());
            if c_resp.hovered() || c_resp.dragged() {
                ctx.set_cursor_icon(CursorIcon::ResizeNwSe);
            }
            if c_resp.dragged() {
                if let Some(pos) = c_resp.interact_pointer_pos() {
                    let sx = (pos.x - screen.min.x) / BASE_WIDTH;
                    let sy = (pos.y - screen.min.y) / base_h;
                    window_state.request_scale(0.5 * (sx + sy));
                }
            }
            if c_resp.drag_stopped() {
                window_state.save_current_scale();
            }

            let ch = ui.ctx().animate_bool_with_time(
                egui::Id::new("rsz_c_h"),
                c_resp.hovered() || c_resp.dragged(),
                anim_time(ctx, 0.12),
            );
            let gcol = lerp_color(palette.text_muted, accent_color(accent, 255), ch);
            let painter = ui.painter();
            for row in 0..3 {
                for col in 0..=row {
                    let px = screen.max.x - (5.0 + col as f32 * 4.5) * scale;
                    let py = screen.max.y - (5.0 + (2 - row) as f32 * 4.5) * scale;
                    if (row + col) >= 1 {
                        painter.rect_filled(
                            Rect::from_center_size(
                                egui::pos2(px, py),
                                egui::vec2(2.6 * scale, 2.6 * scale),
                            ),
                            0.0,
                            gcol,
                        );
                    }
                }
            }
        });
}
