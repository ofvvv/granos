//! Inside-card Bayer 4x4 visual windows, Delay Sync/Hz slider, and interactive
//! 5-band parametric EQ editor shared across every modular FX card.

use crate::dsp::eq5::{eval_eq5_response_db, Eq5Params, EQ5_BAND_COUNT};
use crate::dsp::fx_extra::{
    default_dyn_dn_thresh, default_dyn_up_thresh, DynamicsParams, MorphFilterParams,
    PitchFreqParams, ResonatorParams, VocoderParams,
};
use crate::dsp::post::{
    eval_furnace_curve, shaper_block_bounds, shaper_slot_preset, DelayParams, GrainDelayParams,
    ModSpaceParams, ReverbParams, ShaperParams, STEP_CRUSH, STEP_HALF, STEP_MUTE, STEP_PASS,
    STEP_PITCH_DN, STEP_RETRIG, STEP_REV, STEP_SCRATCH, STEP_STRETCH, STEP_TAPE,
};
use crate::params::{
    FurnaceMode, ModMode, MorphFilterType, PitchFreqMode, ResonatorChord, ResonatorMode, SyncDiv,
    VocoderCarrier,
};
use crate::telemetry::UiTelemetry;
use crate::ui::i18n::{anim_time, is_reduce_motion, tr_ctx};
use crate::ui::surface::{paint_square_radial_dither, push_solid_quad};
use crate::ui::theme::{accent_color, font_micro, lerp_color, set_hover_hint, ThemePalette};
use nih_plug_egui::egui::{self, Color32, CursorIcon, Mesh, Rect, Sense, Stroke};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;

const BAYER_4X4: [f32; 16] = [
    0.5 / 16.0, 8.5 / 16.0, 2.5 / 16.0, 10.5 / 16.0,
    12.5 / 16.0, 4.5 / 16.0, 14.5 / 16.0, 6.5 / 16.0,
    3.5 / 16.0, 11.5 / 16.0, 1.5 / 16.0, 9.5 / 16.0,
    15.5 / 16.0, 7.5 / 16.0, 13.5 / 16.0, 5.5 / 16.0,
];

const SYNC_SLIDER_STEPS: [SyncDiv; 9] = [
    SyncDiv::D1_32,
    SyncDiv::D1_16T,
    SyncDiv::D1_16,
    SyncDiv::D1_8T,
    SyncDiv::D1_8,
    SyncDiv::D1_4,
    SyncDiv::D1_2,
    SyncDiv::D1_1,
    SyncDiv::Free,
];

fn sync_label(div: SyncDiv) -> &'static str {
    match div {
        SyncDiv::D1_64 => "1/64",
        SyncDiv::D1_32 => "1/32",
        SyncDiv::D1_32T => "1/32T",
        SyncDiv::D1_16 => "1/16",
        SyncDiv::D1_16T => "1/16T",
        SyncDiv::D1_8 => "1/8",
        SyncDiv::D1_8T => "1/8T",
        SyncDiv::D1_4 => "1/4",
        SyncDiv::D1_2 => "1/2",
        SyncDiv::D1_1 => "1/1",
        SyncDiv::Free => "FREE",
    }
}

fn sync_to_step(div: SyncDiv) -> usize {
    SYNC_SLIDER_STEPS
        .iter()
        .position(|&d| d == div)
        .unwrap_or(4)
}

#[inline]
fn bayer_hash(a: usize, b: usize) -> f32 {
    let mut x = (a as u32).wrapping_mul(374_761_393) ^ (b as u32).wrapping_mul(668_265_263);
    x = (x ^ (x >> 13)).wrapping_mul(1_274_126_177);
    ((x ^ (x >> 16)) & 0xFFFF) as f32 / 65535.0
}

#[inline]
fn freq_to_norm(freq: f32) -> f32 {
    let lo = 20.0_f32.ln();
    let hi = 20000.0_f32.ln();
    ((freq.clamp(20.0, 20000.0).ln() - lo) / (hi - lo)).clamp(0.0, 1.0)
}

#[inline]
fn norm_to_freq(u: f32) -> f32 {
    let lo = 20.0_f32.ln();
    let hi = 20000.0_f32.ln();
    (lo + u.clamp(0.0, 1.0) * (hi - lo)).exp()
}

fn fmt_freq(f: f32) -> String {
    if f >= 1000.0 {
        format!("{:.1}k", f / 1000.0)
    } else {
        format!("{:.0}Hz", f)
    }
}

/// 1. Furnace transfer curve & interactive Erosion Sine/Noise carrier visualizer.
/// In Erosion modes, drag horizontally for Frequency (`200 Hz–18 kHz`), vertically for Drive,
/// and double-click to reset Frequency (`2.8 kHz`).
#[allow(clippy::too_many_arguments)]
pub fn draw_furnace_visual(
    ui: &mut egui::Ui,
    id: egui::Id,
    mode: FurnaceMode,
    drive: &mut f32,
    bias: f32,
    erosion_freq: &mut f32,
    in_level: f32,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) -> bool {
    let mut changed = false;
    let is_ero = matches!(mode, FurnaceMode::ErosionSine | FurnaceMode::ErosionNoise);
    let is_ero_noise = mode == FurnaceMode::ErosionNoise;
    let (rect, resp) = ui.allocate_exact_size(
        size,
        if is_ero {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let iw = inner.width().max(1.0);
    let ih = inner.height() * 0.46;

    if is_ero {
        let lo = 200.0_f32.ln();
        let hi = 18000.0_f32.ln();
        if resp.double_clicked() {
            *erosion_freq = 2800.0;
            changed = true;
        }
        if resp.clicked() || resp.dragged() {
            if let Some(pos) = resp.interact_pointer_pos() {
                let u = ((pos.x - inner.min.x) / iw).clamp(0.0, 1.0);
                let next_f = (lo + u * (hi - lo)).exp().clamp(200.0, 18000.0);
                if (*erosion_freq - next_f).abs() > 0.5 {
                    *erosion_freq = next_f;
                    changed = true;
                }
            }
            if resp.dragged() {
                let dy = resp.drag_delta().y;
                if dy.abs() > 0.0 {
                    let fine = ui.input(|i| i.modifiers.shift);
                    let sens = if fine { 0.002 } else { 0.006 };
                    *drive = (*drive - dy * sens).clamp(0.0, 1.0);
                    changed = true;
                }
            }
        }
        if resp.dragged() {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
        }
    }

    if resp.hovered() || resp.dragged() {
        if is_ero {
            let fl = if *erosion_freq >= 1000.0 {
                format!("{:.2} kHz", *erosion_freq / 1000.0)
            } else {
                format!("{:.0} Hz", *erosion_freq)
            };
            set_hover_hint(
                ui.ctx(),
                if is_ero_noise { "EROSION NOISE" } else { "EROSION SINE" },
                &format!(
                    "{} · {} ({:.0}%)",
                    fl,
                    tr_ctx(
                        ui.ctx(),
                        "Drag ←→ Freq · ↑↓ Drive · Dbl-click reset",
                        "Arrastra ←→ Freq · ↑↓ Drive · Doble clic reinicia"
                    ),
                    *drive * 100.0
                ),
            );
        } else {
            set_hover_hint(
                ui.ctx(),
                "TRANSFER CURVE",
                tr_ctx(
                    ui.ctx(),
                    "Live waveshaper curve blended by card Mix (0% = linear dry line)",
                    "Curva de distorsión en vivo modulada por Mix (0% = línea seca)",
                ),
            );
        }
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

    let ero_t = ui.ctx().animate_bool_with_time(
        id.with("furn_ero_t"),
        is_ero,
        anim_time(ui.ctx(), 0.22),
    );
    let noise_t = ui.ctx().animate_bool_with_time(
        id.with("furn_ero_nt"),
        is_ero_noise,
        anim_time(ui.ctx(), 0.18),
    );
    let m = mix.clamp(0.0, 1.0);
    let c = rect.center();
    let drive_v = *drive;
    let ero_freq_v = *erosion_freq;

    // Crossfaded waveshaper view
    if ero_t < 0.99 {
        let wt = 1.0 - ero_t;
        painter.line_segment(
            [egui::pos2(inner.min.x, c.y), egui::pos2(inner.max.x, c.y)],
            Stroke::new(scale.max(0.8), palette.border),
        );
        painter.line_segment(
            [egui::pos2(c.x, inner.min.y), egui::pos2(c.x, inner.max.y)],
            Stroke::new(scale.max(0.8), palette.border),
        );

        let cell = (2.0 * scale).round().max(2.0);
        let cols = ((iw / cell).floor() as usize).max(2);
        let sz = egui::vec2(cell, cell);
        let shade_col = accent_color(accent, ((22.0 + m * 90.0) * wt) as u8);
        let mut mesh = Mesh::default();
        for col in 0..cols {
            let u = col as f32 / (cols - 1) as f32;
            let x = -1.0 + 2.0 * u;
            let wet_y = eval_furnace_curve(x, mode, drive_v, bias).clamp(-1.05, 1.05);
            let yv = x * (1.0 - m) + wet_y * m;
            let px = inner.min.x + col as f32 * cell;
            let py = c.y - yv * ih;
            let (y0, y1) = if py < c.y { (py, c.y) } else { (c.y, py) };
            let rows = ((y1 - y0) / cell).floor() as usize;
            for r in 0..rows {
                let yy = y0 + r as f32 * cell;
                let dist_curve = (yy - py).abs() / (y1 - y0).max(1.0);
                let cov = ((0.10 + (1.0 - dist_curve) * 0.65) * (0.2 + m * 0.8)).clamp(0.0, 0.85);
                if cov > BAYER_4X4[((r & 3) << 2) + (col & 3)] {
                    push_solid_quad(&mut mesh, Rect::from_min_size(egui::pos2(px, yy), sz), shade_col);
                }
            }
        }
        if !mesh.indices.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }

        let segs = 44usize;
        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let x = -1.0 + 2.0 * (i as f32 / segs as f32);
            let wet_y = eval_furnace_curve(x, mode, drive_v, bias).clamp(-1.05, 1.05);
            let y = x * (1.0 - m) + wet_y * m;
            pts.push(egui::pos2(inner.min.x + (x * 0.5 + 0.5) * iw, c.y - y * ih));
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(2.0 * scale, accent_color(accent, ((110.0 + m * 145.0) * wt) as u8)),
        ));

        let sx = in_level.clamp(0.0, 1.0);
        let sy = sx * (1.0 - m) + eval_furnace_curve(sx, mode, drive_v, bias).clamp(-1.05, 1.05) * m;
        let dot = egui::pos2(inner.min.x + (sx * 0.5 + 0.5) * iw, c.y - sy * ih);
        paint_square_radial_dither(
            &painter,
            dot,
            (7.0 + m * 7.0) * scale,
            accent_color(accent, ((60.0 + m * 120.0) * wt) as u8),
            scale,
        );
        painter.circle_filled(
            dot,
            2.8 * scale,
            Color32::from_rgba_unmultiplied(
                palette.text_primary.r(),
                palette.text_primary.g(),
                palette.text_primary.b(),
                (255.0 * wt) as u8,
            ),
        );
    }

    // Animated Erosion Sine / Noise frequency-band & draggable carrier handle
    if ero_t > 0.02 {
        let time = if is_reduce_motion(ui.ctx()) {
            0.0
        } else {
            ui.input(|i| i.time as f32)
        };
        let lo = 200.0_f32.ln();
        let hi = 18000.0_f32.ln();
        let fu = ((ero_freq_v.clamp(200.0, 18000.0).ln() - lo) / (hi - lo)).clamp(0.0, 1.0);
        let fx = inner.min.x + fu * iw;
        let q_norm = (bias * 0.5 + 0.5).clamp(0.0, 1.0);
        let bw_u = (0.045 + (1.0 - q_norm) * 0.14) * (0.65 + noise_t * 0.7);
        let amp_e = (0.28 + drive_v.clamp(0.0, 1.0) * 0.65 + in_level * 0.18).clamp(0.2, 1.0);

        painter.line_segment(
            [egui::pos2(inner.min.x, c.y), egui::pos2(inner.max.x, c.y)],
            Stroke::new(scale.max(0.8), palette.border),
        );
        painter.line_segment(
            [egui::pos2(fx, inner.min.y), egui::pos2(fx, inner.max.y)],
            Stroke::new(1.3 * scale, accent_color(accent, (195.0 * ero_t) as u8)),
        );

        // Animated Bayer resonant noise cloud (scales smoothly by `noise_t`)
        if noise_t > 0.04 {
            let cell = (2.0 * scale).round().max(2.0);
            let cols = ((iw / cell).floor() as usize).max(2);
            let rows = ((inner.height() / cell).floor() as usize).max(2);
            let tick = (time * 18.0).floor() as usize;
            let mut nmesh = Mesh::default();
            for col in 0..cols {
                let u = col as f32 / (cols - 1) as f32;
                let du = (u - fu) / bw_u.max(0.02);
                let env = (-du * du * 2.4).exp() * amp_e * (0.35 + m * 0.65);
                if env < 0.05 {
                    continue;
                }
                let px = inner.min.x + col as f32 * cell;
                for r in 0..rows {
                    let v = (r as f32 / (rows - 1) as f32 - 0.5) * 2.0;
                    let h = ((col * 37 + r * 17 + tick * 13) % 101) as f32 / 100.0;
                    let cov = (env * (1.0 - v.abs()) * (0.45 + 0.7 * h)).clamp(0.0, 0.92);
                    if cov > BAYER_4X4[((r & 3) << 2) + (col & 3)] {
                        push_solid_quad(
                            &mut nmesh,
                            Rect::from_min_size(
                                egui::pos2(px, inner.min.y + r as f32 * cell),
                                egui::vec2(cell, cell),
                            ),
                            accent_color(accent, (195.0 * ero_t * noise_t) as u8),
                        );
                    }
                }
            }
            if !nmesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(nmesh));
            }
        }

        // Animated phase-modulation carrier wave (crisp sine morphing to jittered noise ripple)
        let segs = 56usize;
        let mut pts = Vec::with_capacity(segs + 1);
        let freq_cycles = 2.0 + fu * 12.0;
        let tick = (time * 24.0).floor() as usize;
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let du = (u - fu) / bw_u.max(0.025);
            let env = (-du * du * 2.0).exp() * amp_e * (0.25 + m * 0.75);
            let sine_w = (u * TAU * freq_cycles - time * (6.0 + fu * 14.0)).sin();
            let noise_w = (((i * 53 + tick * 19) % 97) as f32 / 48.0 - 1.0) * 0.95;
            let wv = sine_w * (1.0 - noise_t * 0.72) + noise_w * (noise_t * 0.72);
            pts.push(egui::pos2(inner.min.x + u * iw, c.y - wv * ih * env));
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(
                1.9 * scale,
                accent_color(accent, ((130.0 + m * 125.0) * ero_t) as u8),
            ),
        ));

        // Interactive draggable frequency node on the centerline
        let h_node = ui.ctx().animate_bool_with_time(
            id.with("furn_ero_h"),
            resp.hovered() || resp.dragged(),
            anim_time(ui.ctx(), 0.12),
        );
        let handle_pos = egui::pos2(fx, c.y - (drive_v - 0.5) * ih * 1.4);
        paint_square_radial_dither(
            &painter,
            handle_pos,
            (6.0 + h_node * 6.0) * scale,
            accent_color(accent, ((85.0 + h_node * 115.0) * ero_t) as u8),
            scale,
        );
        painter.circle_filled(
            handle_pos,
            (3.0 + h_node * 1.2) * scale,
            Color32::from_rgba_unmultiplied(
                palette.text_primary.r(),
                palette.text_primary.g(),
                palette.text_primary.b(),
                (245.0 * ero_t) as u8,
            ),
        );

        let lbl = if ero_freq_v >= 1000.0 {
            format!("{:.1}kHz", ero_freq_v / 1000.0)
        } else {
            format!("{:.0}Hz", ero_freq_v)
        };
        painter.text(
            egui::pos2((fx + 5.0 * scale).min(inner.max.x - 38.0 * scale), inner.min.y + 1.0 * scale),
            egui::Align2::LEFT_TOP,
            lbl,
            font_micro(scale * 0.76),
            Color32::from_rgba_unmultiplied(
                palette.text_primary.r(),
                palette.text_primary.g(),
                palette.text_primary.b(),
                (235.0 * ero_t) as u8,
            ),
        );
        if !is_reduce_motion(ui.ctx()) {
            ui.ctx().request_repaint();
        }
    }
    changed
}

