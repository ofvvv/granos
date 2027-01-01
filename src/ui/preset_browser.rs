//! Full-overlay categorized Preset Browser modal designed as 3 floating
//! Bayer-feathered surfaces over the live animated background, using unified
//! JetBrains Mono typography and exact 1:1 square-pixel Bayer hover dissolves.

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
use nih_plug_egui::egui::{self, Color32, Rect, Sense, Stroke};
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

#[allow(clippy::too_many_arguments)]
pub fn draw_preset_browser_overlay(
    ctx: &egui::Context,
    full_rect: Rect,
    stage_rect: Rect,
    browser: &mut PresetBrowserState,
    params: &OfvGrainParams,
    rack_bridge: &RackBridge,
    mod_bridge: &ModMatrixBridge,
    setter: &ParamSetter,
    dither_surface: &mut DitherSurfacePainter,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let lang = ui_lang(ctx);
    let open_t = ctx.animate_bool_with_time(
        egui::Id::new("pb_open_anim"),
        browser.open,
        anim_time(ctx, 0.16),
    );
    if open_t <= 0.01 {
        return;
    }

    if browser.open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        browser.open = false;
        browser.saving_mode = false;
        return;
    }

    if browser.user_dirty {
        browser.user_presets = load_user_full_presets();
        browser.favorites = load_favorite_presets();
        browser.user_dirty = false;
    }

    let modal_w = (stage_rect.width() * 0.90).min(full_rect.width() - 36.0 * scale);
    let modal_h = (stage_rect.height() * 0.86).min(full_rect.height() - 36.0 * scale);
    let slide_y = (1.0 - open_t) * 14.0 * scale;
    let modal_rect = Rect::from_center_size(
        egui::pos2(full_rect.center().x, full_rect.center().y + slide_y),
        egui::vec2(modal_w, modal_h),
    );
    let cell_px = (1.25 * scale).round().max(1.0);
    let gutter = 12.0 * scale;
    let modal_fill = Color32::from_rgba_unmultiplied(
        palette.surface_fill.r(),
        palette.surface_fill.g(),
        palette.surface_fill.b(),
        (palette.surface_fill.a() as f32 * open_t) as u8,
    );

    egui::Area::new(egui::Id::new("ofv_preset_browser_overlay"))
        .order(egui::Order::Foreground)
        .fixed_pos(full_rect.min)
        .interactable(browser.open)
        .show(ctx, |ui| {
            // Soft translucent scrim letting the live Bayer background breathe between panels
            let (_, scrim_resp) = ui.allocate_exact_size(full_rect.size(), Sense::click());
            let base_a = if palette.is_dark { 158.0 } else { 104.0 };
            let scrim_col = if palette.is_dark {
                Color32::from_rgba_unmultiplied(5, 7, 12, (base_a * open_t) as u8)
            } else {
                Color32::from_rgba_unmultiplied(26, 32, 44, (base_a * open_t) as u8)
            };
            ui.painter().rect_filled(full_rect, 0.0, scrim_col);
            if scrim_resp.clicked() {
                if let Some(pos) = scrim_resp.interact_pointer_pos() {
                    if !modal_rect.contains(pos) {
                        browser.open = false;
                        browser.saving_mode = false;
                        return;
                    }
                }
            }

            let mut cur_y = modal_rect.min.y;

            // ===== PANEL 1: FLOATING TOP HEADER PANEL =====
            let header_h = 52.0 * scale;
            let header_rect = Rect::from_min_size(
                egui::pos2(modal_rect.min.x, cur_y),
                egui::vec2(modal_rect.width(), header_h),
            );
            cur_y += header_h + gutter;

            let hp = ui.painter_at(header_rect);
            dither_surface.paint_surface(ctx, &hp, header_rect, modal_fill, cell_px);

            let h_inner = header_rect.shrink2(egui::vec2(18.0 * scale, 10.0 * scale));
            let mut hui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(h_inner)
                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
            );
            hui.spacing_mut().item_spacing.x = 10.0 * scale;

            hui.label(
                egui::RichText::new(tr(lang, "PRESET BROWSER", "NAVEGADOR DE PRESETS"))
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
                    tr(lang, "CLOSE", "CERRAR"),
                    false,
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
                let search_w = 224.0 * scale;
                let search_h = 24.0 * scale;
                let (srect, _) =
                    ui.allocate_exact_size(egui::vec2(search_w, search_h), Sense::hover());
                ui.painter()
                    .rect_filled(srect, 2.5 * scale, palette.well_fill);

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
                        crate::ui::theme::lerp_color(palette.text_muted, Color32::WHITE, xh),
                    );
                    if xresp.clicked() {
                        browser.search.clear();
                    }
                }
            });

            // ===== OPTIONAL PANEL 1b: SMOOTH ANIMATED INLINE SAVE DRAWER =====
            let save_t = ctx.animate_bool_with_time(
                egui::Id::new("pb_save_drawer_t"),
                browser.saving_mode,
                anim_time(ctx, 0.18),
            );
            if save_t > 0.01 {
                let save_h = 48.0 * scale * save_t;
                let save_rect = Rect::from_min_size(
                    egui::pos2(modal_rect.min.x, cur_y),
                    egui::vec2(modal_rect.width(), save_h),
                );
                cur_y += save_h + 10.0 * scale * save_t;

                let sp = ui.painter_at(save_rect);
                let save_fill = Color32::from_rgba_unmultiplied(
                    modal_fill.r(),
                    modal_fill.g(),
                    modal_fill.b(),
                    (modal_fill.a() as f32 * save_t) as u8,
                );
                dither_surface.paint_surface(ctx, &sp, save_rect, save_fill, cell_px);

                if save_t > 0.45 {
                    let mut sui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(save_rect.shrink2(egui::vec2(16.0 * scale, 10.0 * scale)))
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    sui.set_clip_rect(save_rect);
                    sui.spacing_mut().item_spacing.x = 8.0 * scale;
                    sui.add_sized(
                        egui::vec2(168.0 * scale, 24.0 * scale),
                        egui::TextEdit::singleline(&mut browser.save_name)
                            .hint_text(tr(lang, "Preset name...", "Nombre del preset..."))
                            .font(font_control(scale)),
                    );
                    sui.add_sized(
                        egui::vec2(214.0 * scale, 24.0 * scale),
                        egui::TextEdit::singleline(&mut browser.save_desc)
                            .hint_text(tr(lang, "Short description...", "Descripción corta..."))
                            .font(font_control(scale)),
                    );
                    egui::ComboBox::from_id_salt("pb_save_purpose")
                        .selected_text(
                            egui::RichText::new(purpose_label(browser.save_purpose, lang))
                                .font(font_micro(scale)),
                        )
                        .width(124.0 * scale)
                        .show_ui(&mut sui, |ui| {
                            for pp in PresetPurpose::ALL {
                                if ui
                                    .selectable_label(
                                        browser.save_purpose == pp,
                                        purpose_label(pp, lang),
                                    )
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
                        .width(124.0 * scale)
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

            // ===== TWO FLOATING LOWER PANELS (LEFT FILTERS + RIGHT LIST) =====
            let body_h = (modal_rect.max.y - cur_y).max(160.0 * scale);
            let sidebar_w = 226.0 * scale;
            let list_w = (modal_rect.width() - sidebar_w - gutter).max(260.0 * scale);

            let sidebar_rect = Rect::from_min_size(
                egui::pos2(modal_rect.min.x, cur_y),
                egui::vec2(sidebar_w, body_h),
            );
            let list_panel_rect = Rect::from_min_size(
                egui::pos2(modal_rect.min.x + sidebar_w + gutter, cur_y),
                egui::vec2(list_w, body_h),
            );

            // Panel 2: Floating Bayer-feathered Filter Sidebar
            let sbp = ui.painter_at(sidebar_rect);
            dither_surface.paint_surface(ctx, &sbp, sidebar_rect, modal_fill, cell_px);

            let sb_inner = sidebar_rect.shrink2(egui::vec2(14.0 * scale, 14.0 * scale));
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

            // Panel 3: Floating Bayer-feathered Preset List Panel
            let lp = ui.painter_at(list_panel_rect);
            dither_surface.paint_surface(ctx, &lp, list_panel_rect, modal_fill, cell_px);

            let list_inner = list_panel_rect.shrink2(egui::vec2(14.0 * scale, 14.0 * scale));
            let active_name = params
                .active_preset_name
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default();
            let q = browser.search.trim().to_lowercase();

            let mut list_ui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(list_inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            list_ui.spacing_mut().item_spacing.y = 0.0;

            let mut delete_user_name: Option<String> = None;
            let mut toggle_fav_name: Option<String> = None;
            let mut close_after_load = false;
            let row_w = (list_inner.width() - 10.0 * scale).max(160.0 * scale);

            egui::ScrollArea::vertical()
                .id_salt("pb_list_scroll")
                .auto_shrink([false, false])
                .max_height(list_inner.height())
                .show(&mut list_ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 6.0 * scale;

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

                    for up in &matching_users {
                        let (tag, ec) = engine_badge(up.snapshot.engine, palette.is_dark);
                        let is_cur = active_name == up.name;
                        let fx_txt = if up.snapshot.fx_slots.is_empty() {
                            tr(lang, "CLEAN", "LIMPIO").to_string()
                        } else {
                            up.snapshot
                                .fx_slots
                                .iter()
                                .map(|s| s.kind.display_name())
                                .collect::<Vec<_>>()
                                .join(" > ")
                        };
                        let row_h = 46.0 * scale;
                        let (rrect, rresp) =
                            ui.allocate_exact_size(egui::vec2(row_w, row_h), Sense::click());
                        let ht = ui.ctx().animate_bool_with_time(
                            rresp.id.with("h"),
                            rresp.hovered(),
                            anim_time(ui.ctx(), 0.12),
                        );
                        let nudge = ht * 3.0 * scale;
                        let p = ui.painter_at(rrect);
                        p.rect_filled(rrect, 2.5 * scale, palette.well_fill);

                        let fade_a = if is_cur {
                            110.0 + ht * 42.0
                        } else {
                            ht * 78.0
                        };
                        if fade_a > 2.0 {
                            paint_square_h_dither_fade(
                                &p,
                                Rect::from_min_size(
                                    rrect.min,
                                    egui::vec2(rrect.width() * 0.72, rrect.height()),
                                ),
                                accent_color(ec, fade_a as u8),
                                scale,
                            );
                        }
                        p.rect_filled(
                            Rect::from_min_size(rrect.min, egui::vec2(3.0 * scale, rrect.height())),
                            0.0,
                            accent_color(ec, 255),
                        );

                        let b_rect = Rect::from_min_size(
                            egui::pos2(rrect.min.x + 12.0 * scale + nudge, rrect.min.y + 8.0 * scale),
                            egui::vec2(34.0 * scale, 14.0 * scale),
                        );
                        p.rect_filled(b_rect, 2.0 * scale, accent_color(ec, 215));
                        p.text(
                            b_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            tag,
                            font_micro(scale),
                            Color32::WHITE,
                        );

                        p.text(
                            egui::pos2(b_rect.max.x + 8.0 * scale, b_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            format!(
                                "{}  ·  {}",
                                up.name.to_uppercase(),
                                tr(lang, "USER", "USUARIO")
                            ),
                            font_control(scale),
                            palette.text_primary,
                        );
                        p.text(
                            egui::pos2(rrect.min.x + 12.0 * scale + nudge, rrect.min.y + 33.0 * scale),
                            egui::Align2::LEFT_CENTER,
                            &up.description,
                            font_desc(scale),
                            palette.text_secondary,
                        );
                        p.text(
                            egui::pos2(rrect.max.x - 32.0 * scale, b_rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            format!(
                                "{} · {}",
                                purpose_label(up.purpose, lang),
                                instrument_label(up.instrument, lang)
                            ),
                            font_micro(scale),
                            palette.text_muted,
                        );
                        p.text(
                            egui::pos2(rrect.max.x - 32.0 * scale, rrect.min.y + 33.0 * scale),
                            egui::Align2::RIGHT_CENTER,
                            fx_txt,
                            font_micro(scale),
                            accent_color(ec, 240),
                        );

                        let is_fav = browser.favorites.contains(&up.name);
                        let star_rect = Rect::from_center_size(
                            egui::pos2(rrect.max.x - 32.0 * scale, rrect.center().y),
                            egui::vec2(16.0 * scale, 16.0 * scale),
                        );
                        let star_resp = ui.interact(
                            star_rect,
                            egui::Id::new(("pb_ufav", &up.name)),
                            Sense::click(),
                        );
                        let sh = ui.ctx().animate_bool_with_time(
                            star_resp.id.with("h"),
                            star_resp.hovered() || is_fav,
                            anim_time(ui.ctx(), 0.12),
                        );
                        paint_star_icon(
                            &p,
                            star_rect.center(),
                            (5.0 + sh * 0.8) * scale,
                            is_fav,
                            lerp_color(palette.text_muted, Color32::from_rgb(244, 194, 68), sh),
                        );
                        let drect = Rect::from_center_size(
                            egui::pos2(rrect.max.x - 14.0 * scale, rrect.center().y),
                            egui::vec2(16.0 * scale, 16.0 * scale),
                        );
                        let dresp = ui.interact(
                            drect,
                            egui::Id::new(("pb_del", &up.name)),
                            Sense::click(),
                        );
                        let dh = ui.ctx().animate_bool_with_time(
                            dresp.id.with("h"),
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
                            crate::ui::theme::lerp_color(palette.text_muted, Color32::WHITE, dh),
                        );
                        if star_resp.clicked() {
                            toggle_fav_name = Some(up.name.clone());
                        } else if dresp.clicked() {
                            delete_user_name = Some(up.name.clone());
                        } else if rresp.clicked() {
                            apply_full_snapshot(&up.name, &up.snapshot, params, rack_bridge, mod_bridge, setter);
                        } else if rresp.double_clicked() {
                            apply_full_snapshot(&up.name, &up.snapshot, params, rack_bridge, mod_bridge, setter);
                            close_after_load = true;
                        }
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

                        let (tag, ec) = engine_badge(fp.engine, palette.is_dark);
                        let is_cur = active_name == fp.name;
                        let row_h = 46.0 * scale;
                        let (rrect, rresp) =
                            ui.allocate_exact_size(egui::vec2(row_w, row_h), Sense::click());
                        let ht = ui.ctx().animate_bool_with_time(
                            rresp.id.with("h"),
                            rresp.hovered(),
                            anim_time(ui.ctx(), 0.12),
                        );
                        let nudge = ht * 3.0 * scale;
                        let p = ui.painter_at(rrect);
                        p.rect_filled(rrect, 2.5 * scale, palette.well_fill);

                        let fade_a = if is_cur {
                            110.0 + ht * 42.0
                        } else {
                            ht * 78.0
                        };
                        if fade_a > 2.0 {
                            paint_square_h_dither_fade(
                                &p,
                                Rect::from_min_size(
                                    rrect.min,
                                    egui::vec2(rrect.width() * 0.72, rrect.height()),
                                ),
                                accent_color(ec, fade_a as u8),
                                scale,
                            );
                        }
                        p.rect_filled(
                            Rect::from_min_size(rrect.min, egui::vec2(3.0 * scale, rrect.height())),
                            0.0,
                            accent_color(ec, if is_cur { 255 } else { 155 }),
                        );

                        let b_rect = Rect::from_min_size(
                            egui::pos2(rrect.min.x + 12.0 * scale + nudge, rrect.min.y + 8.0 * scale),
                            egui::vec2(34.0 * scale, 14.0 * scale),
                        );
                        p.rect_filled(
                            b_rect,
                            2.0 * scale,
                            accent_color(ec, if is_cur { 245 } else { 185 }),
                        );
                        p.text(
                            b_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            tag,
                            font_micro(scale),
                            Color32::WHITE,
                        );

                        p.text(
                            egui::pos2(b_rect.max.x + 8.0 * scale, b_rect.center().y),
                            egui::Align2::LEFT_CENTER,
                            fp.name.to_uppercase(),
                            font_control(scale),
                            palette.text_primary,
                        );
                        p.text(
                            egui::pos2(rrect.min.x + 12.0 * scale + nudge, rrect.min.y + 33.0 * scale),
                            egui::Align2::LEFT_CENTER,
                            fp.description,
                            font_desc(scale),
                            palette.text_secondary,
                        );
                        let is_fav = browser.favorites.contains(fp.name);
                        let f_star_rect = Rect::from_center_size(
                            egui::pos2(rrect.max.x - 16.0 * scale, b_rect.center().y),
                            egui::vec2(16.0 * scale, 16.0 * scale),
                        );
                        let f_star_resp = ui.interact(
                            f_star_rect,
                            egui::Id::new(("pb_ffav", idx)),
                            Sense::click(),
                        );
                        let fsh = ui.ctx().animate_bool_with_time(
                            f_star_resp.id.with("h"),
                            f_star_resp.hovered() || is_fav,
                            anim_time(ui.ctx(), 0.12),
                        );
                        paint_star_icon(
                            &p,
                            f_star_rect.center(),
                            (4.8 + fsh * 0.8) * scale,
                            is_fav,
                            lerp_color(palette.text_muted, Color32::from_rgb(244, 194, 68), fsh),
                        );
                        p.text(
                            egui::pos2(rrect.max.x - 30.0 * scale, b_rect.center().y),
                            egui::Align2::RIGHT_CENTER,
                            format!(
                                "{} · {}",
                                purpose_label(fp.purpose, lang),
                                instrument_label(fp.instrument, lang)
                            ),
                            font_micro(scale),
                            palette.text_muted,
                        );
                        p.text(
                            egui::pos2(rrect.max.x - 14.0 * scale, rrect.min.y + 33.0 * scale),
                            egui::Align2::RIGHT_CENTER,
                            fp.fx_summary,
                            font_micro(scale),
                            accent_color(ec, 240),
                        );

                        if f_star_resp.clicked() {
                            toggle_fav_name = Some(fp.name.to_string());
                        } else if rresp.clicked() {
                            apply_full_preset(idx, params, rack_bridge, setter);
                        }
                        if !f_star_resp.clicked() && rresp.double_clicked() {
                            apply_full_preset(idx, params, rack_bridge, setter);
                            close_after_load = true;
                        }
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
        });
}
