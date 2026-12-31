use crate::ui::theme::ThemePalette;
use nih_plug_egui::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions};
use std::f32::consts::TAU;

// High-res crisp 4:3 Bayer pixel grid (38% fewer pixels to evaluate/upload for silky 60 FPS host UI).
const BG_W: usize = 440;
const BG_H: usize = 330;
const LUT_SIZE: usize = 1024;
const LUT_MASK: usize = LUT_SIZE - 1;
const RAD_TO_LUT: f32 = LUT_SIZE as f32 / TAU;

const BAYER_NORM: [f32; 16] = [
    0.5 / 16.0, 8.5 / 16.0, 2.5 / 16.0, 10.5 / 16.0,
    12.5 / 16.0, 4.5 / 16.0, 14.5 / 16.0, 6.5 / 16.0,
    3.5 / 16.0, 11.5 / 16.0, 1.5 / 16.0, 9.5 / 16.0,
    15.5 / 16.0, 7.5 / 16.0, 13.5 / 16.0, 5.5 / 16.0,
];

#[derive(Clone, Copy)]
struct ProceduralGenome {
    layer_a: u8,
    layer_b: u8,
    blend_ab: f32,
    freq_a: f32,
    freq_b: f32,
    cos_a: f32,
    sin_a: f32,
    symmetry: f32,
    cx1: f32,
    cy1: f32,
    cx2: f32,
    cy2: f32,
    warp: f32,
    speed_dir: f32,
}

impl ProceduralGenome {
    fn from_seed(mut s: u32) -> Self {
        let mut rand = || -> f32 {
            s = s.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            s as f32 / u32::MAX as f32
        };
        let layer_a = (rand() * 8.0) as u8 & 7;
        let mut layer_b = (rand() * 8.0) as u8 & 7;
        if layer_b == layer_a {
            layer_b = (layer_a + 1 + (rand() * 6.0) as u8) & 7;
        }
        let angle = rand() * TAU;
        Self {
            layer_a,
            layer_b,
            blend_ab: 0.30 + rand() * 0.40,
            freq_a: 3.4 + rand() * 5.2,
            freq_b: 2.8 + rand() * 4.8,
            cos_a: angle.cos(),
            sin_a: angle.sin(),
            symmetry: 3.0 + (rand() * 5.0).floor(),
            cx1: 0.20 + rand() * 0.60,
            cy1: 0.20 + rand() * 0.60,
            cx2: 0.20 + rand() * 0.60,
            cy2: 0.20 + rand() * 0.60,
            warp: 0.65 + rand() * 1.35,
            speed_dir: if rand() > 0.5 { 1.0 } else { -1.0 },
        }
    }
}

#[derive(Clone, Copy)]
struct WaterRipple {
    x: f32,
    y: f32,
    born_at: f64,
    life_s: f64,
    max_radius: f32,
    shape: u8,
    cos_r: f32,
    sin_r: f32,
    stretch: f32,
    freq: f32,
    power: f32,
}

#[inline]
fn lerp_rgb(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    let t = t.clamp(0.0, 1.0);
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}

#[inline]
fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0).max(0.0001)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// High-resolution (520×392) borderless zone-colored procedural audio-reactive Bayer 4x4 background.
/// Painted directly on `CentralPanel`'s painter before all floating controls so it always stays
/// strictly behind the UI and recovers cleanly after editor close/reopen via `invalidate_texture()`.
pub struct DitherBackground {
    sin_lut: [f32; LUT_SIZE],
    texture: Option<TextureHandle>,
    pixels: Vec<Color32>,
    target_genome: ProceduralGenome,
    prev_genome: ProceduralGenome,
    morph_blend: f32,
    last_seed: u32,
    phase: f32,
    last_time: f64,
    smooth_bass: f32,
    smooth_mid: f32,
    smooth_treble: f32,
    prev_bass: f32,
    last_auto_ripple: f64,
    ripples: Vec<WaterRipple>,
    rng_state: u32,
    last_static_key: (u32, bool, [u8; 3], bool),
}

