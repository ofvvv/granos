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
    last_hover_u: f32,
    last_dark: bool,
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
            last_hover_u: -2.0,
            last_dark: false,
        }
    }

    pub fn invalidate_texture(&mut self) {
        self.texture = None;
        self.tex_size = [0, 0];
        self.last_time = -1.0;
    }

    #[inline]
    fn sample_amp(telemetry: &UiTelemetry, tab: UiTab, u: f32) -> f32 {
        if tab == UiTab::Stretch {
            let f = u.clamp(0.0, 0.9999) * (SPECTRUM_BINS - 1) as f32;
            let i0 = (f as usize).min(SPECTRUM_BINS - 1);
            let i1 = (i0 + 1).min(SPECTRUM_BINS - 1);
            let frac = f - i0 as f32;
            let a0 = telemetry.spectrum_bins[i0].load(Ordering::Relaxed);
            let a1 = telemetry.spectrum_bins[i1].load(Ordering::Relaxed);
            (a0 + (a1 - a0) * frac).clamp(0.02, 1.0)
        } else {
            let peaks = if tab == UiTab::Quantic {
                &telemetry.quantic_waveform_peaks
            } else {
                &telemetry.cloud_waveform_peaks
            };
            let f = u.clamp(0.0, 0.9999) * (WAVEFORM_BARS - 1) as f32;
            let i0 = (f as usize).min(WAVEFORM_BARS - 1);
            let i1 = (i0 + 1).min(WAVEFORM_BARS - 1);
            let frac = f - i0 as f32;
            let a0 = peaks[i0].load(Ordering::Relaxed);
            let a1 = peaks[i1].load(Ordering::Relaxed);
            (a0 + (a1 - a0) * frac).clamp(0.015, 1.0)
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        rect: Rect,
        telemetry: &UiTelemetry,
        tab: UiTab,
        morph: f32,
        accent: [f32; 3],
        cloud_accent: [f32; 3],
        quantic_accent: [f32; 3],
        palette: &ThemePalette,
        is_frozen: bool,
        cloud_position: &FloatParam,
        quantic_playhead: &FloatParam,
        stretch_position: &FloatParam,
        quantic_jitter: f32,
        setter: &ParamSetter,
        scale: f32,
    ) {
        let time = ui.input(|i| i.time);
        let resp = ui.interact(
            rect,
            egui::Id::new("ofv_waveform_scrub"),
            Sense::click_and_drag(),
        );

        let (target_param, active_norm) = match tab {
            UiTab::Cloud => (
                cloud_position,
                telemetry.cloud_playhead_norm.load(Ordering::Relaxed),
            ),
            UiTab::Quantic => (
                quantic_playhead,
                telemetry.quantic_playhead_norm.load(Ordering::Relaxed),
            ),
            UiTab::Stretch => (
                stretch_position,
                telemetry.stretch_playhead_norm.load(Ordering::Relaxed),
            ),
        };
        let active_norm = active_norm.clamp(0.0, 1.0);
        let pad_x = 6.0 * scale;
        let pad_y = 4.0 * scale;
        let inner = rect.shrink2(egui::vec2(pad_x, pad_y));
        let mid_y = inner.center().y;

        if resp.drag_started() || resp.clicked() {
            setter.begin_set_parameter(target_param);
        }
        if resp.dragged() || resp.clicked() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let norm =
                    ((pos.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0);
                setter.set_parameter_normalized(target_param, norm);
                match tab {
                    UiTab::Cloud => telemetry.cloud_playhead_norm.store(norm, Ordering::Relaxed),
                    UiTab::Quantic => telemetry
                        .quantic_playhead_norm
                        .store(norm, Ordering::Relaxed),
                    UiTab::Stretch => telemetry
                        .stretch_playhead_norm
                        .store(norm, Ordering::Relaxed),
                }
            }
        }
        if resp.drag_stopped() || resp.clicked() {
            setter.end_set_parameter(target_param);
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

        // Live cursor proximity X along the waveform (mirrors knob proximity dither!)
        let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
        let hover_u = pointer_pos
            .filter(|p| rect.expand(18.0 * scale).contains(*p))
            .map(|p| ((p.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0))
            .unwrap_or(-2.0);
        let is_hovering = hover_u >= 0.0;

        let head_norm = if tab == UiTab::Quantic {
            telemetry
                .quantic_write_head_norm
                .load(Ordering::Relaxed)
                .clamp(0.0, 1.0)
        } else {
            telemetry
                .cloud_write_head_norm
                .load(Ordering::Relaxed)
                .clamp(0.0, 1.0)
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
            || (hover_u - self.last_hover_u).abs() > 0.008;
        let periodic_due = (!is_frozen || is_hovering)
            && (self.last_time < 0.0 || (time - self.last_time) >= 0.032);

        if self.texture.is_none() || size_changed || state_changed || periodic_due {
            self.last_time = time;
            self.last_frozen = is_frozen;
            self.last_tab = tab;
            self.last_c_pos = c_pos;
            self.last_q_pos = q_pos;
            self.last_s_pos = s_pos;
            self.last_hover_u = hover_u;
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
                let u = x as f32 / (tex_w - 1).max(1) as f32;
                let amp = Self::sample_amp(telemetry, tab, u);
                let half_h = (amp * max_half).max(1.1);

                let highlight = if tab == UiTab::Stretch {
                    amp > 0.24
                } else if tab == UiTab::Quantic {
                    let d = (u - q_pos).abs().min(1.0 - (u - q_pos).abs());
                    d < (quantic_jitter * 0.16 + 0.045)
                } else {
                    let d = (u - c_pos).abs().min(1.0 - (u - c_pos).abs());
                    d < 0.085 || (head_norm - u).rem_euclid(1.0) < 0.20
                };
                let prox = if is_hovering {
                    let du = (u - hover_u).abs();
                    if du < prox_r {
                        smoothstep(1.0 - du / prox_r)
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

            if morph > 0.02 {
                let (sec_norm, sec_rgb) = if tab == UiTab::Cloud {
                    (q_pos, quantic_accent)
                } else {
                    (c_pos, cloud_accent)
                };
                let sx = inner.min.x + sec_norm * inner.width();
                let mut py = inner.min.y + 4.0 * scale;
                while py < inner.max.y - 4.0 * scale {
                    painter.rect_filled(
                        Rect::from_min_size(
                            egui::pos2(sx - 0.8 * scale, py),
                            egui::vec2(1.6 * scale, 3.0 * scale),
                        ),
                        0.0,
                        accent_color(sec_rgb, 145),
                    );
                    py += 7.0 * scale;
                }
            }
        }

        // Smoothly animated active playhead & glowing diamond handle
        let vis_norm = ui.ctx().animate_value_with_time(
            egui::Id::new("wf_ph_anim"),
            active_norm,
            if resp.dragged() { 0.0 } else { anim_time(ui.ctx(), 0.07) },
        );
        let qx = inner.min.x + vis_norm * inner.width();
        let mut py = inner.min.y;
        while py < inner.max.y {
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(qx - 1.2 * scale, py),
                    egui::vec2(2.4 * scale, 2.8 * scale),
                ),
                0.0,
                palette.text_primary,
            );
            py += 4.5 * scale;
        }
        let d = (5.0 + hover_t * 1.8) * scale;
        let top = egui::pos2(qx, inner.min.y + 4.0 * scale);
        if hover_t > 0.02 {
            paint_square_radial_dither(
                &painter,
                top,
                (10.0 + hover_t * 5.0) * scale,
                accent_color(accent, (hover_t * 125.0) as u8),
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
            accent_color(accent, 255),
            Stroke::new(scale, palette.text_primary),
        ));
    }
}
