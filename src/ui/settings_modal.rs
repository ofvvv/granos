//! Compact centered Bayer-bordered Settings modal opened by clicking `grano`.
//! Provides Language switching (EN / ES), Reduce Animations toggle, and a
//! reverse-relief (debossed) metallic `made by ofv` engraving directly on the surface.

use crate::ui::i18n::{anim_time, set_reduce_motion, set_ui_lang, tr, UiLang};
use crate::ui::surface::DitherSurfacePainter;
use crate::ui::theme::{font_brand, font_control, font_heading, font_micro, font_section, ThemePalette};
use crate::ui::user_store::{save_user_lang, save_user_reduce_motion};
use crate::ui::widgets::ofv_pill_button;
use nih_plug_egui::egui::{self, Color32, Pos2, Rect, Sense};

/// Renders `made by ofv` directly onto the modal background with a debossed
/// (reverse-relief) metallic engraved finish — no gray plaque or background box.
fn paint_debossed_metallic_signature(
    painter: &egui::Painter,
    center: Pos2,
    is_dark: bool,
    scale: f32,
) {
    let font = font_brand(scale * 0.92);
    let text = "made by ofv";

    let (groove_shadow, spec_rim, metal_sheen, metal_core) = if is_dark {
        (
            Color32::from_rgba_unmultiplied(0, 0, 0, 185),
            Color32::from_rgba_unmultiplied(235, 244, 255, 130),
            Color32::from_rgba_unmultiplied(186, 198, 218, 90),
            Color32::from_rgb(132, 144, 164),
        )
    } else {
        (
            Color32::from_rgba_unmultiplied(24, 30, 42, 145),
            Color32::from_rgba_unmultiplied(255, 255, 255, 225),
            Color32::from_rgba_unmultiplied(178, 188, 204, 110),
            Color32::from_rgb(104, 114, 130),
        )
    };

    // 1. Top-left dark inner groove shadow (creates sunken reverse-relief depth)
    painter.text(
        Pos2::new(center.x - 0.75 * scale, center.y - 0.85 * scale),
        egui::Align2::CENTER_CENTER,
        text,
        font.clone(),
        groove_shadow,
    );
    // 2. Bottom-right sharp metallic specular rim highlight
    painter.text(
        Pos2::new(center.x + 0.75 * scale, center.y + 0.90 * scale),
        egui::Align2::CENTER_CENTER,
        text,
        font.clone(),
        spec_rim,
    );
    // 3. Subtle cool silver inner metallic sheen
    painter.text(
        Pos2::new(center.x, center.y + 0.25 * scale),
        egui::Align2::CENTER_CENTER,
        text,
        font.clone(),
        metal_sheen,
    );
    // 4. Engraved brushed-steel core
    painter.text(center, egui::Align2::CENTER_CENTER, text, font, metal_core);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_settings_modal(
    ctx: &egui::Context,
    full_rect: Rect,
    open: &mut bool,
    lang: &mut UiLang,
    reduce_motion: &mut bool,
    dither_surface: &mut DitherSurfacePainter,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) {
    let open_t = ctx.animate_bool_with_time(
        egui::Id::new("ofv_settings_open"),
        *open,
        anim_time(ctx, 0.16),
    );
    if open_t <= 0.01 {
        return;
    }

    if *open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        *open = false;
        return;
    }

    let modal_w = 328.0 * scale;
    let modal_h = 232.0 * scale;
    let slide_y = (1.0 - open_t) * 10.0 * scale;
    let modal_rect = Rect::from_center_size(
        egui::pos2(full_rect.center().x, full_rect.center().y + slide_y),
        egui::vec2(modal_w, modal_h),
    );
    let cell_px = (1.25 * scale).round().max(1.0);
    let modal_fill = Color32::from_rgba_unmultiplied(
        palette.surface_fill.r(),
        palette.surface_fill.g(),
        palette.surface_fill.b(),
        (palette.surface_fill.a() as f32 * open_t) as u8,
    );

    egui::Area::new(egui::Id::new("ofv_settings_modal"))
        .order(egui::Order::Foreground)
        .fixed_pos(full_rect.min)
        .interactable(*open)
        .show(ctx, |ui| {
            let (_, scrim_resp) = ui.allocate_exact_size(full_rect.size(), Sense::click());
            let base_a = if palette.is_dark { 145.0 } else { 96.0 };
            let scrim_col = if palette.is_dark {
                Color32::from_rgba_unmultiplied(5, 7, 12, (base_a * open_t) as u8)
            } else {
                Color32::from_rgba_unmultiplied(26, 32, 44, (base_a * open_t) as u8)
            };
            ui.painter().rect_filled(full_rect, 0.0, scrim_col);
            if scrim_resp.clicked() {
                if let Some(pos) = scrim_resp.interact_pointer_pos() {
                    if !modal_rect.contains(pos) {
                        *open = false;
                        return;
                    }
                }
            }

            let mp = ui.painter_at(modal_rect);
            dither_surface.paint_surface(ctx, &mp, modal_rect, modal_fill, cell_px);

            let inner = modal_rect.shrink2(egui::vec2(20.0 * scale, 18.0 * scale));
            let mut mui = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(egui::Layout::top_down(egui::Align::LEFT)),
            );
            mui.spacing_mut().item_spacing.y = 0.0;

            let cur_lang = *lang;

            // Row 1: Header
            mui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(tr(cur_lang, "SETTINGS", "CONFIGURACIÓN"))
                        .font(font_heading(scale))
                        .color(palette.text_primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ofv_pill_button(
                        ui,
                        dither_surface,
                        "x",
                        false,
                        accent,
                        palette,
                        20.0,
                        scale,
                        false,
                    )
                    .clicked()
                    {
                        *open = false;
                    }
                });
            });
            mui.add_space(16.0 * scale);

            // Row 2: Language selector
            mui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0 * scale;
                    ui.label(
                        egui::RichText::new(tr(cur_lang, "LANGUAGE", "IDIOMA"))
                            .font(font_section(scale))
                            .color(palette.text_primary),
                    );
                    ui.label(
                        egui::RichText::new(tr(
                            cur_lang,
                            "Display language",
                            "Idioma de la interfaz",
                        ))
                        .font(font_micro(scale))
                        .color(palette.text_muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0 * scale;
                    if ofv_pill_button(
                        ui,
                        dither_surface,
                        "ESPAÑOL",
                        cur_lang == UiLang::Es,
                        accent,
                        palette,
                        22.0,
                        scale,
                        false,
                    )
                    .clicked()
                    {
                        *lang = UiLang::Es;
                        save_user_lang(UiLang::Es);
                        set_ui_lang(ctx, UiLang::Es);
                    }
                    if ofv_pill_button(
                        ui,
                        dither_surface,
                        "ENGLISH",
                        cur_lang == UiLang::En,
                        accent,
                        palette,
                        22.0,
                        scale,
                        false,
                    )
                    .clicked()
                    {
                        *lang = UiLang::En;
                        save_user_lang(UiLang::En);
                        set_ui_lang(ctx, UiLang::En);
                    }
                });
            });
            mui.add_space(18.0 * scale);

            // Row 3: Reduce Animations toggle
            mui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0 * scale;
                    ui.label(
                        egui::RichText::new(tr(
                            cur_lang,
                            "REDUCE ANIMATIONS",
                            "REDUCIR ANIMACIONES",
                        ))
                        .font(font_section(scale))
                        .color(palette.text_primary),
                    );
                    ui.label(
                        egui::RichText::new(tr(
                            cur_lang,
                            "Calmer transitions & bg",
                            "Transiciones y fondo suaves",
                        ))
                        .font(font_micro(scale))
                        .color(palette.text_muted),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0 * scale;
                    let on_lbl = tr(cur_lang, "ON", "SÍ");
                    let off_lbl = tr(cur_lang, "OFF", "NO");
                    if ofv_pill_button(
                        ui,
                        dither_surface,
                        on_lbl,
                        *reduce_motion,
                        accent,
                        palette,
                        22.0,
                        scale,
                        false,
                    )
                    .clicked()
                    {
                        *reduce_motion = true;
                        save_user_reduce_motion(true);
                        set_reduce_motion(ctx, true);
                    }
                    if ofv_pill_button(
                        ui,
                        dither_surface,
                        off_lbl,
                        !*reduce_motion,
                        accent,
                        palette,
                        22.0,
                        scale,
                        false,
                    )
                    .clicked()
                    {
                        *reduce_motion = false;
                        save_user_reduce_motion(false);
                        set_reduce_motion(ctx, false);
                    }
                });
            });

            // Subtle hint line + debossed metallic `made by ofv` directly on modal surface
            mui.painter().text(
                egui::pos2(inner.center().x, inner.max.y - 42.0 * scale),
                egui::Align2::CENTER_CENTER,
                tr(
                    cur_lang,
                    "Saved automatically · Esc to close",
                    "Guardado automático · Esc para cerrar",
                ),
                font_control(scale * 0.85),
                palette.text_muted,
            );
            paint_debossed_metallic_signature(
                &mui.painter_at(inner),
                egui::pos2(inner.center().x, inner.max.y - 16.0 * scale),
                palette.is_dark,
                scale,
            );
        });
}