impl Default for DitherBackground {
    fn default() -> Self {
        Self::new()
    }
}

impl DitherBackground {
    pub fn new() -> Self {
        let mut sin_lut = [0.0_f32; LUT_SIZE];
        for (i, v) in sin_lut.iter_mut().enumerate() {
            *v = (i as f32 / LUT_SIZE as f32 * TAU).sin();
        }
        let g = ProceduralGenome::from_seed(133_742);
        Self {
            sin_lut,
            texture: None,
            pixels: vec![Color32::BLACK; BG_W * BG_H],
            target_genome: g,
            prev_genome: g,
            morph_blend: 1.0,
            last_seed: 133_742,
            phase: 0.0,
            last_time: -1.0,
            smooth_bass: 0.0,
            smooth_mid: 0.0,
            smooth_treble: 0.0,
            prev_bass: 0.0,
            last_auto_ripple: -10.0,
            ripples: Vec::with_capacity(10),
            rng_state: 0x1F2E_3D4C,
            last_static_key: (0, false, [0, 0, 0], false),
        }
    }

    /// Force texture recreation on the next frame (fixes blank/black texture after close/reopen).
    pub fn invalidate_texture(&mut self) {
        self.texture = None;
        self.last_time = -1.0;
    }

    #[inline]
    fn fast_sin(&self, rad: f32) -> f32 {
        self.sin_lut[(rad * RAD_TO_LUT) as i32 as usize & LUT_MASK]
    }

    #[inline]
    fn fast_cos(&self, rad: f32) -> f32 {
        self.sin_lut[((rad * RAD_TO_LUT) as i32 + 256) as usize & LUT_MASK]
    }

    fn rand_f32(&mut self) -> f32 {
        self.rng_state = self
            .rng_state
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        self.rng_state as f32 / u32::MAX as f32
    }

    pub fn morph_to_seed(&mut self, seed: u32) {
        if seed == self.last_seed {
            return;
        }
        self.last_seed = seed;
        self.prev_genome = self.target_genome;
        self.target_genome = ProceduralGenome::from_seed(seed);
        self.morph_blend = 0.0;
    }

    pub fn spawn_ripple(&mut self, nx: f32, ny: f32, now: f64, power_scale: f32) {
        let angle = self.rand_f32() * TAU;
        let shape = (self.rand_f32() * 5.0) as u8;
        let life_s = 1.4 + self.rand_f32() as f64 * 0.9;
        let max_radius = 0.34 + self.rand_f32() * 0.42;
        let stretch = if shape == 1 {
            0.62 + self.rand_f32() * 0.25
        } else {
            1.0
        };
        let freq = 32.0 + self.rand_f32() * 22.0;
        let power = (0.58 + self.rand_f32() * 0.26) * power_scale;
        if self.ripples.len() >= 10 {
            self.ripples.remove(0);
        }
        self.ripples.push(WaterRipple {
            x: nx.clamp(0.0, 1.0),
            y: ny.clamp(0.0, 1.0),
            born_at: now,
            life_s,
            max_radius,
            shape,
            cos_r: angle.cos(),
            sin_r: angle.sin(),
            stretch,
            freq,
            power,
        });
    }

