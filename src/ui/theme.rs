use nih_plug_egui::egui::{self, Color32, FontData, FontDefinitions, FontFamily};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiTab {
    Cloud,
    Quantic,
    Stretch,
}

impl UiTab {
    pub fn accent_rgb(self) -> [f32; 3] {
        match self {
            UiTab::Cloud => [82.0, 156.0, 248.0],    // architectural blue
            UiTab::Quantic => [174.0, 112.0, 248.0], // luminous purple
            UiTab::Stretch => [238.0, 86.0, 98.0],   // crimson red
        }
    }

    pub fn post_accent_rgb(self) -> [f32; 3] {
        match self {
            UiTab::Cloud => [64.0, 208.0, 218.0],    // ice cyan
            UiTab::Quantic => [226.0, 108.0, 218.0], // orchid magenta
            UiTab::Stretch => [246.0, 138.0, 82.0],  // ember coral
        }
    }
}

/// Canonical design-system layout tokens (base 1120 x 840, 4:3, exact feather-safe budget).
pub const KNOB_DIAMETER: f32 = 34.0;
pub const KNOB_SLOT_W: f32 = 54.0;
pub const KNOB_SLOT_H: f32 = 56.0;
pub const ENGINE_KNOB_GAP: f32 = 9.0;
pub const OUTER_MARGIN: f32 = 22.0;

#[derive(Clone, Copy)]
pub struct ThemePalette {
    pub is_dark: bool,
    pub bg_base: [u8; 3],
    pub bg_surface: Color32,
    pub bg_elevated: Color32,
    pub bg_subtle: Color32,
    pub card_bg: Color32,
    pub surface_fill: Color32,
    pub well_fill: Color32,
    pub border: Color32,
    pub border_strong: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub dither_mid: [u8; 3],
    pub scrim: Color32,
}

impl ThemePalette {
    pub fn from_dark(is_dark: bool) -> Self {
        if is_dark {
            // Elevated 3-level cool charcoal-slate dark palette mirroring light mode's figure-ground depth.
            Self {
                is_dark: true,
                bg_base: [8, 10, 15],
                bg_surface: Color32::from_rgba_unmultiplied(27, 33, 45, 224),
                bg_elevated: Color32::from_rgba_unmultiplied(38, 46, 62, 244),
                bg_subtle: Color32::from_rgba_unmultiplied(22, 27, 38, 228),
                card_bg: Color32::from_rgba_unmultiplied(27, 33, 45, 224),
                surface_fill: Color32::from_rgba_unmultiplied(27, 33, 45, 224),
                well_fill: Color32::from_rgba_unmultiplied(13, 17, 24, 228),
                border: Color32::from_rgba_unmultiplied(255, 255, 255, 38),
                border_strong: Color32::from_rgba_unmultiplied(255, 255, 255, 86),
                text_primary: Color32::from_rgb(246, 249, 254),
                text_secondary: Color32::from_rgb(206, 214, 230),
                text_muted: Color32::from_rgb(144, 156, 178),
                dither_mid: [17, 21, 30],
                scrim: Color32::from_rgba_unmultiplied(6, 8, 12, 168),
            }
        } else {
            Self {
                is_dark: false,
                bg_base: [232, 236, 243],
                bg_surface: Color32::from_rgba_unmultiplied(246, 248, 252, 226),
                bg_elevated: Color32::from_rgba_unmultiplied(255, 255, 255, 246),
                bg_subtle: Color32::from_rgba_unmultiplied(226, 231, 240, 216),
                card_bg: Color32::from_rgba_unmultiplied(244, 247, 252, 206),
                surface_fill: Color32::from_rgba_unmultiplied(244, 247, 252, 204),
                well_fill: Color32::from_rgba_unmultiplied(224, 229, 238, 188),
                border: Color32::from_rgba_unmultiplied(11, 14, 20, 42),
                border_strong: Color32::from_rgba_unmultiplied(11, 14, 20, 96),
                text_primary: Color32::from_rgb(12, 16, 24),
                text_secondary: Color32::from_rgb(38, 46, 60),
                text_muted: Color32::from_rgb(80, 90, 108),
                dither_mid: [212, 218, 228],
                scrim: Color32::from_rgba_unmultiplied(238, 242, 248, 145),
            }
        }
    }
}

