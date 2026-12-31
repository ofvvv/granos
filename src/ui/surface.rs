//! 100% square-pixel 4x4 Bayer ordered-dither engine (v10).
//! - Seamless 9-slice panel/pill feathering with unfeathered Mesh solid cores (zero AA crack).
//! - Batched Mesh primitives for high-res split knob interior halftone + outer glow,
//!   radial blooms, horizontal dissolves, and cached 2x2 repeating checkerboards.

use crate::ui::theme::accent_color;
use nih_plug_egui::egui::{
    self, Color32, ColorImage, Mesh, Pos2, Rect, TextureFilter, TextureHandle, TextureOptions,
    TextureWrapMode,
};

const FEATHER_CELLS: usize = 8;
const PILL_FEATHER_CELLS: usize = 4;

const BAYER_4X4: [f32; 16] = [
    0.5 / 16.0, 8.5 / 16.0, 2.5 / 16.0, 10.5 / 16.0,
    12.5 / 16.0, 4.5 / 16.0, 14.5 / 16.0, 6.5 / 16.0,
    3.5 / 16.0, 11.5 / 16.0, 1.5 / 16.0, 9.5 / 16.0,
    15.5 / 16.0, 7.5 / 16.0, 13.5 / 16.0, 5.5 / 16.0,
];

#[inline]
fn smoothstep(t: f32) -> f32 {
    let c = t.clamp(0.0, 1.0);
    c * c * (3.0 - 2.0 * c)
}

#[inline]
fn bayer_px(x: usize, y: usize, coverage: f32) -> Color32 {
    let thr = BAYER_4X4[((y & 3) << 2) + (x & 3)];
    if coverage > thr {
        Color32::WHITE
    } else {
        Color32::TRANSPARENT
    }
}

#[inline]
fn bayer_world(gx: i32, gy: i32) -> f32 {
    let x = gx.rem_euclid(4) as usize;
    let y = gy.rem_euclid(4) as usize;
    BAYER_4X4[(y << 2) + x]
}