    #[inline]
    fn eval_layer(
        &self,
        ty: u8,
        g: &ProceduralGenome,
        nx: f32,
        ny: f32,
        phase: f32,
        bass: f32,
        mid: f32,
    ) -> f32 {
        let dx = nx - g.cx1;
        let dy = ny - g.cy1;
        let rx = dx * g.cos_a - dy * g.sin_a;
        let ry = dx * g.sin_a + dy * g.cos_a;
        let morph = 1.0 + bass * 1.1;
        let drift = phase * g.speed_dir + mid * 1.45;

        match ty {
            0 => {
                let r = (dx * dx + dy * dy).sqrt();
                self.fast_sin(r * g.freq_a * 3.1 * morph - drift * 1.7)
            }
            1 => {
                let r = (dx * dx + dy * dy).sqrt();
                let theta = dy.atan2(dx);
                self.fast_sin(theta * g.symmetry + r * g.freq_a * 2.5 * morph - drift * 1.5)
            }
            2 => self.fast_sin(
                rx * g.freq_a * 2.4 + self.fast_sin(ry * g.freq_b * 2.1 + drift) * g.warp * morph,
            ),
            3 => {
                self.fast_sin(rx * g.freq_a * 2.2 + drift)
                    * self.fast_cos(ry * g.freq_b * 2.2 - drift * 0.8)
                    * morph
            }
            4 => {
                (self.fast_sin(nx * g.freq_a * 2.1 + drift)
                    + self.fast_sin(ny * g.freq_b * 2.1 - drift * 0.7)
                    + self.fast_sin((nx - ny) * g.freq_a * 1.5 * morph + drift * 0.5))
                    * 0.36
            }
            5 => {
                let r = (dx * dx + dy * dy).sqrt();
                let theta = dy.atan2(dx);
                self.fast_cos(theta * g.symmetry + self.fast_sin(r * g.freq_b * 2.4 - drift) * morph)
                    * (1.0 - r * 0.65)
            }
            6 => {
                let r1 = (dx * dx + dy * dy).sqrt();
                let d2x = nx - g.cx2;
                let d2y = ny - g.cy2;
                let r2 = (d2x * d2x + d2y * d2y).sqrt();
                (self.fast_sin(r1 * g.freq_a * 3.2 * morph - drift * 1.5)
                    + self.fast_sin(r2 * g.freq_b * 3.2 - drift * 1.2))
                    * 0.55
            }
            _ => {
                self.fast_sin(
                    (rx + self.fast_sin(ry * g.freq_b * 2.0 + drift) * 0.34 * morph) * g.freq_a * 2.4,
                ) * self.fast_cos(
                    (ry + self.fast_cos(rx * g.freq_a * 2.0 - drift) * 0.34 * morph) * g.freq_b * 2.2,
                )
            }
        }
    }

