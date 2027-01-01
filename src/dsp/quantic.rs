use crate::dsp::buffer::{StereoRingBuffer, BUFFER_SECONDS};
use crate::dsp::{eval_grain_envelope, semitones_to_ratio, FastRng, TiltFilter};
use crate::params::OfvGrainParams;
use crate::telemetry::{UiTelemetry, MAX_VIS_GRAINS};
use std::f32::consts::FRAC_PI_2;
use std::sync::atomic::Ordering;

pub const MAX_QUANTIC_GRAINS: usize = 64;

#[derive(Clone, Copy)]
struct QuanticGrain {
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

impl Default for QuanticGrain {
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
pub struct QuanticParamsSnapshot {
    pub playhead: f32,
    pub speed: f32,
    pub size_ms: f32,
    pub density: f32,
    pub jitter: f32,
    pub pitch: f32,
    pub pitch_jitter: f32,
    pub reverse: f32,
    pub spread: f32,
    pub tone: f32,
    pub env_attack: f32,
    pub env_hold: f32,
    pub env_curve: f32,
}

impl QuanticParamsSnapshot {
    pub fn from_params(p: &OfvGrainParams) -> Self {
        Self {
            playhead: p.quantic_playhead.smoothed.next(),
            speed: p.quantic_speed.value(),
            size_ms: p.quantic_size_ms.value(),
            density: p.quantic_density.value(),
            jitter: p.quantic_jitter.value(),
            pitch: p.quantic_pitch.value(),
            pitch_jitter: p.quantic_pitch_jitter.value(),
            reverse: p.quantic_reverse.value(),
            spread: p.quantic_spread.value(),
            tone: p.quantic_tone.value(),
            env_attack: p.quantic_env_attack.value(),
            env_hold: p.quantic_env_hold.value(),
            env_curve: p.quantic_env_curve.value(),
        }
    }
}

/// Real-time 0-latency parked-playhead granular engine.
/// Playhead stays parked permanently at `head_norm` when `speed == 0.0`,
/// completely independent from `CLOUD` and `STRETCH`.
pub struct QuanticEngine {
    grains: [QuanticGrain; MAX_QUANTIC_GRAINS],
    sample_rate: f32,
    head_norm: f64,
    last_param_playhead: f32,
    spawn_counter: f32,
    rng: FastRng,
    tilt: TiltFilter,
    vis_tick: usize,
}

impl QuanticEngine {
    pub fn new(sample_rate: f32) -> Self {
        let mut tilt = TiltFilter::default();
        tilt.set_sample_rate(sample_rate, 1000.0);
        Self {
            grains: [QuanticGrain::default(); MAX_QUANTIC_GRAINS],
            sample_rate: sample_rate.max(8000.0),
            head_norm: 0.25,
            last_param_playhead: 0.25,
            spawn_counter: 0.0,
            rng: FastRng::new(0x0A47_1C5E_ED42_9911),
            tilt,
            vis_tick: 0,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.tilt.set_sample_rate(self.sample_rate, 1000.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        for g in self.grains.iter_mut() {
            g.active = false;
        }
        self.spawn_counter = 0.0;
        self.tilt.reset();
    }

    #[inline]
    pub fn head_norm(&self) -> f64 {
        self.head_norm
    }

    #[inline]
    pub fn current_head_norm(&self) -> f64 {
        self.head_norm
    }

    #[inline]
    pub fn sync_head_to(&mut self, norm: f64) {
        self.head_norm = norm.rem_euclid(1.0);
        self.last_param_playhead = self.head_norm as f32;
    }

    fn spawn_grain(&mut self, buffer: &StereoRingBuffer, p: &QuanticParamsSnapshot) {
        let Some(slot) = self.grains.iter_mut().find(|g| !g.active) else {
            return;
        };

        let len_f = buffer.len() as f64;
        let size_samples = (p.size_ms * 0.001 * self.sample_rate)
            .clamp(192.0, (buffer.len() / 2) as f32);

        let eff_jitter = p.jitter.clamp(0.0, 1.0);
        let jit_offset = self.rng.next_bipolar() as f64 * eff_jitter as f64 * 0.16;
        let grain_norm = (self.head_norm + jit_offset).rem_euclid(1.0);

        let read_pos = if buffer.mode() == crate::dsp::buffer::BufferMode::Live
            && buffer.filled_samples() < buffer.len()
            && buffer.filled_samples() > 1024
        {
            let filled = buffer.filled_samples() as f64;
            let local_delay = grain_norm * (filled - 64.0).max(64.0);
            (buffer.write_idx() as f64 - local_delay).rem_euclid(len_f)
        } else {
            grain_norm * len_f
        };

        let p_jit = self.rng.next_bipolar() * p.pitch_jitter * 12.0;
        let total_st = (p.pitch + p_jit).clamp(-36.0, 36.0);
        let ratio = semitones_to_ratio(total_st) as f64;
        let rev = self.rng.next_f32() < p.reverse.clamp(0.0, 1.0);
        let speed = if rev { -ratio } else { ratio };

        let pan = 0.5 + self.rng.next_bipolar() * p.spread * 0.49;
        let angle = pan.clamp(0.0, 1.0) * FRAC_PI_2;

        *slot = QuanticGrain {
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
        buffer: &StereoRingBuffer,
        p: &QuanticParamsSnapshot,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let delta_param = p.playhead - self.last_param_playhead;
        if delta_param.abs() > 0.0001 {
            self.head_norm = p.playhead.clamp(0.0, 1.0) as f64;
            self.last_param_playhead = p.playhead;
        }

        if p.speed.abs() >= 0.01 {
            let norm_inc = (p.speed as f64) / (BUFFER_SECONDS as f64 * self.sample_rate as f64);
            self.head_norm = (self.head_norm + norm_inc).rem_euclid(1.0);
        }

        let eff_density = p.density.clamp(2.0, 88.0);
        let samples_per_grain = self.sample_rate / eff_density;
        self.spawn_counter -= 1.0;
        if self.spawn_counter <= 0.0 {
            self.spawn_grain(buffer, p);
            let jit = 0.85 + self.rng.next_f32() * 0.30;
            self.spawn_counter = (samples_per_grain * jit).max(48.0);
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

        self.vis_tick += 1;
        if self.vis_tick >= 128 {
            self.vis_tick = 0;
            telemetry
                .quantic_playhead_norm
                .store(self.head_norm as f32, Ordering::Relaxed);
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
