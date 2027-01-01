pub mod buffer;
pub mod cloud;
pub mod databend;
pub mod eq5;
pub mod fx_extra;
pub mod midi;
pub mod mod_matrix;
pub mod oversampling;
pub mod post;
pub mod quantic;
pub mod rack;
pub mod recorder;
pub mod stretch;
#[cfg(test)]
mod tests;

use crate::params::{GrainEnvPreset, PitchScale, ShaperRate, SyncDiv};
use std::f32::consts::PI;

/// Fast allocation-free xorshift64* PRNG for real-time audio.
#[derive(Clone, Copy)]
pub struct FastRng {
    state: u64,
}

impl FastRng {
    pub fn new(seed: u64) -> Self {
        Self {
            state: if seed == 0 { 0x9E37_79B9_7F4A_7C15 } else { seed },
        }
    }

    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        let mut x = self.state;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.state = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    #[inline]
    pub fn next_f32(&mut self) -> f32 {
        ((self.next_u64() >> 40) as f32) * (1.0 / (1u64 << 24) as f32)
    }

    #[inline]
    pub fn next_bipolar(&mut self) -> f32 {
        self.next_f32() * 2.0 - 1.0
    }
}

/// Stereo DC blocker (1-pole HPF at ~18 Hz).
#[derive(Clone, Copy, Default)]
pub struct DcBlocker {
    x1_l: f32,
    y1_l: f32,
    x1_r: f32,
    y1_r: f32,
    r: f32,
}

impl DcBlocker {
    pub fn set_sample_rate(&mut self, sr: f32) {
        let cutoff = 18.0_f32;
        self.r = (-2.0 * PI * cutoff / sr.max(8000.0)).exp();
    }

    pub fn reset(&mut self) {
        self.x1_l = 0.0;
        self.y1_l = 0.0;
        self.x1_r = 0.0;
        self.y1_r = 0.0;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let yl = l - self.x1_l + self.r * self.y1_l;
        self.x1_l = l;
        self.y1_l = if yl.is_finite() { yl } else { 0.0 };

        let yr = r - self.x1_r + self.r * self.y1_r;
        self.x1_r = r;
        self.y1_r = if yr.is_finite() { yr } else { 0.0 };

        (self.y1_l, self.y1_r)
    }
}

/// Cytomic (Andrew Simper) TPT State Variable Filter — unconditionally stable under audio-rate modulation.
#[derive(Clone, Copy, Default)]
pub struct SvfStereo {
    ic1_l: f32,
    ic2_l: f32,
    ic1_r: f32,
    ic2_r: f32,
    a1: f32,
    a2: f32,
    a3: f32,
    k: f32,
}

impl SvfStereo {
    pub fn reset(&mut self) {
        self.ic1_l = 0.0;
        self.ic2_l = 0.0;
        self.ic1_r = 0.0;
        self.ic2_r = 0.0;
    }

    #[inline]
    pub fn set_params(&mut self, sr: f32, cutoff_hz: f32, resonance: f32) {
        let fc = cutoff_hz.clamp(25.0, (sr * 0.44).max(100.0));
        let g = (PI * fc / sr.max(8000.0)).tan();
        let q = 0.55 + resonance.clamp(0.0, 0.94) * 7.5;
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        self.a1 = a1;
        self.a2 = a2;
        self.a3 = a3;
        self.k = k;
    }

    #[inline]
    pub fn process_lp(&mut self, l: f32, r: f32) -> (f32, f32) {
        let v3_l = l - self.ic2_l;
        let v1_l = self.a1 * self.ic1_l + self.a2 * v3_l;
        let v2_l = self.ic2_l + self.a2 * self.ic1_l + self.a3 * v3_l;
        self.ic1_l = 2.0 * v1_l - self.ic1_l;
        self.ic2_l = 2.0 * v2_l - self.ic2_l;

        let v3_r = r - self.ic2_r;
        let v1_r = self.a1 * self.ic1_r + self.a2 * v3_r;
        let v2_r = self.ic2_r + self.a2 * self.ic1_r + self.a3 * v3_r;
        self.ic1_r = 2.0 * v1_r - self.ic1_r;
        self.ic2_r = 2.0 * v2_r - self.ic2_r;

        (v2_l, v2_r)
    }