/// 2. Delay visual window: bright original grain on the left + trailing echoes scaled by `mix`.
#[allow(clippy::too_many_arguments)]
pub fn draw_delay_visual(
    ui: &mut egui::Ui,
    p: &DelayParams,
    delay_sec: f32,
    mix: f32,
    activity: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "DELAY ECHOES",
            tr_ctx(
                ui.ctx(),
                "Original grain on left followed by decaying echo taps scaled by Mix",
                "Grano original a la izquierda seguido de repeticiones moduladas por Mix",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

    let m = mix.clamp(0.0, 1.0);
    let inner = rect.shrink2(egui::vec2(8.0 * scale, 6.0 * scale));
    let base_y = inner.center().y;
    let time = if is_reduce_motion(ui.ctx()) {
        0.0
    } else {
        ui.input(|i| i.time as f32)
    };

    painter.line_segment(
        [egui::pos2(inner.min.x, base_y), egui::pos2(inner.max.x, base_y)],
        Stroke::new(scale.max(0.8), palette.border),
    );

    // Original single grain anchor (left, no bar/label)
    let dry_alpha = (255.0 * (1.0 - m * 0.45)).clamp(110.0, 255.0) as u8;
    let dry_x = inner.min.x + 12.0 * scale;
    let dry_pos = egui::pos2(dry_x, base_y);
    if activity > 0.05 {
        paint_square_radial_dither(
            &painter,
            dry_pos,
            (6.0 + activity * 5.0) * scale,
            Color32::from_rgba_unmultiplied(
                palette.text_primary.r(),
                palette.text_primary.g(),
                palette.text_primary.b(),
                (activity * 95.0) as u8,
            ),
            scale,
        );
    }
    painter.circle_filled(
        dry_pos,
        (3.2 + activity * 0.7) * scale,
        Color32::from_rgba_unmultiplied(
            palette.text_primary.r(),
            palette.text_primary.g(),
            palette.text_primary.b(),
            dry_alpha,
        ),
    );

    // Echo spacing mapped from delay_sec (0.04..1.0s)
    let usable_w = (inner.width() - 28.0 * scale).max(20.0);
    let step_x = ((delay_sec / 0.85).clamp(0.14, 1.0) * usable_w * 0.42).max(16.0 * scale);
    let taps = ((usable_w / step_x).ceil() as usize).clamp(2, 8);
    let cell = (2.0 * scale).round().max(2.0);
    let fb = p.feedback.clamp(0.05, 0.96);
    let pp = p.pingpong.clamp(0.0, 1.0);
    let damp = p.damp.clamp(0.0, 1.0);
    let period = delay_sec.clamp(0.08, 1.5);
    let phase_idx = ((time / period) % taps as f32).floor() as usize;

    let mut mesh = Mesh::default();
    for i in 1..=taps {
        let amp = fb.powi(i as i32) * (0.20 + m * 0.80);
        if amp < 0.03 {
            break;
        }
        let wow_dx = (time * 2.6 + i as f32 * 0.9).sin() * p.wow * 4.0 * scale;
        let ex = dry_x + i as f32 * step_x + wow_dx;
        if ex > inner.max.x - 4.0 * scale {
            break;
        }
        let pan_dir = if i & 1 == 1 { -1.0 } else { 1.0 };
        let ey = base_y + pan_dir * pp * inner.height() * 0.22;
        let eh = (inner.height() * 0.36 * amp).max(3.0 * scale);
        let ew = (4.5 + damp * 5.0) * scale;
        let active_pulse = if i == (phase_idx + 1) && !is_reduce_motion(ui.ctx()) {
            1.0
        } else {
            0.0
        };
        let col = if active_pulse > 0.5 {
            lerp_color(accent_color(accent, 255), palette.text_primary, 0.35)
        } else {
            accent_color(accent, ((90.0 + amp * 165.0) * (0.25 + 0.75 * m)).min(255.0) as u8)
        };

        // Bayer-dithered echo bar (gets softer/dithered as Damp rises or taps decay)
        let bx0 = ex - ew * 0.5;
        let by0 = ey - eh;
        let cols_b = ((ew / cell).ceil() as usize).max(2);
        let rows_b = (((eh * 2.0) / cell).ceil() as usize).max(2);
        for rr in 0..rows_b {
            let vdist = ((rr as f32 + 0.5) / rows_b as f32 - 0.5).abs() * 2.0;
            for cc in 0..cols_b {
                let cov = (amp * (1.1 - vdist * (0.4 + damp * 0.5))).clamp(0.08, 0.98);
                if cov > BAYER_4X4[((rr & 3) << 2) + (cc & 3)] {
                    push_solid_quad(
                        &mut mesh,
                        Rect::from_min_size(
                            egui::pos2(bx0 + cc as f32 * cell, by0 + rr as f32 * cell),
                            egui::vec2(cell, cell),
                        ),
                        col,
                    );
                }
            }
        }
        if active_pulse > 0.5 && m > 0.05 {
            paint_square_radial_dither(
                &painter,
                egui::pos2(ex, ey),
                (10.0 + m * 6.0) * scale,
                accent_color(accent, (m * 140.0) as u8),
                scale,
            );
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// 3. Grain Delay visual window: original grain + scattered, pitch-offset, reversed micro-grains.
#[allow(clippy::too_many_arguments)]
pub fn draw_grain_delay_visual(
    ui: &mut egui::Ui,
    p: &GrainDelayParams,
    delay_sec: f32,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "GRAIN DELAY CLOUD",
            tr_ctx(
                ui.ctx(),
                "Original grain followed by scattered, pitch-shifted micro-grain echoes",
                "Grano original seguido de micro-granos dispersos con pitch y reversa",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

    let m = mix.clamp(0.0, 1.0);
    let inner = rect.shrink2(egui::vec2(8.0 * scale, 6.0 * scale));
    let base_y = inner.center().y;
    let time = if is_reduce_motion(ui.ctx()) {
        0.0
    } else {
        ui.input(|i| i.time as f32)
    };

    painter.line_segment(
        [egui::pos2(inner.min.x, base_y), egui::pos2(inner.max.x, base_y)],
        Stroke::new(scale.max(0.8), palette.border),
    );

    // Original single grain anchor (left, no bar)
    let dry_x = inner.min.x + 12.0 * scale;
    let dry_pos = egui::pos2(dry_x, base_y);
    paint_square_radial_dither(
        &painter,
        dry_pos,
        (6.0 + m * 3.0) * scale,
        Color32::from_rgba_unmultiplied(
            palette.text_primary.r(),
            palette.text_primary.g(),
            palette.text_primary.b(),
            (38.0 + (1.0 - m) * 40.0) as u8,
        ),
        scale,
    );
    painter.circle_filled(
        dry_pos,
        3.2 * scale,
        Color32::from_rgba_unmultiplied(
            palette.text_primary.r(),
            palette.text_primary.g(),
            palette.text_primary.b(),
            (255.0 * (1.0 - m * 0.45)).clamp(110.0, 255.0) as u8,
        ),
    );

    let pitch_bias = (p.pitch / 24.0).clamp(-1.0, 1.0) * inner.height() * 0.24;
    let usable_w = (inner.width() - 26.0 * scale).max(20.0);
    let step_x = ((delay_sec / 0.85).clamp(0.16, 1.0) * usable_w * 0.36).max(16.0 * scale);
    let fb = p.feedback.clamp(0.10, 0.94);
    let scat = p.scatter.clamp(0.0, 1.0);
    let rev = p.reverse.clamp(0.0, 1.0);
    let size_n = ((p.size_ms - 15.0) / 265.0).clamp(0.0, 1.0);
    let cell = (2.0 * scale).round().max(2.0);
    let tick = (time * 3.5).floor() as usize;

    let mut mesh = Mesh::default();
    for tap in 1..=5usize {
        let base_amp = fb.powi(tap as i32) * (0.22 + m * 0.78);
        let base_x = dry_x + tap as f32 * step_x;
        if base_x > inner.max.x - 4.0 * scale {
            break;
        }
        let sub_grains = 3usize;
        for g in 0..sub_grains {
            let h0 = bayer_hash(tap * 13 + g, tick / 2 + 17) - 0.5;
            let h1 = bayer_hash(tap * 29 + g, tick / 3 + 41) - 0.5;
            let h2 = bayer_hash(tap * 7 + g, 99);
            let gx = (base_x + h0 * scat * 26.0 * scale)
                .clamp(dry_x + 8.0 * scale, inner.max.x - 6.0 * scale);
            let gy = (base_y - pitch_bias * (tap as f32 * 0.25).min(1.0) + h1 * (0.25 + scat) * inner.height() * 0.45)
                .clamp(inner.min.y + 4.0 * scale, inner.max.y - 4.0 * scale);
            let gw = (3.0 + size_n * 8.0) * scale;
            let gh = (4.0 + base_amp * 14.0) * scale;
            let is_rev = h2 < rev;
            let col = if is_rev {
                lerp_color(accent_color(accent, 235), palette.text_primary, 0.35)
            } else {
                accent_color(accent, ((95.0 + base_amp * 160.0) * (0.22 + 0.78 * m)).min(255.0) as u8)
            };
            let cols_b = ((gw / cell).ceil() as usize).max(2);
            let rows_b = ((gh / cell).ceil() as usize).max(2);
            for rr in 0..rows_b {
                for cc in 0..cols_b {
                    if base_amp > BAYER_4X4[((rr & 3) << 2) + (cc & 3)] {
                        push_solid_quad(
                            &mut mesh,
                            Rect::from_min_size(
                                egui::pos2(gx - gw * 0.5 + cc as f32 * cell, gy - gh * 0.5 + rr as f32 * cell),
                                egui::vec2(cell, cell),
                            ),
                            col,
                        );
                    }
                }
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// 4. Reverb visual window: pre-delay gap + decaying Bayer-dithered reflection cloud & shimmer.
#[allow(clippy::too_many_arguments)]
pub fn draw_reverb_visual(
    ui: &mut egui::Ui,
    p: &ReverbParams,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "REVERB DECAY",
            tr_ctx(
                ui.ctx(),
                "Pre-delay gap, diffuse room tail, damping, and shimmer scaled by Mix",
                "Pre-delay, cola difusa, amortiguación y shimmer escalados por Mix",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

    let m = mix.clamp(0.0, 1.0);
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let time = if is_reduce_motion(ui.ctx()) {
        0.0
    } else {
        ui.input(|i| i.time as f32)
    };

    let pre_frac = (p.predelay_ms / 120.0).clamp(0.0, 0.30);
    let pre_x = inner.min.x + inner.width() * (0.06 + pre_frac);
    let cell = (2.0 * scale).round().max(2.0);
    let cols = ((inner.width() / cell).floor() as usize).max(4);
    let rows = ((inner.height() / cell).floor() as usize).max(4);
    let decay_len = (0.30 + p.decay.clamp(0.1, 1.0) * 0.68) * (0.45 + p.size * 0.55);
    let damp = p.damp.clamp(0.0, 1.0);
    let shim = p.shimmer.clamp(0.0, 1.0);

    // Dry impulse spike
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(inner.min.x + 3.0 * scale, inner.min.y + 4.0 * scale),
            egui::pos2(inner.min.x + 6.5 * scale, inner.max.y - 4.0 * scale),
        ),
        scale,
        Color32::from_rgba_unmultiplied(
            palette.text_primary.r(),
            palette.text_primary.g(),
            palette.text_primary.b(),
            (255.0 * (1.0 - m * 0.5)).clamp(100.0, 255.0) as u8,
        ),
    );

    let mut mesh = Mesh::default();
    let col_body = accent_color(accent, (65.0 + m * 175.0) as u8);
    let col_shim = lerp_color(accent_color(accent, 255), Color32::WHITE, 0.55);
    for c in 0..cols {
        let px = inner.min.x + c as f32 * cell;
        if px < pre_x {
            continue;
        }
        let u = (px - pre_x) / (inner.max.x - pre_x).max(1.0);
        let env = (-u * (2.6 / decay_len.max(0.2))).exp() * (0.18 + m * 0.82);
        let shimmer_wave = (u * 14.0 - time * 3.0).sin() * 0.5 + 0.5;
        for r in 0..rows {
            let v = r as f32 / (rows - 1).max(1) as f32; // 0 = top (highs), 1 = bottom (lows)
            let high_damp = 1.0 - damp * (1.0 - v) * u * 1.4;
            let cov = (env * high_damp * (0.55 + v * 0.45)).clamp(0.0, 0.95);
            let thr = BAYER_4X4[((r & 3) << 2) + (c & 3)];
            if cov > thr {
                let is_shim = shim > 0.08 && v < 0.35 && shimmer_wave * shim > 0.42;
                push_solid_quad(
                    &mut mesh,
                    Rect::from_min_size(
                        egui::pos2(px, inner.min.y + r as f32 * cell),
                        egui::vec2(cell, cell),
                    ),
                    if is_shim { col_shim } else { col_body },
                );
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// 5. Mod / Space visual window: dual stereo L/R phase wave & mode-specific orbital interference.
#[allow(clippy::too_many_arguments)]
pub fn draw_mod_space_visual(
    ui: &mut egui::Ui,
    p: &ModSpaceParams,
    phase: f32,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "STEREO MOD PHASE",
            tr_ctx(
                ui.ctx(),
                "L/R phase trajectories & stereo spread scaled by card Mix",
                "Trayectorias de fase L/R y apertura estéreo escaladas por Mix",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

    let m = mix.clamp(0.0, 1.0);
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let cy = inner.center().y;
    let ph = if is_reduce_motion(ui.ctx()) {
        0.0
    } else {
        phase * TAU
    };

    painter.line_segment(
        [egui::pos2(inner.min.x, cy), egui::pos2(inner.max.x, cy)],
        Stroke::new(scale.max(0.8), palette.border),
    );

    let amp = inner.height() * 0.36 * (0.20 + p.depth * 0.80) * (0.25 + m * 0.75);
    let voices = match p.mode {
        ModMode::Ensemble => 3,
        ModMode::Phaser => 4,
        _ => 2,
    };
    let segs = 40usize;
    for v_idx in 0..voices {
        let mut pts = Vec::with_capacity(segs + 1);
        let phase_off = match p.mode {
            ModMode::Chorus => v_idx as f32 * 1.57,
            ModMode::Ensemble => v_idx as f32 * (TAU / 3.0),
            ModMode::Flanger => v_idx as f32 * 3.14 * p.feedback.clamp(0.1, 1.0),
            ModMode::Phaser => v_idx as f32 * 0.9,
            ModMode::HaasWide => v_idx as f32 * 1.9 * p.width.clamp(0.2, 2.0),
        };
        let freq = match p.mode {
            ModMode::Flanger => 2.6 + p.feedback * 2.0,
            ModMode::Phaser => 1.5 + v_idx as f32 * 0.65,
            ModMode::HaasWide => 1.2,
            _ => 1.8,
        };
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let x = inner.min.x + u * inner.width();
            let y = cy + (u * TAU * freq + ph + phase_off).sin() * amp;
            pts.push(egui::pos2(x, y));
        }
        let col = if v_idx == 0 {
            accent_color(accent, (105.0 + m * 150.0) as u8)
        } else {
            lerp_color(
                accent_color(accent, (75.0 + m * 135.0) as u8),
                palette.text_primary,
                0.28 + (v_idx as f32 * 0.12).min(0.4),
            )
        };
        painter.add(egui::Shape::line(pts, Stroke::new(1.5 * scale, col)));
    }
}

/// 6. Unified Time-Curve + 16-Step Multi-FX Sequencer + Dual Volume-Curve + 8-Slot Shaper Editor.
/// Combines smooth continuous time-warp drawing, slot-based instant performance triggers,
/// and per-step glitch sequencing in a single borderless Bayer 4x4 editor.
#[allow(clippy::too_many_arguments)]
pub fn draw_shaper_unified_editor(
    ui: &mut egui::Ui,
    id: egui::Id,
    p: &mut ShaperParams,
    phase: f32,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    width: f32,
    scale: f32,
) -> bool {
    let mut changed = false;
    let layer_key = id.with("sh_layer_vol");
    let brush_key = id.with("sh_brush");
    let mut edit_vol: bool = ui.data(|d| d.get_temp(layer_key).unwrap_or(false));
    let mut brush: u8 = ui.data(|d| d.get_temp(brush_key).unwrap_or(STEP_RETRIG));
    let m = mix.clamp(0.0, 1.0);
    let safe_phase = if phase.is_finite() { phase.clamp(0.0, 0.9999) } else { 0.0 };
    let cur_step = ((safe_phase * 16.0) as usize).min(15);

    let step_meta: [(u8, &str, [f32; 3]); 10] = [
        (STEP_PASS, "OFF", [110.0, 120.0, 138.0]),
        (STEP_HALF, "1/2", [82.0, 168.0, 248.0]),
        (STEP_TAPE, "STP", [244.0, 134.0, 74.0]),
        (STEP_REV, "REV", [176.0, 114.0, 248.0]),
        (STEP_RETRIG, "RTG", [82.0, 212.0, 182.0]),
        (STEP_SCRATCH, "SCR", [240.0, 198.0, 76.0]),
        (STEP_CRUSH, "CRS", [238.0, 86.0, 126.0]),
        (STEP_STRETCH, "STR", [96.0, 198.0, 240.0]),
        (STEP_PITCH_DN, "PIT", [228.0, 122.0, 212.0]),
        (STEP_MUTE, "MUT", [148.0, 156.0, 174.0]),
    ];

    let slot_names: [&str; 8] = ["HALF", "STOP", "REV", "STUT", "SCRT", "GATE", "DUCK", "GLCH"];

    ui.allocate_ui(egui::vec2(width, 116.0 * scale), |ui| {
        ui.set_width(width);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;

            // Row 1: TIME/VOL layer toggles + 8 performance slot buttons (16*s)
            ui.horizontal(|ui| {
                ui.set_height(16.0 * scale);
                ui.spacing_mut().item_spacing.x = 2.5 * scale;
                for (lbl, is_vol) in [("TIME", false), ("VOL", true)] {
                    let act = edit_vol == is_vol;
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(30.0 * scale, 15.0 * scale), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        set_hover_hint(
                            ui.ctx(),
                            if is_vol { "VOL CURVE" } else { "TIME CURVE" },
                            if is_vol {
                                tr_ctx(ui.ctx(), "Draw volume/gate envelope curve", "Dibuja la curva de volumen/gate")
                            } else {
                                tr_ctx(ui.ctx(), "Draw continuous playhead time-warp curve", "Dibuja la curva de tiempo continua")
                            },
                        );
                    }
                    if resp.clicked() {
                        edit_vol = is_vol;
                    }
                    let t = ui.ctx().animate_bool_with_time(id.with(("ly", is_vol)), act, anim_time(ui.ctx(), 0.14));
                    let col = if is_vol { [238.0, 168.0, 74.0] } else { accent };
                    ui.painter().rect_filled(r, 2.0 * scale, lerp_color(palette.well_fill, accent_color(col, 238), t));
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, lbl, font_micro(scale * 0.80), lerp_color(palette.text_secondary, Color32::WHITE, t));
                }
                ui.add_space(3.0 * scale);
                let slot_w = ((width - 68.0 * scale - 7.0 * 2.0 * scale) / 8.0).max(24.0 * scale);
                for (si, sname) in slot_names.iter().enumerate() {
                    let act = p.active_slot as usize == si;
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(slot_w, 15.0 * scale), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        set_hover_hint(ui.ctx(), sname, tr_ctx(ui.ctx(), "Instant time/step performance slot preset", "Slot instantáneo de patrón tiempo/pasos"));
                    }
                    if resp.clicked() {
                        let (tc, vc, st, sl, td, vd, rr) = shaper_slot_preset(si as u8);
                        p.time_curve = tc;
                        p.curve = vc;
                        p.steps = st;
                        p.step_links = sl;
                        p.time_depth = td;
                        p.vol_depth = vd;
                        p.retrig_rate = rr;
                        p.active_slot = si as u8;
                        changed = true;
                    }
                    let t = ui.ctx().animate_bool_with_time(id.with(("sl", si)), act, anim_time(ui.ctx(), 0.13));
                    let h = ui.ctx().animate_bool_with_time(id.with(("slh", si)), resp.hovered(), anim_time(ui.ctx(), 0.10));
                    let bg = lerp_color(lerp_color(palette.well_fill, palette.bg_elevated, h), accent_color(accent, 230), t);
                    ui.painter().rect_filled(r, 2.0 * scale, bg);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, *sname, font_micro(scale * 0.72), lerp_color(palette.text_muted, Color32::WHITE, t));
                }
            });
            ui.add_space(4.0 * scale);

            // Row 2: Dual-Curve Interactive Graph (50*s)
            let g_sz = egui::vec2(width, 50.0 * scale);
            let (rect, resp) = ui.allocate_exact_size(g_sz, Sense::click_and_drag());
            let inner = rect.shrink2(egui::vec2(4.0 * scale, 4.0 * scale));
            let right_down = ui.input(|i| i.pointer.secondary_down());
            if resp.hovered() || resp.dragged() {
                ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
                set_hover_hint(
                    ui.ctx(),
                    if edit_vol { "GLITCHER · VOL" } else { "GLITCHER · TIME" },
                    tr_ctx(ui.ctx(), "Left-drag to draw curve, right-click to flatten point", "Arrastra para dibujar curva, clic derecho para aplanar"),
                );
            }
            if resp.clicked() || resp.dragged() || (resp.hovered() && right_down) {
                if let Some(pos) = resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos())) {
                    let u = ((pos.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 0.999);
                    let idx = (u * 16.0) as usize;
                    let val = if right_down {
                        1.0
                    } else {
                        ((inner.max.y - pos.y) / inner.height().max(1.0)).clamp(0.0, 1.0)
                    };
                    let target = if edit_vol { &mut p.curve } else { &mut p.time_curve };
                    if (target[idx] - val).abs() > 0.004 {
                        target[idx] = val;
                        changed = true;
                    }
                }
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 3.0 * scale, palette.well_fill);

            // Subtle 4-beat vertical grid
            for g in 1..4 {
                let gx = inner.min.x + inner.width() * (g as f32 * 0.25);
                painter.line_segment([egui::pos2(gx, inner.min.y), egui::pos2(gx, inner.max.y)], Stroke::new(scale.max(0.7), palette.border));
            }

            let col_time = accent_color(accent, (120.0 + m * 135.0) as u8);
            let col_vol = accent_color([238.0, 168.0, 74.0], (120.0 + m * 135.0) as u8);
            let curve_anim_s = if resp.dragged() { 0.0 } else { anim_time(ui.ctx(), 0.16) };
            let mut disp_time = [0.0_f32; 16];
            let mut disp_vol = [0.0_f32; 16];
            for i in 0..16 {
                disp_time[i] = ui.ctx().animate_value_with_time(
                    id.with(("tc", i)),
                    p.time_curve[i],
                    curve_anim_s,
                );
                disp_vol[i] = ui.ctx().animate_value_with_time(
                    id.with(("vc", i)),
                    p.curve[i],
                    curve_anim_s,
                );
            }
            let active_arr = if edit_vol { &disp_vol } else { &disp_time };
            let ghost_arr = if edit_vol { &disp_time } else { &disp_vol };
            let active_col = if edit_vol { col_vol } else { col_time };
            let ghost_col = if edit_vol {
                accent_color(accent, 80)
            } else {
                accent_color([238.0, 168.0, 74.0], 80)
            };

            // Bayer 4x4 halftone fill under active curve scaled by Mix
            let cell = (2.0 * scale).round().max(2.0);
            let cols = ((inner.width() / cell).floor() as usize).max(4);
            let mut mesh = Mesh::default();
            let fill_col = Color32::from_rgba_unmultiplied(active_col.r(), active_col.g(), active_col.b(), (24.0 + m * 86.0) as u8);
            for cc in 0..cols {
                let u = cc as f32 / (cols - 1) as f32;
                let fp = u * 15.0;
                let i0 = (fp as usize).min(15);
                let i1 = (i0 + 1).min(15);
                let v = active_arr[i0] + (active_arr[i1] - active_arr[i0]) * (fp - i0 as f32);
                let py = inner.max.y - v * inner.height();
                let rows = ((inner.max.y - py) / cell).floor() as usize;
                for rr in 0..rows {
                    if (0.28 + 0.55 * m) > BAYER_4X4[((rr & 3) << 2) + (cc & 3)] {
                        push_solid_quad(
                            &mut mesh,
                            Rect::from_min_size(egui::pos2(inner.min.x + cc as f32 * cell, py + rr as f32 * cell), egui::vec2(cell, cell)),
                            fill_col,
                        );
                    }
                }
            }
            if !mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(mesh));
            }

            // Inactive guide curve
            let mut g_pts = Vec::with_capacity(16);
            for i in 0..16 {
                let px = inner.min.x + (i as f32 / 15.0) * inner.width();
                let py = inner.max.y - ghost_arr[i] * inner.height();
                g_pts.push(egui::pos2(px, py));
            }
            painter.add(egui::Shape::line(g_pts, Stroke::new(1.1 * scale, ghost_col)));

            // Active crisp curve + nodes
            let mut a_pts = Vec::with_capacity(16);
            for i in 0..16 {
                let px = inner.min.x + (i as f32 / 15.0) * inner.width();
                let py = inner.max.y - active_arr[i] * inner.height();
                a_pts.push(egui::pos2(px, py));
            }
            painter.add(egui::Shape::line(a_pts.clone(), Stroke::new(1.9 * scale, active_col)));
            for &pt in &a_pts {
                painter.circle_filled(pt, 2.0 * scale, active_col);
            }

            // Live animated playhead + tracking dot
            let ph_x = inner.min.x + safe_phase * inner.width();
            painter.line_segment([egui::pos2(ph_x, inner.min.y), egui::pos2(ph_x, inner.max.y)], Stroke::new(1.4 * scale, palette.text_primary));
            let fp = safe_phase * 15.0;
            let li = (fp as usize).min(15);
            let ri = (li + 1).min(15);
            let lv = active_arr[li] + (active_arr[ri] - active_arr[li]) * (fp - li as f32);
            let dot = egui::pos2(ph_x, inner.max.y - lv * inner.height());
            paint_square_radial_dither(&painter, dot, 9.0 * scale, accent_color(accent, (80.0 + m * 100.0) as u8), scale);
            painter.circle_filled(dot, 2.8 * scale, palette.text_primary);
            ui.add_space(4.0 * scale);

            // Row 3: 10 Glitch Brushes + RND + CLR (16*s)
            ui.horizontal(|ui| {
                ui.set_height(16.0 * scale);
                ui.spacing_mut().item_spacing.x = 1.8 * scale;
                let bw = ((width - 11.0 * 1.8 * scale) / 12.0).max(21.0 * scale);
                for &(code, lbl, bcol) in &step_meta {
                    let act = brush == code;
                    let (r, resp) = ui.allocate_exact_size(egui::vec2(bw, 15.0 * scale), Sense::click());
                    if resp.hovered() {
                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                        let tip = match code {
                            STEP_PASS => tr_ctx(ui.ctx(), "Erase step back to dry", "Borra el paso a señal seca"),
                            STEP_HALF => tr_ctx(ui.ctx(), "Half-speed playback (drag to span multiple steps)", "Reproducción a mitad de velocidad (arrastra para unir pasos)"),
                            STEP_TAPE => tr_ctx(ui.ctx(), "Smooth vinyl brake across full merged span", "Freno de vinilo continuo sobre el bloque unido"),
                            STEP_REV => tr_ctx(ui.ctx(), "Reverse audio across full merged span", "Reversa continua sobre el bloque unido"),
                            STEP_RETRIG => tr_ctx(ui.ctx(), "Stutter slice repeats across merged span", "Repeticiones stutter sobre el bloque unido"),
                            STEP_SCRATCH => tr_ctx(ui.ctx(), "Turntable scratch swing across merged span", "Scratch rítmico sobre el bloque unido"),
                            STEP_CRUSH => tr_ctx(ui.ctx(), "Bitcrush & sample-rate hold across span", "Bitcrush y reducción de muestreo sobre el bloque"),
                            STEP_STRETCH => tr_ctx(ui.ctx(), "Granular time-stretch freeze across span", "Estiramiento granular sobre el bloque unido"),
                            STEP_PITCH_DN => tr_ctx(ui.ctx(), "Pitch dive / octave drop across span", "Caída de tono / octava sobre el bloque unido"),
                            _ => tr_ctx(ui.ctx(), "Clean rhythmic mute gate across span", "Puerta de silencio rítmica sobre el bloque unido"),
                        };
                        set_hover_hint(ui.ctx(), lbl, tip);
                    }
                    if resp.clicked() {
                        brush = code;
                    }
                    let t = ui.ctx().animate_bool_with_time(id.with(("br", code)), act, anim_time(ui.ctx(), 0.12));
                    let fill = lerp_color(palette.well_fill, accent_color(bcol, 238), t);
                    ui.painter().rect_filled(r, 2.0 * scale, fill);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, lbl, font_micro(scale * 0.66), lerp_color(accent_color(bcol, 220), Color32::WHITE, t));
                }
                // RND button (generates merged multi-step blocks too!)
                let (rr, rresp) = ui.allocate_exact_size(egui::vec2(bw, 15.0 * scale), Sense::click());
                if rresp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    set_hover_hint(ui.ctx(), "RANDOM", tr_ctx(ui.ctx(), "Generate random single & merged multi-step glitch blocks", "Genera bloques glitch aleatorios simples y unidos"));
                }
                if rresp.clicked() {
                    let seed = (ui.input(|i| i.time) * 1000.0) as u32;
                    p.steps = [STEP_PASS; 16];
                    p.step_links = [false; 16];
                    let mut si = 0usize;
                    while si < 16 {
                        let h = bayer_hash(si, seed as usize);
                        if h > 0.60 {
                            let code = 1 + ((bayer_hash(si + 31, seed as usize + 7) * 9.0) as u8).min(8);
                            let span = if bayer_hash(si + 13, seed as usize + 3) > 0.52 {
                                2 + ((bayer_hash(si + 7, seed as usize + 19) * 2.0) as usize)
                            } else {
                                1
                            };
                            let end = (si + span).min(16);
                            for k in si..end {
                                p.steps[k] = code;
                                p.step_links[k] = k > si;
                            }
                            si = end;
                        } else {
                            si += 1;
                        }
                    }
                    changed = true;
                }
                let rnd_h = ui.ctx().animate_bool_with_time(id.with("rnd_h"), rresp.hovered(), anim_time(ui.ctx(), 0.12));
                ui.painter().rect_filled(rr, 2.0 * scale, lerp_color(palette.well_fill, palette.bg_elevated, rnd_h));
                ui.painter().text(rr.center(), egui::Align2::CENTER_CENTER, "RND", font_micro(scale * 0.66), lerp_color(palette.text_secondary, palette.text_primary, rnd_h));

                // CLR button
                let (cr, cresp) = ui.allocate_exact_size(egui::vec2(bw, 15.0 * scale), Sense::click());
                if cresp.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                    set_hover_hint(ui.ctx(), "CLEAR", tr_ctx(ui.ctx(), "Clear all 16 glitch sequencer steps & merged blocks", "Limpia todos los 16 pasos y bloques unidos"));
                }
                if cresp.clicked() {
                    p.steps = [STEP_PASS; 16];
                    p.step_links = [false; 16];
                    changed = true;
                }
                let clr_h = ui.ctx().animate_bool_with_time(id.with("clr_h"), cresp.hovered(), anim_time(ui.ctx(), 0.12));
                ui.painter().rect_filled(cr, 2.0 * scale, lerp_color(palette.well_fill, palette.bg_elevated, clr_h));
                ui.painter().text(cr.center(), egui::Align2::CENTER_CENTER, "CLR", font_micro(scale * 0.66), lerp_color(palette.text_muted, palette.text_primary, clr_h));
            });
            ui.add_space(3.0 * scale);

            // Row 4: 16 Interactive Drag-to-Merge Multi-Block Step Tiles (23*s)
            let (seq_rect, seq_resp) = ui.allocate_exact_size(egui::vec2(width, 23.0 * scale), Sense::click_and_drag());
            let tile_gap = 2.0 * scale;
            let tile_w = (width - 15.0 * tile_gap) / 16.0;
            let anchor_key = id.with("sh_drag_anchor");
            let s_right = ui.input(|i| i.pointer.secondary_down());
            if seq_resp.hovered() || seq_resp.dragged() {
                ui.ctx().set_cursor_icon(if seq_resp.dragged() {
                    CursorIcon::ResizeHorizontal
                } else {
                    CursorIcon::PointingHand
                });
                set_hover_hint(
                    ui.ctx(),
                    "MULTI-STEP GLITCHER",
                    tr_ctx(
                        ui.ctx(),
                        "Click to paint · Drag across 2+ steps to MERGE into one continuous block · Right-click erases",
                        "Clic pinta · Arrastra 2+ cuadros para UNIRLOS en un solo bloque continuo · Clic der. borra",
                    ),
                );
            }

            let step_at = |pos: egui::Pos2| -> usize {
                (((pos.x - seq_rect.min.x) / (tile_w + tile_gap)) as isize).clamp(0, 15) as usize
            };

            if s_right && (seq_resp.hovered() || seq_resp.dragged()) {
                if let Some(pos) = seq_resp.interact_pointer_pos().or_else(|| ui.input(|i| i.pointer.latest_pos())) {
                    let si = step_at(pos);
                    if p.steps[si] != STEP_PASS || p.step_links[si] {
                        p.steps[si] = STEP_PASS;
                        p.step_links[si] = false;
                        if si + 1 < 16 {
                            p.step_links[si + 1] = false;
                        }
                        changed = true;
                    }
                }
            } else if seq_resp.drag_started() {
                if let Some(pos) = seq_resp.interact_pointer_pos() {
                    let si = step_at(pos);
                    ui.data_mut(|d| d.insert_temp(anchor_key, si));
                    p.steps[si] = brush;
                    p.step_links[si] = false;
                    if si + 1 < 16 {
                        p.step_links[si + 1] = false;
                    }
                    changed = true;
                }
            } else if seq_resp.dragged() {
                if let Some(pos) = seq_resp.interact_pointer_pos() {
                    let cur_si = step_at(pos);
                    let anchor: usize = ui.data(|d| d.get_temp(anchor_key).unwrap_or(cur_si));
                    let lo = anchor.min(cur_si);
                    let hi = anchor.max(cur_si);
                    for k in lo..=hi {
                        let want_link = k > lo && brush != STEP_PASS;
                        if p.steps[k] != brush || p.step_links[k] != want_link {
                            p.steps[k] = brush;
                            p.step_links[k] = want_link;
                            changed = true;
                        }
                    }
                    if hi + 1 < 16 && p.step_links[hi + 1] && p.steps[hi + 1] == brush {
                        p.step_links[hi + 1] = false;
                        changed = true;
                    }
                }
            } else if seq_resp.clicked() {
                if let Some(pos) = seq_resp.interact_pointer_pos() {
                    let si = step_at(pos);
                    p.steps[si] = brush;
                    p.step_links[si] = false;
                    if si + 1 < 16 {
                        p.step_links[si + 1] = false;
                    }
                    changed = true;
                }
            } else if seq_resp.drag_stopped() {
                ui.data_mut(|d| d.remove::<usize>(anchor_key));
            }

            let sp = ui.painter_at(seq_rect);
            let mut si = 0usize;
            while si < 16 {
                let code = p.steps[si];
                if code == STEP_PASS {
                    let tx = seq_rect.min.x + si as f32 * (tile_w + tile_gap);
                    let trect = Rect::from_min_size(egui::pos2(tx, seq_rect.min.y), egui::vec2(tile_w, seq_rect.height()));
                    let is_now = si == cur_step && !is_reduce_motion(ui.ctx());
                    let now_t = ui.ctx().animate_bool_with_time(id.with(("sn", si)), is_now, anim_time(ui.ctx(), 0.08));
                    let col = lerp_color(palette.well_fill, palette.text_primary, now_t * 0.18);
                    sp.rect_filled(trect, 2.0 * scale, col);
                    if si % 4 == 0 {
                        sp.rect_filled(Rect::from_center_size(trect.center(), egui::vec2(2.2 * scale, 2.2 * scale)), 0.0, palette.border_strong);
                    }
                    si += 1;
                } else {
                    let (start, len) = shaper_block_bounds(&p.steps, &p.step_links, si);
                    let (_, lbl, scol) = step_meta.iter().find(|&&(c, _, _)| c == code).copied().unwrap_or(step_meta[0]);
                    let bx0 = seq_rect.min.x + start as f32 * (tile_w + tile_gap);
                    let bx1 = seq_rect.min.x + (start + len - 1) as f32 * (tile_w + tile_gap) + tile_w;
                    let brect = Rect::from_min_max(
                        egui::pos2(bx0, seq_rect.min.y),
                        egui::pos2(bx1, seq_rect.max.y),
                    );
                    let block_active = cur_step >= start && cur_step < start + len && !is_reduce_motion(ui.ctx());
                    let now_t = ui.ctx().animate_bool_with_time(id.with(("bn", start)), block_active, anim_time(ui.ctx(), 0.08));
                    let base_col = accent_color(scol, (165.0 + m * 90.0) as u8);
                    let fill_col = lerp_color(base_col, Color32::WHITE, now_t * 0.22);
                    sp.rect_filled(brect, 2.5 * scale, fill_col);

                    // Subtle internal step division ticks on merged spans
                    for k in 1..len {
                        let tx = seq_rect.min.x + (start + k) as f32 * (tile_w + tile_gap) - tile_gap * 0.5;
                        sp.line_segment(
                            [egui::pos2(tx, brect.min.y + 3.0 * scale), egui::pos2(tx, brect.max.y - 3.0 * scale)],
                            Stroke::new(1.0 * scale, Color32::from_rgba_unmultiplied(255, 255, 255, 65)),
                        );
                    }

                    // Live sweep hairline across the merged block while playing inside it
                    if block_active {
                        let local_u = ((safe_phase * 16.0 - start as f32) / len as f32).clamp(0.0, 1.0);
                        let px = brect.min.x + local_u * brect.width();
                        sp.line_segment(
                            [egui::pos2(px, brect.min.y), egui::pos2(px, brect.max.y)],
                            Stroke::new(2.0 * scale, Color32::from_rgba_unmultiplied(255, 255, 255, 215)),
                        );
                    }

                    let txt = if len >= 2 {
                        format!("{lbl} · {len}")
                    } else {
                        lbl.to_string()
                    };
                    sp.text(
                        brect.center(),
                        egui::Align2::CENTER_CENTER,
                        txt,
                        font_micro(scale * if len >= 2 { 0.72 } else { 0.62 }),
                        Color32::WHITE,
                    );
                    si = start + len;
                }
            }
        });
    });

    ui.data_mut(|d| {
        d.insert_temp(layer_key, edit_vol);
        d.insert_temp(brush_key, brush);
    });
    changed
}