    #[inline]
    fn eval_genome(
        &self,
        g: &ProceduralGenome,
        nx: f32,
        ny: f32,
        phase: f32,
        bass: f32,
        mid: f32,
    ) -> f32 {
        let a = self.eval_layer(g.layer_a, g, nx, ny, phase, bass, mid);
        let b = self.eval_layer(g.layer_b, g, nx, ny, phase * 0.82, bass, mid);
        a * (1.0 - g.blend_ab) + b * g.blend_ab
    }

    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rect: Rect,
        palette: &ThemePalette,
        engine_accent: [f32; 3],
        post_accent: [f32; 3],
        cloud_accent: [f32; 3],
        quantic_accent: [f32; 3],
        is_recording: bool,
        is_modal_open: bool,
        reduce_motion: bool,
        bass: f32,
        mid: f32,
        treble: f32,
    ) {
        let now = ctx.input(|i| i.time);

        if reduce_motion {
            self.ripples.clear();
            self.morph_blend = 1.0;
            let static_key = (
                self.last_seed,
                palette.is_dark,
                [
                    engine_accent[0].round() as u8,
                    engine_accent[1].round() as u8,
                    engine_accent[2].round() as u8,
                ],
                is_recording,
            );
            let should_update = self.texture.is_none() || static_key != self.last_static_key;
            if !should_update {
                if let Some(tex) = &self.texture {
                    painter.image(
                        tex.id(),
                        rect,
                        Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
                return;
            }
            self.last_static_key = static_key;
            self.smooth_bass = 0.0;
            self.smooth_mid = 0.0;
            self.smooth_treble = 0.0;
        } else {
            self.last_static_key = (0, false, [0, 0, 0], false);
        }

        // Reliable interactive water ripple on click anywhere
        let clicked_pos = if reduce_motion {
            None
        } else {
            ctx.input(|i| {
                if i.pointer.any_pressed() {
                    i.pointer.latest_pos()
                } else {
                    None
                }
            })
        };
        if let Some(pos) = clicked_pos {
            if rect.contains(pos) {
                let nx = (pos.x - rect.min.x) / rect.width().max(1.0);
                let ny = (pos.y - rect.min.y) / rect.height().max(1.0);
                self.spawn_ripple(nx, ny, now, 1.0);
            }
        }

        // Automatic procedural audio-reactive ripple on bass transients!
        let bass_clamped = if reduce_motion { 0.0 } else { bass.clamp(0.0, 1.0) };
        if !reduce_motion
            && (bass_clamped - self.prev_bass) > 0.14
            && (now - self.last_auto_ripple) > 0.28
        {
            self.last_auto_ripple = now;
            let rx = 0.12 + self.rand_f32() * 0.76;
            let ry = 0.14 + self.rand_f32() * 0.68;
            let power = (0.42 + bass_clamped * 0.45).min(0.85);
            self.spawn_ripple(rx, ry, now, power);
        }
        self.prev_bass = bass_clamped;

        let min_dt = if reduce_motion {
            0.0
        } else if is_modal_open {
            0.11
        } else if !self.ripples.is_empty() || self.morph_blend < 1.0 || bass_clamped > 0.015 {
            0.042
        } else {
            0.080
        };

        let should_update = reduce_motion
            || self.texture.is_none()
            || self.last_time < 0.0
            || (now - self.last_time) >= min_dt;
        if should_update {
            self.last_time = now;
            self.ripples.retain(|r| (now - r.born_at) < r.life_s);

            if !reduce_motion {
                self.smooth_bass = self.smooth_bass * 0.70 + bass_clamped * 0.30;
                self.smooth_mid = self.smooth_mid * 0.74 + mid.clamp(0.0, 1.0) * 0.26;
                self.smooth_treble = self.smooth_treble * 0.72 + treble.clamp(0.0, 1.0) * 0.28;

                let active_energy = self.smooth_bass + self.smooth_mid;
                self.phase += 0.011 + active_energy * 0.11;

                if self.morph_blend < 1.0 {
                    self.morph_blend = (self.morph_blend + 0.07).min(1.0);
                }
            }

            let br = palette.bg_base[0];
            let bg = palette.bg_base[1];
            let bb = palette.bg_base[2];
            let dr = palette.dither_mid[0];
            let dg = palette.dither_mid[1];
            let db = palette.dither_mid[2];
            let base_f = [br as f32, bg as f32, bb as f32];
            let mid_f = [dr as f32, dg as f32, db as f32];

            let col_base = Color32::from_rgb(br, bg, bb);
            let col_mid = Color32::from_rgb(dr, dg, db);

            let rec_rgb = [232.0_f32, 62.0, 74.0];
            let rec_pulse = if is_recording {
                0.55 + 0.45 * self.fast_sin(now as f32 * 5.2)
            } else {
                0.0
            };

            // Balanced contrast so elevated dark-mode slate cards float cleanly above the canvas
            let accent_mix = if palette.is_dark {
                0.17 + self.smooth_bass * 0.14 + self.smooth_treble * 0.07
            } else {
                0.14 + self.smooth_bass * 0.12 + self.smooth_treble * 0.06
            };
            let hi_mix = if palette.is_dark {
                0.27 + self.smooth_bass * 0.14
            } else {
                0.22 + self.smooth_bass * 0.12
            };

            let aspect = BG_W as f32 / BG_H as f32;
            let amp = 0.24 + self.smooth_bass * 0.26 + self.smooth_mid * 0.12;
            let blend = self.morph_blend;
            let cur_g = self.target_genome;
            let old_g = self.prev_genome;

            let prepared: Vec<(f32, f32, f32, f32, f32, u8, f32, f32, f32, f32, f32)> = self
                .ripples
                .iter()
                .map(|rp| {
                    let age = ((now - rp.born_at) / rp.life_s) as f32;
                    let radius = age * rp.max_radius;
                    let decay = (1.0 - age).max(0.0).powf(1.35);
                    (
                        rp.x,
                        rp.y,
                        radius,
                        radius + 0.16,
                        decay,
                        rp.shape,
                        rp.cos_r,
                        rp.sin_r,
                        rp.stretch,
                        rp.freq,
                        rp.power,
                    )
                })
                .collect();

            let inv_w = 1.0 / BG_W as f32;
            let inv_h = 1.0 / BG_H as f32;

            for y in 0..BG_H {
                let ny = y as f32 * inv_h;
                let b_row = (y & 3) << 2;
                let row_off = y * BG_W;

                // Vertical zone weights:
                // - ny < 0.44: engine_accent (Blue/Purple/Red)
                // - 0.42..0.50: morph transition band blending horizontal Cloud -> Quantic gradient
                // - 0.48..0.90: post_accent (Cyan/Orchid/Coral) for FX Chain + Master strip
                // - ny > 0.88: subtle crimson pulse when recording
                let w_post = smoothstep(0.48, 0.56, ny);
                let w_morph = smoothstep(0.40, 0.45, ny) * (1.0 - smoothstep(0.48, 0.53, ny));
                let w_rec = if is_recording {
                    smoothstep(0.86, 0.96, ny) * (0.45 + 0.35 * rec_pulse)
                } else {
                    0.0
                };

                // Fast row-level color for non-morph rows
                let base_zone_rgb = lerp_rgb(engine_accent, post_accent, w_post);
                let base_zone_rgb = if w_rec > 0.0 {
                    lerp_rgb(base_zone_rgb, rec_rgb, w_rec)
                } else {
                    base_zone_rgb
                };

                let row_acc_col = Color32::from_rgb(
                    (mid_f[0] * (1.0 - accent_mix) + base_zone_rgb[0] * accent_mix).round() as u8,
                    (mid_f[1] * (1.0 - accent_mix) + base_zone_rgb[1] * accent_mix).round() as u8,
                    (mid_f[2] * (1.0 - accent_mix) + base_zone_rgb[2] * accent_mix).round() as u8,
                );
                let row_hi_col = Color32::from_rgb(
                    (base_f[0] * (1.0 - hi_mix) + base_zone_rgb[0] * hi_mix).round() as u8,
                    (base_f[1] * (1.0 - hi_mix) + base_zone_rgb[1] * hi_mix).round() as u8,
                    (base_f[2] * (1.0 - hi_mix) + base_zone_rgb[2] * hi_mix).round() as u8,
                );

                let has_ripples = !prepared.is_empty();
                let is_morph_row = w_morph > 0.01;
                for x in 0..BG_W {
                    let nx = x as f32 * inv_w;
                    let threshold = BAYER_NORM[b_row + (x & 3)];

                    let mut sx = nx;
                    let mut sy = ny;
                    let mut ripple_off = 0.0_f32;

                    if has_ripples {
                        let mut energy_sum = 0.0_f32;
                        let mut hits = 0u32;
                        for &(rx0, ry0, radius, reach, decay, shape, cr, sr, stretch, freq, power) in
                            &prepared
                        {
                            let dx = (nx - rx0) * aspect;
                            let dy = ny - ry0;
                            if dx > reach || dx < -reach || dy > reach || dy < -reach {
                                continue;
                            }
                            let dist = if shape == 1 {
                                let rx = dx * cr - dy * sr;
                                let ry = (dx * sr + dy * cr) / stretch;
                                (rx * rx + ry * ry).sqrt()
                            } else if shape == 2 || shape == 3 {
                                let bd = (dx * dx + dy * dy).sqrt();
                                let ang = dy.atan2(dx);
                                let lobes = if shape == 2 { 4.0 } else { 6.0 };
                                bd * (1.0 + 0.14 * self.fast_cos(ang * lobes + radius * 6.0))
                            } else {
                                (dx * dx + dy * dy).sqrt()
                            };
                            let delta = dist - radius;
                            if delta > 0.16 || delta < -0.20 {
                                continue;
                            }
                            let mut env = (-delta * delta * 125.0).exp() * decay;
                            if shape == 4 {
                                let d2 = delta + 0.08;
                                env += (-d2 * d2 * 175.0).exp() * decay * 0.65;
                            }
                            if env > 0.014 {
                                let wave = self.fast_sin(delta * freq) * env;
                                ripple_off += wave * power;
                                sx += (dx / (dist + 0.025)) * wave * 0.036;
                                sy += (dy / (dist + 0.025)) * wave * 0.036;
                                energy_sum += env;
                                hits += 1;
                            }
                        }
                        if hits >= 2 {
                            ripple_off += (energy_sum * energy_sum * 0.34).min(0.45);
                        }
                    }

                    let mut v =
                        self.eval_genome(&cur_g, sx, sy, self.phase, self.smooth_bass, self.smooth_mid);
                    if blend < 1.0 {
                        let vo = self.eval_genome(
                            &old_g,
                            sx,
                            sy,
                            self.phase,
                            self.smooth_bass,
                            self.smooth_mid,
                        );
                        v = vo * (1.0 - blend) + v * blend;
                    }

                    let field = 0.38 + v * amp + ripple_off;
                    if field > threshold + 0.42 {
                        self.pixels[row_off + x] = if is_morph_row {
                            let h_rgb = lerp_rgb(cloud_accent, quantic_accent, nx);
                            let z_rgb = lerp_rgb(base_zone_rgb, h_rgb, w_morph * 0.85);
                            Color32::from_rgb(
                                (base_f[0] * (1.0 - hi_mix) + z_rgb[0] * hi_mix).round() as u8,
                                (base_f[1] * (1.0 - hi_mix) + z_rgb[1] * hi_mix).round() as u8,
                                (base_f[2] * (1.0 - hi_mix) + z_rgb[2] * hi_mix).round() as u8,
                            )
                        } else {
                            row_hi_col
                        };
                    } else if field > threshold + 0.16 {
                        self.pixels[row_off + x] = if is_morph_row {
                            let h_rgb = lerp_rgb(cloud_accent, quantic_accent, nx);
                            let z_rgb = lerp_rgb(base_zone_rgb, h_rgb, w_morph * 0.85);
                            Color32::from_rgb(
                                (mid_f[0] * (1.0 - accent_mix) + z_rgb[0] * accent_mix).round() as u8,
                                (mid_f[1] * (1.0 - accent_mix) + z_rgb[1] * accent_mix).round() as u8,
                                (mid_f[2] * (1.0 - accent_mix) + z_rgb[2] * accent_mix).round() as u8,
                            )
                        } else {
                            row_acc_col
                        };
                    } else if field > threshold {
                        self.pixels[row_off + x] = col_mid;
                    } else {
                        self.pixels[row_off + x] = col_base;
                    }
                }
            }

            let image = ColorImage {
                size: [BG_W, BG_H],
                pixels: self.pixels.clone(),
            };
            match &mut self.texture {
                Some(tex) => tex.set(image, TextureOptions::NEAREST),
                None => {
                    self.texture = Some(ctx.load_texture(
                        "ofv_bayer_bg",
                        image,
                        TextureOptions::NEAREST,
                    ));
                }
            }
        }

        if let Some(tex) = &self.texture {
            painter.image(
                tex.id(),
                rect,
                Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
}
