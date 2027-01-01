use crate::dsp::{
    hann_window, hermite, semitones_to_ratio, shaper_rate_to_beats, soft_limit,
    sync_div_to_seconds, wrap_buffer_pos_f32, wrap_buffer_pos_f64, FastRng, OnePoleLp, SvfStereo,
    TiltFilter,
};
use crate::params::{FurnaceBand, FurnaceMode, ModMode, ShaperRate, ShaperTarget, SyncDiv};
use crate::telemetry::{default_shaper_curve, UiTelemetry, SHAPER_POINTS};
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use std::sync::atomic::Ordering;

pub const POST_GRAIN_COUNT: usize = 24;
const DELAY_MAX_SECS: f32 = 2.0;
const MOD_BUF_LEN: usize = 4096;
const REV_LINES: usize = 8;
const REV_BASE_LENGTHS: [usize; REV_LINES] = [1483, 1787, 2081, 2411, 2791, 3167, 3559, 3989];

// ===== SERIALIZABLE PER-CARD PARAMETER STRUCTS =====

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FurnaceParams {
    pub mode: FurnaceMode,
    pub band: FurnaceBand,
    pub drive: f32,
    pub bias: f32,
    pub xover: f32,
    pub hicut: f32,
    pub feedback: f32,
    pub tone: f32,
    pub width: f32,
}

impl Default for FurnaceParams {
    fn default() -> Self {
        Self {
            mode: FurnaceMode::WarmTube,
            band: FurnaceBand::Full,
            drive: 0.42,
            bias: 0.0,
            xover: 360.0,
            hicut: 14000.0,
            feedback: 0.0,
            tone: 0.10,
            width: 1.10,
        }
    }
}

fn default_shaper_band() -> FurnaceBand {
    FurnaceBand::Full
}