/// Push an unfeathered solid colored quad onto a `Mesh::default()` (zero AA seam shrink).
#[inline]
pub fn push_solid_quad(mesh: &mut Mesh, rect: Rect, color: Color32) {
    let base = mesh.vertices.len() as u32;
    let uv = egui::epaint::WHITE_UV;
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_top(),
        uv,
        color,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_top(),
        uv,
        color,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_bottom(),
        uv,
        color,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_bottom(),
        uv,
        color,
    });
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// High-resolution world-grid-aligned 1:1 square-pixel Bayer 4x4 knob effect (batched into 1 Mesh):
/// - Zone A (strictly INSIDE `inner_r`): crisp fine halftone overlay pulling toward the cursor.
/// - Clean gap around the knob arc track so the dial ring stays razor sharp.
/// - Zone B (strictly OUTSIDE `outer_start`): distinct soft radial dithered outer glow.
pub fn paint_proximity_knob_dither(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    pointer_pos: Option<Pos2>,
    dragging: bool,
    accent: [f32; 3],
    scale: f32,
) {
    let prox_reach = 76.0 * scale;
    let prox = if dragging {
        1.0
    } else if let Some(ptr) = pointer_pos {
        let d = center.distance(ptr);
        if d >= prox_reach {
            return;
        }
        smoothstep(1.0 - d / prox_reach)
    } else {
        return;
    };

    if prox < 0.02 {
        return;
    }

    // Balanced crisp dither cells: slightly larger than 1px so the halftone reads cleanly.
    let cell = (1.5 * scale).round().max(2.0);
    let inner_r = (radius - 2.3 * scale).max(2.0);
    let inner_r_sq = inner_r * inner_r;
    let outer_start = radius + 1.8 * scale;
    let outer_start_sq = outer_start * outer_start;
    let outer_reach = outer_start + (10.5 + 3.5 * prox) * scale;
    let outer_reach_sq = outer_reach * outer_reach;
    let outer_span = (outer_reach - outer_start).max(1.0);
    let cursor_reach = 42.0 * scale;

    let gx0 = ((center.x - outer_reach) / cell).floor() as i32;
    let gx1 = ((center.x + outer_reach) / cell).ceil() as i32;
    let gy0 = ((center.y - outer_reach) / cell).floor() as i32;
    let gy1 = ((center.y + outer_reach) / cell).ceil() as i32;

    let mut mesh = Mesh::default();
    let sz = egui::vec2(cell, cell);

    for gy in gy0..=gy1 {
        let py = (gy as f32 + 0.5) * cell;
        let dy_k = py - center.y;
        let dy_k_sq = dy_k * dy_k;
        for gx in gx0..=gx1 {
            let px = (gx as f32 + 0.5) * cell;
            let dx_k = px - center.x;
            let dist_sq = dx_k * dx_k + dy_k_sq;
            if dist_sq > outer_reach_sq {
                continue;
            }

            if dist_sq <= inner_r_sq {
                // Zone A: High-res interior halftone only
                let dist = dist_sq.sqrt();
                let rn = dist / inner_r;
                let cursor_boost = if let Some(ptr) = pointer_pos {
                    let dc = (Pos2::new(px, py).distance(ptr) / cursor_reach).clamp(0.0, 1.0);
                    0.48 + 0.52 * smoothstep(1.0 - dc)
                } else {
                    1.0
                };
                let cov = prox * (0.28 + 0.62 * rn) * cursor_boost;
                if cov > bayer_world(gx, gy) {
                    let alpha = (prox * (90.0 + rn * 105.0)).min(195.0) as u8;
                    push_solid_quad(
                        &mut mesh,
                        Rect::from_min_size(Pos2::new(gx as f32 * cell, gy as f32 * cell), sz),
                        accent_color(accent, alpha),
                    );
                }
            } else if dist_sq >= outer_start_sq {
                // Zone B: Subtle, refined atmospheric outer dithered glow
                let dist = dist_sq.sqrt();
                let t = (dist - outer_start) / outer_span;
                let falloff = (1.0 - t) * (1.0 - t);
                let cov = prox * falloff * 0.62;
                if cov > bayer_world(gx, gy) {
                    let alpha = (prox * falloff * 76.0).clamp(10.0, 76.0) as u8;
                    push_solid_quad(
                        &mut mesh,
                        Rect::from_min_size(Pos2::new(gx as f32 * cell, gy as f32 * cell), sz),
                        accent_color(accent, alpha),
                    );
                }
            }
        }
    }

    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// Batched world-grid-aligned 1:1 square-pixel radial Bayer 4x4 glow bloom.
pub fn paint_square_radial_dither(
    painter: &egui::Painter,
    center: Pos2,
    radius: f32,
    color: Color32,
    scale: f32,
) {
    if radius < 1.5 || color.a() == 0 {
        return;
    }
    let cell = (2.0 * scale).round().max(1.5);
    let gx0 = ((center.x - radius) / cell).floor() as i32;
    let gx1 = ((center.x + radius) / cell).ceil() as i32;
    let gy0 = ((center.y - radius) / cell).floor() as i32;
    let gy1 = ((center.y + radius) / cell).ceil() as i32;
    let base_a = color.a() as f32;
    let sz = egui::vec2(cell, cell);
    let mut mesh = Mesh::default();

    for gy in gy0..=gy1 {
        let py = (gy as f32 + 0.5) * cell;
        let dy = py - center.y;
        for gx in gx0..=gx1 {
            let px = (gx as f32 + 0.5) * cell;
            let dx = px - center.x;
            let d = (dx * dx + dy * dy).sqrt() / radius;
            if d >= 1.0 {
                continue;
            }
            let cov = smoothstep(1.0 - d) * 0.90;
            if cov > bayer_world(gx, gy) {
                let a = (base_a * (0.45 + 0.55 * (1.0 - d))).clamp(0.0, 255.0) as u8;
                push_solid_quad(
                    &mut mesh,
                    Rect::from_min_size(Pos2::new(gx as f32 * cell, gy as f32 * cell), sz),
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a),
                );
            }
        }
    }

    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// Batched world-grid-aligned 1:1 square-pixel horizontal Bayer 4x4 dissolve
/// (solid on the left -> transparent on the right).
pub fn paint_square_h_dither_fade(
    painter: &egui::Painter,
    rect: Rect,
    color: Color32,
    scale: f32,
) {
    if rect.width() < 2.0 || rect.height() < 2.0 || color.a() == 0 {
        return;
    }
    let cell = (1.5 * scale).round().max(1.0);
    let gx0 = (rect.min.x / cell).floor() as i32;
    let gx1 = (rect.max.x / cell).ceil() as i32;
    let gy0 = (rect.min.y / cell).floor() as i32;
    let gy1 = (rect.max.y / cell).ceil() as i32;
    let inv_w = 1.0 / rect.width().max(1.0);
    let base_a = color.a() as f32;
    let mut mesh = Mesh::default();

    for gy in gy0..=gy1 {
        let y0 = (gy as f32 * cell).max(rect.min.y);
        let y1 = ((gy + 1) as f32 * cell).min(rect.max.y);
        if y1 <= y0 {
            continue;
        }
        for gx in gx0..=gx1 {
            let x0 = (gx as f32 * cell).max(rect.min.x);
            let x1 = ((gx + 1) as f32 * cell).min(rect.max.x);
            if x1 <= x0 {
                continue;
            }
            let cx = 0.5 * (x0 + x1);
            let u = ((cx - rect.min.x) * inv_w).clamp(0.0, 1.0);
            let cov = smoothstep(1.0 - u) * 0.94;
            if cov > bayer_world(gx, gy) {
                let a = (base_a * (0.4 + 0.6 * (1.0 - u))).clamp(0.0, 255.0) as u8;
                push_solid_quad(
                    &mut mesh,
                    Rect::from_min_max(Pos2::new(x0, y0), Pos2::new(x1, y1)),
                    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a),
                );
            }
        }
    }

    if !mesh.indices.is_empty() {
        painter.add(egui::Shape::mesh(mesh));
    }
}