/// Continuously lerp an FX accent color from neutral monochrome gray (`mix = 0.0`)
/// to full vivid saturation (`mix = 1.0`).
#[inline]
pub fn desaturate_accent(rgb: [f32; 3], mix: f32, is_dark: bool) -> [f32; 3] {
    let t = mix.clamp(0.0, 1.0);
    let gray = if is_dark {
        [134.0, 140.0, 152.0]
    } else {
        [124.0, 130.0, 142.0]
    };
    [
        gray[0] + (rgb[0] - gray[0]) * t,
        gray[1] + (rgb[1] - gray[1]) * t,
        gray[2] + (rgb[2] - gray[2]) * t,
    ]
}

/// Tune accent luminance so dark mode gleams cleanly against slate while light mode stays crisp.
pub fn accent_for_theme(rgb: [f32; 3], is_dark: bool) -> [f32; 3] {
    if is_dark {
        [
            (rgb[0] * 1.06 + 8.0).min(255.0),
            (rgb[1] * 1.06 + 8.0).min(255.0),
            (rgb[2] * 1.06 + 8.0).min(255.0),
        ]
    } else {
        [rgb[0] * 0.72, rgb[1] * 0.70, rgb[2] * 0.76]
    }
}

pub fn accent_color(rgb: [f32; 3], alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(
        rgb[0].round().clamp(0.0, 255.0) as u8,
        rgb[1].round().clamp(0.0, 255.0) as u8,
        rgb[2].round().clamp(0.0, 255.0) as u8,
        alpha,
    )
}

pub fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

pub fn serif_italic(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("serif_italic".into()))
}

pub fn serif(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("serif".into()))
}

pub fn mono(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Monospace)
}

pub fn mono_med(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("mono_med".into()))
}

pub fn sans(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Proportional)
}

// Strict typographic scale tokens:
// - Instrument Serif Italic exclusively for the `ofv grain` brand mark
// - Crisp JetBrains Mono across ALL controls, knob labels, values, headers & browser text
//   matching the exact style of `CLOUD / QUANTIC / STRETCH` and section overlines.
#[inline]
pub fn font_brand(scale: f32) -> egui::FontId {
    serif_italic(25.0 * scale)
}

#[inline]
pub fn font_heading(scale: f32) -> egui::FontId {
    mono_med(12.0 * scale)
}

#[inline]
pub fn font_desc(scale: f32) -> egui::FontId {
    mono(8.6 * scale)
}

#[inline]
pub fn font_section(scale: f32) -> egui::FontId {
    mono_med(9.0 * scale)
}

#[inline]
pub fn font_control(scale: f32) -> egui::FontId {
    mono_med(8.8 * scale)
}

#[inline]
pub fn font_knob_label(scale: f32) -> egui::FontId {
    mono_med(8.8 * scale)
}

#[inline]
pub fn font_knob_value(scale: f32) -> egui::FontId {
    mono(8.1 * scale)
}

#[inline]
pub fn font_micro(scale: f32) -> egui::FontId {
    mono(7.8 * scale)
}

// Per-frame contextual hover hint helpers displayed in the header info strip.
const HOVER_HINT_ID: &str = "ofv_active_hover_hint";

pub fn clear_hover_hint(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<Option<(String, String)>>(egui::Id::new(HOVER_HINT_ID));
    });
}

pub fn set_hover_hint(ctx: &egui::Context, title: &str, desc: &str) {
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::new(HOVER_HINT_ID),
            Some((title.to_string(), desc.to_string())),
        );
    });
}