/// Horizontal Delay / Grain Delay time slider (`1/32..1/1/Free`) with adjacent **`HZ`** toggle button.
/// Shows crisp ticks and a clear highlighted readout badge while adjusting.
#[allow(clippy::too_many_arguments)]
pub fn ofv_delay_time_slider(
    ui: &mut egui::Ui,
    id: egui::Id,
    sync: &mut SyncDiv,
    hz_mode: &mut bool,
    rate_hz: &mut f32,
    width: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    scale: f32,
) -> bool {
    let mut changed = false;
    let h = 22.0 * scale;
    let btn_w = 32.0 * scale;
    let gap = 5.0 * scale;
    let sl_w = (width - btn_w - gap).max(90.0 * scale);

    ui.allocate_ui_with_layout(
        egui::vec2(width, h),
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = gap;
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(sl_w, h), Sense::click_and_drag());
            let active = resp.dragged() || resp.hovered();
            if active {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                set_hover_hint(
                    ui.ctx(),
                    if *hz_mode { "DELAY HZ" } else { "DELAY TIME" },
                    if *hz_mode {
                        tr_ctx(
                            ui.ctx(),
                            "Drag to sweep free delay repetition rate in Hz (0.5–20 Hz)",
                            "Arrastra para ajustar la velocidad libre en Hz (0.5–20 Hz)",
                        )
                    } else {
                        tr_ctx(
                            ui.ctx(),
                            "Drag to step rhythmic division (1/32, 1/16T, 1/16, 1/8T, 1/8, 1/4, 1/2, 1/1)",
                            "Arrastra para cambiar la figura rítmica (1/32..1/1)",
                        )
                    },
                );
            }

            let pad_x = 8.0 * scale;
            let track_x0 = rect.min.x + pad_x;
            let track_x1 = rect.max.x - pad_x;
            let track_w = (track_x1 - track_x0).max(12.0);
            let cy = rect.center().y;

            if resp.clicked() || resp.dragged() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    let u = ((pos.x - track_x0) / track_w).clamp(0.0, 1.0);
                    if *hz_mode {
                        let lo = 0.5_f32.ln();
                        let hi = 20.0_f32.ln();
                        let next = (lo + u * (hi - lo)).exp().clamp(0.5, 20.0);
                        if (next - *rate_hz).abs() > 0.01 {
                            *rate_hz = next;
                            changed = true;
                        }
                    } else {
                        let step = ((u * (SYNC_SLIDER_STEPS.len() - 1) as f32).round() as usize)
                            .min(SYNC_SLIDER_STEPS.len() - 1);
                        let next = SYNC_SLIDER_STEPS[step];
                        if next != *sync {
                            *sync = next;
                            changed = true;
                        }
                    }
                }
            }

            let u_cur = if *hz_mode {
                let lo = 0.5_f32.ln();
                let hi = 20.0_f32.ln();
                ((rate_hz.clamp(0.5, 20.0).ln() - lo) / (hi - lo)).clamp(0.0, 1.0)
            } else {
                sync_to_step(*sync) as f32 / (SYNC_SLIDER_STEPS.len() - 1) as f32
            };
            let anim_u = ui.ctx().animate_value_with_time(
                id.with("u"),
                u_cur,
                anim_time(ui.ctx(), 0.09),
            );
            let ht = ui.ctx().animate_bool_with_time(
                id.with("h"),
                active,
                anim_time(ui.ctx(), 0.12),
            );

            let p = ui.painter_at(rect);
            p.rect_filled(
                rect,
                2.5 * scale,
                lerp_color(palette.well_fill, palette.bg_elevated, ht * 0.7),
            );

            // Track line + notch ticks
            p.line_segment(
                [egui::pos2(track_x0, cy), egui::pos2(track_x1, cy)],
                Stroke::new(1.5 * scale, palette.border_strong),
            );
            if !*hz_mode {
                for i in 0..SYNC_SLIDER_STEPS.len() {
                    let tx = track_x0 + (i as f32 / (SYNC_SLIDER_STEPS.len() - 1) as f32) * track_w;
                    p.line_segment(
                        [
                            egui::pos2(tx, cy - 3.5 * scale),
                            egui::pos2(tx, cy + 3.5 * scale),
                        ],
                        Stroke::new(scale.max(0.8), palette.text_muted),
                    );
                }
            }

            let tx = track_x0 + anim_u * track_w;
            p.line_segment(
                [egui::pos2(track_x0, cy), egui::pos2(tx, cy)],
                Stroke::new(2.5 * scale, accent_color(accent, 240)),
            );

            let badge_txt = if *hz_mode {
                format!("{:.1}Hz", *rate_hz)
            } else {
                sync_label(*sync).to_string()
            };
            let badge_w = (36.0 * scale + ht * 6.0 * scale).min(track_w * 0.48);
            let bx = tx.clamp(track_x0 + badge_w * 0.5 - 2.0 * scale, track_x1 - badge_w * 0.5 + 2.0 * scale);
            let badge_rect = Rect::from_center_size(
                egui::pos2(bx, cy),
                egui::vec2(badge_w, (15.0 + ht * 2.0) * scale),
            );
            p.rect_filled(
                badge_rect,
                2.5 * scale,
                lerp_color(accent_color(accent, 225), accent_color(accent, 255), ht),
            );
            p.text(
                badge_rect.center(),
                egui::Align2::CENTER_CENTER,
                badge_txt,
                font_micro(scale),
                Color32::WHITE,
            );

            // Adjacent HZ toggle button
            let (brect, bresp) = ui.allocate_exact_size(egui::vec2(btn_w, h), Sense::click());
            if bresp.hovered() {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                set_hover_hint(
                    ui.ctx(),
                    "HZ MODE",
                    tr_ctx(
                        ui.ctx(),
                        "Switch delay slider between BPM note divisions and Hz rate",
                        "Alterna entre figuras rítmicas (BPM) y modo libre en Hz",
                    ),
                );
            }
            if bresp.clicked() {
                *hz_mode = !*hz_mode;
                changed = true;
            }
            let b_on = ui.ctx().animate_bool_with_time(
                id.with("hz_on"),
                *hz_mode,
                anim_time(ui.ctx(), 0.14),
            );
            let bp = ui.painter_at(brect);
            bp.rect_filled(
                brect,
                2.5 * scale,
                lerp_color(palette.well_fill, accent_color(accent, 240), b_on),
            );
            bp.text(
                brect.center(),
                egui::Align2::CENTER_CENTER,
                "HZ",
                font_micro(scale),
                lerp_color(palette.text_secondary, Color32::WHITE, b_on),
            );
        },
    );

    changed
}