pub struct DitherSurfacePainter {
    edge_tb: Option<TextureHandle>,
    edge_lr: Option<TextureHandle>,
    corner: Option<TextureHandle>,
    pill_tb: Option<TextureHandle>,
    pill_lr: Option<TextureHandle>,
    pill_corner: Option<TextureHandle>,
    checker_tex: Option<TextureHandle>,
}

impl Default for DitherSurfacePainter {
    fn default() -> Self {
        Self::new()
    }
}

impl DitherSurfacePainter {
    pub fn new() -> Self {
        Self {
            edge_tb: None,
            edge_lr: None,
            corner: None,
            pill_tb: None,
            pill_lr: None,
            pill_corner: None,
            checker_tex: None,
        }
    }

    /// Force texture recreation after editor close/reopen so textures always bind
    /// to the active `egui::Context` and GL context.
    pub fn invalidate_texture(&mut self) {
        self.edge_tb = None;
        self.edge_lr = None;
        self.corner = None;
        self.pill_tb = None;
        self.pill_lr = None;
        self.pill_corner = None;
        self.checker_tex = None;
    }

    fn build_feather_set(
        ctx: &egui::Context,
        prefix: &str,
        feather_cells: usize,
        opts_repeat: TextureOptions,
        opts_clamp: TextureOptions,
    ) -> (TextureHandle, TextureHandle, TextureHandle) {
        let mut tb_pixels = vec![Color32::TRANSPARENT; 4 * feather_cells];
        for y in 0..feather_cells {
            let cov = smoothstep((y as f32 + 0.5) / feather_cells as f32);
            for x in 0..4 {
                tb_pixels[y * 4 + x] = bayer_px(x, y, cov);
            }
        }
        let tb = ctx.load_texture(
            format!("{prefix}_tb"),
            ColorImage {
                size: [4, feather_cells],
                pixels: tb_pixels,
            },
            opts_repeat,
        );

        let mut lr_pixels = vec![Color32::TRANSPARENT; feather_cells * 4];
        for y in 0..4 {
            for x in 0..feather_cells {
                let cov = smoothstep((x as f32 + 0.5) / feather_cells as f32);
                lr_pixels[y * feather_cells + x] = bayer_px(x, y, cov);
            }
        }
        let lr = ctx.load_texture(
            format!("{prefix}_lr"),
            ColorImage {
                size: [feather_cells, 4],
                pixels: lr_pixels,
            },
            opts_repeat,
        );

        let mut c_pixels = vec![Color32::TRANSPARENT; feather_cells * feather_cells];
        let max_d = (feather_cells as f32 - 0.5).max(1.0);
        for y in 0..feather_cells {
            for x in 0..feather_cells {
                let dx = max_d - x as f32;
                let dy = max_d - y as f32;
                let d = (dx * dx + dy * dy).sqrt();
                let cov = smoothstep(1.0 - (d / max_d));
                c_pixels[y * feather_cells + x] = bayer_px(x, y, cov);
            }
        }
        let corner = ctx.load_texture(
            format!("{prefix}_corner"),
            ColorImage {
                size: [feather_cells, feather_cells],
                pixels: c_pixels,
            },
            opts_clamp,
        );

        (tb, lr, corner)
    }