    #[inline]
    pub fn process_hp(&mut self, l: f32, r: f32) -> (f32, f32) {
        let v3_l = l - self.ic2_l;
        let v1_l = self.a1 * self.ic1_l + self.a2 * v3_l;
        let v2_l = self.ic2_l + self.a2 * self.ic1_l + self.a3 * v3_l;
        self.ic1_l = 2.0 * v1_l - self.ic1_l;
        self.ic2_l = 2.0 * v2_l - self.ic2_l;
        let hp_l = l - self.k * v1_l - v2_l;

        let v3_r = r - self.ic2_r;
        let v1_r = self.a1 * self.ic1_r + self.a2 * v3_r;
        let v2_r = self.ic2_r + self.a2 * self.ic1_r + self.a3 * v3_r;
        self.ic1_r = 2.0 * v1_r - self.ic1_r;
        self.ic2_r = 2.0 * v2_r - self.ic2_r;
        let hp_r = r - self.k * v1_r - v2_r;

        (hp_l, hp_r)
    }

    #[inline]
    pub fn process_bp(&mut self, l: f32, r: f32) -> (f32, f32) {
        let v3_l = l - self.ic2_l;
        let v1_l = self.a1 * self.ic1_l + self.a2 * v3_l;
        let v2_l = self.ic2_l + self.a2 * self.ic1_l + self.a3 * v3_l;
        self.ic1_l = 2.0 * v1_l - self.ic1_l;
        self.ic2_l = 2.0 * v2_l - self.ic2_l;

        let v3_r = r - self.ic2_r;
        let v1_r = self.a1 * self.ic1_r + self.a2 * v3_r;
        let v2_r = self.ic2_r + self.a2 * self.ic1_r + self.a3 * v3_r;
        self.ic1_r = 2.0 * v1_r - self.ic1_r;
        self.ic2_r = 2.0 * v2_r - self.ic2_r;

        (v1_l, v1_r)
    }
}

/// Smooth musical 1-pole tilt EQ (`tone` in `[-1.0, 1.0]`).
#[derive(Clone, Copy, Default)]
pub struct TiltFilter {
    lp_l: f32,
    lp_r: f32,
    coeff: f32,
}

impl TiltFilter {
    pub fn set_sample_rate(&mut self, sr: f32, pivot_hz: f32) {
        self.coeff = 1.0 - (-2.0 * PI * pivot_hz / sr.max(8000.0)).exp();
    }

    pub fn reset(&mut self) {
        self.lp_l = 0.0;
        self.lp_r = 0.0;
    }

    #[inline]
    pub fn process(&mut self, l: f32, r: f32, tone: f32) -> (f32, f32) {
        self.lp_l += self.coeff * (l - self.lp_l);
        self.lp_r += self.coeff * (r - self.lp_r);
        let hp_l = l - self.lp_l;
        let hp_r = r - self.lp_r;
        let t = tone.clamp(-1.0, 1.0);
        let lo_gain = 1.0 - t * 0.65;
        let hi_gain = 1.0 + t * 0.85;
        (self.lp_l * lo_gain + hp_l * hi_gain, self.lp_r * lo_gain + hp_r * hi_gain)
    }
}

#[derive(Clone, Copy, Default)]
pub struct OnePoleLp {
    l: f32,
    r: f32,
}

impl OnePoleLp {
    pub fn reset(&mut self) {
        self.l = 0.0;
        self.r = 0.0;
    }

    #[inline]
    pub fn process(&mut self, il: f32, ir: f32, coeff: f32) -> (f32, f32) {
        self.l += coeff * (il - self.l);
        self.r += coeff * (ir - self.r);
        if self.l.abs() < 1e-20 {
            self.l = 0.0;
        }
        if self.r.abs() < 1e-20 {
            self.r = 0.0;
        }
        (self.l, self.r)
    }
}

/// Canonical `(attack, hold, curve)` values for each selectable grain envelope preset.
#[inline]
pub fn grain_env_preset_values(preset: GrainEnvPreset) -> (f32, f32, f32) {
    match preset {
        GrainEnvPreset::Hann => (0.50, 0.0, 0.0),
        GrainEnvPreset::Tukey => (0.24, 0.52, 0.0),
        GrainEnvPreset::Triangle => (0.50, 0.0, 0.15),
        GrainEnvPreset::Pluck => (0.04, 0.0, -0.78),
        GrainEnvPreset::Swell => (0.86, 0.0, -0.52),
        GrainEnvPreset::Perc => (0.03, 0.12, -0.60),
        GrainEnvPreset::Custom => (0.35, 0.25, 0.0),
    }
}

