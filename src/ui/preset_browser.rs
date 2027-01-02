//! Full-canvas integrated Preset Browser stage designed natively with the
//! plugin's feathered Bayer 4x4 surfaces floating directly over the live
//! audio-reactive background — no modal scrim or generic dialog chrome.

use crate::dsp::mod_matrix::ModMatrixBridge;
use crate::dsp::rack::RackBridge;
use crate::params::{EngineMode, OfvGrainParams};
use crate::presets::{
    apply_full_preset, apply_full_snapshot, capture_full_snapshot, PresetInstrument, PresetPurpose,
    ALL_PRESETS,
};
use crate::ui::i18n::{anim_time, instrument_label, purpose_label, tr, ui_lang};
use crate::ui::surface::{paint_square_h_dither_fade, DitherSurfacePainter};
use crate::ui::theme::{
    accent_color, accent_for_theme, font_control, font_desc, font_heading, font_micro,
    font_section, lerp_color, ThemePalette, UiTab,
};
use crate::ui::user_store::{
    delete_user_full_preset, load_favorite_presets, load_user_full_presets, save_user_full_preset,
    toggle_favorite_preset, UserFullPreset,
};
use crate::ui::widgets::ofv_pill_button;
use nih_plug::prelude::ParamSetter;
use nih_plug_egui::egui::{self, Color32, CursorIcon, Rect, Sense, Stroke};
use std::collections::HashSet;

pub struct PresetBrowserState {
    pub open: bool,
    pub filter_engine: Option<EngineMode>,
    pub filter_purpose: Option<PresetPurpose>,
    pub filter_instrument: Option<PresetInstrument>,
    pub filter_favorites: bool,
    pub search: String,
    pub saving_mode: bool,
    pub save_name: String,
    pub save_desc: String,
    pub save_purpose: PresetPurpose,
    pub save_instrument: PresetInstrument,
    pub user_presets: Vec<UserFullPreset>,
    pub favorites: HashSet<String>,
    pub user_dirty: bool,
}

impl Default for PresetBrowserState {
    fn default() -> Self {
        Self {
            open: false,
            filter_engine: None,
            filter_purpose: None,
            filter_instrument: None,
            filter_favorites: false,
            search: String::new(),
            saving_mode: false,
            save_name: String::new(),
            save_desc: String::new(),
            save_purpose: PresetPurpose::TextureGrain,
            save_instrument: PresetInstrument::MelodicLeads,
            user_presets: Vec::new(),
            favorites: HashSet::new(),
            user_dirty: true,
        }
    }
}

fn paint_star_icon(painter: &egui::Painter, center: egui::Pos2, r: f32, filled: bool, col: Color32) {
    let mut pts = Vec::with_capacity(10);
    for i in 0..10 {
        let ang = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 5.0;
        let rad = if i & 1 == 0 { r } else { r * 0.44 };
        pts.push(egui::pos2(center.x + ang.cos() * rad, center.y + ang.sin() * rad));
    }
    if filled {
        for i in 0..10 {
            let p1 = pts[i];
            let p2 = pts[(i + 1) % 10];
            painter.add(egui::Shape::convex_polygon(
                vec![center, p1, p2],
                col,
                Stroke::NONE,
            ));
        }
        pts.push(pts[0]);
        painter.add(egui::Shape::line(pts, Stroke::new(0.8_f32, col)));
    } else {
        pts.push(pts[0]);
        painter.add(egui::Shape::line(pts, Stroke::new(1.15_f32, col)));
    }
}

fn engine_badge(engine: EngineMode, is_dark: bool) -> (&'static str, [f32; 3]) {
    match engine {
        EngineMode::Cloud => ("CLD", accent_for_theme(UiTab::Cloud.accent_rgb(), is_dark)),
        EngineMode::Quantic => ("QNT", accent_for_theme(UiTab::Quantic.accent_rgb(), is_dark)),
        EngineMode::Stretch => ("STR", accent_for_theme(UiTab::Stretch.accent_rgb(), is_dark)),
    }
}