    fn ensure_textures(&mut self, ctx: &egui::Context) {
        if self.edge_tb.is_some()
            && self.edge_lr.is_some()
            && self.corner.is_some()
            && self.pill_tb.is_some()
            && self.pill_lr.is_some()
            && self.pill_corner.is_some()
            && self.checker_tex.is_some()
        {
            return;
        }

        let opts_repeat = TextureOptions {
            magnification: TextureFilter::Nearest,
            minification: TextureFilter::Nearest,
            wrap_mode: TextureWrapMode::Repeat,
            ..Default::default()
        };
        let opts_clamp = TextureOptions {
            magnification: TextureFilter::Nearest,
            minification: TextureFilter::Nearest,
            wrap_mode: TextureWrapMode::ClampToEdge,
            ..Default::default()
        };

        if self.edge_tb.is_none() || self.edge_lr.is_none() || self.corner.is_none() {
            let (tb, lr, cn) = Self::build_feather_set(
                ctx,
                "ofv_dither_edge",
                FEATHER_CELLS,
                opts_repeat,
                opts_clamp,
            );
            self.edge_tb = Some(tb);
            self.edge_lr = Some(lr);
            self.corner = Some(cn);
        }

        if self.pill_tb.is_none() || self.pill_lr.is_none() || self.pill_corner.is_none() {
            let (tb, lr, cn) = Self::build_feather_set(
                ctx,
                "ofv_dither_pill",
                PILL_FEATHER_CELLS,
                opts_repeat,
                opts_clamp,
            );
            self.pill_tb = Some(tb);
            self.pill_lr = Some(lr);
            self.pill_corner = Some(cn);
        }

        if self.checker_tex.is_none() {
            self.checker_tex = Some(ctx.load_texture(
                "ofv_dither_checker_2x2",
                ColorImage {
                    size: [2, 2],
                    pixels: vec![
                        Color32::WHITE,
                        Color32::TRANSPARENT,
                        Color32::TRANSPARENT,
                        Color32::WHITE,
                    ],
                },
                opts_repeat,
            ));
        }
    }