/// Parametric graphical grain envelope shared by `CLOUD`, `QUANTIC`, and UI canvas.
/// Strictly `0.0` at `phase <= 0.0` and `phase >= 1.0`, peaking at `1.0` during the hold plateau.
/// `curve` in `[-1.0, 1.0]`: negative = concave/exponential pluck, `0.0` = smooth cosine, positive = convex/punchy.
#[inline]
pub fn eval_grain_envelope(phase: f32, attack: f32, hold: f32, curve: f32) -> f32 {
    if phase <= 0.0 || phase >= 1.0 {
        return 0.0;
    }
    let h = hold.clamp(0.0, 0.92);
    let avail = (1.0 - h).max(0.04);
    let a_len = (attack.clamp(0.02, 0.95) * avail).clamp(0.01, avail - 0.01);
    let d_start = a_len + h;
    let d_len = (1.0 - d_start).max(0.01);
    let c = curve.clamp(-1.0, 1.0);

    let ramp_shape = |u: f32| -> f32 {
        let clamped = u.clamp(0.0, 1.0);
        if c.abs() < 0.02 {
            // Smooth Hann half-cosine
            0.5 - 0.5 * (PI * clamped).cos()
        } else if c < 0.0 {
            // Concave / exponential pluck
            let exp = 1.0 + (-c) * 3.0;
            clamped.powf(exp)
        } else {
            // Convex / punchy rounded trapezoid
            let exp = 1.0 / (1.0 + c * 3.0);
            clamped.powf(exp)
        }
    };

    if phase < a_len {
        ramp_shape(phase / a_len)
    } else if phase <= d_start {
        1.0
    } else {
        ramp_shape((1.0 - phase) / d_len)
    }
}

/// Smooth Hann window helper (used by Post Grain Delay).
#[inline]
pub fn hann_window(phase: f32) -> f32 {
    let p = phase.clamp(0.0, 1.0);
    0.5 - 0.5 * (2.0 * PI * p).cos()
}

const SCALE_OCTAVES: &[f32] = &[0.0];
const SCALE_FIFTHS: &[f32] = &[0.0, 7.0];
const SCALE_MAJOR: &[f32] = &[0.0, 2.0, 4.0, 5.0, 7.0, 9.0, 11.0];
const SCALE_MINOR: &[f32] = &[0.0, 2.0, 3.0, 5.0, 7.0, 8.0, 10.0];
const SCALE_DORIAN: &[f32] = &[0.0, 2.0, 3.0, 5.0, 7.0, 9.0, 10.0];
const SCALE_PENT: &[f32] = &[0.0, 2.0, 4.0, 7.0, 9.0];
const SCALE_LYDIAN: &[f32] = &[0.0, 2.0, 4.0, 6.0, 7.0, 9.0, 11.0];

#[inline]
pub fn quantize_semitones(st: f32, scale: PitchScale) -> f32 {
    let intervals = match scale {
        PitchScale::Free => return st,
        PitchScale::Chromatic => return st.round(),
        PitchScale::Octaves => SCALE_OCTAVES,
        PitchScale::Fifths => SCALE_FIFTHS,
        PitchScale::Major => SCALE_MAJOR,
        PitchScale::Minor => SCALE_MINOR,
        PitchScale::Dorian => SCALE_DORIAN,
        PitchScale::Pentatonic => SCALE_PENT,
        PitchScale::Lydian => SCALE_LYDIAN,
    };

    let oct = (st / 12.0).floor();
    let rem = st - oct * 12.0;
    let mut best = 0.0_f32;
    let mut best_dist = 99.0_f32;
    for &note in intervals {
        let d1 = (rem - note).abs();
        if d1 < best_dist {
            best_dist = d1;
            best = note;
        }
        let d2 = (rem - (note + 12.0)).abs();
        if d2 < best_dist {
            best_dist = d2;
            best = note + 12.0;
        }
    }
    oct * 12.0 + best
}