/// Renders the Preset Browser as a full-canvas dither-native stage directly below the header.
/// Returns the main feathered rects so `DitherBackground` can deflect around them like air.
#[allow(clippy::too_many_arguments)]
pub fn draw_preset_browser_stage(
    ui: &mut egui::Ui,
    body_rect: Rect,
    browser: &mut PresetBrowserState,
    params: &OfvGrainParams,
    rack_bridge: &RackBridge,
    mod_bridge: &ModMatrixBridge,
    setter: &ParamSetter,
    dither_surface: &mut DitherSurfacePainter,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> Vec<Rect> {
    let ctx = ui.ctx().clone();
    let lang = ui_lang(&ctx);
    let mut out_rects = Vec::with_capacity(4);

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        browser.open = false;
        browser.saving_mode = false;
        return out_rects;
    }

    if browser.user_dirty {
        browser.user_presets = load_user_full_presets();
        browser.favorites = load_favorite_presets();
        browser.user_dirty = false;
    }

    let cell_px = (1.25 * scale).round().max(1.0);
    let gutter = 12.0 * scale;
    let mut cur_y = body_rect.min.y;

    // ===== 1. TOP FEATHERED BROWSER BAR =====
    let bar_h = 44.0 * scale;
    let bar_rect = Rect::from_min_size(
        egui::pos2(body_rect.min.x, cur_y),
        egui::vec2(body_rect.width(), bar_h),
    );
    out_rects.push(bar_rect);
    cur_y += bar_h + gutter;

    let bp = ui.painter_at(bar_rect);
    dither_surface.paint_surface(&ctx, &bp, bar_rect, palette.surface_fill, cell_px);

    let mut hui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(bar_rect.shrink2(egui::vec2(16.0 * scale, 8.0 * scale)))
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    hui.spacing_mut().item_spacing.x = 10.0 * scale;

    hui.label(
        egui::RichText::new(tr(lang, "PRESETS", "PRESETS"))
            .font(font_heading(scale))
            .color(palette.text_primary),
    );
    hui.label(
        egui::RichText::new(format!(
            "{} {} · {} {} ·",
            ALL_PRESETS.len(),
            tr(lang, "FACTORY", "FÁBRICA"),
            browser.user_presets.len(),
            tr(lang, "USER", "USUARIO"),
        ))
        .font(font_micro(scale))
        .color(palette.text_muted),
    );
    let (hdr_sr, _) = hui.allocate_exact_size(egui::vec2(10.0 * scale, 12.0 * scale), Sense::hover());
    paint_star_icon(
        hui.painter(),
        hdr_sr.center(),
        4.2 * scale,
        !browser.favorites.is_empty(),
        if browser.favorites.is_empty() {
            palette.text_muted
        } else {
            Color32::from_rgb(244, 194, 68)
        },
    );
    hui.label(
        egui::RichText::new(format!("{}", browser.favorites.len()))
            .font(font_micro(scale))
            .color(palette.text_muted),
    );

    hui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0 * scale;
        if ofv_pill_button(
            ui,
            dither_surface,
            tr(lang, "<- SYNTH", "<- VOLVER"),
            true,
            accent,
            palette,
            24.0,
            scale,
            false,
        )
        .clicked()
        {
            browser.open = false;
            browser.saving_mode = false;
        }
        if ofv_pill_button(
            ui,
            dither_surface,
            if browser.saving_mode {
                tr(lang, "CANCEL", "CANCELAR")
            } else {
                tr(lang, "SAVE CURRENT", "GUARDAR ACTUAL")
            },
            browser.saving_mode,
            accent,
            palette,
            24.0,
            scale,
            false,
        )
        .clicked()
        {
            browser.saving_mode = !browser.saving_mode;
        }

        // Recessed search well with magnifier icon, clear x, & accent bottom focus hairline
        let search_w = 248.0 * scale;
        let search_h = 24.0 * scale;
        let (srect, _) = ui.allocate_exact_size(egui::vec2(search_w, search_h), Sense::hover());
        ui.painter().rect_filled(srect, 2.5 * scale, palette.well_fill);

        let gc = egui::pos2(srect.min.x + 12.0 * scale, srect.center().y - 1.0 * scale);
        ui.painter().circle_stroke(
            gc,
            3.6 * scale,
            Stroke::new(1.2 * scale, palette.text_muted),
        );
        ui.painter().line_segment(
            [
                egui::pos2(gc.x + 2.6 * scale, gc.y + 2.6 * scale),
                egui::pos2(gc.x + 5.6 * scale, gc.y + 5.6 * scale),
            ],
            Stroke::new(1.2 * scale, palette.text_muted),
        );

        let has_q = !browser.search.is_empty();
        let text_rect = Rect::from_min_max(
            egui::pos2(srect.min.x + 22.0 * scale, srect.min.y + 2.0 * scale),
            egui::pos2(
                srect.max.x - if has_q { 22.0 * scale } else { 8.0 * scale },
                srect.max.y - 2.0 * scale,
            ),
        );
        let mut tui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(text_rect)
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        let te_resp = tui.add_sized(
            text_rect.size(),
            egui::TextEdit::singleline(&mut browser.search)
                .frame(false)
                .hint_text(
                    egui::RichText::new(tr(lang, "Search presets...", "Buscar presets..."))
                        .font(font_control(scale))
                        .color(palette.text_muted),
                )
                .font(font_control(scale)),
        );

        let focus_t = ui.ctx().animate_bool_with_time(
            egui::Id::new("pb_srch_f"),
            te_resp.has_focus(),
            anim_time(ui.ctx(), 0.14),
        );
        if focus_t > 0.02 {
            let fw = (srect.width() - 4.0 * scale) * focus_t;
            ui.painter().rect_filled(
                Rect::from_center_size(
                    egui::pos2(srect.center().x, srect.max.y - 1.0 * scale),
                    egui::vec2(fw, 1.8 * scale),
                ),
                0.0,
                accent_color(accent, (focus_t * 255.0) as u8),
            );
        }

        if has_q {
            let xr = Rect::from_center_size(
                egui::pos2(srect.max.x - 11.0 * scale, srect.center().y),
                egui::vec2(16.0 * scale, 16.0 * scale),
            );
            let xresp = ui.interact(xr, egui::Id::new("pb_search_clr"), Sense::click());
            let xh = ui.ctx().animate_bool_with_time(
                egui::Id::new("pb_srch_clr_h"),
                xresp.hovered(),
                anim_time(ui.ctx(), 0.12),
            );
            if xh > 0.02 {
                ui.painter().rect_filled(
                    xr.shrink(1.0 * scale),
                    2.0 * scale,
                    accent_color(accent, (xh * 140.0) as u8),
                );
            }
            ui.painter().text(
                xr.center(),
                egui::Align2::CENTER_CENTER,
                "x",
                font_micro(scale),
                lerp_color(palette.text_muted, Color32::WHITE, xh),
            );
            if xresp.clicked() {
                browser.search.clear();
            }
        }
    });

    // ===== 2. OPTIONAL ANIMATED INLINE SAVE DRAWER =====
    let save_t = ctx.animate_bool_with_time(
        egui::Id::new("pb_save_drawer_t"),
        browser.saving_mode,
        anim_time(&ctx, 0.18),
    );
    if save_t > 0.01 {
        let save_h = 46.0 * scale * save_t;
        let save_rect = Rect::from_min_size(
            egui::pos2(body_rect.min.x, cur_y),
            egui::vec2(body_rect.width(), save_h),
        );
        out_rects.push(save_rect);
        cur_y += save_h + gutter * save_t;

        let sp = ui.painter_at(save_rect);
        let save_fill = Color32::from_rgba_unmultiplied(
            palette.surface_fill.r(),
            palette.surface_fill.g(),
            palette.surface_fill.b(),
            (palette.surface_fill.a() as f32 * save_t) as u8,
        );
        dither_surface.paint_surface(&ctx, &sp, save_rect, save_fill, cell_px);

        if save_t > 0.45 {
            let mut sui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(save_rect.shrink2(egui::vec2(16.0 * scale, 9.0 * scale)))
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            sui.set_clip_rect(save_rect);
            sui.spacing_mut().item_spacing.x = 8.0 * scale;
            sui.add_sized(
                egui::vec2(190.0 * scale, 24.0 * scale),
                egui::TextEdit::singleline(&mut browser.save_name)
                    .hint_text(tr(lang, "Preset name...", "Nombre del preset..."))
                    .font(font_control(scale)),
            );
            sui.add_sized(
                egui::vec2(260.0 * scale, 24.0 * scale),
                egui::TextEdit::singleline(&mut browser.save_desc)
                    .hint_text(tr(lang, "Short description...", "Descripción corta..."))
                    .font(font_control(scale)),
            );
            egui::ComboBox::from_id_salt("pb_save_purpose")
                .selected_text(
                    egui::RichText::new(purpose_label(browser.save_purpose, lang))
                        .font(font_micro(scale)),
                )
                .width(136.0 * scale)
                .show_ui(&mut sui, |ui| {
                    for pp in PresetPurpose::ALL {
                        if ui
                            .selectable_label(browser.save_purpose == pp, purpose_label(pp, lang))
                            .clicked()
                        {
                            browser.save_purpose = pp;
                        }
                    }
                });
            egui::ComboBox::from_id_salt("pb_save_inst")
                .selected_text(
                    egui::RichText::new(instrument_label(browser.save_instrument, lang))
                        .font(font_micro(scale)),
                )
                .width(136.0 * scale)
                .show_ui(&mut sui, |ui| {
                    for pi in PresetInstrument::ALL {
                        if ui
                            .selectable_label(
                                browser.save_instrument == pi,
                                instrument_label(pi, lang),
                            )
                            .clicked()
                        {
                            browser.save_instrument = pi;
                        }
                    }
                });
            if ofv_pill_button(
                &mut sui,
                dither_surface,
                tr(lang, "SAVE", "GUARDAR"),
                true,
                accent,
                palette,
                24.0,
                scale,
                false,
            )
            .clicked()
                && !browser.save_name.trim().is_empty()
            {
                let snap = capture_full_snapshot(params, rack_bridge, mod_bridge);
                save_user_full_preset(UserFullPreset {
                    name: browser.save_name.trim().to_string(),
                    purpose: browser.save_purpose,
                    instrument: browser.save_instrument,
                    description: if browser.save_desc.trim().is_empty() {
                        tr(lang, "Custom user preset", "Preset de usuario").to_string()
                    } else {
                        browser.save_desc.trim().to_string()
                    },
                    snapshot: snap,
                });
                if let Ok(mut n) = params.active_preset_name.lock() {
                    *n = browser.save_name.trim().to_string();
                }
                browser.save_name.clear();
                browser.save_desc.clear();
                browser.saving_mode = false;
                browser.user_dirty = true;
            }
        }
    }

    // ===== 3. LEFT FEATHERED SIDEBAR + RIGHT OPEN 2-COLUMN DITHER CARD GRID =====
    let list_h = (body_rect.max.y - cur_y).max(160.0 * scale);
    let sidebar_w = 216.0 * scale;
    let sidebar_rect = Rect::from_min_size(
        egui::pos2(body_rect.min.x, cur_y),
        egui::vec2(sidebar_w, list_h),
    );
    out_rects.push(sidebar_rect);

    let sbp = ui.painter_at(sidebar_rect);
    dither_surface.paint_surface(&ctx, &sbp, sidebar_rect, palette.surface_fill, cell_px);

    let sb_inner = sidebar_rect.shrink2(egui::vec2(14.0 * scale, 12.0 * scale));
    let mut sb_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(sb_inner)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    sb_ui.spacing_mut().item_spacing.y = 0.0;

    egui::ScrollArea::vertical()
        .id_salt("pb_filter_scroll")
        .auto_shrink([false, false])
        .max_height(sb_inner.height())
        .show(&mut sb_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0 * scale;

            let fav_resp = ofv_pill_button(
                ui,
                dither_surface,
                &format!(
                    "   {} ({})",
                    tr(lang, "FAVORITES", "FAVORITOS"),
                    browser.favorites.len()
                ),
                browser.filter_favorites,
                [244.0, 194.0, 68.0],
                palette,
                22.0,
                scale,
                false,
            );
            let fav_star_col = if browser.filter_favorites {
                Color32::WHITE
            } else if !browser.favorites.is_empty() || fav_resp.hovered() {
                Color32::from_rgb(244, 194, 68)
            } else {
                palette.text_secondary
            };
            paint_star_icon(
                ui.painter(),
                egui::pos2(fav_resp.rect.min.x + 12.0 * scale, fav_resp.rect.center().y),
                4.2 * scale,
                browser.filter_favorites || !browser.favorites.is_empty(),
                fav_star_col,
            );
            if fav_resp.clicked() {
                browser.filter_favorites = !browser.filter_favorites;
            }
            ui.add_space(6.0 * scale);

            ui.label(
                egui::RichText::new(tr(lang, "ENGINE", "MOTOR"))
                    .font(font_section(scale))
                    .color(palette.text_secondary),
            );
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0 * scale, 4.0 * scale);
                if ofv_pill_button(
                    ui,
                    dither_surface,
                    tr(lang, "ALL", "TODO"),
                    browser.filter_engine.is_none(),
                    accent,
                    palette,
                    20.0,
                    scale,
                    false,
                )
                .clicked()
                {
                    browser.filter_engine = None;
                }
                for (mode, lbl) in [
                    (EngineMode::Cloud, "CLD"),
                    (EngineMode::Quantic, "QNT"),
                    (EngineMode::Stretch, "STR"),
                ] {
                    let (_, ec) = engine_badge(mode, palette.is_dark);
                    if ofv_pill_button(
                        ui,
                        dither_surface,
                        lbl,
                        browser.filter_engine == Some(mode),
                        ec,
                        palette,
                        20.0,
                        scale,
                        false,
                    )
                    .clicked()
                    {
                        browser.filter_engine = Some(mode);
                    }
                }
            });

            ui.add_space(10.0 * scale);
            ui.label(
                egui::RichText::new(tr(lang, "PURPOSE", "PROPÓSITO"))
                    .font(font_section(scale))
                    .color(palette.text_secondary),
            );
            if ofv_pill_button(
                ui,
                dither_surface,
                tr(lang, "All Purposes", "Todos"),
                browser.filter_purpose.is_none(),
                accent,
                palette,
                20.0,
                scale,
                false,
            )
            .clicked()
            {
                browser.filter_purpose = None;
            }
            for pp in PresetPurpose::ALL {
                if ofv_pill_button(
                    ui,
                    dither_surface,
                    purpose_label(pp, lang),
                    browser.filter_purpose == Some(pp),
                    accent,
                    palette,
                    20.0,
                    scale,
                    false,
                )
                .clicked()
                {
                    browser.filter_purpose = Some(pp);
                }
            }

            ui.add_space(10.0 * scale);
            ui.label(
                egui::RichText::new(tr(lang, "INSTRUMENT", "INSTRUMENTO"))
                    .font(font_section(scale))
                    .color(palette.text_secondary),
            );
            if ofv_pill_button(
                ui,
                dither_surface,
                tr(lang, "All Instruments", "Todos"),
                browser.filter_instrument.is_none(),
                accent,
                palette,
                20.0,
                scale,
                false,
            )
            .clicked()
            {
                browser.filter_instrument = None;
            }
            for pi in PresetInstrument::ALL {
                if ofv_pill_button(
                    ui,
                    dither_surface,
                    instrument_label(pi, lang),
                    browser.filter_instrument == Some(pi),
                    accent,
                    palette,
                    20.0,
                    scale,
                    false,
                )
                .clicked()
                {
                    browser.filter_instrument = Some(pi);
                }
            }

            let filtered = browser.filter_engine.is_some()
                || browser.filter_purpose.is_some()
                || browser.filter_instrument.is_some()
                || browser.filter_favorites
                || !browser.search.trim().is_empty();
            if filtered {
                ui.add_space(10.0 * scale);
                if ofv_pill_button(
                    ui,
                    dither_surface,
                    tr(lang, "RESET FILTERS", "LIMPIAR FILTROS"),
                    false,
                    accent,
                    palette,
                    22.0,
                    scale,
                    false,
                )
                .clicked()
                {
                    browser.filter_engine = None;
                    browser.filter_purpose = None;
                    browser.filter_instrument = None;
                    browser.filter_favorites = false;
                    browser.search.clear();
                }
            }
        });

    // Open borderless 2-column feathered preset card grid directly over the live Bayer background!
    let grid_rect = Rect::from_min_max(
        egui::pos2(sidebar_rect.max.x + gutter, cur_y),
        egui::pos2(body_rect.max.x, body_rect.max.y),
    );
    let active_name = params
        .active_preset_name
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    let q = browser.search.trim().to_lowercase();

    let mut grid_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(grid_rect)
            .layout(egui::Layout::top_down(egui::Align::LEFT)),
    );
    grid_ui.spacing_mut().item_spacing.y = 0.0;

    let mut delete_user_name: Option<String> = None;
    let mut toggle_fav_name: Option<String> = None;
    let mut close_after_load = false;

    enum CardEntry<'a> {
        User(&'a UserFullPreset),
        Factory(usize, &'a crate::presets::FullPreset),
    }

    let matching_users: Vec<UserFullPreset> = browser
        .user_presets
        .iter()
        .filter(|up| {
            if browser.filter_favorites && !browser.favorites.contains(&up.name) {
                return false;
            }
            if let Some(fe) = browser.filter_engine {
                if up.snapshot.engine != fe {
                    return false;
                }
            }
            if let Some(fp) = browser.filter_purpose {
                if up.purpose != fp {
                    return false;
                }
            }
            if let Some(fi) = browser.filter_instrument {
                if up.instrument != fi {
                    return false;
                }
            }
            if !q.is_empty() {
                let hay = format!(
                    "{} {} {} {} {} {}",
                    up.name,
                    up.description,
                    up.purpose.label(),
                    purpose_label(up.purpose, lang),
                    up.instrument.label(),
                    instrument_label(up.instrument, lang)
                )
                .to_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .cloned()
        .collect();

    let mut entries: Vec<CardEntry<'_>> = Vec::with_capacity(matching_users.len() + ALL_PRESETS.len());
    for up in &matching_users {
        entries.push(CardEntry::User(up));
    }
    for (idx, fp) in ALL_PRESETS.iter().enumerate() {
        if browser.filter_favorites && !browser.favorites.contains(fp.name) {
            continue;
        }
        if let Some(fe) = browser.filter_engine {
            if fp.engine != fe {
                continue;
            }
        }
        if let Some(fpur) = browser.filter_purpose {
            if fp.purpose != fpur {
                continue;
            }
        }
        if let Some(fi) = browser.filter_instrument {
            if fp.instrument != fi {
                continue;
            }
        }
        if !q.is_empty() {
            let hay = format!(
                "{} {} {} {} {} {} {}",
                fp.name,
                fp.description,
                fp.purpose.label(),
                purpose_label(fp.purpose, lang),
                fp.instrument.label(),
                instrument_label(fp.instrument, lang),
                fp.fx_summary
            )
            .to_lowercase();
            if !hay.contains(&q) {
                continue;
            }
        }
        entries.push(CardEntry::Factory(idx, fp));
    }

    let col_gap = 12.0 * scale;
    let card_h = 68.0 * scale;
    let col_w = ((grid_rect.width() - col_gap - 12.0 * scale) * 0.5).max(160.0 * scale);

    egui::ScrollArea::vertical()
        .id_salt("pb_list_scroll")
        .auto_shrink([false, false])
        .max_height(grid_rect.height())
        .show(&mut grid_ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0 * scale;
            if entries.is_empty() {
                ui.add_space(28.0 * scale);
                ui.label(
                    egui::RichText::new(tr(
                        lang,
                        "No presets match your filters.",
                        "Ningún preset coincide con los filtros.",
                    ))
                    .font(font_control(scale))
                    .color(palette.text_muted),
                );
                return;
            }

            for pair in entries.chunks(2) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = col_gap;
                    for entry in pair {
                        let (id_salt, name, desc, purpose, instrument, engine, fx_txt, is_user) =
                            match entry {
                                CardEntry::User(up) => {
                                    let fx = if up.snapshot.fx_slots.is_empty() {
                                        tr(lang, "CLEAN", "LIMPIO").to_string()
                                    } else {
                                        up.snapshot
                                            .fx_slots
                                            .iter()
                                            .map(|s| s.kind.display_name())
                                            .collect::<Vec<_>>()
                                            .join(" > ")
                                    };
                                    (
                                        egui::Id::new(("pb_uc", &up.name)),
                                        up.name.clone(),
                                        up.description.clone(),
                                        up.purpose,
                                        up.instrument,
                                        up.snapshot.engine,
                                        fx,
                                        true,
                                    )
                                }
                                CardEntry::Factory(idx, fp) => (
                                    egui::Id::new(("pb_fc", *idx)),
                                    fp.name.to_string(),
                                    fp.description.to_string(),
                                    fp.purpose,
                                    fp.instrument,
                                    fp.engine,
                                    fp.fx_summary.to_string(),
                                    false,
                                ),
                            };

                        let (tag, ec) = engine_badge(engine, palette.is_dark);
                        let is_cur = active_name == name;
                        let is_fav = browser.favorites.contains(&name);
                        let (crect, cresp) =
                            ui.allocate_exact_size(egui::vec2(col_w, card_h), Sense::click());
                        if cresp.hovered() {
                            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        }
                        let ht = ui.ctx().animate_bool_with_time(
                            id_salt.with("h"),
                            cresp.hovered(),
                            anim_time(ui.ctx(), 0.12),
                        );

                        let p = ui.painter_at(crect.expand(4.0 * scale));
                        let fill = if is_cur {
                            lerp_color(palette.card_bg, accent_color(ec, 58), 0.35)
                        } else {
                            lerp_color(palette.card_bg, palette.bg_elevated, ht * 0.45)
                        };
                        dither_surface.paint_surface(&ctx, &p, crect, fill, cell_px);

                        let fade_a = if is_cur { 95.0 + ht * 40.0 } else { ht * 68.0 };
                        if fade_a > 2.0 {
                            paint_square_h_dither_fade(
                                &p,
                                Rect::from_min_size(
                                    crect.min,
                                    egui::vec2(crect.width() * 0.72, crect.height()),
                                ),
                                accent_color(ec, fade_a as u8),
                                scale,
                            );
                        }

                        // Matching top FX-card signature accent bar
                        let bar_inset = 12.0 * scale;
                        p.rect_filled(
                            Rect::from_min_size(
                                egui::pos2(crect.min.x + bar_inset, crect.min.y + 4.0 * scale),
                                egui::vec2((crect.width() - bar_inset * 2.0).max(8.0), 2.2 * scale),
                            ),
                            scale,
                            accent_color(ec, if is_cur { 255 } else { (155.0 + ht * 95.0) as u8 }),
                        );

                        let lift = ht * 2.0 * scale;
                        let b_rect = Rect::from_min_size(
                            egui::pos2(crect.min.x + 12.0 * scale + lift, crect.min.y + 13.0 * scale),
                            egui::vec2(32.0 * scale, 14.0 * scale),
                        );
                        p.rect_filled(b_rect, 2.0 * scale, accent_color(ec, if is_cur { 245 } else { 190 }));
                        p.text(
                            b_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            tag,
                            font_micro(scale * 0.90),
                            Color32::WHITE,
                        );

                        let title_txt = if is_user {
                            format!("{} · {}", name.to_uppercase(), tr(lang, "USER", "USR"))
                        } else {
                            name.to_uppercase()
                        };
                        p.text(
                            egui::pos2(b_rect.max.x + 7.0 * scale, b_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            title_txt,
                            font_control(scale),
                            palette.text_primary,
                        );

                        p.text(
                            egui::pos2(crect.min.x + 12.0 * scale + lift, crect.min.y + 38.0 * scale),
                            egui::Align2::LEFT_CENTER,
                            &desc,
                            font_desc(scale),
                            palette.text_secondary,
                        );

                        p.text(
                            egui::pos2(crect.min.x + 12.0 * scale + lift, crect.min.y + 56.0 * scale),
                            egui::Align2::LEFT_CENTER,
                            format!(
                                "{} · {}",
                                purpose_label(purpose, lang),
                                instrument_label(instrument, lang)
                            ),
                            font_micro(scale * 0.90),
                            palette.text_muted,
                        );

                        p.text(
                            egui::pos2(crect.max.x - 12.0 * scale, crect.min.y + 56.0 * scale),
                            egui::Align2::RIGHT_CENTER,
                            fx_txt,
                            font_micro(scale * 0.90),
                            accent_color(ec, 240),
                        );

                        // Right-edge favorite star (+ delete for user presets)
                        let star_x = if is_user {
                            crect.max.x - 32.0 * scale
                        } else {
                            crect.max.x - 16.0 * scale
                        };
                        let star_rect = Rect::from_center_size(
                            egui::pos2(star_x, b_rect.center().y),
                            egui::vec2(16.0 * scale, 16.0 * scale),
                        );
                        let star_resp = ui.interact(star_rect, id_salt.with("fav"), Sense::click());
                        let sh = ui.ctx().animate_bool_with_time(
                            id_salt.with("favh"),
                            star_resp.hovered() || is_fav,
                            anim_time(ui.ctx(), 0.12),
                        );
                        paint_star_icon(
                            &p,
                            star_rect.center(),
                            (4.8 + sh * 0.8) * scale,
                            is_fav,
                            lerp_color(palette.text_muted, Color32::from_rgb(244, 194, 68), sh),
                        );

                        let mut del_clicked = false;
                        if is_user {
                            let drect = Rect::from_center_size(
                                egui::pos2(crect.max.x - 14.0 * scale, b_rect.center().y),
                                egui::vec2(16.0 * scale, 16.0 * scale),
                            );
                            let dresp = ui.interact(drect, id_salt.with("del"), Sense::click());
                            let dh = ui.ctx().animate_bool_with_time(
                                id_salt.with("delh"),
                                dresp.hovered(),
                                anim_time(ui.ctx(), 0.12),
                            );
                            if dh > 0.02 {
                                p.rect_filled(
                                    drect.shrink(1.0 * scale),
                                    2.0 * scale,
                                    Color32::from_rgba_unmultiplied(228, 86, 86, (dh * 185.0) as u8),
                                );
                            }
                            p.text(
                                drect.center(),
                                egui::Align2::CENTER_CENTER,
                                "x",
                                font_control(scale),
                                lerp_color(palette.text_muted, Color32::WHITE, dh),
                            );
                            del_clicked = dresp.clicked();
                        }

                        if star_resp.clicked() {
                            toggle_fav_name = Some(name);
                        } else if del_clicked {
                            delete_user_name = Some(name);
                        } else if cresp.clicked() || cresp.double_clicked() {
                            match entry {
                                CardEntry::User(up) => {
                                    apply_full_snapshot(
                                        &up.name,
                                        &up.snapshot,
                                        params,
                                        rack_bridge,
                                        mod_bridge,
                                        setter,
                                    );
                                }
                                CardEntry::Factory(idx, _) => {
                                    apply_full_preset(*idx, params, rack_bridge, setter);
                                }
                            }
                            if cresp.double_clicked() {
                                close_after_load = true;
                            }
                        }
                    }
                });
            }
        });

    if let Some(fnm) = toggle_fav_name {
        let now_fav = toggle_favorite_preset(&fnm);
        if now_fav {
            browser.favorites.insert(fnm);
        } else {
            browser.favorites.remove(&fnm);
        }
    }
    if let Some(dn) = delete_user_name {
        delete_user_full_preset(&dn);
        browser.user_dirty = true;
    }
    if close_after_load {
        browser.open = false;
        browser.saving_mode = false;
    }

    out_rects
}
