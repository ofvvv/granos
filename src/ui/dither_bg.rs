use crate::dsp::rack::FxKind;
use crate::ui::theme::ThemePalette;
use nih_plug_egui::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions};
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static BG_ENTROPY_CTR: AtomicU64 = AtomicU64::new(1);

fn fresh_bg_seed() -> u32 {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15);
    let ctr = BG_ENTROPY_CTR.fetch_add(1, Ordering::Relaxed);
    let mixed = nanos ^ ctr.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    ((mixed >> 32) ^ mixed) as u32 | 1
}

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
struct VortexSpec {
    cx: f32,
    cy: f32,
    drift_rx: f32,
    drift_ry: f32,
    drift_spd: f32,
    drift_ph: f32,
    inv_scale: f32,
    twist: f32,
    arms: f32,
    spin_dir: f32,
    weight: f32,
}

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
    vortex_count: usize,
    vortices: [VortexSpec; 3],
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
        let roll = rand();
        let vortex_count = if roll < 0.35 {
            1
        } else if roll < 0.80 {
            2
        } else {
            3
        };
        let mut vortices = [VortexSpec {
            cx: 0.5,
            cy: 0.5,
            drift_rx: 0.12,
            drift_ry: 0.12,
            drift_spd: 0.10,
            drift_ph: 0.0,
            inv_scale: 1.8,
            twist: 2.2,
            arms: 2.0,
            spin_dir: 1.0,
            weight: 0.5,
        }; 3];
        for v in vortices.iter_mut().take(vortex_count) {
            let scale = 0.24 + rand() * 0.62;
            let twist_mag = 1.1 + rand() * 2.7;
            let twist_sign = if rand() > 0.5 { 1.0 } else { -1.0 };
            *v = VortexSpec {
                // Origin can spawn anywhere on screen OR outside the edges
                cx: -0.32 + rand() * 1.64,
                cy: -0.32 + rand() * 1.64,
                drift_rx: 0.08 + rand() * 0.22,
                drift_ry: 0.08 + rand() * 0.22,
                drift_spd: 0.06 + rand() * 0.12,
                drift_ph: rand() * TAU,
                inv_scale: 1.0 / scale,
                twist: twist_mag * twist_sign,
                arms: 1.0 + (rand() * 3.0).floor(),
                spin_dir: if rand() > 0.5 { 1.0 } else { -1.0 },
                weight: 0.45 + rand() * 0.45,
            };
        }
        Self {
            layer_a,
            layer_b,
            blend_ab: 0.30 + rand() * 0.40,
            freq_a: 3.4 + rand() * 5.2,
            freq_b: 2.8 + rand() * 4.8,
            cos_a: angle.cos(),
            sin_a: angle.sin(),
            symmetry: 3.0 + (rand() * 5.0).floor(),
            cx1: -0.22 + rand() * 1.44,
            cy1: -0.22 + rand() * 1.44,
            cx2: -0.22 + rand() * 1.44,
            cy2: -0.22 + rand() * 1.44,
            warp: 0.65 + rand() * 1.35,
            speed_dir: if rand() > 0.5 { 1.0 } else { -1.0 },
            vortex_count,
            vortices,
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

/// Outside-border expanding water-drop ripple emitted exclusively from a Delay or Grain Delay card.
#[derive(Clone, Copy)]
struct CardBorderRipple {
    rect_norm: [f32; 4], // [x0, y0, x1, y1]
    accent_rgb: [f32; 3],
    born_at: f64,
    life_s: f64,
    max_dist: f32,
    power: f32,
    is_granular: bool,
    scatter: f32,
    pingpong: f32,
    seed: f32,
}

/// Snapshot passed from `rack_ui` into `DitherBackground` each frame so every active FX card
/// transforms the procedural Bayer 4x4 background strictly outside its frame.
#[derive(Clone, Copy, Debug)]
pub struct FxHaloSpec {
    pub slot_id: u64,
    pub kind: FxKind,
    pub rect_norm: [f32; 4], // [x0, y0, x1, y1] in 0..1 of full_rect
    pub accent_rgb: [f32; 3],
    pub mix: f32,
    pub p1: f32,
    pub p2: f32,
    pub p3: f32,
    pub p4: f32,
    pub p5: f32,
    pub p6: f32,
    pub p7: f32,
    pub phase: f32,
}

/// Parameters to spawn an audio-synced water-drop ripple from a card's rectangular border.
#[derive(Clone, Copy, Debug)]
pub struct CardRippleSpawn {
    pub rect_norm: [f32; 4],
    pub accent_rgb: [f32; 3],
    pub power: f32,
    pub is_granular: bool,
    pub scatter: f32,
    pub feedback: f32,
    pub pingpong: f32,
    pub seed: f32,
}

/// Signed distance from point `(nx, ny)` to axis-aligned box `[x0, y0, x1, y1]`
/// corrected for screen `aspect`. Strictly `> 0` outside the card border.
#[inline]
fn box_sd_outside(nx: f32, ny: f32, r: [f32; 4], aspect: f32) -> (f32, f32, f32) {
    let cx = 0.5 * (r[0] + r[2]);
    let cy = 0.5 * (r[1] + r[3]);
    let hx = 0.5 * (r[2] - r[0]).max(0.001) * aspect;
    let hy = 0.5 * (r[3] - r[1]).max(0.001);
    let dx = (nx - cx) * aspect;
    let dy = ny - cy;
    let qx = dx.abs() - hx;
    let qy = dy.abs() - hy;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    let out_dist = (ox * ox + oy * oy).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    (out_dist + in_dist, dx, dy)
}

#[inline]
fn hash_u32(mut x: u32) -> f32 {
    x = x.wrapping_mul(0x27D4_EB2D);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x & 0x00FF_FFFF) as f32 / 16_777_215.0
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
    card_ripples: Vec<CardBorderRipple>,
    rng_state: u32,
    last_static_key: (u32, bool, [u8; 3], bool, usize),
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
        let seed = fresh_bg_seed();
        let g = ProceduralGenome::from_seed(seed);
        Self {
            sin_lut,
            texture: None,
            pixels: vec![Color32::BLACK; BG_W * BG_H],
            target_genome: g,
            prev_genome: g,
            morph_blend: 1.0,
            last_seed: seed,
            phase: 0.0,
            last_time: -1.0,
            smooth_bass: 0.0,
            smooth_mid: 0.0,
            smooth_treble: 0.0,
            prev_bass: 0.0,
            last_auto_ripple: -10.0,
            ripples: Vec::with_capacity(10),
            card_ripples: Vec::with_capacity(16),
            rng_state: seed ^ 0x1F2E_3D4C,
            last_static_key: (0, false, [0, 0, 0], false, 0),
        }
    }

    /// Emit a Delay / Grain Delay water-drop ripple radiating exclusively from the card border.
    pub fn spawn_card_border_ripple(&mut self, spawn: CardRippleSpawn, now: f64) {
        if self.card_ripples.len() >= 16 {
            self.card_ripples.remove(0);
        }
        let life_s = (0.85 + spawn.feedback.clamp(0.0, 1.0) * 0.85) as f64;
        let max_dist = 0.14 + spawn.feedback.clamp(0.0, 1.0) * 0.16;
        self.card_ripples.push(CardBorderRipple {
            rect_norm: spawn.rect_norm,
            accent_rgb: spawn.accent_rgb,
            born_at: now,
            life_s,
            max_dist,
            power: spawn.power.clamp(0.15, 1.0),
            is_granular: spawn.is_granular,
            scatter: spawn.scatter.clamp(0.0, 1.0),
            pingpong: spawn.pingpong.clamp(0.0, 1.0),
            seed: spawn.seed,
        });
    }

    /// Force texture recreation on the next frame (fixes blank/black texture after close/reopen)
    /// and re-randomize procedural multi-vortex layout on every plugin editor open.
    pub fn invalidate_texture(&mut self) {
        self.texture = None;
        self.last_time = -1.0;
        let seed = fresh_bg_seed();
        let g = ProceduralGenome::from_seed(seed);
        self.target_genome = g;
        self.prev_genome = g;
        self.morph_blend = 1.0;
        self.last_seed = seed;
    }

    #[inline]
    fn fast_sin(&self, rad: f32) -> f32 {
        self.sin_lut[(rad * RAD_TO_LUT) as i32 as usize & LUT_MASK]
    }

    #[inline]
    fn fast_cos(&self, rad: f32) -> f32 {
        self.sin_lut[((rad * RAD_TO_LUT) as i32 + 256) as usize & LUT_MASK]
    }

    /// Smooth subtle air-current vector synced to the live background wave phase & audio energy.
    pub fn air_wind_offset(&self, now: f64, reduce_motion: bool) -> (f32, f32) {
        if reduce_motion {
            return (0.0, 0.0);
        }
        let t = now as f32;
        let energy = (0.35 + self.smooth_bass * 0.75 + self.smooth_mid * 0.45).clamp(0.25, 1.35);
        let wx = (self.fast_sin(t * 0.92 + self.phase * 0.45) * 0.7
            + self.fast_sin(t * 2.15 + 1.1) * 0.3)
            * energy;
        let wy = (self.fast_cos(t * 0.78 - self.phase * 0.38) * 0.7
            + self.fast_sin(t * 1.85 + 2.4) * 0.3)
            * energy;
        (wx.clamp(-1.0, 1.0), wy.clamp(-1.0, 1.0))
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
        fx_halos: &[FxHaloSpec],
        repel_rects: &[[f32; 4]],
        heat_haze_rect: Option<([f32; 4], f32)>,
    ) {
        let _ = (cloud_accent, quantic_accent);
        let now = ctx.input(|i| i.time);

        if reduce_motion {
            self.ripples.clear();
            self.card_ripples.clear();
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
                fx_halos.len(),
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
            self.last_static_key = (0, false, [0, 0, 0], false, 0);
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

        let has_active_halos = fx_halos.iter().any(|h| h.mix > 0.01);
        let min_dt = if reduce_motion {
            0.0
        } else if is_modal_open {
            0.11
        } else if !self.ripples.is_empty()
            || !self.card_ripples.is_empty()
            || self.morph_blend < 1.0
            || bass_clamped > 0.015
            || has_active_halos
        {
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
            self.card_ripples.retain(|r| (now - r.born_at) < r.life_s);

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

            let aspect = (rect.width() / rect.height().max(1.0)).clamp(0.8, 2.5);
            let amp = 0.24 + self.smooth_bass * 0.26 + self.smooth_mid * 0.12;
            let blend = self.morph_blend;
            let cur_g = self.target_genome;
            let old_g = self.prev_genome;

            let prepared_cards: Vec<([f32; 4], [f32; 3], f32, f32, f32, bool, f32, f32, f32)> = self
                .card_ripples
                .iter()
                .map(|cr| {
                    let age = ((now - cr.born_at) / cr.life_s) as f32;
                    let radius = age * cr.max_dist;
                    let decay = (1.0 - age).max(0.0).powf(1.25);
                    (
                        cr.rect_norm,
                        cr.accent_rgb,
                        radius,
                        decay,
                        cr.power,
                        cr.is_granular,
                        cr.scatter,
                        cr.pingpong,
                        cr.seed,
                    )
                })
                .collect();
            let has_card_ripples = !prepared_cards.is_empty();
            let t_now = now as f32;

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
            let t_now_v = now as f32;

            // Precompute live drifting multi-vortex centers once per frame (zero extra loop overhead)
            let mut active_vortices = [(0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32); 3];
            let v_count = cur_g.vortex_count.min(3);
            for vi in 0..v_count {
                let v = cur_g.vortices[vi];
                let vx = v.cx + self.fast_sin(t_now_v * v.drift_spd + v.drift_ph) * v.drift_rx;
                let vy = v.cy + self.fast_cos(t_now_v * v.drift_spd * 0.87 + v.drift_ph) * v.drift_ry;
                let v_ph = self.phase * v.spin_dir + self.smooth_mid * 1.1;
                active_vortices[vi] = (vx, vy, v.inv_scale, v.twist, v.arms, v_ph, v.weight);
            }

            // Precompute padded air-repel AABBs for the logo & feathered panels (max 10)
            let repel_pad = 0.055_f32;
            let repel_pad_x = repel_pad / aspect.max(0.5);
            let mut repel_arr = [([0.0_f32; 4], [0.0_f32; 4]); 10];
            let repel_len = repel_rects.len().min(10);
            for ri in 0..repel_len {
                let r = repel_rects[ri];
                repel_arr[ri] = (
                    r,
                    [r[0] - repel_pad_x, r[1] - repel_pad, r[2] + repel_pad_x, r[3] + repel_pad],
                );
            }
            let air_strength = 0.018 + self.smooth_bass * 0.032 + self.smooth_mid * 0.020;

            for y in 0..BG_H {
                let ny = y as f32 * inv_h;
                let b_row = (y & 3) << 2;
                let row_off = y * BG_W;

                // Smooth vertical zone gradient only (phantom mid-ribbon completely removed):
                // - ny < 0.48: engine_accent (Blue / Purple / Red)
                // - ny >= 0.56: post_accent (Cyan / Orchid / Coral)
                // - ny > 0.86: subtle crimson pulse when recording
                let w_post = smoothstep(0.48, 0.56, ny);
                let w_rec = if is_recording {
                    smoothstep(0.86, 0.96, ny) * (0.45 + 0.35 * rec_pulse)
                } else {
                    0.0
                };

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
                for x in 0..BG_W {
                    let nx = x as f32 * inv_w;
                    let threshold = BAYER_NORM[b_row + (x & 3)];

                    let mut sx = nx;
                    let mut sy = ny;
                    let mut ripple_off = 0.0_f32;

                    // Subtle thermal shimmer behind bypassed FX rack cards
                    if let Some((hr, ht)) = heat_haze_rect {
                        if ht > 0.01 && nx >= hr[0] && nx <= hr[2] && ny >= hr[1] && ny <= hr[3] {
                            sy += self.fast_sin(nx * 42.0 + t_now * 4.2) * 0.008 * ht;
                            sx += self.fast_sin(ny * 36.0 - t_now * 5.6) * 0.006 * ht;
                        }
                    }

                    // Air-repel deflection around the `granos` logo & feathered panel borders
                    if repel_len > 0 {
                        for &(r, pad) in &repel_arr[..repel_len] {
                            if nx < pad[0] || nx > pad[2] || ny < pad[1] || ny > pad[3] {
                                continue;
                            }
                            let (sd, dx, dy) = box_sd_outside(nx, ny, r, aspect);
                            if sd > 0.0 && sd < repel_pad {
                                let f = 1.0 - sd / repel_pad;
                                let f2 = f * f;
                                let inv_len = 1.0 / (dx * dx + dy * dy).sqrt().max(0.02);
                                sx += dx * inv_len * (f2 * air_strength / aspect);
                                sy += dy * inv_len * (f2 * air_strength);
                                ripple_off += f2 * 0.14 * (0.35 + self.smooth_bass);
                            }
                        }
                    }

                    // Procedural multi-vortex swirl field (bounded cutoff skips far pixels for speed)
                    if v_count > 0 {
                        let mut v_sum = 0.0_f32;
                        for &(vx, vy, inv_sc, twist, arms, v_ph, weight) in &active_vortices[..v_count] {
                            let dx = (nx - vx) * aspect * inv_sc;
                            let dy = (ny - vy) * inv_sc;
                            let r2 = dx * dx + dy * dy;
                            if r2 < 2.25 {
                                let r = r2.sqrt();
                                let fall = (1.0 - r * 0.666).max(0.0);
                                let theta = dy.atan2(dx);
                                v_sum += self.fast_sin(theta * arms + r * twist * 3.1 - v_ph)
                                    * fall
                                    * weight;
                            }
                        }
                        ripple_off += v_sum * 0.24;
                    }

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

                    let mut field = 0.38 + v * amp + ripple_off;
                    let mut halo_tint: Option<([f32; 3], f32)> = None;
                    let mut ca_shift = 0.0_f32;
                    let mut dropout_hit = false;

                    // Per-FX outside-border background modulation (scaled strictly by card mix)
                    if has_active_halos {
                        for h in fx_halos {
                            let mix = h.mix.clamp(0.0, 1.0);
                            if mix <= 0.01 {
                                continue;
                            }
                            let reach = match h.kind {
                                FxKind::Furnace => 0.11 + h.p1 * 0.09 * mix,
                                FxKind::Reverb => 0.13 + h.p1 * 0.11 * mix,
                                FxKind::Databend => 0.10 + (h.p4.max(h.p5).max(h.p6)) * 0.08 * mix,
                                FxKind::ModSpace => 0.10 + h.p2 * 0.08 * mix,
                                FxKind::Delay | FxKind::GrainDelay => 0.065 + h.p2 * 0.06 * mix,
                                FxKind::Shaper => 0.075 + (h.p1.max(h.p2)) * 0.07 * mix,
                                FxKind::Resonator => 0.09 + (h.p1.max(h.p2)) * 0.08 * mix,
                                FxKind::MorphFilter => 0.085 + h.p2 * 0.075 * mix,
                                FxKind::Vocoder => 0.095 + h.p1 * 0.075 * mix,
                                FxKind::Dynamics => 0.085 + h.p1 * 0.065 * mix,
                                FxKind::PitchFreq => 0.09 + (h.p1.max(h.p2)) * 0.075 * mix,
                            };
                            let (sd, dx, dy) = box_sd_outside(nx, ny, h.rect_norm, aspect);
                            if sd <= 0.0 || sd > reach {
                                continue;
                            }
                            let fall = (1.0 - sd / reach.max(0.001)).max(0.0);
                            let fall2 = fall * fall;

                            match h.kind {
                                FxKind::Furnace => {
                                    // Heat-distortion warp + 3-tap blur + RGB chromatic aberration halo
                                    let drive = h.p1.clamp(0.0, 1.0);
                                    let bias = h.p2.clamp(-1.0, 1.0);
                                    let str_k = mix * (0.28 + drive * 0.72) * fall2;
                                    let warp = self.fast_sin(ny * 44.0 + t_now * 6.5 + bias * 3.0)
                                        * 0.022
                                        * str_k;
                                    let b0 = self.eval_genome(
                                        &cur_g,
                                        sx + warp,
                                        sy - warp * 0.6,
                                        self.phase,
                                        self.smooth_bass,
                                        self.smooth_mid,
                                    );
                                    let b1 = self.eval_genome(
                                        &cur_g,
                                        sx + 0.014 * fall,
                                        sy + 0.011 * fall,
                                        self.phase,
                                        self.smooth_bass,
                                        self.smooth_mid,
                                    );
                                    field = field * (1.0 - str_k * 0.65)
                                        + (0.44 + (b0 + b1) * 0.5 * amp + 0.24 * drive * fall)
                                            * (str_k * 0.65);
                                    ca_shift = ca_shift.max(str_k * (0.55 + drive * 0.85));
                                    halo_tint = Some((h.accent_rgb, (str_k * 0.78).min(0.82)));
                                }
                                FxKind::Databend => {
                                    // Progressive information loss / corruption around the card frame
                                    let paint_a = h.p1;
                                    let tel_a = h.p2;
                                    let loss_a = h.p3;
                                    let dec_a = h.p4;
                                    let crush_a = h.p5;
                                    let rot_a = h.p6;
                                    let block = 1usize + ((crush_a * mix * 6.0) as usize);
                                    let qx = ((x / block) * block) as f32 * inv_w;
                                    let qy = if dec_a > 0.08 {
                                        let row_b = 1usize + ((dec_a * mix * 4.0) as usize);
                                        ((y / row_b) * row_b) as f32 * inv_h
                                    } else {
                                        ny
                                    };
                                    let corrupted = self.eval_genome(
                                        &cur_g,
                                        qx,
                                        qy,
                                        self.phase,
                                        self.smooth_bass,
                                        self.smooth_mid,
                                    );
                                    let c_amt = mix * fall;
                                    field = field * (1.0 - c_amt * 0.55)
                                        + (0.38 + corrupted * amp * 1.15) * (c_amt * 0.55);

                                    // Missing-data dropout holes & cassette scanline skips
                                    let frame_tick = (t_now * 7.5) as u32;
                                    let cell_id = ((x / block.max(2)) as u32)
                                        .wrapping_mul(73856093)
                                        ^ ((y / 2) as u32).wrapping_mul(19349663)
                                        ^ frame_tick;
                                    let rnd = hash_u32(cell_id);
                                    let drop_prob = (loss_a * 0.42 + rot_a * 0.36 + tel_a * 0.16)
                                        * mix
                                        * fall;
                                    let scan_skip = rot_a > 0.08
                                        && ((y as u32).wrapping_add(frame_tick * 5) % 11 == 0)
                                        && rnd < (rot_a * mix * fall * 0.9);
                                    if rnd < drop_prob || scan_skip {
                                        dropout_hit = true;
                                    } else if paint_a > 0.12 {
                                        let sweep = ((nx - h.rect_norm[0])
                                            / (h.rect_norm[2] - h.rect_norm[0]).max(0.01)
                                            - h.phase)
                                            .abs();
                                        if sweep < 0.08 {
                                            field += 0.28 * paint_a * mix * fall;
                                            halo_tint = Some((h.accent_rgb, (0.55 * mix * fall).min(0.7)));
                                        }
                                    }
                                    if halo_tint.is_none() && (tel_a + crush_a) > 0.15 {
                                        halo_tint = Some((h.accent_rgb, (0.32 * mix * fall2).min(0.5)));
                                    }
                                }
                                FxKind::Reverb => {
                                    // Soft 4-tap diffuse blur + 3 stepped "mini-delay" ghost echo outlines
                                    let size = h.p1.clamp(0.1, 1.0);
                                    let decay = h.p2.clamp(0.1, 1.0);
                                    let damp = h.p3.clamp(0.0, 1.0);
                                    let shim = h.p4.clamp(0.0, 1.0);
                                    let pre = h.p5.clamp(0.0, 1.0);
                                    let eps = 0.010 + damp * 0.016;
                                    let blur_v = 0.25
                                        * (self.eval_genome(&cur_g, sx + eps, sy, self.phase, self.smooth_bass, self.smooth_mid)
                                            + self.eval_genome(&cur_g, sx - eps, sy, self.phase, self.smooth_bass, self.smooth_mid)
                                            + self.eval_genome(&cur_g, sx, sy + eps, self.phase, self.smooth_bass, self.smooth_mid)
                                            + self.eval_genome(&cur_g, sx, sy - eps, self.phase, self.smooth_bass, self.smooth_mid));
                                    let blur_k = mix * fall * (0.35 + decay * 0.45);
                                    field = field * (1.0 - blur_k) + (0.38 + blur_v * amp) * blur_k;

                                    let mut echo = 0.0_f32;
                                    for ring in 0..3 {
                                        let r_pos = (0.018 + pre * 0.030)
                                            + ring as f32 * (0.022 + size * 0.024);
                                        let rd = (sd - r_pos).abs();
                                        let w = (-rd * rd * 1400.0).exp()
                                            * (0.72 - ring as f32 * 0.20)
                                            * decay;
                                        echo += w;
                                    }
                                    let shim_spark = shim
                                        * self.fast_sin(dx * 55.0 + dy * 48.0 - t_now * 4.0)
                                            .max(0.0)
                                        * fall2
                                        * 0.22;
                                    let add = (echo * 0.42 + shim_spark) * mix;
                                    field += add;
                                    halo_tint = Some((
                                        h.accent_rgb,
                                        ((echo * 0.55 + fall2 * 0.25 * decay) * mix).min(0.68),
                                    ));
                                }
                                FxKind::ModSpace => {
                                    // Stereo orbital phase-wave interference halo
                                    let depth = h.p2.clamp(0.0, 1.0);
                                    let fdbk = h.p3.clamp(0.0, 1.0);
                                    let width = h.p4.clamp(0.0, 2.0);
                                    let ph = h.phase * TAU;
                                    let side_sign = if dx >= 0.0 { 1.0 } else { -1.0 };
                                    let ang = dy.atan2(dx);
                                    let w1 = self.fast_sin(sd * (48.0 + fdbk * 34.0) - ph * side_sign);
                                    let w2 = self.fast_cos(ang * (2.0 + width * 2.0) + ph);
                                    let wave = (w1 * 0.65 + w2 * 0.35) * (0.28 + depth * 0.52) * fall * mix;
                                    field += wave;
                                    halo_tint = Some((h.accent_rgb, (wave.abs() * 1.15 + fall2 * 0.16 * mix).min(0.65)));
                                }
                                FxKind::Delay | FxKind::GrainDelay => {
                                    // Subtle glowing edge priming around Delay / Grain Delay frame
                                    let glow = fall2 * fall * mix * 0.24;
                                    field += glow;
                                    if glow > 0.04 {
                                        halo_tint = Some((h.accent_rgb, (glow * 1.6).min(0.45)));
                                    }
                                }
                                FxKind::Shaper => {
                                    // Tempo-synced time-slice scanline & step-glitch border halo
                                    let t_amt = h.p1.clamp(0.0, 1.0);
                                    let v_amt = h.p2.clamp(0.0, 1.0);
                                    let step_on = h.p3;
                                    let sweep_u = ((nx - h.rect_norm[0])
                                        / (h.rect_norm[2] - h.rect_norm[0]).max(0.01))
                                    .clamp(0.0, 1.0);
                                    let scan_d = (sweep_u - h.phase).abs().min(1.0 - (sweep_u - h.phase).abs());
                                    let scan = (-scan_d * scan_d * 240.0).exp() * (0.35 + t_amt * 0.65);
                                    let slice = if step_on > 0.1 {
                                        let band = ((y as u32 + (t_now * 14.0) as u32) % 7) == 0;
                                        if band { 0.48 * step_on } else { 0.18 * step_on }
                                    } else {
                                        0.0
                                    };
                                    let chop = self.fast_sin(sd * 56.0 - h.phase * TAU * 2.0)
                                        * 0.18
                                        * (t_amt.max(v_amt));
                                    let energy = (scan * 0.48 + slice + chop) * fall * mix;
                                    field += energy;
                                    halo_tint = Some((
                                        h.accent_rgb,
                                        ((scan * 0.62 + slice * 0.72 + fall2 * 0.18) * mix).min(0.75),
                                    ));
                                }
                                FxKind::Resonator => {
                                    // Standing-wave harmonic fringes + dispersion chirp sweep
                                    let disp = h.p2.clamp(0.0, 1.0);
                                    let decay = h.p1.clamp(0.0, 1.0);
                                    let waves = self.fast_sin(sd * (42.0 + disp * 46.0) - t_now * 4.5);
                                    let ring = (waves * 0.5 + 0.5) * fall * (0.35 + decay * 0.65);
                                    field += ring * 0.42 * mix;
                                    halo_tint = Some((h.accent_rgb, (ring * 0.68 * mix).min(0.72)));
                                }
                                FxKind::MorphFilter => {
                                    // Breathing cutoff aura pulsing outward with live modulated cutoff
                                    let fc_u = h.phase.clamp(0.0, 1.0);
                                    let res = h.p2.clamp(0.0, 1.0);
                                    let band = self.fast_sin(sd * (26.0 + fc_u * 40.0) - fc_u * TAU);
                                    let glow = (band * 0.5 + 0.5) * fall2 * (0.4 + res * 0.6);
                                    field += glow * 0.45 * mix;
                                    halo_tint = Some((h.accent_rgb, (glow * 0.72 * mix).min(0.75)));
                                }
                                FxKind::Vocoder => {
                                    // Formant-band shimmering bars radiating along the card perimeter
                                    let bands = h.p1.clamp(0.2, 1.0);
                                    let ang = dy.atan2(dx);
                                    let bars = self.fast_sin(ang * (8.0 + bands * 14.0) + t_now * 3.0).abs();
                                    let shimmer = bars * fall * (0.3 + h.p2 * 0.6);
                                    field += shimmer * 0.40 * mix;
                                    halo_tint = Some((h.accent_rgb, (shimmer * 0.66 * mix).min(0.70)));
                                }
                                FxKind::Dynamics => {
                                    // 3-zone Low/Mid/High rhythmic compression pulses on left/center/right
                                    let u = ((nx - h.rect_norm[0]) / (h.rect_norm[2] - h.rect_norm[0]).max(0.01)).clamp(0.0, 1.0);
                                    let pulse = if u < 0.33 { h.p2 } else if u < 0.66 { h.p3 } else { h.p4 };
                                    let energy = (pulse.abs() * 0.85 + 0.15) * fall2 * mix;
                                    field += energy * 0.42;
                                    halo_tint = Some((h.accent_rgb, (energy * 0.75).min(0.78)));
                                }
                                FxKind::PitchFreq => {
                                    // Rotating Hilbert barberpole phase-interference swirl
                                    let speed = h.p2.clamp(-1.0, 1.0);
                                    let ang = dy.atan2(dx);
                                    let swirl = self.fast_sin(ang * 3.0 + sd * 38.0 - t_now * (2.5 + speed * 7.0));
                                    let amt = (swirl * 0.5 + 0.5) * fall * (0.35 + h.p1 * 0.65);
                                    field += amt * 0.40 * mix;
                                    halo_tint = Some((h.accent_rgb, (amt * 0.68 * mix).min(0.72)));
                                }
                            }
                        }
                    }

                    // Water-drop border ripples triggered strictly by Delay / Grain Delay hits
                    if has_card_ripples {
                        for &(rn, cr_rgb, radius, decay, power, is_gran, scatter, pp, seed) in
                            &prepared_cards
                        {
                            let (sd, dx, dy) = box_sd_outside(nx, ny, rn, aspect);
                            if sd <= 0.0 {
                                continue;
                            }
                            let mut eff_sd = sd;
                            if is_gran && scatter > 0.05 {
                                let ang = dy.atan2(dx);
                                let grain_n = self.fast_sin(ang * 14.0 + seed * 13.0) * 0.014 * scatter;
                                eff_sd += grain_n;
                            }
                            let delta = eff_sd - radius;
                            if delta > 0.075 || delta < -0.095 {
                                continue;
                            }
                            let env = (-delta * delta * 520.0).exp() * decay;
                            let side_bias = if dx >= 0.0 {
                                1.0 + pp * 0.25 * self.fast_sin(seed * 9.0)
                            } else {
                                1.0 - pp * 0.25 * self.fast_sin(seed * 9.0)
                            };
                            let wave = self.fast_sin(delta * if is_gran { 74.0 } else { 58.0 }) * env * power * side_bias;
                            if is_gran && scatter > 0.18 {
                                let fleck = hash_u32(
                                    (x as u32).wrapping_mul(374761393)
                                        ^ (y as u32).wrapping_mul(668265263)
                                        ^ ((seed * 999.0) as u32),
                                );
                                if fleck < 0.22 * scatter {
                                    continue;
                                }
                            }
                            field += wave * 0.72;
                            if env > 0.12 {
                                halo_tint = Some((cr_rgb, (env * power * 0.78).min(0.85)));
                            }
                        }
                    }

                    let mut out_col = if dropout_hit {
                        // Carved "missing information" void pixels for Databend corruption halo
                        if ((x + y) & 3) == 0 {
                            col_mid
                        } else {
                            col_base
                        }
                    } else if field > threshold + 0.42 {
                        if let Some((h_rgb, h_amt)) = halo_tint {
                            let z = lerp_rgb(base_zone_rgb, h_rgb, h_amt);
                            Color32::from_rgb(
                                (base_f[0] * (1.0 - hi_mix) + z[0] * hi_mix).round() as u8,
                                (base_f[1] * (1.0 - hi_mix) + z[1] * hi_mix).round() as u8,
                                (base_f[2] * (1.0 - hi_mix) + z[2] * hi_mix).round() as u8,
                            )
                        } else {
                            row_hi_col
                        }
                    } else if field > threshold + 0.16 {
                        if let Some((h_rgb, h_amt)) = halo_tint {
                            let z = lerp_rgb(base_zone_rgb, h_rgb, h_amt);
                            Color32::from_rgb(
                                (mid_f[0] * (1.0 - accent_mix) + z[0] * accent_mix).round() as u8,
                                (mid_f[1] * (1.0 - accent_mix) + z[1] * accent_mix).round() as u8,
                                (mid_f[2] * (1.0 - accent_mix) + z[2] * accent_mix).round() as u8,
                            )
                        } else {
                            row_acc_col
                        }
                    } else if field > threshold {
                        col_mid
                    } else {
                        col_base
                    };

                    // Real RGB chromatic aberration fringe around active Furnace cards
                    if ca_shift > 0.08 && !dropout_hit {
                        let shift = (ca_shift * 52.0) as i16;
                        let r_boost = (out_col.r() as i16 + shift).clamp(0, 255) as u8;
                        let b_drop = (out_col.b() as i16 - shift / 2).clamp(0, 255) as u8;
                        let g_shift = if (x & 1) == 0 {
                            (out_col.g() as i16 + shift / 4).clamp(0, 255) as u8
                        } else {
                            (out_col.g() as i16 - shift / 5).clamp(0, 255) as u8
                        };
                        out_col = Color32::from_rgb(
                            if (x & 1) == 0 { r_boost } else { out_col.r() },
                            g_shift,
                            if (x & 1) == 1 {
                                (out_col.b() as i16 + shift * 3 / 4).clamp(0, 255) as u8
                            } else {
                                b_drop
                            },
                        );
                    }

                    self.pixels[row_off + x] = out_col;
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