/// Interactive 5-band parametric EQ editor attached to every FX card.
/// - Band 0 = Highpass (left edge)
/// - Bands 1..3 = Peaks
/// - Band 4 = Lowpass (right edge)
/// - Mouse wheel over any node adjusts its **Q** and sets `wheel_consumed = true`
///   so the horizontal FX rack does not scroll simultaneously.
/// Returns `(changed, wheel_consumed)`.
#[allow(clippy::too_many_arguments)]
pub fn ofv_fx_eq5_editor(
    ui: &mut egui::Ui,
    id: egui::Id,
    eq: &mut Eq5Params,
    sample_rate: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    width: f32,
    scale: f32,
) -> (bool, bool) {
    let mut changed = false;
    let mut wheel_consumed = false;
    let sr = sample_rate.max(8000.0);

    let drag_key = id.with("eq_drag_band");
    let mut drag_band: Option<usize> = ui.data(|d| d.get_temp::<usize>(drag_key));
    let mut active_info: Option<String> = None;

    ui.allocate_ui(egui::vec2(width, 62.0 * scale), |ui| {
        ui.set_width(width);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            // Header strip: EQ 5 · SCROLL=Q   [FLAT]
            ui.horizontal(|ui| {
                ui.set_height(15.0 * scale);
                ui.label(
                    egui::RichText::new(tr_ctx(ui.ctx(), "EQ 5 · WHEEL = Q", "EQ 5 · RUEDA = Q"))
                        .font(font_micro(scale * 0.92))
                        .color(palette.text_muted),
                );
                let is_flat = eq.is_flat();
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (frect, fresp) = ui.allocate_exact_size(
                        egui::vec2(34.0 * scale, 13.0 * scale),
                        Sense::click(),
                    );
                    if fresp.hovered() {
                        set_hover_hint(
                            ui.ctx(),
                            "EQ FLAT",
                            tr_ctx(
                                ui.ctx(),
                                "Reset all 5 EQ bands (HPF, 3 Peaks, LPF) to completely flat",
                                "Reinicia las 5 bandas de EQ (HPF, 3 Peaks, LPF) a plano",
                            ),
                        );
                    }
                    if fresp.clicked() && !is_flat {
                        *eq = Eq5Params::default();
                        changed = true;
                    }
                    let fp = ui.painter_at(frect);
                    fp.rect_filled(
                        frect,
                        2.0 * scale,
                        if is_flat {
                            palette.well_fill
                        } else {
                            accent_color(accent, 210)
                        },
                    );
                    fp.text(
                        frect.center(),
                        egui::Align2::CENTER_CENTER,
                        tr_ctx(ui.ctx(), "FLAT", "PLANO"),
                        font_micro(scale * 0.85),
                        if is_flat {
                            palette.text_muted
                        } else {
                            Color32::WHITE
                        },
                    );
                });
            });
            ui.add_space(2.0 * scale);

            // EQ graph canvas (44 * scale)
            let canvas_sz = egui::vec2(width, 44.0 * scale);
            let (rect, resp) = ui.allocate_exact_size(canvas_sz, Sense::click_and_drag());
            let inner = rect.shrink2(egui::vec2(6.0 * scale, 4.0 * scale));
            let mid_y = inner.center().y;
            let db_to_y = |db: f32| -> f32 {
                (mid_y - (db.clamp(-18.0, 18.0) / 18.0) * (inner.height() * 0.46))
                    .clamp(inner.min.y, inner.max.y)
            };
            let node_pos = |i: usize, params: &Eq5Params| -> egui::Pos2 {
                let b = params.bands[i];
                let x = inner.min.x + freq_to_norm(b.freq) * inner.width();
                let y = match i {
                    0 | 4 => mid_y,
                    _ => db_to_y(b.gain_db),
                };
                egui::pos2(x, y)
            };

            let pointer_pos = ui.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()));
            let hovered_band = pointer_pos
                .filter(|p| rect.contains(*p))
                .and_then(|p| {
                    let mut best: Option<(usize, f32)> = None;
                    for i in 0..EQ5_BAND_COUNT {
                        let d = node_pos(i, eq).distance(p);
                        if d < 14.0 * scale && best.map_or(true, |(_, bd)| d < bd) {
                            best = Some((i, d));
                        }
                    }
                    best.map(|(i, _)| i)
                });

            if resp.hovered() {
                set_hover_hint(
                    ui.ctx(),
                    "5-BAND EQ",
                    tr_ctx(
                        ui.ctx(),
                        "Drag nodes (HPF, 3 Peaks, LPF). Hover node + scroll wheel = Q. Double-click = reset.",
                        "Arrastra nodos (HPF, 3 Peaks, LPF). Rueda encima = Q. Doble clic = reset.",
                    ),
                );
            }

            if resp.drag_started() {
                drag_band = hovered_band;
                if let Some(b) = drag_band {
                    ui.data_mut(|d| d.insert_temp::<usize>(drag_key, b));
                }
            }
            if let Some(bi) = drag_band {
                if resp.dragged() {
                    if let Some(pos) = resp.interact_pointer_pos() {
                        let u = ((pos.x - inner.min.x) / inner.width().max(1.0)).clamp(0.0, 1.0);
                        let raw_f = norm_to_freq(u);
                        let b = &mut eq.bands[bi];
                        match bi {
                            0 => b.freq = raw_f.clamp(20.0, 4000.0),
                            4 => b.freq = raw_f.clamp(600.0, 20000.0),
                            _ => {
                                b.freq = raw_f.clamp(40.0, 16000.0);
                                let gn = ((mid_y - pos.y) / (inner.height() * 0.46)).clamp(-1.0, 1.0);
                                b.gain_db = (gn * 15.0).clamp(-15.0, 15.0);
                            }
                        }
                        changed = true;
                    }
                }
            }
            if resp.drag_stopped() {
                drag_band = None;
                ui.data_mut(|d| d.remove::<usize>(drag_key));
            }

            if resp.double_clicked() {
                if let Some(bi) = hovered_band {
                    eq.reset_band(bi);
                    changed = true;
                }
            }

            // Mouse wheel controls Q on hovered (or actively dragged) band
            if let Some(bi) = drag_band.or(hovered_band) {
                let wheel_y = ui.input(|i| i.smooth_scroll_delta.y);
                if wheel_y.abs() > 0.1 {
                    let b = &mut eq.bands[bi];
                    let (min_q, max_q) = if bi == 0 || bi == 4 {
                        (0.4, 6.0)
                    } else {
                        (0.35, 8.0)
                    };
                    let delta = wheel_y * 0.012;
                    let next_q = (b.q * (1.0 + delta)).clamp(min_q, max_q);
                    if (next_q - b.q).abs() > 0.005 {
                        b.q = next_q;
                        changed = true;
                    }
                    wheel_consumed = true;
                }
                let b = eq.bands[bi];
                active_info = Some(match bi {
                    0 => format!("HP {} Q{:.1}", fmt_freq(b.freq), b.q),
                    4 => format!("LP {} Q{:.1}", fmt_freq(b.freq), b.q),
                    _ => format!("P{} {} {:+.1}dB Q{:.1}", bi, fmt_freq(b.freq), b.gain_db, b.q),
                });
            }

            let painter = ui.painter_at(rect);
            painter.rect_filled(rect, 2.5 * scale, palette.well_fill);

            // 0 dB line
            painter.line_segment(
                [egui::pos2(inner.min.x, mid_y), egui::pos2(inner.max.x, mid_y)],
                Stroke::new(scale.max(0.7), palette.border),
            );

            // Response curve + Bayer 4x4 shaded area
            let is_flat = eq.is_flat();
            let segs = ((inner.width() / (2.0 * scale)).floor() as usize).clamp(16, 120);
            let mut pts = Vec::with_capacity(segs + 1);
            let cell = (2.0 * scale).round().max(2.0);
            let mut mesh = Mesh::default();
            let fill_col = accent_color(accent, if is_flat { 36 } else { 98 });

            for i in 0..=segs {
                let u = i as f32 / segs as f32;
                let freq = norm_to_freq(u);
                let db = if is_flat {
                    0.0
                } else {
                    eval_eq5_response_db(eq, freq, sr)
                };
                let px = inner.min.x + u * inner.width();
                let py = db_to_y(db);
                pts.push(egui::pos2(px, py));

                if !is_flat && (py - mid_y).abs() > 1.5 {
                    let (y0, y1) = if py < mid_y { (py, mid_y) } else { (mid_y, py) };
                    let rows = ((y1 - y0) / cell).floor() as usize;
                    for rr in 0..rows {
                        if 0.65 > BAYER_4X4[((rr & 3) << 2) + (i & 3)] {
                            push_solid_quad(
                                &mut mesh,
                                Rect::from_min_size(
                                    egui::pos2(px, y0 + rr as f32 * cell),
                                    egui::vec2(cell, cell),
                                ),
                                fill_col,
                            );
                        }
                    }
                }
            }
            if !mesh.indices.is_empty() {
                painter.add(egui::Shape::mesh(mesh));
            }
            painter.add(egui::Shape::line(
                pts,
                Stroke::new(
                    1.6 * scale,
                    if is_flat {
                        palette.text_muted
                    } else {
                        accent_color(accent, 255)
                    },
                ),
            ));

            // 5 draggable nodes
            for i in 0..EQ5_BAND_COUNT {
                let np = node_pos(i, eq);
                let active_b = eq.band_is_active(i);
                let is_hi = drag_band == Some(i) || hovered_band == Some(i);
                let hi_t = ui.ctx().animate_bool_with_time(
                    id.with(("eqn_h", i)),
                    is_hi,
                    anim_time(ui.ctx(), 0.12),
                );
                let r = (3.3 + hi_t * 1.3) * scale;
                if hi_t > 0.04 {
                    paint_square_radial_dither(
                        &painter,
                        np,
                        (7.0 + hi_t * 5.0) * scale,
                        accent_color(accent, (hi_t * 145.0) as u8),
                        scale,
                    );
                }
                let col = lerp_color(
                    if active_b {
                        accent_color(accent, 255)
                    } else {
                        palette.text_muted
                    },
                    palette.text_primary,
                    hi_t,
                );
                painter.circle_filled(np, r, col);
                painter.circle_stroke(np, r, Stroke::new(scale.max(0.8), palette.card_bg));
            }

            if let Some(txt) = active_info {
                let badge = Rect::from_min_size(
                    egui::pos2(inner.min.x + 2.0 * scale, inner.min.y + 1.0 * scale),
                    egui::vec2((txt.len() as f32 * 5.2 + 8.0) * scale, 13.0 * scale),
                );
                painter.rect_filled(badge, 2.0 * scale, palette.card_bg);
                painter.text(
                    badge.center(),
                    egui::Align2::CENTER_CENTER,
                    txt,
                    font_micro(scale * 0.85),
                    palette.text_primary,
                );
            }
        });
    });

    (changed, wheel_consumed)
}