pub fn get_hover_hint(ctx: &egui::Context) -> Option<(String, String)> {
    ctx.data(|d| {
        d.get_temp::<Option<(String, String)>>(egui::Id::new(HOVER_HINT_ID))
            .flatten()
    })
}

pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    fonts.font_data.insert(
        "inter_reg".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inter_semi".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "jetbrains_reg".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "jetbrains_med".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/JetBrainsMono-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inst_serif".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/InstrumentSerif-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "inst_serif_italic".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../assets/fonts/InstrumentSerif-Italic.ttf"
        ))),
    );

    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "inter_reg".into());
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "jetbrains_reg".into());
    fonts.families.insert(
        FontFamily::Name("serif".into()),
        vec!["inst_serif".into(), "inter_reg".into()],
    );
    fonts.families.insert(
        FontFamily::Name("serif_italic".into()),
        vec!["inst_serif_italic".into(), "inter_reg".into()],
    );
    fonts.families.insert(
        FontFamily::Name("sans_bold".into()),
        vec!["inter_semi".into(), "inter_reg".into()],
    );
    fonts.families.insert(
        FontFamily::Name("mono_med".into()),
        vec!["jetbrains_med".into(), "inter_reg".into()],
    );

    ctx.set_fonts(fonts);
}

pub fn configure_visuals(
    ctx: &egui::Context,
    palette: &ThemePalette,
    accent: [f32; 3],
    scale: f32,
) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = if palette.is_dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    visuals.override_text_color = Some(palette.text_primary);
    visuals.panel_fill = Color32::TRANSPARENT;
    visuals.window_fill = palette.bg_elevated;
    visuals.window_stroke = egui::Stroke::NONE;
    visuals.selection.bg_fill = accent_color(accent, 96);
    visuals.selection.stroke = egui::Stroke::new(1.0_f32 * scale, accent_color(accent, 255));
    visuals.widgets.inactive.bg_fill = palette.well_fill;
    visuals.widgets.inactive.weak_bg_fill = palette.well_fill;
    visuals.widgets.inactive.bg_stroke = egui::Stroke::NONE;
    visuals.widgets.hovered.bg_fill = palette.bg_elevated;
    visuals.widgets.hovered.weak_bg_fill = palette.bg_elevated;
    visuals.widgets.hovered.bg_stroke = egui::Stroke::NONE;
    visuals.widgets.active.bg_fill = accent_color(accent, 215);
    visuals.widgets.active.weak_bg_fill = accent_color(accent, 215);
    visuals.widgets.active.bg_stroke = egui::Stroke::NONE;
    visuals.popup_shadow = egui::Shadow::NONE;
    visuals.window_shadow = egui::Shadow::NONE;
    style.visuals = visuals;

    // Uniformly scale built-in egui widgets (ComboBoxes, popups, scrollbars).
    style.spacing.item_spacing = egui::vec2(8.0 * scale, 8.0 * scale);
    style.spacing.button_padding = egui::vec2(6.0 * scale, 2.0 * scale);
    style.spacing.interact_size = egui::vec2(28.0 * scale, 18.0 * scale);
    style.spacing.combo_height = 240.0 * scale;
    style.spacing.icon_width = 12.0 * scale;
    style.spacing.icon_spacing = 4.0 * scale;
    style.spacing.scroll.bar_width = 6.0 * scale;
    style.spacing.scroll.floating_width = 5.0 * scale;

    style.text_styles.insert(egui::TextStyle::Body, font_control(scale));
    style.text_styles.insert(egui::TextStyle::Button, font_control(scale));
    style.text_styles.insert(egui::TextStyle::Monospace, font_knob_value(scale));
    style.text_styles.insert(egui::TextStyle::Small, font_micro(scale));
    style.text_styles.insert(egui::TextStyle::Heading, font_section(scale));

    ctx.set_style(style);
}
