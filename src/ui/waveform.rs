use crate::telemetry::{UiTelemetry, MAX_VIS_GRAINS, SPECTRUM_BINS, WAVEFORM_BARS};
use crate::ui::i18n::{anim_time, is_reduce_motion};
use crate::ui::surface::{paint_square_radial_dither, push_solid_quad};
use crate::ui::theme::{accent_color, lerp_color, ThemePalette, UiTab};
use nih_plug::prelude::{FloatParam, ParamSetter};
use nih_plug_egui::egui::{
    self, Color32, ColorImage, Mesh, Pos2, Rect, Sense, Stroke, TextureFilter, TextureHandle,
    TextureOptions, TextureWrapMode,
};
use std::sync::atomic::Ordering;

const BAYER_4X4: [f32; 16] = [
    0.5 / 16.0, 8.5 / 16.0, 2.5 / 16.0, 10.5 / 16.0,
    12.5 / 16.0, 4.5 / 16.0, 14.5 / 16.0, 6.5 / 16.0,
    3.5 / 16.0, 11.5 / 16.0, 1.5 / 16.0, 9.5 / 16.0,
    15.5 / 16.0, 7.5 / 16.0, 13.5 / 16.0, 5.5 / 16.0,
];

#[inline]
fn bayer_world(gx: i32, gy: i32) -> f32 {
    let x = gx.rem_euclid(4) as usize;
    let y = gy.rem_euclid(4) as usize;
    BAYER_4X4[(y << 2) + x]
}