/// 6. Resonator & Cascaded All-Pass Phase Disperser visual window.
#[allow(clippy::too_many_arguments)]
pub fn draw_resonator_visual(
    ui: &mut egui::Ui,
    p: &ResonatorParams,
    mix: f32,
    midi_active: bool,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "RESONATOR / DISPERSER",
            tr_ctx(
                ui.ctx(),
                "Harmonic chord peaks + cascaded all-pass group-delay curve",
                "Picos armónicos del acorde + curva de dispersión de fase",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let m = mix.clamp(0.0, 1.0);
    let cell = (2.0 * scale).round().max(2.0);
    let base_y = inner.max.y - 2.0 * scale;

    painter.line_segment(
        [egui::pos2(inner.min.x, base_y), egui::pos2(inner.max.x, base_y)],
        Stroke::new(scale.max(0.8), palette.border),
    );

    // Draw harmonic comb/modal resonance peaks
    if p.mode != ResonatorMode::DisperseOnly {
        let base_hz = 440.0 * 2.0_f32.powf((p.note - 69.0) / 12.0);
        let ratios: [f32; 4] = match p.chord {
            ResonatorChord::Unison => [1.0, 2.0, 0.5, 4.0],
            ResonatorChord::Fifth => [1.0, 1.498, 2.0, 2.997],
            ResonatorChord::Minor => [1.0, 1.189, 1.498, 2.0],
            ResonatorChord::Major => [1.0, 1.26, 1.498, 2.0],
            ResonatorChord::Sus4 => [1.0, 1.335, 1.498, 2.0],
            ResonatorChord::Min9 => [1.0, 1.189, 1.782, 2.245],
            ResonatorChord::Inharm => [1.0, 1.414, 2.275, 3.631],
        };
        let mut mesh = Mesh::default();
        for (i, ratio) in ratios.iter().enumerate() {
            let f = (base_hz * ratio).clamp(30.0, 16000.0);
            let u = freq_to_norm(f);
            let px = inner.min.x + u * inner.width();
            let h = (inner.height() * (0.28 + p.decay * 0.62) * (0.3 + m * 0.7)
                * (1.0 - i as f32 * 0.12))
                .max(4.0 * scale);
            let rows = (h / cell).floor() as usize;
            let col = accent_color(accent, (95.0 + m * 155.0) as u8);
            for r in 0..rows {
                let fy = r as f32 / rows.max(1) as f32;
                if fy * 0.85 + 0.18 > BAYER_4X4[((r & 3) << 2) + (i & 3)] {
                    push_solid_quad(
                        &mut mesh,
                        Rect::from_min_size(
                            egui::pos2(px - cell * 1.5, base_y - (r + 1) as f32 * cell),
                            egui::vec2(cell * 3.0, cell),
                        ),
                        col,
                    );
                }
            }
        }
        if !mesh.indices.is_empty() {
            painter.add(egui::Shape::mesh(mesh));
        }
    }

    // Draw cascaded all-pass group-delay chirp curve
    if p.mode != ResonatorMode::CombChord {
        let df_u = freq_to_norm(p.disp_freq);
        let sigma = (0.24 - p.disp_pinch * 0.18).max(0.035);
        let segs = 40usize;
        let mut pts = Vec::with_capacity(segs + 1);
        for i in 0..=segs {
            let u = i as f32 / segs as f32;
            let d = (u - df_u) / sigma;
            let gd = (-d * d).exp() * p.disp_amt * (0.25 + m * 0.75);
            pts.push(egui::pos2(
                inner.min.x + u * inner.width(),
                base_y - gd * inner.height() * 0.86,
            ));
        }
        painter.add(egui::Shape::line(
            pts,
            Stroke::new(1.8 * scale, palette.text_primary),
        ));
    }

    if midi_active {
        painter.text(
            egui::pos2(inner.max.x - 2.0 * scale, inner.min.y + 1.0 * scale),
            egui::Align2::RIGHT_TOP,
            "MIDI",
            font_micro(scale * 0.82),
            accent_color(accent, 255),
        );
    }
}

/// 7. Morph Filter live response curve & modulated cutoff crosshair.
#[allow(clippy::too_many_arguments)]
pub fn draw_morph_filter_visual(
    ui: &mut egui::Ui,
    p: &MorphFilterParams,
    mod_fc_norm: f32,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "MORPH",
            tr_ctx(
                ui.ctx(),
                "Live filter curve with envelope & LFO modulated cutoff tracker",
                "Curva de filtro en vivo con seguimiento de envolvente y LFO",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let m = mix.clamp(0.0, 1.0);
    let cu = mod_fc_norm.clamp(0.0, 1.0);
    let morph = p.morph.clamp(0.0, 1.0);
    let res = p.resonance.clamp(0.0, 0.95);
    let cell = (2.0 * scale).round().max(2.0);
    let cols = ((inner.width() / cell).floor() as usize).max(4);
    let mut mesh = Mesh::default();
    let mut pts = Vec::with_capacity(cols);
    let fill_col = accent_color(accent, (32.0 + m * 105.0) as u8);

    for i in 0..cols {
        let u = i as f32 / (cols - 1).max(1) as f32;
        let d = u - cu;
        let resp_v = match p.mode {
            MorphFilterType::LpBpHp => {
                let lp = 1.0 / (1.0 + (d * 10.0).max(0.0).powi(2));
                let bp = (-d * d * 42.0).exp();
                let hp = 1.0 / (1.0 + ((-d) * 10.0).max(0.0).powi(2));
                let base = if morph < 0.5 {
                    lp * (1.0 - morph * 2.0) + bp * (morph * 2.0)
                } else {
                    bp * (1.0 - (morph - 0.5) * 2.0) + hp * ((morph - 0.5) * 2.0)
                };
                (base + res * 0.48 * (-d * d * 120.0).exp()).clamp(0.0, 1.0)
            }
            MorphFilterType::LpNotchHp => {
                let notch = 1.0 - 0.78 * (-d * d * 60.0).exp();
                let lp = 1.0 / (1.0 + (d * 9.0).max(0.0).powi(2));
                let hp = 1.0 / (1.0 + ((-d) * 9.0).max(0.0).powi(2));
                (lp * (1.0 - morph) + hp * morph) * notch
            }
            MorphFilterType::VocalFormant => {
                let f1 = (0.34 + 0.14 * (morph * TAU).sin() - (0.5 - cu) * 0.25).clamp(0.1, 0.9);
                let f2 = (0.56 + 0.16 * (morph * 4.5).cos() - (0.5 - cu) * 0.25).clamp(0.1, 0.9);
                let f3 = (0.76 - 0.08 * morph).clamp(0.1, 0.9);
                let p1 = (-(u - f1) * (u - f1) * 90.0).exp();
                let p2 = (-(u - f2) * (u - f2) * 110.0).exp() * 0.85;
                let p3 = (-(u - f3) * (u - f3) * 130.0).exp() * 0.6;
                (0.12 + (p1 + p2 + p3) * (0.45 + res * 0.55)).clamp(0.0, 1.0)
            }
            MorphFilterType::CombNotch => {
                let n = 4.0 + cu * 12.0;
                (0.5 + 0.45 * ((u - cu) * n * TAU).cos() * (0.35 + res * 0.65)).clamp(0.0, 1.0)
            }
            MorphFilterType::DualPeak => {
                let sep = 0.08 + morph * 0.28;
                let p1 = (-(u - (cu - sep * 0.5)).powi(2) * (55.0 + res * 70.0)).exp();
                let p2 = (-(u - (cu + sep * 0.5)).powi(2) * (55.0 + res * 70.0)).exp();
                (0.10 + (p1 + p2) * 0.88).clamp(0.0, 1.0)
            }
        };
        let px = inner.min.x + i as f32 * cell;
        let py = inner.max.y - resp_v * inner.height() * 0.88 - 2.0 * scale;
        pts.push(egui::pos2(px, py));
        let rows = ((inner.max.y - py) / cell).floor() as usize;
        for rr in 0..rows {
            if 0.62 > BAYER_4X4[((rr & 3) << 2) + (i & 3)] {
                push_solid_quad(
                    &mut mesh,
                    Rect::from_min_size(egui::pos2(px, py + rr as f32 * cell), egui::vec2(cell, cell)),
                    fill_col,
                );
            }
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(1.8 * scale, accent_color(accent, (120.0 + m * 135.0) as u8)),
    ));

    let cx = inner.min.x + cu * inner.width();
    painter.line_segment(
        [egui::pos2(cx, inner.min.y), egui::pos2(cx, inner.max.y)],
        Stroke::new(scale.max(0.9), palette.text_muted),
    );
    paint_square_radial_dither(
        &painter,
        egui::pos2(cx, inner.center().y),
        7.0 * scale,
        accent_color(accent, (m * 140.0) as u8),
        scale,
    );
}

/// 8. Interactive dynamic `8..40` band Vocoder visual with 3 morphing mode geometries:
///    - `Spectral`:   bottom-anchored Bayer 4x4 columns + paintable 40-point gain curve
///    - `Whisper`:    center-mirrored airy columns + drifting Bayer mist flecks
///    - `Self-Robot`: quantized LED/bit-matrix blocks + animated robotic carrier pulse
///    Right column: clickable universal `SC/MD` (`ext_carrier`), `FRZ`, and `RST` pills.
/// Returns `true` when `band_gains`, `ext_carrier`, `freeze`, or `RST` changes.
#[allow(clippy::too_many_arguments)]
pub fn draw_vocoder_visual(
    ui: &mut egui::Ui,
    id: egui::Id,
    p: &mut VocoderParams,
    telemetry: &UiTelemetry,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) -> bool {
    let mut changed = false;
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let m = mix.clamp(0.0, 1.0);
    let midi_voices = telemetry.midi_active_voices.load(Ordering::Relaxed);
    let sc_active = telemetry.sidechain_active.load(Ordering::Relaxed);
    let time = if is_reduce_motion(ui.ctx()) {
        0.0
    } else {
        ui.input(|i| i.time as f32)
    };

    // Smoothly animate exact live band count (8..=40) and mode transition weights
    let anim_bands = ui
        .ctx()
        .animate_value_with_time(
            id.with("voc_nb"),
            p.bands.clamp(8.0, 40.0),
            anim_time(ui.ctx(), 0.22),
        )
        .clamp(8.0, 40.0);
    let vis_count = (anim_bands.ceil() as usize).clamp(8, 40);
    let n_active = (p.bands.round() as usize).clamp(8, 40);

    let t_spec = ui.ctx().animate_bool_with_time(
        id.with("voc_ms"),
        p.carrier == VocoderCarrier::Spectral,
        anim_time(ui.ctx(), 0.24),
    );
    let t_whsp = ui.ctx().animate_bool_with_time(
        id.with("voc_mw"),
        p.carrier == VocoderCarrier::Whisper,
        anim_time(ui.ctx(), 0.24),
    );
    let t_robo = ui.ctx().animate_bool_with_time(
        id.with("voc_mr"),
        p.carrier == VocoderCarrier::SelfRobot,
        anim_time(ui.ctx(), 0.24),
    );
    let t_ext = ui
        .ctx()
        .animate_bool_with_time(id.with("voc_ext"), p.ext_carrier, anim_time(ui.ctx(), 0.18));

    let right_col_w = 50.0 * scale;
    let plot_rect = Rect::from_min_max(
        inner.min,
        egui::pos2(
            (inner.max.x - right_col_w - 4.0 * scale).max(inner.min.x + 60.0 * scale),
            inner.max.y,
        ),
    );
    let plot_resp = ui.interact(plot_rect, id.with("voc_plot"), Sense::click_and_drag());
    if plot_resp.hovered() || plot_resp.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::Crosshair);
        set_hover_hint(
            ui.ctx(),
            "SPECTRAL BANDS",
            tr_ctx(
                ui.ctx(),
                "Live 8–40 band visualizer. Drag across bars to sculpt band gain & color (0%–200%)",
                "Visor vivo de 8–40 bandas. Arrastra sobre las barras para moldear ganancia y color (0%–200%)",
            ),
        );
    }
    if plot_resp.clicked() || plot_resp.dragged() {
        if let Some(pos) = plot_resp.interact_pointer_pos() {
            let ux = ((pos.x - plot_rect.min.x) / plot_rect.width().max(1.0)).clamp(0.0, 0.9999);
            let uy = (1.0 - (pos.y - plot_rect.min.y) / plot_rect.height().max(1.0)).clamp(0.0, 1.0);
            let new_g = (uy * 2.0).clamp(0.0, 2.0);
            // Paint the full underlying span corresponding to the hovered visible band
            let bi = ((ux * n_active as f32) as usize).min(n_active - 1);
            let g0 = if n_active > 1 { (bi * 39) / n_active } else { 0 };
            let g1 = if n_active > 1 {
                (((bi + 1) * 39) / n_active).max(g0)
            } else {
                39
            };
            for g in &mut p.band_gains[g0..=g1.min(39)] {
                if (*g - new_g).abs() > 0.005 {
                    *g = new_g;
                    changed = true;
                }
            }
        }
    }

    // Unity 1.0 gain reference line
    let mid_y = plot_rect.center().y;
    painter.line_segment(
        [egui::pos2(plot_rect.min.x, mid_y), egui::pos2(plot_rect.max.x, mid_y)],
        Stroke::new(scale.max(0.7), palette.border),
    );

    let bw = plot_rect.width() / anim_bands;
    let cell = (2.0 * scale).round().max(2.0);
    let mut mesh = Mesh::default();
    let mut curve_pts = Vec::with_capacity(vis_count);
    let mut robo_pts = Vec::with_capacity(vis_count);

    for i in 0..vis_count {
        let entry = (anim_bands - i as f32).clamp(0.0, 1.0);
        if entry <= 0.02 {
            continue;
        }
        let lvl_raw = telemetry.load_vocoder_band(i);
        let lvl = ui.ctx().animate_value_with_time(
            id.with(("vb_lv", i)),
            lvl_raw,
            anim_time(ui.ctx(), 0.065),
        );
        let g_idx = if n_active > 1 {
            (i.min(n_active - 1) * 39) / (n_active - 1)
        } else {
            0
        };
        let gain_norm = (p.band_gains[g_idx].clamp(0.0, 2.0) * 0.5).clamp(0.0, 1.0);
        let h_base = ((0.06 + lvl * 0.90) * plot_rect.height() * (0.35 + m * 0.65) * entry).max(cell);
        let bx = plot_rect.min.x + i as f32 * bw;
        let bar_w = (bw - (if vis_count > 26 { 1.0 } else { 2.0 }) * scale).max(cell);

        // Smooth vertical anchor morph: Spectral (bottom), Whisper (center), Robot (bottom quantized)
        let spec_y0 = plot_rect.max.y - h_base;
        let whsp_y0 = mid_y - h_base * 0.5;
        let whsp_h = h_base;
        let y0 = spec_y0 * (1.0 - t_whsp) + whsp_y0 * t_whsp;
        let h = h_base * (1.0 - t_whsp) + whsp_h * t_whsp;

        let alpha_base = (88.0 + lvl * 145.0 * (0.32 + m * 0.68)) * entry;
        let col = if p.freeze {
            lerp_color(accent_color(accent, alpha_base.min(255.0) as u8), Color32::WHITE, 0.35)
        } else if t_robo > 0.5 {
            lerp_color(accent_color(accent, alpha_base.min(255.0) as u8), palette.text_primary, 0.18 * lvl)
        } else {
            accent_color(accent, alpha_base.min(255.0) as u8)
        };

        let cols_b = (bar_w / cell).floor().max(1.0) as usize;
        let rows = (h / cell).floor().max(1.0) as usize;
        for r in 0..rows {
            // Self-Robot mode slices bars into discrete stepped LED/bit-matrix blocks
            if t_robo > 0.25 && ((r + 1) % 3 == 0) && t_robo > 0.55 {
                continue;
            }
            let py = y0 + r as f32 * cell;
            for c in 0..cols_b {
                let dither_prob = 0.48 + lvl * 0.48 - t_whsp * 0.22;
                if dither_prob > BAYER_4X4[((r & 3) << 2) + (c & 3)] {
                    push_solid_quad(
                        &mut mesh,
                        Rect::from_min_size(egui::pos2(bx + c as f32 * cell, py), egui::vec2(cell, cell)),
                        col,
                    );
                }
            }
        }

        // Whisper mode: drifting Bayer mist flecks above & below active bands
        if t_whsp > 0.08 && lvl > 0.08 {
            let tick = (time * 6.0).floor() as usize;
            let hy = (bayer_hash(i * 17, tick) - 0.5) * plot_rect.height() * 0.85;
            let fy = (mid_y + hy).clamp(plot_rect.min.y, plot_rect.max.y - cell);
            push_solid_quad(
                &mut mesh,
                Rect::from_min_size(egui::pos2(bx + bar_w * 0.35, fy), egui::vec2(cell, cell)),
                accent_color(accent, (t_whsp * lvl * 185.0 * entry).min(255.0) as u8),
            );
        }

        let cx = bx + bar_w * 0.5;
        let gy = plot_rect.max.y - gain_norm * (plot_rect.height() - 4.0 * scale) - 2.0 * scale;
        curve_pts.push(egui::pos2(cx, gy));
        let step_y = (plot_rect.max.y - h_base).clamp(plot_rect.min.y, plot_rect.max.y);
        robo_pts.push(egui::pos2(cx, step_y));

        // Crisp band cap dot/bar showing gain multiplier
        if t_spec > 0.1 || vis_count <= 28 {
            let cap_col = if (p.band_gains[g_idx] - 1.0).abs() > 0.04 {
                accent_color(accent, (255.0 * entry) as u8)
            } else {
                Color32::from_rgba_unmultiplied(
                    palette.text_primary.r(),
                    palette.text_primary.g(),
                    palette.text_primary.b(),
                    (220.0 * entry) as u8,
                )
            };
            painter.rect_filled(
                Rect::from_min_size(egui::pos2(bx, gy - 1.1 * scale), egui::vec2(bar_w, 2.2 * scale)),
                0.5 * scale,
                cap_col,
            );
        }
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }

    // Paintable band-gain curve line smoothly fading with Spectral mode
    if curve_pts.len() >= 2 {
        painter.add(egui::Shape::line(
            curve_pts,
            Stroke::new(
                (1.1 + t_spec * 0.5) * scale,
                Color32::from_rgba_unmultiplied(
                    palette.text_primary.r(),
                    palette.text_primary.g(),
                    palette.text_primary.b(),
                    (110.0 + t_spec * 120.0) as u8,
                ),
            ),
        ));
    }

    // Self-Robot mode: crisp pulsing robotic carrier envelope trace across tops
    if t_robo > 0.08 && robo_pts.len() >= 2 {
        painter.add(egui::Shape::line(
            robo_pts,
            Stroke::new(1.4 * scale, accent_color(accent, (t_robo * 220.0) as u8)),
        ));
    }

    // Universal External Carrier ribbon when SC/MD toggle is enabled
    if t_ext > 0.04 {
        let live_ext = sc_active || midi_voices > 0;
        let segs = 28usize;
        let mut epts = Vec::with_capacity(segs + 1);
        let amp_e = if live_ext { 3.5 * scale } else { 1.2 * scale };
        for s_i in 0..=segs {
            let u = s_i as f32 / segs as f32;
            let px = plot_rect.min.x + u * plot_rect.width();
            let wy = plot_rect.max.y - 4.0 * scale + (u * 18.0 - time * 9.0).sin() * amp_e;
            epts.push(egui::pos2(px, wy));
        }
        painter.add(egui::Shape::line(
            epts,
            Stroke::new(
                1.5 * scale,
                accent_color(accent, ((if live_ext { 245.0 } else { 105.0 }) * t_ext) as u8),
            ),
        ));
    }

    // Subtle live band-count readout in top-left corner of plot
    painter.text(
        egui::pos2(plot_rect.min.x + 2.0 * scale, plot_rect.min.y + 1.0 * scale),
        egui::Align2::LEFT_TOP,
        format!("{n_active}B"),
        font_micro(scale * 0.74),
        palette.text_muted,
    );

    // Right-side 3 clickable pills: universal MIDI toggle, FRZ, RST
    let badge_x = inner.max.x - right_col_w;
    let bh = ((inner.height() - 4.0 * scale) / 3.0).clamp(13.0 * scale, 16.0 * scale);
    let gap = ((inner.height() - bh * 3.0) * 0.5).max(1.0 * scale);

    let (ext_lbl, ext_lit) = if p.ext_carrier {
        if midi_voices > 0 {
            (format!("MIDI {midi_voices}"), true)
        } else {
            ("MIDI".to_string(), true)
        }
    } else {
        ("MIDI".to_string(), false)
    };
    let ext_rect = Rect::from_min_size(egui::pos2(badge_x, inner.min.y), egui::vec2(right_col_w, bh));
    let ext_resp = ui.interact(ext_rect, id.with("voc_ext_btn"), Sense::click());
    if ext_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        set_hover_hint(
            ui.ctx(),
            "MIDI",
            tr_ctx(
                ui.ctx(),
                "Enable polyphonic MIDI carrier (or Aux 1 fallback) in ANY Vocoder mode",
                "Activa el portador MIDI polifónico (o Aux 1) en CUALQUIER modo del Vocoder",
            ),
        );
    }
    let ext_h = ui.ctx().animate_bool_with_time(
        id.with("voc_ext_h"),
        ext_resp.hovered(),
        anim_time(ui.ctx(), 0.12),
    );
    let ext_bg = if ext_lit {
        let on_a = if sc_active || midi_voices > 0 { 240 } else { 170 };
        lerp_color(accent_color(accent, on_a), accent_color(accent, 255), ext_h)
    } else {
        lerp_color(palette.card_bg, palette.bg_elevated, ext_h)
    };
    painter.rect_filled(ext_rect, 2.0 * scale, ext_bg);
    painter.text(
        ext_rect.center(),
        egui::Align2::CENTER_CENTER,
        ext_lbl,
        font_micro(scale * 0.78),
        if ext_lit { Color32::WHITE } else { lerp_color(palette.text_secondary, palette.text_primary, ext_h) },
    );
    if ext_resp.clicked() {
        p.ext_carrier = !p.ext_carrier;
        changed = true;
    }

    let frz_rect = Rect::from_min_size(
        egui::pos2(badge_x, inner.min.y + bh + gap),
        egui::vec2(right_col_w, bh),
    );
    let frz_resp = ui.interact(frz_rect, id.with("voc_frz"), Sense::click());
    if frz_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        set_hover_hint(
            ui.ctx(),
            tr_ctx(ui.ctx(), "FREEZE", "CONGELAR"),
            tr_ctx(
                ui.ctx(),
                "Freeze current spectral band envelopes indefinitely",
                "Congela indefinidamente las envolventes de banda espectral",
            ),
        );
    }
    let frz_h = ui.ctx().animate_bool_with_time(id.with("voc_frz_h"), frz_resp.hovered(), anim_time(ui.ctx(), 0.12));
    let frz_on = ui.ctx().animate_bool_with_time(id.with("voc_frz_on"), p.freeze, anim_time(ui.ctx(), 0.14));
    painter.rect_filled(
        frz_rect,
        2.0 * scale,
        lerp_color(lerp_color(palette.card_bg, palette.bg_elevated, frz_h), accent_color(accent, 238), frz_on),
    );
    painter.text(
        frz_rect.center(),
        egui::Align2::CENTER_CENTER,
        "FRZ",
        font_micro(scale * 0.80),
        lerp_color(palette.text_secondary, Color32::WHITE, frz_on),
    );
    if frz_resp.clicked() {
        p.freeze = !p.freeze;
        changed = true;
    }

    let rst_rect = Rect::from_min_size(
        egui::pos2(badge_x, inner.min.y + (bh + gap) * 2.0),
        egui::vec2(right_col_w, bh),
    );
    let rst_resp = ui.interact(rst_rect, id.with("voc_rst"), Sense::click());
    if rst_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        set_hover_hint(
            ui.ctx(),
            tr_ctx(ui.ctx(), "RESET BANDS", "REINICIAR BANDAS"),
            tr_ctx(
                ui.ctx(),
                "Reset all band gain multipliers back to unity (100%)",
                "Reinicia todas las ganancias de banda al 100%",
            ),
        );
    }
    let rst_h = ui.ctx().animate_bool_with_time(id.with("voc_rst_h"), rst_resp.hovered(), anim_time(ui.ctx(), 0.12));
    painter.rect_filled(
        rst_rect,
        2.0 * scale,
        lerp_color(palette.card_bg, palette.bg_elevated, rst_h),
    );
    painter.text(
        rst_rect.center(),
        egui::Align2::CENTER_CENTER,
        "RST",
        font_micro(scale * 0.80),
        lerp_color(palette.text_secondary, palette.text_primary, rst_h),
    );
    if rst_resp.clicked() {
        p.band_gains = [1.0; 40];
        changed = true;
    }

    changed
}