fn default_shaper_res() -> f32 {
    0.25
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ShaperParams {
    pub rate: ShaperRate,
    pub target: ShaperTarget,
    pub depth: f32,
    pub smooth: f32,
    pub curve: [f32; SHAPER_POINTS],
    #[serde(default = "default_shaper_band")]
    pub band: FurnaceBand,
    #[serde(default = "default_shaper_res")]
    pub res_tone: f32,
}

impl Default for ShaperParams {
    fn default() -> Self {
        Self {
            rate: ShaperRate::D1_4,
            target: ShaperTarget::Volume,
            depth: 0.72,
            smooth: 0.22,
            curve: default_shaper_curve(),
            band: FurnaceBand::Full,
            res_tone: 0.25,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ReverbParams {
    pub size: f32,
    pub decay: f32,
    pub damp: f32,
    pub predelay_ms: f32,
    pub shimmer: f32,
    pub modulation: f32,
    pub lowcut: f32,
}

impl Default for ReverbParams {
    fn default() -> Self {
        Self {
            size: 0.68,
            decay: 0.62,
            damp: 0.42,
            predelay_ms: 18.0,
            shimmer: 0.22,
            modulation: 0.35,
            lowcut: 140.0,
        }
    }
}

fn default_delay_hz() -> f32 {
    4.0
}

/// Effective delay period in seconds for either rhythmic BPM Sync or free Hz mode.
#[inline]
pub fn effective_delay_seconds(
    sync: SyncDiv,
    hz_mode: bool,
    rate_hz: f32,
    time_ms: f32,
    bpm: f64,
) -> f32 {
    if hz_mode {
        (1.0 / rate_hz.clamp(0.5, 20.0)).clamp(0.02, 1.8)
    } else {
        sync_div_to_seconds(sync, bpm, (time_ms * 0.001).clamp(0.01, 1.5))
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DelayParams {
    pub time_ms: f32,
    pub sync: SyncDiv,
    pub feedback: f32,
    pub pingpong: f32,
    pub damp: f32,
    pub wow: f32,
    pub duck: f32,
    #[serde(default)]
    pub hz_mode: bool,
    #[serde(default = "default_delay_hz")]
    pub rate_hz: f32,
}

impl Default for DelayParams {
    fn default() -> Self {
        Self {
            time_ms: 375.0,
            sync: SyncDiv::D1_8,
            feedback: 0.48,
            pingpong: 0.65,
            damp: 0.38,
            wow: 0.25,
            duck: 0.20,
            hz_mode: false,
            rate_hz: 4.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GrainDelayParams {
    pub time_ms: f32,
    pub sync: SyncDiv,
    pub size_ms: f32,
    pub pitch: f32,
    pub feedback: f32,
    pub scatter: f32,
    pub reverse: f32,
    pub spread: f32,
    #[serde(default)]
    pub hz_mode: bool,
    #[serde(default = "default_delay_hz")]
    pub rate_hz: f32,
}

impl Default for GrainDelayParams {
    fn default() -> Self {
        Self {
            time_ms: 260.0,
            sync: SyncDiv::D1_8,
            size_ms: 90.0,
            pitch: 12.0,
            feedback: 0.36,
            scatter: 0.55,
            reverse: 0.25,
            spread: 0.82,
            hz_mode: false,
            rate_hz: 4.0,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ModSpaceParams {
    pub mode: ModMode,
    pub rate: f32,
    pub depth: f32,
    pub feedback: f32,
    pub tone: f32,
    pub width: f32,
}

impl Default for ModSpaceParams {
    fn default() -> Self {
        Self {
            mode: ModMode::Ensemble,
            rate: 0.75,
            depth: 0.52,
            feedback: 0.28,
            tone: 0.08,
            width: 1.25,
        }
    }
}

/// Pure transfer function for all 12 distortion topologies in the Furnace module.
#[inline]
pub fn eval_furnace_curve(x: f32, mode: FurnaceMode, drive: f32, bias: f32) -> f32 {
    let drv = drive.clamp(0.0, 1.0);
    let pre = 1.0 + drv * 13.0;
    let biased = x * pre + bias.clamp(-1.0, 1.0) * (0.2 + drv * 0.9);
    let raw = match mode {
        FurnaceMode::WarmTube => {
            let asym = biased + 0.22 * biased * biased / (1.0 + biased.abs());
            asym.tanh()
        }
        FurnaceMode::AnalogTape => (biased * 1.15).atan() * (2.0 / PI),
        FurnaceMode::DiodeClip => {
            let k = 1.0 + drv * 5.0;
            biased.signum() * (1.0 - (-biased.abs() * k).exp())
        }
        FurnaceMode::HardClip => biased.clamp(-1.0, 1.0),
        FurnaceMode::SineFold => (biased * 1.45).sin(),
        FurnaceMode::TriFold => {
            let u = (biased * 0.72 + 1.0).rem_euclid(4.0);
            if u < 2.0 { u - 1.0 } else { 3.0 - u }
        }
        FurnaceMode::FullRectify => (biased.abs() * 1.25).tanh() * 1.1 - 0.32 * (0.3 + drv * 0.7),
        FurnaceMode::HalfRectify => {
            let h = if biased > 0.0 { biased } else { biased * 0.14 };
            h.tanh()
        }
        FurnaceMode::BitCrush => {
            let folded = (biased * 1.15).tanh();
            let levels = (20.0 - drv * 16.5).max(2.0);
            (folded * levels).round() / levels
        }
        FurnaceMode::ScreamFuzz => {
            let s = (biased * 2.2).tanh();
            let snap = (biased * 4.5).sin() * 0.22 * drv;
            (s + snap).clamp(-1.0, 1.0)
        }
        FurnaceMode::SlewGrit => {
            let c = (biased * 0.85).clamp(-1.25, 1.25);
            (c - (c * c * c) * 0.21).tanh()
        }
        FurnaceMode::PhaseWarp => {
            (biased + (biased * PI * 0.85).sin() * (0.35 + drv * 0.55)).tanh()
        }
    };
    let comp = 1.0 / (1.0 + drv * 0.65);
    (raw * comp).clamp(-1.2, 1.2)
}

// ===== 1. FURNACE FX =====
pub struct FurnaceFx {
    sample_rate: f32,
    xover_l: f32,
    xover_r: f32,
    hicut: OnePoleLp,
    fb_l: f32,
    fb_r: f32,
    slew_l: f32,
    slew_r: f32,
    tilt: TiltFilter,
}

impl FurnaceFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let mut tilt = TiltFilter::default();
        tilt.set_sample_rate(sr, 1200.0);
        Self {
            sample_rate: sr,
            xover_l: 0.0,
            xover_r: 0.0,
            hicut: OnePoleLp::default(),
            fb_l: 0.0,
            fb_r: 0.0,
            slew_l: 0.0,
            slew_r: 0.0,
            tilt,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.tilt.set_sample_rate(self.sample_rate, 1200.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.xover_l = 0.0;
        self.xover_r = 0.0;
        self.hicut.reset();
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.slew_l = 0.0;
        self.slew_r = 0.0;
        self.tilt.reset();
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &FurnaceParams,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let fb = p.feedback.clamp(0.0, 0.72);
        let in_l = l + self.fb_l * fb;
        let in_r = r + self.fb_r * fb;

        let lvl = in_l.abs().max(in_r.abs()).clamp(0.0, 1.0);
        telemetry.furnace_in_level.store(lvl, Ordering::Relaxed);

        let xover_c = 1.0 - (-TAU * p.xover.clamp(60.0, 4000.0) / self.sample_rate).exp();
        self.xover_l += xover_c * (in_l - self.xover_l);
        self.xover_r += xover_c * (in_r - self.xover_r);
        let hi_l = in_l - self.xover_l;
        let hi_r = in_r - self.xover_r;

        let (proc_l, proc_r, clean_l, clean_r) = match p.band {
            FurnaceBand::Full => (in_l, in_r, 0.0, 0.0),
            FurnaceBand::Highs => (hi_l, hi_r, self.xover_l, self.xover_r),
            FurnaceBand::Lows => (self.xover_l, self.xover_r, hi_l, hi_r),
            FurnaceBand::Mids => (
                hi_l * 0.75 + self.xover_l * 0.25,
                hi_r * 0.75 + self.xover_r * 0.25,
                self.xover_l * 0.5,
                self.xover_r * 0.5,
            ),
        };

        let (mut dl, mut dr) = if p.mode == FurnaceMode::SlewGrit {
            let max_slew = 0.03 + (1.0 - p.drive) * 0.45;
            let pre = 1.0 + p.drive * 4.5;
            let tgt_l = (proc_l * pre + p.bias * 0.25).tanh();
            let tgt_r = (proc_r * pre + p.bias * 0.25).tanh();
            self.slew_l += (tgt_l - self.slew_l).clamp(-max_slew, max_slew);
            self.slew_r += (tgt_r - self.slew_r).clamp(-max_slew, max_slew);
            (self.slew_l, self.slew_r)
        } else {
            (
                eval_furnace_curve(proc_l, p.mode, p.drive, p.bias),
                eval_furnace_curve(proc_r, p.mode, p.drive, p.bias),
            )
        };

        let hc_c = 1.0 - (-TAU * p.hicut.clamp(1200.0, 18000.0) / self.sample_rate).exp();
        (dl, dr) = self.hicut.process(dl, dr, hc_c);

        self.fb_l = soft_limit(dl * 0.65).0;
        self.fb_r = soft_limit(dr * 0.65).0;

        let (tl, tr) = self.tilt.process(dl + clean_l, dr + clean_r, p.tone);
        let mid = 0.5 * (tl + tr);
        let side = 0.5 * (tl - tr) * p.width.clamp(0.0, 2.0);
        (mid + side, mid - side)
    }
}

// ===== 2. MULTI-MODE SHAPER FX (Vol, Half-Time, Time Warp, Reverse, Tape Stop, Filters, Pan, Width, Multiband) =====
pub struct ShaperFx {
    sample_rate: f32,
    free_phase: f64,
    prev_phase: f32,
    smooth_val: f32,
    svf: SvfStereo,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write_idx: usize,
    cycle_start: usize,
    prev_tail_pos: f64,
    tape_pos: f64,
    xover_l: f32,
    xover_r: f32,
    tilt: TiltFilter,
}

impl ShaperFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let len = ((sr * 4.5) as usize).max(16384);
        let mut tilt = TiltFilter::default();
        tilt.set_sample_rate(sr, 1200.0);
        Self {
            sample_rate: sr,
            free_phase: 0.0,
            prev_phase: 0.0,
            smooth_val: 1.0,
            svf: SvfStereo::default(),
            buf_l: vec![0.0; len],
            buf_r: vec![0.0; len],
            write_idx: 0,
            cycle_start: 0,
            prev_tail_pos: 0.0,
            tape_pos: 0.0,
            xover_l: 0.0,
            xover_r: 0.0,
            tilt,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let len = ((self.sample_rate * 4.5) as usize).max(16384);
        self.buf_l.resize(len, 0.0);
        self.buf_r.resize(len, 0.0);
        self.tilt.set_sample_rate(self.sample_rate, 1200.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.free_phase = 0.0;
        self.prev_phase = 0.0;
        self.smooth_val = 1.0;
        self.svf.reset();
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_idx = 0;
        self.cycle_start = 0;
        self.prev_tail_pos = 0.0;
        self.tape_pos = 0.0;
        self.xover_l = 0.0;
        self.xover_r = 0.0;
        self.tilt.reset();
    }

    #[inline]
    fn read_hermite(&self, pos: f64) -> (f32, f32) {
        let len = self.buf_l.len();
        if len < 4 {
            return (0.0, 0.0);
        }
        let (i1, frac) = wrap_buffer_pos_f64(pos, len);
        let i0 = if i1 == 0 { len - 1 } else { i1 - 1 };
        let i2 = if i1 + 1 >= len { 0 } else { i1 + 1 };
        let i3 = if i2 + 1 >= len { 0 } else { i2 + 1 };
        let l = hermite(self.buf_l[i0], self.buf_l[i1], self.buf_l[i2], self.buf_l[i3], frac);
        let r = hermite(self.buf_r[i0], self.buf_r[i1], self.buf_r[i2], self.buf_r[i3], frac);
        (
            if l.is_finite() { l } else { 0.0 },
            if r.is_finite() { r } else { 0.0 },
        )
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &ShaperParams,
        bpm: f64,
        pos_samples: Option<i64>,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        // Optional multiband split around 360 Hz (Full / Highs / Mids / Lows)
        let (proc_l, proc_r, clean_l, clean_r) = if p.band == FurnaceBand::Full {
            (l, r, 0.0, 0.0)
        } else {
            let xc = 1.0 - (-TAU * 360.0 / self.sample_rate).exp();
            self.xover_l += xc * (l - self.xover_l);
            self.xover_r += xc * (r - self.xover_r);
            let hi_l = l - self.xover_l;
            let hi_r = r - self.xover_r;
            match p.band {
                FurnaceBand::Full => (l, r, 0.0, 0.0),
                FurnaceBand::Highs => (hi_l, hi_r, self.xover_l, self.xover_r),
                FurnaceBand::Lows => (self.xover_l, self.xover_r, hi_l, hi_r),
                FurnaceBand::Mids => (
                    hi_l * 0.75 + self.xover_l * 0.25,
                    hi_r * 0.75 + self.xover_r * 0.25,
                    self.xover_l * 0.5,
                    self.xover_r * 0.5,
                ),
            }
        };

        let buf_len = self.buf_l.len();
        self.buf_l[self.write_idx] = if proc_l.is_finite() { proc_l } else { 0.0 };
        self.buf_r[self.write_idx] = if proc_r.is_finite() { proc_r } else { 0.0 };

        let cycle_beats = shaper_rate_to_beats(p.rate);
        let cycle_samples =
            (60.0 / bpm.clamp(20.0, 400.0) * cycle_beats * self.sample_rate as f64).max(256.0);
        let eff_cycle = cycle_samples.min((buf_len.saturating_sub(64)) as f64);

        let phase = if let Some(pos) = pos_samples {
            ((pos.max(0) as f64 % cycle_samples) / cycle_samples) as f32
        } else {
            self.free_phase += 1.0 / cycle_samples;
            if self.free_phase >= 1.0 {
                self.free_phase -= 1.0;
            }
            self.free_phase as f32
        };
        telemetry.shaper_phase.store(phase, Ordering::Relaxed);

        if phase < self.prev_phase - 0.25 {
            let (ti, tf) =
                wrap_buffer_pos_f64(self.cycle_start as f64 + eff_cycle * 0.5, buf_len);
            self.prev_tail_pos = ti as f64 + tf as f64;
            self.cycle_start = self.write_idx;
            self.tape_pos = 0.0;
        }
        self.prev_phase = phase;

        let safe_phase = if phase.is_finite() {
            phase.clamp(0.0, 0.9999)
        } else {
            0.0
        };
        let sp = safe_phase * SHAPER_POINTS as f32;
        let i0 = (sp as usize).min(SHAPER_POINTS - 1);
        let i1 = (i0 + 1) % SHAPER_POINTS;
        let f = sp - i0 as f32;
        let t = 0.5 - 0.5 * (f * PI).cos();
        let raw_val = p.curve[i0] + (p.curve[i1] - p.curve[i0]) * t;

        let smooth_coeff = 1.0 - (0.996 - (1.0 - p.smooth.clamp(0.0, 1.0)) * 0.14);
        self.smooth_val += smooth_coeff * (raw_val - self.smooth_val);
        let depth = p.depth.clamp(0.0, 1.0);
        let res_tone = p.res_tone.clamp(0.0, 1.0);
        let val = 1.0 - depth * (1.0 - self.smooth_val);
        let fade_frac = (0.015 + p.smooth.clamp(0.0, 1.0) * 0.14).clamp(0.01, 0.22);

        let (mut ol, mut or) = match p.target {
            ShaperTarget::Volume => {
                let (tl, tr) = self.tilt.process(proc_l * val, proc_r * val, (res_tone - 0.5) * 0.8);
                (tl, tr)
            }
            ShaperTarget::HalfTime => {
                let cur_pos = self.cycle_start as f64 + safe_phase as f64 * eff_cycle * 0.5;
                let (mut hl, mut hr) = self.read_hermite(cur_pos);
                if safe_phase < fade_frac {
                    let (tl, tr) = self.read_hermite(self.prev_tail_pos);
                    let (ti, tf) = wrap_buffer_pos_f64(self.prev_tail_pos + 0.5, buf_len);
                    self.prev_tail_pos = ti as f64 + tf as f64;
                    let x = (safe_phase / fade_frac).clamp(0.0, 1.0);
                    let g_in = (x * FRAC_PI_2).sin();
                    let g_out = (x * FRAC_PI_2).cos();
                    hl = hl * g_in + tl * g_out;
                    hr = hr * g_in + tr * g_out;
                }
                let mix = (depth * self.smooth_val).clamp(0.0, 1.0);
                let (tl, tr) = self.tilt.process(hl, hr, (res_tone - 0.5) * 0.6);
                (
                    proc_l * (1.0 - mix) + tl * mix,
                    proc_r * (1.0 - mix) + tr * mix,
                )
            }
            ShaperTarget::TimeWarp => {
                let delay = (1.0 - self.smooth_val).clamp(0.0, 1.0) * depth * (eff_cycle * 0.5) as f32;
                let read_pos = self.write_idx as f64 - 2.0 - delay as f64;
                let (wl, wr) = self.read_hermite(read_pos);
                let mix = (depth * 0.95).clamp(0.0, 1.0);
                (
                    proc_l * (1.0 - mix) + wl * mix,
                    proc_r * (1.0 - mix) + wr * mix,
                )
            }
            ShaperTarget::Reverse => {
                let read_pos = self.cycle_start as f64 - safe_phase as f64 * eff_cycle;
                let (mut rl, mut rr) = self.read_hermite(read_pos);
                let win = if safe_phase < fade_frac {
                    (safe_phase / fade_frac * FRAC_PI_2).sin()
                } else if safe_phase > 1.0 - fade_frac {
                    ((1.0 - safe_phase) / fade_frac * FRAC_PI_2).sin()
                } else {
                    1.0
                };
                rl *= win;
                rr *= win;
                let mix = (depth * self.smooth_val).clamp(0.0, 1.0);
                (
                    proc_l * (1.0 - mix) + rl * mix,
                    proc_r * (1.0 - mix) + rr * mix,
                )
            }
            ShaperTarget::TapeStop => {
                let curve_pow = 1.15 + res_tone * 2.0;
                let speed = (1.0 - safe_phase).clamp(0.0, 1.0).powf(curve_pow);
                self.tape_pos += speed as f64;
                let read_pos = self.cycle_start as f64 + self.tape_pos.min(eff_cycle);
                let (mut sl, mut sr) = self.read_hermite(read_pos);
                let env = (speed * 2.5).clamp(0.0, 1.0);
                sl *= env;
                sr *= env;
                let mix = (depth * self.smooth_val).clamp(0.0, 1.0);
                (
                    proc_l * (1.0 - mix) + sl * mix,
                    proc_r * (1.0 - mix) + sr * mix,
                )
            }
            ShaperTarget::Filter => {
                let cutoff = 95.0 * (18000.0_f32 / 95.0).powf(val.clamp(0.0, 1.0));
                let q = (0.08 + res_tone * 0.72).clamp(0.05, 0.85);
                self.svf.set_params(self.sample_rate, cutoff, q);
                self.svf.process_lp(proc_l, proc_r)
            }
            ShaperTarget::FilterHp => {
                let cutoff = 95.0 * (14000.0_f32 / 95.0).powf((1.0 - val).clamp(0.0, 1.0));
                let q = (0.08 + res_tone * 0.72).clamp(0.05, 0.85);
                self.svf.set_params(self.sample_rate, cutoff, q);
                self.svf.process_hp(proc_l, proc_r)
            }
            ShaperTarget::FilterBp => {
                let cutoff = 140.0 * (12000.0_f32 / 140.0).powf(val.clamp(0.0, 1.0));
                let q = (0.14 + res_tone * 0.72).clamp(0.08, 0.88);
                self.svf.set_params(self.sample_rate, cutoff, q);
                let (bl, br) = self.svf.process_bp(proc_l, proc_r);
                (bl * 1.35, br * 1.35)
            }
            ShaperTarget::Pan => {
                let pan = (0.5 + (self.smooth_val - 0.5) * depth).clamp(0.0, 1.0);
                let ang = pan * FRAC_PI_2;
                (proc_l * ang.cos() * 1.35, proc_r * ang.sin() * 1.35)
            }
            ShaperTarget::Width => {
                let mid = 0.5 * (proc_l + proc_r);
                let side = 0.5 * (proc_l - proc_r) * (val * 2.2);
                (mid + side, mid - side)
            }
            ShaperTarget::VolFilter => {
                let v_l = proc_l * (0.25 + 0.75 * val);
                let v_r = proc_r * (0.25 + 0.75 * val);
                let cutoff = 120.0 * (18000.0_f32 / 120.0).powf(val.clamp(0.0, 1.0));
                let q = (0.08 + res_tone * 0.65).clamp(0.05, 0.82);
                self.svf.set_params(self.sample_rate, cutoff, q);
                self.svf.process_lp(v_l, v_r)
            }
        };

        self.write_idx += 1;
        if self.write_idx >= buf_len {
            self.write_idx = 0;
        }

        if !ol.is_finite() {
            ol = 0.0;
        }
        if !or.is_finite() {
            or = 0.0;
        }
        (ol + clean_l, or + clean_r)
    }
}

// ===== 3. REVERB FX (8-line FDN + shimmer) =====
pub struct ReverbFx {
    sample_rate: f32,
    predelay_l: Vec<f32>,
    predelay_r: Vec<f32>,
    pre_write: usize,
    lines: [Vec<f32>; REV_LINES],
    pos: [usize; REV_LINES],
    lp: [f32; REV_LINES],
    hp_l: f32,
    hp_r: f32,
    mod_phase: f32,
    shim_buf_l: Vec<f32>,
    shim_buf_r: Vec<f32>,
    shim_write: usize,
    shim_phase: f32,
}

impl ReverbFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let pre_len = ((sr * 0.14) as usize).max(2048);
        let sr_ratio = sr / 44100.0;
        let lines = std::array::from_fn(|i| {
            vec![0.0; ((REV_BASE_LENGTHS[i] as f32 * sr_ratio) as usize).max(256)]
        });
        let shim_len = ((sr * 0.25) as usize).max(4096);
        Self {
            sample_rate: sr,
            predelay_l: vec![0.0; pre_len],
            predelay_r: vec![0.0; pre_len],
            pre_write: 0,
            lines,
            pos: [0; REV_LINES],
            lp: [0.0; REV_LINES],
            hp_l: 0.0,
            hp_r: 0.0,
            mod_phase: 0.0,
            shim_buf_l: vec![0.0; shim_len],
            shim_buf_r: vec![0.0; shim_len],
            shim_write: 0,
            shim_phase: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let pre_len = ((self.sample_rate * 0.14) as usize).max(2048);
        self.predelay_l.resize(pre_len, 0.0);
        self.predelay_r.resize(pre_len, 0.0);
        let sr_ratio = self.sample_rate / 44100.0;
        for i in 0..REV_LINES {
            self.lines[i].resize(((REV_BASE_LENGTHS[i] as f32 * sr_ratio) as usize).max(256), 0.0);
        }
        let shim_len = ((self.sample_rate * 0.25) as usize).max(4096);
        self.shim_buf_l.resize(shim_len, 0.0);
        self.shim_buf_r.resize(shim_len, 0.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.predelay_l.fill(0.0);
        self.predelay_r.fill(0.0);
        self.pre_write = 0;
        for line in self.lines.iter_mut() {
            line.fill(0.0);
        }
        self.pos = [0; REV_LINES];
        self.lp = [0.0; REV_LINES];
        self.hp_l = 0.0;
        self.hp_r = 0.0;
        self.shim_buf_l.fill(0.0);
        self.shim_buf_r.fill(0.0);
        self.shim_write = 0;
        self.shim_phase = 0.0;
    }

    #[inline]
    pub fn process_sample(&mut self, l: f32, r: f32, p: &ReverbParams) -> (f32, f32) {
        let pre_len = self.predelay_l.len();
        let pre_samps = ((p.predelay_ms * 0.001 * self.sample_rate) as usize).min(pre_len - 2);
        let pre_ridx = (self.pre_write + pre_len - pre_samps) % pre_len;
        let mut xl = self.predelay_l[pre_ridx];
        let mut xr = self.predelay_r[pre_ridx];
        self.predelay_l[self.pre_write] = l;
        self.predelay_r[self.pre_write] = r;
        self.pre_write = (self.pre_write + 1) % pre_len;

        let hp_c = 1.0 - (-TAU * p.lowcut.clamp(40.0, 800.0) / self.sample_rate).exp();
        self.hp_l += hp_c * (xl - self.hp_l);
        self.hp_r += hp_c * (xr - self.hp_r);
        xl -= self.hp_l;
        xr -= self.hp_r;

        let shim_len = self.shim_buf_l.len();
        let (idx_a, _) =
            wrap_buffer_pos_f32(self.shim_write as f32 + self.shim_phase * shim_len as f32, shim_len);
        let (idx_b, _) = wrap_buffer_pos_f32(idx_a as f32 + shim_len as f32 * 0.5, shim_len);
        let w_a = hann_window(self.shim_phase);
        let w_b = hann_window((self.shim_phase + 0.5) % 1.0);
        let shim_l = self.shim_buf_l[idx_a] * w_a + self.shim_buf_l[idx_b] * w_b;
        let shim_r = self.shim_buf_r[idx_a] * w_a + self.shim_buf_r[idx_b] * w_b;
        self.shim_phase = (self.shim_phase + 1.0 / (shim_len as f32)) % 1.0;

        self.mod_phase = (self.mod_phase + 0.28 / self.sample_rate) % 1.0;
        let mod_s = (TAU * self.mod_phase).sin() * p.modulation * 6.0;
        let damp_c = (1.0 - p.damp.clamp(0.0, 0.94) * 0.85).clamp(0.06, 1.0);
        let decay_gain = (0.42 + p.decay.clamp(0.1, 1.0) * 0.54).clamp(0.1, 0.965);
        let size_scale = (0.35 + p.size.clamp(0.1, 1.0) * 0.65).clamp(0.25, 1.0);

        let mut taps = [0.0_f32; REV_LINES];
        let mut sum = 0.0_f32;
        for i in 0..REV_LINES {
            let line = &self.lines[i];
            let len = line.len();
            let tap_delay = ((len as f32 * size_scale) + if i & 1 == 0 { mod_s } else { -mod_s })
                .clamp(32.0, (len - 2) as f32);
            let (rpos, _) = wrap_buffer_pos_f32(self.pos[i] as f32 - tap_delay, len);
            let raw = line[rpos];
            self.lp[i] += damp_c * (raw - self.lp[i]);
            taps[i] = self.lp[i];
            sum += taps[i];
        }

        let avg = sum * (2.0 / REV_LINES as f32);
        let inject_l = (xl + shim_l * p.shimmer * 0.55) * 0.35;
        let inject_r = (xr + shim_r * p.shimmer * 0.55) * 0.35;

        let mut out_l = 0.0_f32;
        let mut out_r = 0.0_f32;
        for i in 0..REV_LINES {
            let inj = if i & 1 == 0 { inject_l } else { inject_r };
            let next_val = (inj + (taps[i] - avg) * decay_gain).clamp(-2.0, 2.0);
            let pos = self.pos[i];
            self.lines[i][pos] = next_val;
            self.pos[i] = (pos + 1) % self.lines[i].len();
            if i < 4 { out_l += taps[i]; } else { out_r += taps[i]; }
        }

        out_l *= 0.42;
        out_r *= 0.42;
        self.shim_buf_l[self.shim_write] = (out_l * 0.8 + xl * 0.2).clamp(-1.5, 1.5);
        self.shim_buf_r[self.shim_write] = (out_r * 0.8 + xr * 0.2).clamp(-1.5, 1.5);
        self.shim_write = (self.shim_write + 1) % shim_len;
        (out_l, out_r)
    }
}

// ===== 4. DELAY FX (Tape / Ping-Pong / Ducking — pure wet output!) =====
pub struct DelayFx {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    len: usize,
    write: usize,
    lp: OnePoleLp,
    lfo_phase: f32,
    duck_env: f32,
    pulse_ctr: f32,
}

impl DelayFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let len = ((sr * DELAY_MAX_SECS) as usize).max(16384);
        Self {
            sample_rate: sr,
            buf_l: vec![0.0; len],
            buf_r: vec![0.0; len],
            len,
            write: 0,
            lp: OnePoleLp::default(),
            lfo_phase: 0.0,
            duck_env: 0.0,
            pulse_ctr: 0.0,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let new_len = ((self.sample_rate * DELAY_MAX_SECS) as usize).max(16384);
        self.buf_l.resize(new_len, 0.0);
        self.buf_r.resize(new_len, 0.0);
        self.len = new_len;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write = 0;
        self.lp.reset();
        self.duck_env = 0.0;
        self.pulse_ctr = 0.0;
    }

    /// Returns **100% pure wet** delayed signal so the rack's `mix` knob blends
    /// strictly `dry * (1 - mix) + wet * mix` (`100%` = zero dry bleed, `50%` = 50/50).
    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &DelayParams,
        bpm: f64,
        slot_idx: usize,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let delay_sec = effective_delay_seconds(p.sync, p.hz_mode, p.rate_hz, p.time_ms, bpm);
        telemetry.store_slot_delay_sec(slot_idx, delay_sec);

        self.lfo_phase = (self.lfo_phase + 0.42 / self.sample_rate) % 1.0;
        let wow = (TAU * self.lfo_phase).sin() * p.wow * 0.0028 * self.sample_rate;
        let delay_samps = (delay_sec * self.sample_rate + wow).clamp(16.0, (self.len - 8) as f32);

        let (i0, t) = wrap_buffer_pos_f64(self.write as f64 - delay_samps as f64, self.len);
        let im1 = if i0 == 0 { self.len - 1 } else { i0 - 1 };
        let i1 = (i0 + 1) % self.len;
        let i2 = (i0 + 2) % self.len;
        let raw_l = hermite(self.buf_l[im1], self.buf_l[i0], self.buf_l[i1], self.buf_l[i2], t);
        let raw_r = hermite(self.buf_r[im1], self.buf_r[i0], self.buf_r[i1], self.buf_r[i2], t);

        let damp_coeff = (1.0 - p.damp.clamp(0.0, 0.96) * 0.88).clamp(0.05, 1.0);
        let (dl, dr) = self.lp.process(raw_l, raw_r, damp_coeff);

        let fb = p.feedback.clamp(0.0, 0.94);
        let pp = p.pingpong.clamp(0.0, 1.0);
        let fb_l = dl * (1.0 - pp) + dr * pp;
        let fb_r = dr * (1.0 - pp) + dl * pp;
        self.buf_l[self.write] = soft_limit(l + fb_l * fb).0;
        self.buf_r[self.write] = soft_limit(r + fb_r * fb).0;
        self.write = (self.write + 1) % self.len;

        let mag = l.abs().max(r.abs());
        if mag > self.duck_env {
            self.duck_env = self.duck_env * 0.94 + mag * 0.06;
        } else {
            self.duck_env = self.duck_env * 0.9992 + mag * 0.0008;
        }
        let duck_gain = (1.0 - self.duck_env * p.duck * 2.2).clamp(0.18, 1.0);
        let wet_l = dl * duck_gain;
        let wet_r = dr * duck_gain;

        // Emit border water-ripple pulse each delay echo period when audible energy flows
        self.pulse_ctr -= 1.0;
        if self.pulse_ctr <= 0.0 {
            let energy = wet_l.abs().max(wet_r.abs()).max(mag * 0.65);
            if energy > 0.012 {
                telemetry.trigger_slot_pulse(slot_idx, (energy * 1.4).clamp(0.25, 1.0));
            }
            self.pulse_ctr = delay_samps.max((self.sample_rate * 0.09).max(1200.0));
        }

        (wet_l, wet_r)
    }
}

// ===== 5. GRAIN DELAY FX (24 grains) =====
#[derive(Clone, Copy, Default)]
struct PostGrain {
    active: bool,
    read_pos: f64,
    speed: f64,
    phase: f32,
    phase_inc: f32,
    pan_l: f32,
    pan_r: f32,
}

pub struct GrainDelayFx {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    len: usize,
    write: usize,
    spawn_ctr: f32,
    pulse_cooldown: f32,
    fb_l: f32,
    fb_r: f32,
    lp: OnePoleLp,
    grains: [PostGrain; POST_GRAIN_COUNT],
    rng: FastRng,
}

impl GrainDelayFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let len = ((sr * 1.5) as usize).max(12288);
        Self {
            sample_rate: sr,
            buf_l: vec![0.0; len],
            buf_r: vec![0.0; len],
            len,
            write: 0,
            spawn_ctr: 0.0,
            pulse_cooldown: 0.0,
            fb_l: 0.0,
            fb_r: 0.0,
            lp: OnePoleLp::default(),
            grains: [PostGrain::default(); POST_GRAIN_COUNT],
            rng: FastRng::new(0x9057_62A1_BEEF_1337),
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let new_len = ((self.sample_rate * 1.5) as usize).max(12288);
        self.buf_l.resize(new_len, 0.0);
        self.buf_r.resize(new_len, 0.0);
        self.len = new_len;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write = 0;
        self.spawn_ctr = 0.0;
        self.pulse_cooldown = 0.0;
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        self.lp.reset();
        for g in self.grains.iter_mut() {
            g.active = false;
        }
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &GrainDelayParams,
        bpm: f64,
        slot_idx: usize,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let (fl, fr) = self.lp.process(self.fb_l, self.fb_r, 0.25);
        let fb = p.feedback.clamp(0.0, 0.86);
        self.buf_l[self.write] = (l + fl * fb).clamp(-2.0, 2.0);
        self.buf_r[self.write] = (r + fr * fb).clamp(-2.0, 2.0);
        self.write = (self.write + 1) % self.len;

        let delay_sec = effective_delay_seconds(p.sync, p.hz_mode, p.rate_hz, p.time_ms, bpm);
        telemetry.store_slot_delay_sec(slot_idx, delay_sec);
        let base_delay = (delay_sec * self.sample_rate).clamp(128.0, (self.len - 512) as f32);
        let size_samples = (p.size_ms * 0.001 * self.sample_rate).clamp(256.0, (self.len / 2) as f32);

        if self.pulse_cooldown > 0.0 {
            self.pulse_cooldown -= 1.0;
        }
        self.spawn_ctr -= 1.0;
        if self.spawn_ctr <= 0.0 {
            if let Some(slot) = self.grains.iter_mut().find(|g| !g.active) {
                let ratio = semitones_to_ratio(p.pitch) as f64;
                let rev = self.rng.next_f32() < p.reverse.clamp(0.0, 1.0);
                let scatter = self.rng.next_bipolar() * p.scatter * 0.45 * base_delay;
                let delay = (base_delay + scatter).clamp(128.0, (self.len - 64) as f32);
                let len_f = self.len as f64;
                let start = (self.write as f64 - delay as f64).rem_euclid(len_f);
                let pan = (0.5 + self.rng.next_bipolar() * p.spread * 0.48).clamp(0.0, 1.0) * FRAC_PI_2;
                *slot = PostGrain {
                    active: true,
                    read_pos: start,
                    speed: if rev { -ratio } else { ratio },
                    phase: 0.0,
                    phase_inc: 1.0 / size_samples,
                    pan_l: pan.cos(),
                    pan_r: pan.sin(),
                };
                if self.pulse_cooldown <= 0.0 {
                    let energy = l.abs().max(r.abs()).max(self.fb_l.abs()).max(self.fb_r.abs());
                    if energy > 0.012 {
                        telemetry.trigger_slot_pulse(slot_idx, (energy * 1.4).clamp(0.25, 1.0));
                        self.pulse_cooldown = (self.sample_rate * 0.095).max(1600.0);
                    }
                }
            }
            self.spawn_ctr = (size_samples * 0.24).max(80.0);
        }

        let len_f = self.len as f64;
        let mut gl_sum = 0.0_f32;
        let mut gr_sum = 0.0_f32;
        let mut count = 0usize;
        for g in self.grains.iter_mut() {
            if !g.active {
                continue;
            }
            let (i0, t) = wrap_buffer_pos_f64(g.read_pos, self.len);
            let im1 = if i0 == 0 { self.len - 1 } else { i0 - 1 };
            let i1 = (i0 + 1) % self.len;
            let i2 = (i0 + 2) % self.len;
            let sl = hermite(self.buf_l[im1], self.buf_l[i0], self.buf_l[i1], self.buf_l[i2], t);
            let sr = hermite(self.buf_r[im1], self.buf_r[i0], self.buf_r[i1], self.buf_r[i2], t);
            let env = hann_window(g.phase);
            gl_sum += sl * env * g.pan_l;
            gr_sum += sr * env * g.pan_r;
            count += 1;
            g.read_pos = (g.read_pos + g.speed).rem_euclid(len_f);
            g.phase += g.phase_inc;
            if g.phase >= 1.0 {
                g.active = false;
            }
        }
        let norm = if count > 0 { 1.0 / (count as f32).sqrt() } else { 1.0 };
        let wl = gl_sum * norm;
        let wr = gr_sum * norm;
        self.fb_l = wl;
        self.fb_r = wr;
        (wl, wr)
    }
}

// ===== 6. MOD / SPACE FX =====
#[derive(Clone, Copy, Default)]
struct Allpass1 {
    z1: f32,
}

impl Allpass1 {
    #[inline]
    fn process(&mut self, x: f32, a: f32) -> f32 {
        let y = -a * x + self.z1;
        self.z1 = x + a * y;
        y
    }
    fn reset(&mut self) {
        self.z1 = 0.0;
    }
}

pub struct ModSpaceFx {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    write: usize,
    phase: f32,
    fb_l: f32,
    fb_r: f32,
    phaser_l: [Allpass1; 4],
    phaser_r: [Allpass1; 4],
    tilt: TiltFilter,
}

impl ModSpaceFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let mut tilt = TiltFilter::default();
        tilt.set_sample_rate(sr, 1400.0);
        Self {
            sample_rate: sr,
            buf_l: vec![0.0; MOD_BUF_LEN],
            buf_r: vec![0.0; MOD_BUF_LEN],
            write: 0,
            phase: 0.0,
            fb_l: 0.0,
            fb_r: 0.0,
            phaser_l: [Allpass1::default(); 4],
            phaser_r: [Allpass1::default(); 4],
            tilt,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.tilt.set_sample_rate(self.sample_rate, 1400.0);
        self.reset();
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write = 0;
        self.phase = 0.0;
        self.fb_l = 0.0;
        self.fb_r = 0.0;
        for ap in self.phaser_l.iter_mut().chain(self.phaser_r.iter_mut()) {
            ap.reset();
        }
        self.tilt.reset();
    }

    #[inline]
    fn read_delay(&self, delay_samples: f32, right: bool) -> f32 {
        let len_f = MOD_BUF_LEN as f32;
        let d = if delay_samples.is_finite() {
            delay_samples
        } else {
            1.0
        };
        let (i0, t) = wrap_buffer_pos_f32(
            self.write as f32 - d.clamp(1.0, len_f - 4.0),
            MOD_BUF_LEN,
        );
        let mask = MOD_BUF_LEN - 1;
        let buf = if right { &self.buf_r } else { &self.buf_l };
        hermite(buf[i0.wrapping_sub(1) & mask], buf[i0], buf[(i0 + 1) & mask], buf[(i0 + 2) & mask], t)
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &ModSpaceParams,
        slot_idx: usize,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let mask = MOD_BUF_LEN - 1;
        let fb = p.feedback.clamp(0.0, 0.85);
        self.buf_l[self.write] = (l + self.fb_l * fb).clamp(-2.0, 2.0);
        self.buf_r[self.write] = (r + self.fb_r * fb).clamp(-2.0, 2.0);

        self.phase = (self.phase + p.rate / self.sample_rate) % 1.0;
        telemetry.store_slot_mod_phase(slot_idx, self.phase);
        let s1 = (TAU * self.phase).sin();
        let s2 = (TAU * (self.phase + 0.333)).sin();
        let s3 = (TAU * (self.phase + 0.666)).sin();
        let c1 = (TAU * self.phase).cos();
        let depth = p.depth.clamp(0.0, 1.0);
        let ms = self.sample_rate * 0.001;

        let (mut wl, mut wr) = match p.mode {
            ModMode::Chorus => {
                let dl = (14.0 + s1 * depth * 7.5) * ms;
                let dr = (14.0 + c1 * depth * 7.5) * ms;
                (self.read_delay(dl, false), self.read_delay(dr, true))
            }
            ModMode::Ensemble => {
                let l1 = self.read_delay((11.0 + s1 * depth * 5.5) * ms, false);
                let l2 = self.read_delay((18.0 + s2 * depth * 6.5) * ms, false);
                let r1 = self.read_delay((12.0 + s2 * depth * 5.5) * ms, true);
                let r2 = self.read_delay((19.0 + s3 * depth * 6.5) * ms, true);
                (0.5 * (l1 + l2), 0.5 * (r1 + r2))
            }
            ModMode::Flanger => {
                let dl = (2.8 + s1 * depth * 2.2) * ms;
                let dr = (2.8 + c1 * depth * 2.2) * ms;
                (self.read_delay(dl, false), self.read_delay(dr, true))
            }
            ModMode::Phaser => {
                let fc_l = 280.0 + (s1 * 0.5 + 0.5) * depth * 2600.0;
                let fc_r = 280.0 + (c1 * 0.5 + 0.5) * depth * 2600.0;
                let al = ((PI * fc_l / self.sample_rate).tan() - 1.0) / ((PI * fc_l / self.sample_rate).tan() + 1.0);
                let ar = ((PI * fc_r / self.sample_rate).tan() - 1.0) / ((PI * fc_r / self.sample_rate).tan() + 1.0);
                let mut xl = l + self.fb_l * fb * 0.7;
                let mut xr = r + self.fb_r * fb * 0.7;
                for ap in self.phaser_l.iter_mut() { xl = ap.process(xl, al); }
                for ap in self.phaser_r.iter_mut() { xr = ap.process(xr, ar); }
                (xl, xr)
            }
            ModMode::HaasWide => {
                let dl = (0.5 + depth * 0.5) * ms;
                let dr = (6.0 + depth * 18.0) * ms;
                (self.read_delay(dl, false), self.read_delay(dr, true))
            }
        };

        self.fb_l = wl * 0.7;
        self.fb_r = wr * 0.7;
        self.write = (self.write + 1) & mask;

        (wl, wr) = self.tilt.process(wl, wr, p.tone);
        let mid = 0.5 * (wl + wr);
        let side = 0.5 * (wl - wr) * p.width.clamp(0.0, 2.0);
        (mid + side, mid - side)
    }
}