#[inline]
fn smoothstep(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

/// Cached dynamic 1:1 square-pixel Bayer 4x4 ordered-dither waveform texture.
/// Features knob-style cursor-proximity halftone illumination, subtle animated shimmer
/// on active/frozen audio, and a world-grid-aligned dynamic Quantic playhead cloud.
pub struct WaveformVisual {
    texture: Option<TextureHandle>,
    pixels: Vec<Color32>,
    tex_size: [usize; 2],
    last_time: f64,
    last_frozen: bool,
    last_tab: UiTab,
    last_c_pos: f32,
    last_q_pos: f32,
    last_s_pos: f32,
    last_s_start: f32,
    last_s_end: f32,
    last_view_start: f32,
    last_view_end: f32,
    last_hover_u: f32,
    last_hover_vis: f32,
    smooth_hover_u: f32,
    last_dark: bool,
    stretch_view_start: f32,
    stretch_view_end: f32,
}

impl Default for WaveformVisual {
    fn default() -> Self {
        Self::new()
    }
}

impl WaveformVisual {
    pub fn new() -> Self {
        Self {
            texture: None,
            pixels: Vec::new(),
            tex_size: [0, 0],
            last_time: -1.0,
            last_frozen: false,
            last_tab: UiTab::Cloud,
            last_c_pos: -1.0,
            last_q_pos: -1.0,
            last_s_pos: -1.0,
            last_s_start: -1.0,
            last_s_end: -1.0,
            last_view_start: -1.0,
            last_view_end: -1.0,
            last_hover_u: -2.0,
            last_hover_vis: 0.0,
            smooth_hover_u: 0.5,
            last_dark: false,
            stretch_view_start: 0.0,
            stretch_view_end: 1.0,
        }
    }

    pub fn invalidate_texture(&mut self) {
        self.texture = None;
        self.tex_size = [0, 0];
        self.last_time = -1.0;
    }

    #[inline]
    pub fn stretch_zoom_factor(&self) -> f32 {
        (1.0 / (self.stretch_view_end - self.stretch_view_start).max(1.0 / 32.0)).clamp(1.0, 32.0)
    }

    pub fn stretch_zoom_by(&mut self, factor: f32, anchor_u: f32) {
        let cur_span = (self.stretch_view_end - self.stretch_view_start).clamp(1.0 / 32.0, 1.0);
        let new_span = (cur_span / factor.max(0.1)).clamp(1.0 / 32.0, 1.0);
        let anchor_norm = self.stretch_view_start + anchor_u.clamp(0.0, 1.0) * cur_span;
        let mut s = anchor_norm - anchor_u.clamp(0.0, 1.0) * new_span;
        let mut e = s + new_span;
        if s < 0.0 {
            e -= s;
            s = 0.0;
        }
        if e > 1.0 {
            s -= e - 1.0;
            e = 1.0;
        }
        self.stretch_view_start = s.clamp(0.0, 1.0);
        self.stretch_view_end = e.clamp((self.stretch_view_start + 1.0 / 32.0).min(1.0), 1.0);
    }

    pub fn stretch_zoom_reset(&mut self) {
        self.stretch_view_start = 0.0;
        self.stretch_view_end = 1.0;
    }

    #[inline]
    fn sample_amp(telemetry: &UiTelemetry, tab: UiTab, u: f32) -> f32 {
        let peaks = match tab {
            UiTab::Quantic => &telemetry.quantic_waveform_peaks,
            UiTab::Stretch => &telemetry.stretch_waveform_peaks,
            UiTab::Cloud => &telemetry.cloud_waveform_peaks,
        };
        let f = u.clamp(0.0, 0.9999) * (WAVEFORM_BARS - 1) as f32;
        let i0 = (f as usize).min(WAVEFORM_BARS - 1);
        let i1 = (i0 + 1).min(WAVEFORM_BARS - 1);
        let frac = f - i0 as f32;
        let a0 = peaks[i0].load(Ordering::Relaxed);
        let a1 = peaks[i1].load(Ordering::Relaxed);
        (a0 + (a1 - a0) * frac).clamp(0.015, 1.0)
    }

    #[inline]
    fn sample_spectrum(telemetry: &UiTelemetry, u: f32) -> f32 {
        let f = u.clamp(0.0, 0.9999) * (SPECTRUM_BINS - 1) as f32;
        let i0 = (f as usize).min(SPECTRUM_BINS - 1);
        let i1 = (i0 + 1).min(SPECTRUM_BINS - 1);
        let frac = f - i0 as f32;
        let a0 = telemetry.spectrum_bins[i0].load(Ordering::Relaxed);
        let a1 = telemetry.spectrum_bins[i1].load(Ordering::Relaxed);
        (a0 + (a1 - a0) * frac).clamp(0.0, 1.0)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        telemetry: &UiTelemetry,
        tab: UiTab,
        morph_weights: (f32, f32, f32),
        accent: [f32; 3],
        cloud_accent: [f32; 3],
        quantic_accent: [f32; 3],
        stretch_accent: [f32; 3],
        palette: &ThemePalette,
        is_frozen: bool,
        cloud_position: &FloatParam,
        quantic_playhead: &FloatParam,
        stretch_position: &FloatParam,
        stretch_start: &FloatParam,
        stretch_end: &FloatParam,
        quantic_jitter: f32,
        setter: &ParamSetter,
        scale: f32,
    ) {
        let morph = morph_weights.1;
        let time = ui.input(|i| i.time);
        let resp = ui.interact(
            rect,
            egui::Id::new("ofv_waveform_scrub"),
            Sense::click_and_drag(),
        );

        let target_param = match tab {
            UiTab::Cloud => cloud_position,
            UiTab::Quantic => quantic_playhead,
            UiTab::Stretch => stretch_position,
        };
        let pad_x = 6.0 * scale;
        let pad_y = 4.0 * scale;
        let inner = rect.shrink2(egui::vec2(pad_x, pad_y));
        let mid_y = inner.center().y;

        let is_stretch = tab == UiTab::Stretch;
        let mut s_lo = stretch_start.value().clamp(0.0, 0.98);
        let mut s_hi = stretch_end.value().clamp((s_lo + 0.02).min(1.0), 1.0);

        // Stretch-only mouse-wheel zoom around cursor X & Shift/Middle-drag pan
        if is_stretch && rect.contains(ui.input(|i| i.pointer.hover_pos().unwrap_or(egui::pos2(-999.0, -999.0)))) {
            let scroll_y = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll_y.abs() > 0.2 {
                let hp = ui.input(|i| i.pointer.hover_pos()).unwrap_or(inner.center());
                let anchor_u = ((hp.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0);
                let factor = (scroll_y * 0.012).exp().clamp(0.65, 1.55);
                self.stretch_zoom_by(factor, anchor_u);
            }
        }
        let view_s = if is_stretch { self.stretch_view_start } else { 0.0 };
        let view_e = if is_stretch { self.stretch_view_end } else { 1.0 };
        let view_span = (view_e - view_s).max(1.0 / 32.0);
        let norm_to_x = |n: f32| inner.min.x + ((n - view_s) / view_span) * inner.width();
        let x_to_norm = |x: f32| (view_s + ((x - inner.min.x) / inner.width().max(1.0)) * view_span).clamp(0.0, 1.0);

        let apply_scrub = |norm: f32| {
            let clamped = if is_stretch { norm.clamp(s_lo, s_hi) } else { norm };
            match tab {
                UiTab::Cloud => {
                    if is_frozen {
                        setter.set_parameter_normalized(cloud_position, clamped);
                    } else {
                        let head = telemetry
                            .cloud_write_head_norm
                            .load(Ordering::Relaxed)
                            .clamp(0.0, 1.0);
                        let behind = (head - clamped).rem_euclid(1.0).clamp(0.0, 0.96);
                        setter.set_parameter_normalized(cloud_position, behind);
                    }
                    telemetry
                        .cloud_playhead_norm
                        .store(clamped, Ordering::Relaxed);
                }
                UiTab::Quantic => {
                    setter.set_parameter_normalized(quantic_playhead, clamped);
                    telemetry
                        .quantic_playhead_norm
                        .store(clamped, Ordering::Relaxed);
                }
                UiTab::Stretch => {
                    setter.set_parameter_normalized(stretch_position, clamped);
                    telemetry
                        .stretch_playhead_norm
                        .store(clamped, Ordering::Relaxed);
                }
            }
        };

        let drag_mode_key = egui::Id::new("ofv_wf_drag_mode");
        let pan_shift = ui.input(|i| i.modifiers.shift || i.pointer.middle_down());
        if resp.drag_started() {
            let mode: u8 = if is_stretch && pan_shift && view_span < 0.999 {
                3 // Pan view
            } else if is_stretch {
                let px = resp.interact_pointer_pos().map(|p| p.x).unwrap_or(-999.0);
                let sx = norm_to_x(s_lo);
                let ex = norm_to_x(s_hi);
                if (px - sx).abs() <= 11.0 * scale {
                    setter.begin_set_parameter(stretch_start);
                    1 // Start handle
                } else if (px - ex).abs() <= 11.0 * scale {
                    setter.begin_set_parameter(stretch_end);
                    2 // End handle
                } else {
                    setter.begin_set_parameter(target_param);
                    0 // Playhead scrub
                }
            } else {
                setter.begin_set_parameter(target_param);
                0
            };
            ui.ctx().data_mut(|d| d.insert_temp(drag_mode_key, mode));
        } else if resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let norm = x_to_norm(pos.x);
                setter.begin_set_parameter(target_param);
                apply_scrub(norm);
                setter.end_set_parameter(target_param);
            }
        }
        if resp.dragged() {
            let mode: u8 = ui.ctx().data(|d| d.get_temp(drag_mode_key).unwrap_or(0));
            if mode == 3 {
                let dx_norm = -resp.drag_delta().x / inner.width().max(1.0) * view_span;
                let mut ns = self.stretch_view_start + dx_norm;
                let mut ne = ns + view_span;
                if ns < 0.0 {
                    ne -= ns;
                    ns = 0.0;
                }
                if ne > 1.0 {
                    ns -= ne - 1.0;
                    ne = 1.0;
                }
                self.stretch_view_start = ns.clamp(0.0, 1.0);
                self.stretch_view_end = ne.clamp((self.stretch_view_start + 1.0 / 32.0).min(1.0), 1.0);
            } else if let Some(pos) = resp.interact_pointer_pos() {
                let norm = x_to_norm(pos.x);
                if mode == 1 {
                    s_lo = norm.clamp(0.0, (s_hi - 0.02).max(0.0));
                    setter.set_parameter_normalized(stretch_start, s_lo / 0.98);
                } else if mode == 2 {
                    s_hi = norm.clamp((s_lo + 0.02).min(1.0), 1.0);
                    setter.set_parameter_normalized(stretch_end, (s_hi - 0.02) / 0.98);
                } else {
                    apply_scrub(norm);
                }
            }
        }
        if resp.drag_stopped() {
            let mode: u8 = ui.ctx().data(|d| d.get_temp(drag_mode_key).unwrap_or(0));
            match mode {
                1 => setter.end_set_parameter(stretch_start),
                2 => setter.end_set_parameter(stretch_end),
                3 => {}
                _ => setter.end_set_parameter(target_param),
            }
            ui.ctx().data_mut(|d| d.insert_temp(drag_mode_key, 0u8));
        }

        // Cursor hint when hovering Start/End handles in Stretch mode
        if is_stretch && !resp.dragged() {
            if let Some(hp) = ui.input(|i| i.pointer.hover_pos()).filter(|p| inner.expand(8.0 * scale).contains(*p)) {
                let sx = norm_to_x(s_lo);
                let ex = norm_to_x(s_hi);
                if (hp.x - sx).abs() <= 10.0 * scale || (hp.x - ex).abs() <= 10.0 * scale {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                } else if pan_shift && view_span < 0.999 {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
                }
            }
        }

        let reduce = is_reduce_motion(ui.ctx());
        let hover_t = ui.ctx().animate_bool_with_time(
            egui::Id::new("ofv_wf_hover"),
            resp.hovered() || resp.dragged(),
            anim_time(ui.ctx(), 0.14),
        );
        let freeze_t = ui.ctx().animate_bool_with_time(
            egui::Id::new("ofv_wf_frz_t"),
            is_frozen,
            anim_time(ui.ctx(), 0.22),
        );

        // Live cursor proximity X along the waveform with silky fade-in/out & glide
        let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
        let raw_hover_u = pointer_pos
            .filter(|p| rect.expand(18.0 * scale).contains(*p))
            .map(|p| ((p.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0))
            .unwrap_or(-2.0);
        let is_hovering = raw_hover_u >= 0.0;
        let hover_vis = ui.ctx().animate_bool_with_time(
            egui::Id::new("ofv_wf_prox_vis"),
            is_hovering,
            anim_time(ui.ctx(), 0.24),
        );
        if is_hovering {
            if self.last_hover_vis < 0.02 || reduce {
                self.smooth_hover_u = raw_hover_u;
            } else {
                let dt = ui.input(|i| i.stable_dt.clamp(0.001, 0.05));
                let k = (1.0 - (-dt * 18.0).exp()).clamp(0.08, 0.65);
                self.smooth_hover_u += (raw_hover_u - self.smooth_hover_u) * k;
            }
        }
        let hover_u = self.smooth_hover_u;
        if hover_vis > 0.004 && hover_vis < 0.996 {
            ui.ctx().request_repaint();
        }

        let head_norm = match tab {
            UiTab::Quantic => telemetry
                .quantic_write_head_norm
                .load(Ordering::Relaxed)
                .clamp(0.0, 1.0),
            UiTab::Stretch => telemetry
                .stretch_write_head_norm
                .load(Ordering::Relaxed)
                .clamp(0.0, 1.0),
            UiTab::Cloud => telemetry
                .cloud_write_head_norm
                .load(Ordering::Relaxed)
                .clamp(0.0, 1.0),
        };
        let q_pos = telemetry
            .quantic_playhead_norm
            .load(Ordering::Relaxed)
            .clamp(0.0, 1.0);
        let c_pos = telemetry
            .cloud_playhead_norm
            .load(Ordering::Relaxed)
            .clamp(0.0, 1.0);
        let s_pos = telemetry
            .stretch_playhead_norm
            .load(Ordering::Relaxed)
            .clamp(0.0, 1.0);

        let cell = (2.0 * scale).round().max(2.0);
        let tex_w = ((inner.width() / cell).round() as usize).clamp(64, 720);
        let tex_h = ((inner.height() / cell).round() as usize).clamp(24, 160);
        let size_changed = self.tex_size != [tex_w, tex_h];
        let state_changed = is_frozen != self.last_frozen
            || tab != self.last_tab
            || palette.is_dark != self.last_dark
            || (c_pos - self.last_c_pos).abs() > 0.002
            || (q_pos - self.last_q_pos).abs() > 0.002
            || (s_pos - self.last_s_pos).abs() > 0.002
            || (s_lo - self.last_s_start).abs() > 0.002
            || (s_hi - self.last_s_end).abs() > 0.002
            || (view_s - self.last_view_start).abs() > 0.001
            || (view_e - self.last_view_end).abs() > 0.001
            || (hover_vis - self.last_hover_vis).abs() > 0.004
            || (hover_vis > 0.004 && (hover_u - self.last_hover_u).abs() > 0.004);
        let periodic_due = (!is_frozen || is_hovering || hover_vis > 0.004)
            && (self.last_time < 0.0 || (time - self.last_time) >= 0.032);

        if self.texture.is_none() || size_changed || state_changed || periodic_due {
            self.last_time = time;
            self.last_frozen = is_frozen;
            self.last_tab = tab;
            self.last_c_pos = c_pos;
            self.last_q_pos = q_pos;
            self.last_s_pos = s_pos;
            self.last_s_start = s_lo;
            self.last_s_end = s_hi;
            self.last_view_start = view_s;
            self.last_view_end = view_e;
            self.last_hover_u = hover_u;
            self.last_hover_vis = hover_vis;
            self.last_dark = palette.is_dark;

            if size_changed {
                self.tex_size = [tex_w, tex_h];
                self.pixels.resize(tex_w * tex_h, Color32::TRANSPARENT);
            }
            let mid_row = (tex_h - 1) as f32 * 0.5;
            let max_half = (mid_row - 2.0).max(4.0);
            let t32 = time as f32;

            let col_acc = accent_color(accent, 255);
            let col_acc_soft = accent_color(accent, 192);
            let col_acc_glow = accent_color(accent, 84);
            let col_peak_hi = lerp_color(
                col_acc,
                palette.text_primary,
                if palette.is_dark { 0.44 } else { 0.14 },
            );

            let col_idle_edge = if palette.is_dark {
                Color32::from_rgba_unmultiplied(210, 220, 238, 178)
            } else {
                Color32::from_rgba_unmultiplied(46, 56, 74, 158)
            };
            let col_idle_body = if palette.is_dark {
                Color32::from_rgba_unmultiplied(166, 178, 202, 118)
            } else {
                Color32::from_rgba_unmultiplied(74, 86, 108, 108)
            };
            let col_idle_glow = if palette.is_dark {
                Color32::from_rgba_unmultiplied(140, 154, 180, 40)
            } else {
                Color32::from_rgba_unmultiplied(80, 92, 116, 32)
            };

            let halo_span = (tex_h as f32 * 0.11).clamp(3.0, 7.0);
            let prox_r = 0.11_f32;
            for x in 0..tex_w {
                let u_vis = x as f32 / (tex_w - 1).max(1) as f32;
                let u = if tab == UiTab::Stretch {
                    (view_s + u_vis * view_span).clamp(0.0, 1.0)
                } else {
                    u_vis
                };
                let amp = if tab == UiTab::Stretch {
                    // Real captured waveform with subtle spectral glow mix
                    Self::sample_amp(telemetry, tab, u).max(Self::sample_spectrum(telemetry, u_vis) * 0.22)
                } else {
                    Self::sample_amp(telemetry, tab, u)
                };
                let half_h = (amp * max_half).max(1.1);

                let highlight = if tab == UiTab::Stretch {
                    u >= s_lo && u <= s_hi
                } else if tab == UiTab::Quantic {
                    let d = (u - q_pos).abs().min(1.0 - (u - q_pos).abs());
                    d < (quantic_jitter * 0.16 + 0.045)
                } else {
                    let d = (u - c_pos).abs().min(1.0 - (u - c_pos).abs());
                    d < 0.085 || (head_norm - u).rem_euclid(1.0) < 0.20
                };
                let prox = if hover_vis > 0.004 {
                    let du = (u_vis - hover_u).abs();
                    if du < prox_r {
                        smoothstep(1.0 - du / prox_r) * hover_vis
                    } else {
                        0.0
                    }
                } else {
                    0.0
                };
                let lit = highlight || is_frozen || prox > 0.35;
                let shimmer = if lit && !reduce {
                    0.06 * (x as f32 * 0.18 - t32 * 4.5).sin()
                } else {
                    0.0
                };

                for y in 0..tex_h {
                    let dist = (y as f32 - mid_row).abs();
                    let thr = BAYER_4X4[((y & 3) << 2) + (x & 3)];
                    let px = if dist <= half_h {
                        let edge_t = dist / half_h.max(0.5);
                        if half_h - dist < 1.1 {
                            if lit {
                                col_peak_hi
                            } else {
                                lerp_color(col_idle_edge, col_acc, prox)
                            }
                        } else {
                            // Knob-style dynamic halftone: intensifies toward peaks & cursor proximity
                            let cov = (0.18 + edge_t * edge_t * 0.78 + prox * 0.28 + shimmer)
                                .clamp(0.0, 0.98);
                            if cov > thr {
                                if lit {
                                    if edge_t > 0.65 || prox > 0.55 {
                                        col_acc
                                    } else {
                                        col_acc_soft
                                    }
                                } else if prox > 0.04 {
                                    lerp_color(col_idle_body, col_acc_soft, prox)
                                } else {
                                    col_idle_body
                                }
                            } else {
                                Color32::TRANSPARENT
                            }
                        }
                    } else if dist <= half_h + halo_span {
                        let g = 1.0 - (dist - half_h) / halo_span;
                        let cov = g * g * (if lit { 0.45 } else { 0.20 } + prox * 0.28);
                        if cov > thr {
                            if lit {
                                col_acc_glow
                            } else {
                                lerp_color(col_idle_glow, col_acc_glow, prox)
                            }
                        } else {
                            Color32::TRANSPARENT
                        }
                    } else {
                        Color32::TRANSPARENT
                    };
                    self.pixels[y * tex_w + x] = px;
                }
            }

            let image = ColorImage {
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
                self.texture = Some(ui.ctx().load_texture("ofv_wf_dither", image, opts));
            } else if let Some(tex) = &mut self.texture {
                tex.set(image, opts);
            }
        }

        let painter = ui.painter_at(rect);

        // Subtle animated Freeze tint across the timeline bed
        if freeze_t > 0.02 {
            painter.rect_filled(
                inner,
                2.0 * scale,
                accent_color(accent, (freeze_t * 22.0) as u8),
            );
        }

        // Subtle center horizon line
        painter.line_segment(
            [egui::pos2(inner.min.x, mid_y), egui::pos2(inner.max.x, mid_y)],
            Stroke::new(scale.max(0.8), palette.border),
        );

        // World-grid-aligned dynamic Quantic jitter cloud (pixels shimmer & materialize in place!)
        if tab == UiTab::Quantic || morph > 0.02 {
            let spread = (quantic_jitter * 0.16).max(0.012) * inner.width();
            let qx = inner.min.x + q_pos * inner.width();
            let x0 = (qx - spread).max(inner.min.x);
            let x1 = (qx + spread).min(inner.max.x);
            let qcell = (2.0 * scale).round().max(2.0);
            let gx0 = (x0 / qcell).floor() as i32;
            let gx1 = (x1 / qcell).ceil() as i32;
            let gy0 = (inner.min.y / qcell).floor() as i32;
            let gy1 = (inner.max.y / qcell).ceil() as i32;
            let half_h = (inner.height() * 0.5).max(1.0);
            let base_gain = if tab == UiTab::Quantic { 0.78 } else { 0.38 };
            let t32 = time as f32;
            let sz = egui::vec2(qcell, qcell);
            let mut qmesh = Mesh::default();

            for gy in gy0..=gy1 {
                let py = (gy as f32 + 0.5) * qcell;
                let dy = ((py - mid_y).abs() / half_h).clamp(0.0, 1.0);
                let y_taper = 1.0 - 0.35 * dy * dy;
                for gx in gx0..=gx1 {
                    let px = (gx as f32 + 0.5) * qcell;
                    let dx = ((px - qx).abs() / spread.max(1.0)).clamp(0.0, 1.0);
                    let shimmer = if reduce {
                        1.0
                    } else {
                        0.85 + 0.15 * (gx as f32 * 0.35 + gy as f32 * 0.25 + t32 * 3.8).sin()
                    };
                    let cov = (1.0 - dx * dx) * y_taper * shimmer * base_gain;
                    if cov > bayer_world(gx, gy) {
                        let a = ((1.0 - dx) * if tab == UiTab::Quantic { 112.0 } else { 62.0 })
                            .clamp(16.0, 120.0) as u8;
                        push_solid_quad(
                            &mut qmesh,
                            Rect::from_min_size(
                                Pos2::new(gx as f32 * qcell, gy as f32 * qcell),
                                sz,
                            ),
                            accent_color(quantic_accent, a),
                        );
                    }
                }
            }
            if !qmesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(qmesh));
            }
        }

        // Draw dynamic 1:1 square-pixel Bayer 4x4 waveform texture
        if let Some(tex) = &self.texture {
            painter.image(
                tex.id(),
                inner,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }

        // Writehead (recording head) & live animated pulsing grain orbs
        if tab != UiTab::Stretch {
            let hx = inner.min.x + head_norm * inner.width();
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(hx - 0.8 * scale, inner.min.y),
                    egui::vec2(1.6 * scale, inner.height()),
                ),
                0.0,
                if tab == UiTab::Quantic {
                    palette.border_strong
                } else {
                    palette.text_primary
                },
            );

            let t32 = time as f32;
            for i in 0..MAX_VIS_GRAINS {
                if !telemetry.grain_active[i].load(Ordering::Relaxed) {
                    continue;
                }
                let pos = telemetry.grain_pos[i].load(Ordering::Relaxed).clamp(0.0, 1.0);
                let amp = telemetry.grain_amp[i].load(Ordering::Relaxed).clamp(0.0, 1.0);
                let pitch = telemetry.grain_pitch[i]
                    .load(Ordering::Relaxed)
                    .clamp(-1.0, 1.0);
                let rev = telemetry.grain_rev[i].load(Ordering::Relaxed);

                let gx = inner.min.x + pos * inner.width();
                let gy = mid_y - pitch * inner.height() * 0.34;
                let pulse = if reduce {
                    1.0
                } else {
                    1.0 + 0.14 * (t32 * 9.0 + i as f32).sin()
                };
                let radius = (2.0 + amp * 4.2) * pulse * scale;

                if rev {
                    painter.circle_stroke(
                        egui::pos2(gx, gy),
                        radius,
                        Stroke::new(1.4 * scale, palette.text_primary),
                    );
                } else {
                    painter.circle_filled(
                        egui::pos2(gx, gy),
                        radius + 2.4 * scale,
                        accent_color(accent, (amp * 65.0) as u8),
                    );
                    painter.circle_filled(
                        egui::pos2(gx, gy),
                        radius,
                        accent_color(accent, (170.0 + amp * 85.0) as u8),
                    );
                }
            }
        }

        // Smoothly animated active playheads for ALL 3 engines (Cloud, Quantic, Stretch)
        // Inactive engines fade & shrink out smoothly instead of vanishing instantaneously.
        if is_stretch {
            let sx = norm_to_x(s_lo).clamp(inner.min.x, inner.max.x);
            let ex = norm_to_x(s_hi).clamp(inner.min.x, inner.max.x);
            let dim_col = if palette.is_dark {
                Color32::from_rgba_unmultiplied(10, 12, 18, 120)
            } else {
                Color32::from_rgba_unmultiplied(210, 214, 224, 130)
            };
            if sx > inner.min.x {
                painter.rect_filled(Rect::from_min_max(inner.min, egui::pos2(sx, inner.max.y)), 0.0, dim_col);
            }
            if ex < inner.max.x {
                painter.rect_filled(Rect::from_min_max(egui::pos2(ex, inner.min.y), inner.max), 0.0, dim_col);
            }
            // Crisp Start (`S`) and End (`E`) loop-region bracket handles
            for (hx, is_start) in [(sx, true), (ex, false)] {
                let col = accent_color(accent, 255);
                painter.rect_filled(
                    Rect::from_min_max(
                        egui::pos2(hx - 1.1 * scale, inner.min.y),
                        egui::pos2(hx + 1.1 * scale, inner.max.y),
                    ),
                    0.0,
                    col,
                );
                let flag_w = 13.0 * scale;
                let flag_h = 13.0 * scale;
                let fx0 = if is_start { hx } else { hx - flag_w };
                let fr = Rect::from_min_size(egui::pos2(fx0, inner.min.y), egui::vec2(flag_w, flag_h));
                painter.rect_filled(fr, 1.5 * scale, col);
                painter.text(
                    fr.center(),
                    egui::Align2::CENTER_CENTER,
                    if is_start { "S" } else { "E" },
                    egui::FontId::monospace(8.5 * scale),
                    Color32::WHITE,
                );
            }
        }

        let playheads = [
            (0usize, UiTab::Cloud, c_pos, cloud_accent, morph_weights.0),
            (1usize, UiTab::Quantic, q_pos, quantic_accent, morph_weights.1),
            (2usize, UiTab::Stretch, s_pos, stretch_accent, morph_weights.2),
        ];

        // Pass 1: Secondary active engines (behind primary playhead)
        for &(idx, eng_tab, raw_norm, eng_rgb, weight) in &playheads {
            if eng_tab == tab {
                continue;
            }
            let is_act = weight > 0.01;
            let vis_t = ui.ctx().animate_bool_with_time(
                egui::Id::new(("wf_ph_vis", idx)),
                is_act,
                anim_time(ui.ctx(), 0.22),
            );
            if vis_t <= 0.01 {
                continue;
            }
            let anim_norm = ui.ctx().animate_value_with_time(
                egui::Id::new(("wf_ph_pos", idx)),
                raw_norm,
                anim_time(ui.ctx(), 0.07),
            );
            let px = norm_to_x(anim_norm);
            if px < inner.min.x - 2.0 || px > inner.max.x + 2.0 {
                continue;
            }
            let line_a = (vis_t * (110.0 + weight.clamp(0.0, 1.0) * 115.0)).clamp(0.0, 235.0) as u8;
            let mut py = inner.min.y + 4.0 * scale;
            while py < inner.max.y - 4.0 * scale {
                painter.rect_filled(
                    Rect::from_min_size(
                        egui::pos2(px - 0.9 * scale, py),
                        egui::vec2(1.8 * scale, 3.0 * scale),
                    ),
                    0.0,
                    accent_color(eng_rgb, line_a),
                );
                py += 6.5 * scale;
            }
            let d = (3.8 * (0.45 + 0.55 * vis_t)) * scale;
            let top = egui::pos2(px, inner.min.y + 4.0 * scale);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(top.x, top.y - d),
                    egui::pos2(top.x + d, top.y),
                    egui::pos2(top.x, top.y + d),
                    egui::pos2(top.x - d, top.y),
                ],
                accent_color(eng_rgb, line_a),
                Stroke::new(
                    0.8 * scale,
                    Color32::from_rgba_unmultiplied(
                        palette.text_primary.r(),
                        palette.text_primary.g(),
                        palette.text_primary.b(),
                        line_a,
                    ),
                ),
            ));
        }

        // Pass 2: Primary viewed-tab playhead on top
        for &(idx, eng_tab, raw_norm, eng_rgb, weight) in &playheads {
            if eng_tab != tab {
                continue;
            }
            let vis_t = ui.ctx().animate_bool_with_time(
                egui::Id::new(("wf_ph_vis", idx)),
                true,
                anim_time(ui.ctx(), 0.22),
            );
            let _ = weight;
            let vis_norm = ui.ctx().animate_value_with_time(
                egui::Id::new(("wf_ph_pos", idx)),
                raw_norm,
                if resp.dragged() { 0.0 } else { anim_time(ui.ctx(), 0.07) },
            );
            let qx = norm_to_x(vis_norm);
            if qx >= inner.min.x - 2.0 && qx <= inner.max.x + 2.0 {
                let mut py = inner.min.y;
                while py < inner.max.y {
                    painter.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(qx - 1.2 * scale, py),
                            egui::vec2(2.4 * scale, 2.8 * scale),
                        ),
                        0.0,
                        Color32::from_rgba_unmultiplied(
                            palette.text_primary.r(),
                            palette.text_primary.g(),
                            palette.text_primary.b(),
                            (vis_t * 255.0) as u8,
                        ),
                    );
                    py += 4.5 * scale;
                }
                let d = (5.0 + hover_t * 1.8) * (0.65 + 0.35 * vis_t) * scale;
                let top = egui::pos2(qx, inner.min.y + 4.0 * scale);
                if hover_t > 0.02 {
                    paint_square_radial_dither(
                        &painter,
                        top,
                        (10.0 + hover_t * 5.0) * scale,
                        accent_color(eng_rgb, (hover_t * 125.0) as u8),
                        scale,
                    );
                }
                painter.add(egui::Shape::convex_polygon(
                    vec![
                        egui::pos2(top.x, top.y - d),
                        egui::pos2(top.x + d, top.y),
                        egui::pos2(top.x, top.y + d),
                        egui::pos2(top.x - d, top.y),
                    ],
                    accent_color(eng_rgb, (vis_t * 255.0) as u8),
                    Stroke::new(scale, palette.text_primary),
                ));
            }
        }
    }
}