/// 9. Interactive 3-Band LR4 Dynamics visualizer with draggable LOW / MID / HIGH
/// upward/downward threshold handles and vertical band-gain drag.
/// Returns `(any_changed, gain_changed)`.
#[allow(clippy::too_many_arguments)]
pub fn draw_dynamics_visual(
    ui: &mut egui::Ui,
    id: egui::Id,
    p: &mut DynamicsParams,
    telemetry: &UiTelemetry,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) -> (bool, bool) {
    let mut changed = false;
    let mut gain_changed = false;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "DYNAMICS BANDS",
            tr_ctx(
                ui.ctx(),
                "Drag left/right edges for Up/Down thresholds · Drag center up/down for band dB · Dbl-click resets",
                "Arrastra bordes izq/der para umbrales Subida/Bajada · Centro arriba/abajo para dB · Doble clic reinicia",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);
    let inner = rect.shrink2(egui::vec2(7.0 * scale, 4.0 * scale));
    let m = mix.clamp(0.0, 1.0);
    let labels = ["LOW", "MID", "HIGH"];
    let def_dn = default_dyn_dn_thresh();
    let def_up = default_dyn_up_thresh();
    let def_g = [2.0_f32, 1.5, 2.5];
    let row_h = (inner.height() - 4.0 * scale) / 3.0;
    let cell = (2.0 * scale).round().max(2.0);
    let label_w = 34.0 * scale;
    let gain_w = 38.0 * scale;
    let meter_x0 = inner.min.x + label_w;
    let meter_w = (inner.max.x - meter_x0 - gain_w - 4.0 * scale).max(48.0 * scale);
    let mut mesh = Mesh::default();

    // Drag target state: 0 = up_thresh, 1 = dn_thresh, 2 = gain
    let drag_key = id.with("dyn_drag_mode");

    for b in 0..3 {
        let ry = inner.min.y + b as f32 * (row_h + 2.0 * scale);
        let track_rect = Rect::from_min_size(
            egui::pos2(meter_x0, ry + 1.5 * scale),
            egui::vec2(meter_w, (row_h - 3.0 * scale).max(8.0 * scale)),
        );
        let bresp = ui.interact(
            track_rect.expand2(egui::vec2(3.0 * scale, 1.0 * scale)),
            id.with(("dyn_band", b)),
            Sense::click_and_drag(),
        );
        let up_u = ((p.band_up_thresh[b].clamp(-60.0, -3.0) + 60.0) / 60.0).clamp(0.0, 1.0);
        let dn_u = ((p.band_dn_thresh[b].clamp(-48.0, 0.0) + 60.0) / 60.0).clamp(0.0, 1.0);
        let up_x = track_rect.min.x + up_u * meter_w;
        let dn_x = track_rect.min.x + dn_u * meter_w;

        if bresp.double_clicked() {
            p.band_up_thresh[b] = def_up[b];
            p.band_dn_thresh[b] = def_dn[b];
            match b {
                0 => p.low_gain = def_g[0],
                1 => p.mid_gain = def_g[1],
                _ => p.high_gain = def_g[2],
            }
            changed = true;
            gain_changed = true;
        }
        if bresp.drag_started() {
            if let Some(pos) = bresp.interact_pointer_pos() {
                let d_up = (pos.x - up_x).abs();
                let d_dn = (pos.x - dn_x).abs();
                let mode = if d_up <= 10.0 * scale && d_up <= d_dn {
                    0u8
                } else if d_dn <= 10.0 * scale {
                    1u8
                } else {
                    2u8
                };
                ui.data_mut(|d| d.insert_temp(drag_key.with(b), mode));
            }
        }
        if bresp.dragged() {
            let mode: u8 = ui.data(|d| d.get_temp(drag_key.with(b)).unwrap_or(2));
            let fine = ui.input(|i| i.modifiers.shift);
            if mode == 0 || mode == 1 {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                if let Some(pos) = bresp.interact_pointer_pos() {
                    let db = (((pos.x - track_rect.min.x) / meter_w).clamp(0.0, 1.0) * 60.0) - 60.0;
                    if mode == 0 {
                        p.band_up_thresh[b] = db.clamp(-60.0, (p.band_dn_thresh[b] - 3.0).max(-60.0));
                    } else {
                        p.band_dn_thresh[b] = db.clamp((p.band_up_thresh[b] + 3.0).min(0.0), 0.0);
                    }
                    changed = true;
                }
            } else {
                ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
                let dy = bresp.drag_delta().y;
                if dy.abs() > 0.0 {
                    let sens = if fine { 0.05 } else { 0.16 };
                    let g = match b {
                        0 => &mut p.low_gain,
                        1 => &mut p.mid_gain,
                        _ => &mut p.high_gain,
                    };
                    *g = (*g - dy * sens).clamp(-12.0, 12.0);
                    changed = true;
                    gain_changed = true;
                }
            }
        } else if bresp.hovered() {
            if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                if (pos.x - up_x).abs() <= 8.0 * scale || (pos.x - dn_x).abs() <= 8.0 * scale {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
                } else {
                    ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
                }
            }
            set_hover_hint(
                ui.ctx(),
                &format!("{} BAND", labels[b]),
                &format!(
                    "Up {:+.0}dB · Dn {:+.0}dB · Gain {:+.1}dB",
                    p.band_up_thresh[b],
                    p.band_dn_thresh[b],
                    match b {
                        0 => p.low_gain,
                        1 => p.mid_gain,
                        _ => p.high_gain,
                    }
                ),
            );
        }

        let in_raw = telemetry.load_dyn_band_in(b);
        let in_lvl = ui.ctx().animate_value_with_time(
            id.with(("dyn_in_a", b)),
            in_raw,
            anim_time(ui.ctx(), 0.06),
        );
        let gr_raw = telemetry.load_dyn_band_gr(b);
        let gr = ui.ctx().animate_value_with_time(
            id.with(("dyn_gr_a", b)),
            gr_raw,
            anim_time(ui.ctx(), 0.08),
        );

        painter.text(
            egui::pos2(inner.min.x, ry + row_h * 0.5),
            egui::Align2::LEFT_CENTER,
            labels[b],
            font_micro(scale * 0.78),
            palette.text_secondary,
        );
        painter.rect_filled(track_rect, 1.5 * scale, palette.card_bg);

        // Live Bayer-dithered signal level fill across -60..0 dBFS
        let in_w = (in_lvl * meter_w).clamp(0.0, meter_w);
        if in_w > 1.0 {
            let cols_i = (in_w / cell).floor() as usize;
            let rows_i = ((track_rect.height() - 2.0 * scale).max(4.0) / cell).floor() as usize;
            let sig_col = Color32::from_rgba_unmultiplied(
                palette.text_muted.r(),
                palette.text_muted.g(),
                palette.text_muted.b(),
                (70.0 + m * 50.0) as u8,
            );
            for rr in 0..rows_i {
                for cc in 0..cols_i {
                    if 0.62 > BAYER_4X4[((rr & 3) << 2) + (cc & 3)] {
                        push_solid_quad(
                            &mut mesh,
                            Rect::from_min_size(
                                egui::pos2(track_rect.min.x + cc as f32 * cell, track_rect.min.y + scale + rr as f32 * cell),
                                egui::vec2(cell, cell),
                            ),
                            sig_col,
                        );
                    }
                }
            }
        }

        // Active threshold bracket fill + GR/Lift bar
        let win_rect = Rect::from_min_max(
            egui::pos2(up_x, track_rect.min.y + scale),
            egui::pos2(dn_x.max(up_x + 2.0), track_rect.max.y - scale),
        );
        let win_col = if gr >= 0.02 {
            Color32::from_rgba_unmultiplied(108, 224, 168, (35.0 + gr.abs() * 140.0 * (0.35 + m * 0.65)) as u8)
        } else if gr <= -0.02 {
            accent_color(accent, (35.0 + gr.abs() * 155.0 * (0.35 + m * 0.65)) as u8)
        } else {
            accent_color(accent, (26.0 + m * 36.0) as u8)
        };
        painter.rect_filled(win_rect, 1.0 * scale, win_col);

        // Live GR/Lift edge strip attached to the active threshold side
        if gr.abs() > 0.02 {
            let gw = (gr.abs() * meter_w * 0.28 * (0.4 + m * 0.6)).max(1.5 * scale);
            let gx0 = if gr >= 0.0 {
                up_x
            } else {
                (dn_x - gw).max(track_rect.min.x)
            };
            let gcol = if gr >= 0.0 {
                Color32::from_rgba_unmultiplied(108, 224, 168, 225)
            } else {
                accent_color(accent, 235)
            };
            painter.rect_filled(
                Rect::from_min_size(
                    egui::pos2(gx0, track_rect.min.y + 1.5 * scale),
                    egui::vec2(gw.min(track_rect.max.x - gx0), (track_rect.height() - 3.0 * scale).max(4.0)),
                ),
                0.5 * scale,
                gcol,
            );
        }

        // Draggable Up & Down vertical threshold handles
        painter.rect_filled(
            Rect::from_center_size(
                egui::pos2(up_x, track_rect.center().y),
                egui::vec2(3.0 * scale, track_rect.height()),
            ),
            scale,
            Color32::from_rgba_unmultiplied(108, 224, 168, 240),
        );
        painter.rect_filled(
            Rect::from_center_size(
                egui::pos2(dn_x, track_rect.center().y),
                egui::vec2(3.0 * scale, track_rect.height()),
            ),
            scale,
            accent_color(accent, 248),
        );

        let bg_db = match b {
            0 => p.low_gain,
            1 => p.mid_gain,
            _ => p.high_gain,
        };
        painter.text(
            egui::pos2(inner.max.x, ry + row_h * 0.5),
            egui::Align2::RIGHT_CENTER,
            format!("{:+.1}", bg_db),
            font_micro(scale * 0.74),
            if bg_db.abs() > 0.05 {
                accent_color(accent, 245)
            } else {
                palette.text_muted
            },
        );
    }
    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
    (changed, gain_changed)
}

