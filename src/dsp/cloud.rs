use crate::dsp::buffer::StereoRingBuffer;
use crate::dsp::{
    eval_grain_envelope, random_pitch_offset, semitones_to_ratio, soft_limit,
    sync_div_to_seconds, FastRng, OnePoleLp, TiltFilter,
};
use crate::params::{OfvGrainParams, PitchScale, SyncDiv};
use crate::telemetry::{UiTelemetry, MAX_VIS_GRAINS};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;

pub const MAX_CLOUD_GRAINS: usize = 64;

#[derive(Clone, Copy)]
struct Grain {
    active: bool,
    read_pos: f64,
    speed: f64,
    phase: f32,
    phase_inc: f32,
    pan_l: f32,
    pan_r: f32,
    env_attack: f32,
    env_hold: f32,
    env_curve: f32,
    pitch_norm: f32,
    reverse: bool,
    amp: f32,
}

impl Default for Grain {
    fn default() -> Self {
        Self {
            active: false,
            read_pos: 0.0,
            speed: 1.0,
            phase: 0.0,
            phase_inc: 0.001,
            pan_l: 0.707,
            pan_r: 0.707,
            env_attack: 0.5,
            env_hold: 0.0,
            env_curve: 0.0,
            pitch_norm: 0.0,
            reverse: false,
            amp: 0.0,
        }
    }
}

#[derive(Clone, Copy)]
pub struct CloudParamsSnapshot {
    pub max_grains: usize,
    pub size_ms: f32,
    pub sync: SyncDiv,
    pub density: f32,
    pub position: f32,
    pub spray: f32,
    pub pitch: f32,
    pub scale: PitchScale,
    pub pitch_spray: f32,
    pub reverse: f32,
    pub env_attack: f32,
    pub env_hold: f32,
    pub env_curve: f32,
    pub spread: f32,
    pub feedback: f32,
    pub tone: f32,
    pub bpm: f64,
}

impl CloudParamsSnapshot {
    pub fn from_params(p: &OfvGrainParams, bpm: f64) -> Self {
        Self {
            max_grains: (p.cloud_max_grains.value() as usize).clamp(1, MAX_CLOUD_GRAINS),
            size_ms: p.cloud_size_ms.value(),
            sync: p.cloud_sync.value(),
            density: p.cloud_density.value(),
            position: p.cloud_position.value(),
            spray: p.cloud_spray.value(),
            pitch: p.cloud_pitch.value(),
            scale: p.cloud_scale.value(),
            pitch_spray: p.cloud_pitch_spray.value(),
            reverse: p.cloud_reverse.value(),
            env_attack: p.grain_env_attack.value(),
            env_hold: p.grain_env_hold.value(),
            env_curve: p.grain_env_curve.value(),
            spread: p.cloud_spread.value(),
            feedback: p.cloud_feedback.value(),
            tone: p.cloud_tone.value(),
            bpm,
        }
    }
}

/// Real-time 0-latency 64-grain stereo granular engine with independent playhead
/// and explicit active grain polyphony cap (`max_grains`).
pub struct CloudEngine {
    grains: [Grain; MAX_CLOUD_GRAINS],
    sample_rate: f32,
    spawn_counter: f32,
    rng: FastRng,
    fb_l: f32,
    fb_r: f32,
    fb_lp: OnePoleLp,
    tilt: TiltFilter,
    vis_tick: usize,
    last_head_norm: f64,
}