    /// Paint a crisp 1:1 square checkerboard across `rect` in ONE textured quad.
    pub fn paint_square_checkerboard(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        color: Color32,
        cell_px: f32,
    ) {
        if rect.width() < 2.0 || rect.height() < 2.0 || color.a() == 0 {
            return;
        }
        self.ensure_textures(ctx);
        let Some(tex) = &self.checker_tex else {
            return;
        };
        let cell = cell_px.round().max(1.0);
        let tile_span = 2.0 * cell;
        let rep_x = (rect.width() / tile_span).max(0.5);
        let rep_y = (rect.height() / tile_span).max(0.5);
        let mut m = Mesh::with_texture(tex.id());
        add_quad(&mut m, rect, 0.0, 0.0, rep_x, rep_y, color);
        painter.add(egui::Shape::mesh(m));
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_nine_slice(
        painter: &egui::Painter,
        rect: Rect,
        fill_color: Color32,
        feather: f32,
        eff_cell: f32,
        tb: &TextureHandle,
        lr: &TextureHandle,
        cn: &TextureHandle,
    ) {
        // Snap rect & feather to exact integer pixels to eliminate any hairline gap
        // between the unfeathered Mesh solid core and the Bayer edge textures.
        let snapped = Rect::from_min_max(
            Pos2::new(rect.min.x.round(), rect.min.y.round()),
            Pos2::new(rect.max.x.round(), rect.max.y.round()),
        );
        let f = feather.round().max(1.0);
        let core = Rect::from_min_max(
            Pos2::new(snapped.min.x + f, snapped.min.y + f),
            Pos2::new(snapped.max.x - f, snapped.max.y - f),
        );

        // Plain unfeathered Mesh quad (ZERO egui AA shrink seam!)
        if core.width() > 0.0 && core.height() > 0.0 {
            let mut cm_core = Mesh::default();
            push_solid_quad(&mut cm_core, core, fill_color);
            painter.add(egui::Shape::mesh(cm_core));
        }

        // Strict 1:1 square texels on every edge
        let tile_span = (4.0 * eff_cell).max(1.0);
        let rep_x = (core.width() / tile_span).max(0.01);
        let rep_y = (core.height() / tile_span).max(0.01);

        if core.width() > 0.0 {
            let mut m = Mesh::with_texture(tb.id());
            add_quad(
                &mut m,
                Rect::from_min_max(
                    Pos2::new(core.min.x, snapped.min.y),
                    Pos2::new(core.max.x, core.min.y),
                ),
                0.0,
                0.0,
                rep_x,
                1.0,
                fill_color,
            );
            add_quad(
                &mut m,
                Rect::from_min_max(
                    Pos2::new(core.min.x, core.max.y),
                    Pos2::new(core.max.x, snapped.max.y),
                ),
                0.0,
                1.0,
                rep_x,
                0.0,
                fill_color,
            );
            painter.add(egui::Shape::mesh(m));
        }

        if core.height() > 0.0 {
            let mut m = Mesh::with_texture(lr.id());
            add_quad(
                &mut m,
                Rect::from_min_max(
                    Pos2::new(snapped.min.x, core.min.y),
                    Pos2::new(core.min.x, core.max.y),
                ),
                0.0,
                0.0,
                1.0,
                rep_y,
                fill_color,
            );
            add_quad(
                &mut m,
                Rect::from_min_max(
                    Pos2::new(core.max.x, core.min.y),
                    Pos2::new(snapped.max.x, core.max.y),
                ),
                1.0,
                0.0,
                0.0,
                rep_y,
                fill_color,
            );
            painter.add(egui::Shape::mesh(m));
        }

        let mut cm = Mesh::with_texture(cn.id());
        add_quad(
            &mut cm,
            Rect::from_min_max(snapped.min, core.min),
            0.0,
            0.0,
            1.0,
            1.0,
            fill_color,
        );
        add_quad(
            &mut cm,
            Rect::from_min_max(
                Pos2::new(core.max.x, snapped.min.y),
                Pos2::new(snapped.max.x, core.min.y),
            ),
            1.0,
            0.0,
            0.0,
            1.0,
            fill_color,
        );
        add_quad(
            &mut cm,
            Rect::from_min_max(
                Pos2::new(snapped.min.x, core.max.y),
                Pos2::new(core.min.x, snapped.max.y),
            ),
            0.0,
            1.0,
            1.0,
            0.0,
            fill_color,
        );
        add_quad(
            &mut cm,
            Rect::from_min_max(core.max, snapped.max),
            1.0,
            1.0,
            0.0,
            0.0,
            fill_color,
        );
        painter.add(egui::Shape::mesh(cm));
    }

    /// Paint a translucent panel whose edges dissolve outward using exact 1:1 square-pixel
    /// 4x4 Bayer ordered dithering (8-cell feather band) with zero inner seam.
    pub fn paint_surface(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        fill_color: Color32,
        cell_px: f32,
    ) {
        if rect.width() < 4.0 || rect.height() < 4.0 || fill_color.a() == 0 {
            return;
        }
        self.ensure_textures(ctx);

        let raw_cell = cell_px.round().max(1.0);
        let feather = (FEATHER_CELLS as f32 * raw_cell)
            .min(rect.width() * 0.25)
            .min(rect.height() * 0.25);
        let eff_cell = (feather / FEATHER_CELLS as f32).max(1.0);

        let (Some(tb), Some(lr), Some(cn)) = (&self.edge_tb, &self.edge_lr, &self.corner) else {
            return;
        };
        Self::paint_nine_slice(painter, rect, fill_color, feather, eff_cell, tb, lr, cn);
    }

    /// Paint a compact borderless pill button with exact 1:1 square-pixel 4x4 Bayer
    /// edge feathering (4-cell band) and zero inner seam.
    pub fn paint_pill_surface(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        fill_color: Color32,
        cell_px: f32,
    ) {
        if rect.width() < 4.0 || rect.height() < 4.0 || fill_color.a() == 0 {
            return;
        }
        self.ensure_textures(ctx);

        let raw_cell = cell_px.round().max(1.0);
        let feather = (PILL_FEATHER_CELLS as f32 * raw_cell)
            .min(rect.width() * 0.20)
            .min(rect.height() * 0.30);
        let eff_cell = (feather / PILL_FEATHER_CELLS as f32).max(1.0);

        let (Some(tb), Some(lr), Some(cn)) = (&self.pill_tb, &self.pill_lr, &self.pill_corner)
        else {
            return;
        };
        Self::paint_nine_slice(painter, rect, fill_color, feather, eff_cell, tb, lr, cn);
    }
}

#[inline]
fn add_quad(
    mesh: &mut Mesh,
    rect: Rect,
    u0: f32,
    v0: f32,
    u1: f32,
    v1: f32,
    color: Color32,
) {
    let base = mesh.vertices.len() as u32;
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_top(),
        uv: Pos2::new(u0, v0),
        color,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_top(),
        uv: Pos2::new(u1, v0),
        color,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.right_bottom(),
        uv: Pos2::new(u1, v1),
        color,
    });
    mesh.vertices.push(egui::epaint::Vertex {
        pos: rect.left_bottom(),
        uv: Pos2::new(u0, v1),
        color,
    });
    mesh.indices
        .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}