/// 10. Unified Voice / Freq visual: formant curve + Hilbert ring + clickable LINK pill + MIDI badge.
/// Returns `true` when the user toggles the LINK pill.
#[allow(clippy::too_many_arguments)]
pub fn draw_pitch_freq_visual(
    ui: &mut egui::Ui,
    id: egui::Id,
    p: &mut PitchFreqParams,
    midi_active: bool,
    mix: f32,
    accent: [f32; 3],
    palette: &ThemePalette,
    size: egui::Vec2,
    scale: f32,
) -> bool {
    let mut changed = false;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    if resp.hovered() {
        set_hover_hint(
            ui.ctx(),
            "SHIFTER",
            tr_ctx(
                ui.ctx(),
                "Formant shift curve & Hilbert SSB / Ring Mod phase orbit",
                "Curva de formantes y órbita de fase Hilbert SSB / Ring Mod",
            ),
        );
    }
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 3.0 * scale, palette.well_fill);
    let inner = rect.shrink2(egui::vec2(6.0 * scale, 5.0 * scale));
    let m = mix.clamp(0.0, 1.0);
    let time = if is_reduce_motion(ui.ctx()) {
        0.0
    } else {
        ui.input(|i| i.time as f32)
    };

    // Left: vocal formant response curve shifted by formant_st (or pitch_st when linked)
    let fmt_val = if p.link { p.pitch_st } else { p.formant_st };
    let shift_u = (fmt_val / 24.0).clamp(-0.4, 0.4);
    let plot_w = inner.width() - 56.0 * scale;
    let segs = 32usize;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let u = i as f32 / segs as f32;
        let su = (u - shift_u * 0.5).clamp(0.0, 1.0);
        let hump = (-(su - 0.30).powi(2) * 32.0).exp() * 0.85
            + (-(su - 0.62).powi(2) * 44.0).exp() * 0.65;
        let px = inner.min.x + u * plot_w;
        let py = inner.max.y - (0.14 + hump * 0.72) * inner.height();
        pts.push(egui::pos2(px, py));
    }
    painter.add(egui::Shape::line(
        pts,
        Stroke::new(1.8 * scale, accent_color(accent, (120.0 + m * 135.0) as u8)),
    ));

    // Rotating Hilbert/Ring phase dot
    let orbit_c = egui::pos2(inner.min.x + plot_w * 0.5, inner.center().y);
    let speed = if matches!(p.mode, PitchFreqMode::FreqShift | PitchFreqMode::RingMod | PitchFreqMode::Hybrid) {
        (p.freq_hz / 60.0).clamp(-6.0, 6.0)
    } else {
        p.pitch_st * 0.12
    };
    let ang = time * speed * 2.0;
    let dot = egui::pos2(
        orbit_c.x + ang.cos() * 14.0 * scale,
        orbit_c.y + ang.sin() * 11.0 * scale,
    );
    paint_square_radial_dither(
        &painter,
        dot,
        (6.0 + p.ring_amt * 6.0 + p.drive * 4.0) * scale,
        accent_color(accent, (65.0 + m * 135.0) as u8),
        scale,
    );
    painter.circle_filled(dot, 2.5 * scale, palette.text_primary);

    // Right: clickable LINK button + MIDI indicator
    let bx = inner.max.x - 46.0 * scale;
    let link_rect = Rect::from_min_size(
        egui::pos2(bx, inner.min.y + 2.0 * scale),
        egui::vec2(44.0 * scale, 16.0 * scale),
    );
    let link_resp = ui.interact(link_rect, id.with("pf_link"), Sense::click());
    if link_resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        set_hover_hint(
            ui.ctx(),
            "LINK",
            tr_ctx(
                ui.ctx(),
                "Link vocal formant shift directly to pitch shift",
                "Vincula el formante directamente al cambio de tono",
            ),
        );
    }
    let link_h = ui.ctx().animate_bool_with_time(id.with("pf_lh"), link_resp.hovered(), anim_time(ui.ctx(), 0.12));
    let link_on = ui.ctx().animate_bool_with_time(id.with("pf_lon"), p.link, anim_time(ui.ctx(), 0.14));
    painter.rect_filled(
        link_rect,
        2.0 * scale,
        lerp_color(lerp_color(palette.card_bg, palette.bg_elevated, link_h), accent_color(accent, 238), link_on),
    );
    painter.text(
        link_rect.center(),
        egui::Align2::CENTER_CENTER,
        "LINK",
        font_micro(scale * 0.82),
        lerp_color(palette.text_secondary, Color32::WHITE, link_on),
    );
    if link_resp.clicked() {
        p.link = !p.link;
        changed = true;
    }

    let midi_rect = Rect::from_min_size(
        egui::pos2(bx, inner.max.y - 18.0 * scale),
        egui::vec2(44.0 * scale, 16.0 * scale),
    );
    painter.rect_filled(
        midi_rect,
        2.0 * scale,
        if midi_active {
            accent_color(accent, 220)
        } else {
            palette.card_bg
        },
    );
    painter.text(
        midi_rect.center(),
        egui::Align2::CENTER_CENTER,
        if midi_active { "MIDI" } else { "INT" },
        font_micro(scale * 0.80),
        if midi_active {
            Color32::WHITE
        } else {
            palette.text_muted
        },
    );

    changed
}