impl CloudEngine {
    pub fn new(sample_rate: f32) -> Self {
        let mut tilt = TiltFilter::default();
        tilt.set_sample_rate(sample_rate, 1100.0);
        Self {
            grains: [Grain::default(); MAX_CLOUD_GRAINS],
            sample_rate: sample_rate.max(8000.0),
            spawn_counter: 0.0,
            rng: FastRng::new(0xC10D_5EED_A1B2_C3D4),
            fb_l: 0.0,
            fb_r: 0.0,
            fb_lp: OnePoleLp::default(),
            tilt,
            vis_tick: 0,
            last_head_norm: 0.25,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.tilt.set_sample_rate(self.sample_rate, 1100.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        for g in self.grains.iter_mut() {
            g.active = false;
        }
        self.spawn_counter = 0.0;
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.fb_lp.reset();
        self.tilt.reset();
    }

    #[inline]
    pub fn current_head_norm(&self) -> f64 {
        self.last_head_norm
    }

    #[inline]
    pub fn sync_head_to(&mut self, norm: f64) {
        self.last_head_norm = norm.rem_euclid(1.0);
    }

    fn compute_timing(&self, p: &CloudParamsSnapshot, buffer_len: usize) -> (f32, f32) {
        let target_grains = p.max_grains.clamp(1, MAX_CLOUD_GRAINS) as f32;
        if p.sync == SyncDiv::Free {
            let grain_sec = (p.size_ms * 0.001).clamp(0.008, 0.500);
            let size_samples = (grain_sec * self.sample_rate).clamp(32.0, (buffer_len / 2).max(64) as f32);
            let samples_per_grain = (size_samples / target_grains).max(1.0);
            (size_samples, samples_per_grain)
        } else {
            // In Sync mode, Sync sets the BPM-locked rhythmic trigger interval while
            // Size directly shapes each grain's duration (staccato <-> overlapping cloud!).
            let sync_sec = sync_div_to_seconds(p.sync, p.bpm, 0.125);
            let size_ratio = (p.size_ms / 100.0).clamp(0.08, 5.0);
            let grain_sec = (sync_sec * size_ratio).clamp(0.008, 2.0);
            let max_buf_s = (buffer_len / 2).max(64) as f32;
            let size_samples = (grain_sec * self.sample_rate).clamp(32.0, (self.sample_rate * 2.0).min(max_buf_s));
            let samples_per_grain = ((sync_sec * self.sample_rate) / target_grains).max(1.0);
            (size_samples, samples_per_grain)
        }
    }

    fn spawn_grain(&mut self, buffer: &StereoRingBuffer, p: &CloudParamsSnapshot, size_samples: f32) {
        let cur_active = self.grains.iter().filter(|g| g.active).count();
        if cur_active >= p.max_grains.clamp(1, MAX_CLOUD_GRAINS) {
            return;
        }
        let Some(slot) = self.grains.iter_mut().find(|g| !g.active) else {
            return;
        };

        let pitch_off = random_pitch_offset(&mut self.rng, p.scale, p.pitch_spray.clamp(0.0, 1.0));
        let total_st = (p.pitch + pitch_off).clamp(-36.0, 36.0);
        let ratio = semitones_to_ratio(total_st) as f64;
        let rev = self.rng.next_f32() < p.reverse.clamp(0.0, 1.0);
        let speed = if rev { -ratio } else { ratio };

        let len_f = buffer.len() as f64;
        let mut read_pos = if buffer.mode() == crate::dsp::buffer::BufferMode::Frozen {
            // Independent frozen scrub position driven solely by Cloud's own Position param
            self.last_head_norm = p.position.clamp(0.0, 1.0) as f64;
            let jitter = self.rng.next_bipolar() as f64 * p.spray as f64 * 0.14;
            ((self.last_head_norm + jitter).rem_euclid(1.0)) * len_f
        } else {
            let base_pos = p.position.clamp(0.0, 0.96);
            let spray_off = self.rng.next_bipolar() * p.spray.clamp(0.0, 1.0) * 0.32;
            let delay_norm = (base_pos + spray_off).clamp(0.0, 0.96);
            let curved_norm = delay_norm * delay_norm * 0.72 + delay_norm * 0.28;
            let available = (buffer.filled_samples() as f64)
                .min(self.sample_rate as f64 * 4.0)
                .min(len_f - 64.0)
                .max(size_samples as f64 * 0.5 + 16.0);
            let min_delay = (size_samples as f64 * 0.35 * ratio.max(1.0)).max(64.0);
            let max_delay = (available - 16.0).max(min_delay);
            let delay_samples = (min_delay + (curved_norm as f64) * (max_delay - min_delay))
                .clamp(16.0, (buffer.len() - 32) as f64);
            let pos = (buffer.write_idx() as f64 - delay_samples).rem_euclid(len_f);
            self.last_head_norm = pos / len_f;
            pos
        };
        if rev {
            read_pos = (read_pos + size_samples as f64 * ratio * 0.5).rem_euclid(len_f);
        }

        let pan = 0.5 + self.rng.next_bipolar() * p.spread * 0.48;
        let angle = pan.clamp(0.0, 1.0) * FRAC_PI_2;

        *slot = Grain {
            active: true,
            read_pos,
            speed,
            phase: 0.0,
            phase_inc: 1.0 / size_samples,
            pan_l: angle.cos(),
            pan_r: angle.sin(),
            env_attack: p.env_attack,
            env_hold: p.env_hold,
            env_curve: p.env_curve,
            pitch_norm: (total_st / 24.0).clamp(-1.0, 1.0),
            reverse: rev,
            amp: 0.0,
        };
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        buffer: &mut StereoRingBuffer,
        p: &CloudParamsSnapshot,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let fb_amt = p.feedback.clamp(0.0, 0.90);
        if fb_amt > 0.001 {
            let (dl, dr) = self.fb_lp.process(self.fb_l, self.fb_r, 0.22);
            let (sl, _) = soft_limit(dl * fb_amt);
            let (sr, _) = soft_limit(dr * fb_amt);
            buffer.add_feedback(sl, sr, 0.85);
        }

        let (size_samples, samples_per_grain) = self.compute_timing(p, buffer.len());
        let max_g = p.max_grains.clamp(1, MAX_CLOUD_GRAINS);
        let spacing = (samples_per_grain * 0.996).max(1.0);
        self.spawn_counter -= 1.0;
        let mut spawned_now = 0usize;
        while self.spawn_counter <= 0.0 && spawned_now < 16 {
            self.spawn_grain(buffer, p, size_samples);
            let jitter = if p.spray <= 0.01 {
                1.0
            } else {
                0.97 + self.rng.next_f32() * 0.06
            };
            self.spawn_counter += (spacing * jitter).max(1.0);
            spawned_now += 1;
        }
        // Keep spawn accumulator tightly bounded when polyphony is saturated so voice count never drops
        if self.spawn_counter < -spacing {
            self.spawn_counter = 0.0;
        }

        let len_f = buffer.len() as f64;
        let mut sum_l = 0.0_f32;
        let mut sum_r = 0.0_f32;
        let mut active_count = 0usize;

        for g in self.grains.iter_mut() {
            if !g.active {
                continue;
            }
            let env = eval_grain_envelope(g.phase, g.env_attack, g.env_hold, g.env_curve);
            let (gl, gr) = buffer.read_abs_hermite(g.read_pos);
            sum_l += gl * env * g.pan_l;
            sum_r += gr * env * g.pan_r;
            g.amp = env;
            active_count += 1;

            g.read_pos += g.speed;
            if g.read_pos < 0.0 {
                g.read_pos += len_f;
            }
            if g.read_pos >= len_f || !g.read_pos.is_finite() {
                g.read_pos = 0.0;
            }

            g.phase += g.phase_inc;
            if g.phase >= 1.0 {
                g.active = false;
                g.amp = 0.0;
            }
        }

        let gain_comp = if active_count > 0 {
            1.0 / ((active_count as f32).sqrt() * 0.62 + 0.55)
        } else {
            1.0
        };
        let (out_l, out_r) = self.tilt.process(sum_l * gain_comp, sum_r * gain_comp, p.tone);

        self.fb_l = out_l;
        self.fb_r = out_r;

        let active_reported = active_count.min(max_g);
        self.vis_tick += 1;
        if self.vis_tick >= 256 {
            self.vis_tick = 0;
            telemetry
                .cloud_active_grains
                .store(active_reported as u32, Ordering::Relaxed);
            telemetry
                .cloud_playhead_norm
                .store(self.last_head_norm as f32, Ordering::Relaxed);
            let inv_len = 1.0 / len_f as f32;
            let mut slot = 0usize;
            for g in self.grains.iter() {
                if slot >= MAX_VIS_GRAINS {
                    break;
                }
                if g.active {
                    telemetry.grain_active[slot].store(true, Ordering::Relaxed);
                    telemetry.grain_pos[slot].store(g.read_pos as f32 * inv_len, Ordering::Relaxed);
                    telemetry.grain_amp[slot].store(g.amp, Ordering::Relaxed);
                    telemetry.grain_pitch[slot].store(g.pitch_norm, Ordering::Relaxed);
                    telemetry.grain_rev[slot].store(g.reverse, Ordering::Relaxed);
                    slot += 1;
                }
            }
            for i in slot..MAX_VIS_GRAINS {
                telemetry.grain_active[i].store(false, Ordering::Relaxed);
            }
        }

        (out_l, out_r)
    }
}