#[inline]
pub fn random_pitch_offset(rng: &mut FastRng, scale: PitchScale, amount: f32) -> f32 {
    if amount <= 0.001 {
        return 0.0;
    }
    match scale {
        PitchScale::Octaves => {
            let r = rng.next_f32();
            if r < amount * 0.45 {
                12.0
            } else if r < amount * 0.7 {
                -12.0
            } else {
                0.0
            }
        }
        PitchScale::Fifths => {
            let r = rng.next_f32();
            if r < amount * 0.35 {
                12.0
            } else if r < amount * 0.65 {
                7.0
            } else if r < amount * 0.85 {
                -12.0
            } else {
                0.0
            }
        }
        PitchScale::Free => rng.next_bipolar() * amount * 12.0,
        _ => {
            let spread = rng.next_bipolar() * amount * 14.0;
            quantize_semitones(spread, scale)
        }
    }
}

#[inline]
pub fn sync_div_to_beats(div: SyncDiv) -> Option<f64> {
    match div {
        SyncDiv::Free => None,
        SyncDiv::D1_64 => Some(1.0 / 16.0),
        SyncDiv::D1_32 => Some(1.0 / 8.0),
        SyncDiv::D1_32T => Some(1.0 / 12.0),
        SyncDiv::D1_16 => Some(1.0 / 4.0),
        SyncDiv::D1_16T => Some(1.0 / 6.0),
        SyncDiv::D1_8 => Some(1.0 / 2.0),
        SyncDiv::D1_8T => Some(1.0 / 3.0),
        SyncDiv::D1_4 => Some(1.0),
        SyncDiv::D1_2 => Some(2.0),
        SyncDiv::D1_1 => Some(4.0),
    }
}

#[inline]
pub fn sync_div_to_seconds(div: SyncDiv, bpm: f64, fallback_s: f32) -> f32 {
    match sync_div_to_beats(div) {
        Some(beats) => {
            let safe_bpm = bpm.clamp(20.0, 400.0);
            ((60.0 / safe_bpm) * beats) as f32
        }
        None => fallback_s,
    }
}

#[inline]
pub fn shaper_rate_to_beats(rate: ShaperRate) -> f64 {
    match rate {
        ShaperRate::D1_16 => 0.25,
        ShaperRate::D1_8 => 0.5,
        ShaperRate::D1_4 => 1.0,
        ShaperRate::D1_2 => 2.0,
        ShaperRate::Bar1 => 4.0,
        ShaperRate::Bar2 => 8.0,
    }
}

#[inline]
pub fn semitones_to_ratio(st: f32) -> f32 {
    2.0_f32.powf(st / 12.0)
}

#[inline]
pub fn soft_limit(x: f32) -> (f32, f32) {
    if !x.is_finite() {
        return (0.0, 1.0);
    }
    let ax = x.abs();
    let knee = 0.88_f32;
    if ax <= knee {
        (x, 0.0)
    } else {
        let excess = ax - knee;
        let ceiling = 0.99_f32;
        let span = ceiling - knee;
        let compressed = knee + span * (excess / span).tanh();
        let hit = (excess * 2.0).clamp(0.0, 1.0);
        (compressed.copysign(x), hit)
    }
}

#[inline]
pub fn wrap_buffer_pos_f64(pos: f64, len: usize) -> (usize, f32) {
    if len == 0 || !pos.is_finite() {
        return (0, 0.0);
    }
    let len_f = len as f64;
    let mut p = pos % len_f;
    if p < 0.0 {
        p += len_f;
    }
    if p >= len_f || !p.is_finite() {
        return (0, 0.0);
    }
    let i0 = (p as usize) % len;
    let frac = (p - i0 as f64).clamp(0.0, 1.0) as f32;
    (i0, frac)
}

#[inline]
pub fn wrap_buffer_pos_f32(pos: f32, len: usize) -> (usize, f32) {
    if len == 0 || !pos.is_finite() {
        return (0, 0.0);
    }
    let len_f = len as f32;
    let mut p = pos % len_f;
    if p < 0.0 {
        p += len_f;
    }
    if p >= len_f || !p.is_finite() {
        return (0, 0.0);
    }
    let i0 = (p as usize) % len;
    let frac = (p - i0 as f32).clamp(0.0, 1.0);
    (i0, frac)
}

#[inline]
pub fn hermite(ym1: f32, y0: f32, y1: f32, y2: f32, t: f32) -> f32 {
    let c0 = y0;
    let c1 = 0.5 * (y1 - ym1);
    let c2 = ym1 - 2.5 * y0 + 2.0 * y1 - 0.5 * y2;
    let c3 = 0.5 * (y2 - ym1) + 1.5 * (y0 - y1);
    ((c3 * t + c2) * t + c1) * t + c0
}
