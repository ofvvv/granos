//! 5-band stereo parametric EQ module (HPF, Peak 1, Peak 2, Peak 3, LPF)
//! attached to every modular FX card. Starts completely flat with zero CPU cost
//! when bypassed/flat and uses RBJ Transposed Direct Form II biquads.

use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;

pub const EQ5_BAND_COUNT: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct EqBandParam {
    pub freq: f32,
    pub gain_db: f32,
    pub q: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Eq5Params {
    pub bands: [EqBandParam; EQ5_BAND_COUNT],
}

impl Default for Eq5Params {
    fn default() -> Self {
        Self {
            bands: [
                // Band 0: Highpass
                EqBandParam {
                    freq: 20.0,
                    gain_db: 0.0,
                    q: 0.707,
                },
                // Band 1: Peak 1 (low-mid)
                EqBandParam {
                    freq: 160.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                // Band 2: Peak 2 (mid)
                EqBandParam {
                    freq: 1000.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                // Band 3: Peak 3 (high-mid)
                EqBandParam {
                    freq: 4500.0,
                    gain_db: 0.0,
                    q: 1.0,
                },
                // Band 4: Lowpass
                EqBandParam {
                    freq: 20000.0,
                    gain_db: 0.0,
                    q: 0.707,
                },
            ],
        }
    }
}

impl Eq5Params {
    #[inline]
    pub fn band_is_active(&self, idx: usize) -> bool {
        let b = self.bands[idx];
        match idx {
            0 => b.freq > 20.5 || (b.q - 0.707).abs() >= 0.05,
            4 => b.freq < 19950.0 || (b.q - 0.707).abs() >= 0.05,
            _ => b.gain_db.abs() >= 0.05,
        }
    }

    #[inline]
    pub fn is_flat(&self) -> bool {
        !(0..EQ5_BAND_COUNT).any(|i| self.band_is_active(i))
    }

    pub fn reset_band(&mut self, idx: usize) {
        let def = Self::default();
        if idx < EQ5_BAND_COUNT {
            self.bands[idx] = def.bands[idx];
        }
    }
}

#[derive(Clone, Copy, Default)]
struct BiquadCoeffs {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    active: bool,
}

impl BiquadCoeffs {
    fn bypass() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            active: false,
        }
    }

    fn highpass(sr: f32, freq: f32, q: f32) -> Self {
        let fc = freq.clamp(20.0, (sr * 0.45).min(4000.0));
        let w0 = TAU * fc / sr.max(8000.0);
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / (2.0 * q.clamp(0.4, 6.0));
        let inv_a0 = 1.0 / (1.0 + alpha);
        Self {
            b0: ((1.0 + cw) * 0.5) * inv_a0,
            b1: -(1.0 + cw) * inv_a0,
            b2: ((1.0 + cw) * 0.5) * inv_a0,
            a1: (-2.0 * cw) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
            active: true,
        }
    }

    fn lowpass(sr: f32, freq: f32, q: f32) -> Self {
        let fc = freq.clamp(600.0, (sr * 0.46).min(20000.0));
        let w0 = TAU * fc / sr.max(8000.0);
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / (2.0 * q.clamp(0.4, 6.0));
        let inv_a0 = 1.0 / (1.0 + alpha);
        Self {
            b0: ((1.0 - cw) * 0.5) * inv_a0,
            b1: (1.0 - cw) * inv_a0,
            b2: ((1.0 - cw) * 0.5) * inv_a0,
            a1: (-2.0 * cw) * inv_a0,
            a2: (1.0 - alpha) * inv_a0,
            active: true,
        }
    }

    fn peak(sr: f32, freq: f32, gain_db: f32, q: f32) -> Self {
        let fc = freq.clamp(40.0, (sr * 0.45).min(16000.0));
        let a = 10.0_f32.powf(gain_db.clamp(-15.0, 15.0) * 0.025);
        let w0 = TAU * fc / sr.max(8000.0);
        let cw = w0.cos();
        let sw = w0.sin();
        let alpha = sw / (2.0 * q.clamp(0.35, 8.0));
        let inv_a0 = 1.0 / (1.0 + alpha / a);
        Self {
            b0: (1.0 + alpha * a) * inv_a0,
            b1: (-2.0 * cw) * inv_a0,
            b2: (1.0 - alpha * a) * inv_a0,
            a1: (-2.0 * cw) * inv_a0,
            a2: (1.0 - alpha / a) * inv_a0,
            active: true,
        }
    }

    #[inline]
    fn mag_sq(&self, cos_w: f32, sin_w: f32, cos_2w: f32, sin_2w: f32) -> f32 {
        if !self.active {
            return 1.0;
        }
        let num_re = self.b0 + self.b1 * cos_w + self.b2 * cos_2w;
        let num_im = -self.b1 * sin_w - self.b2 * sin_2w;
        let den_re = 1.0 + self.a1 * cos_w + self.a2 * cos_2w;
        let den_im = -self.a1 * sin_w - self.a2 * sin_2w;
        let num = num_re * num_re + num_im * num_im;
        let den = (den_re * den_re + den_im * den_im).max(1e-12);
        num / den
    }
}

#[derive(Clone, Copy, Default)]
struct BiquadState {
    z1: f32,
    z2: f32,
}

impl BiquadState {
    #[inline]
    fn process(&mut self, x: f32, c: &BiquadCoeffs) -> f32 {
        let y = c.b0 * x + self.z1;
        let mut nz1 = c.b1 * x - c.a1 * y + self.z2;
        let mut nz2 = c.b2 * x - c.a2 * y;
        if nz1.abs() < 1e-24 {
            nz1 = 0.0;
        }
        if nz2.abs() < 1e-24 {
            nz2 = 0.0;
        }
        self.z1 = if nz1.is_finite() { nz1 } else { 0.0 };
        self.z2 = if nz2.is_finite() { nz2 } else { 0.0 };
        if y.is_finite() {
            y
        } else {
            0.0
        }
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

fn compute_coeffs(sr: f32, p: &Eq5Params) -> [BiquadCoeffs; EQ5_BAND_COUNT] {
    let mut out = [BiquadCoeffs::bypass(); EQ5_BAND_COUNT];
    for (i, slot) in out.iter_mut().enumerate() {
        if !p.band_is_active(i) {
            continue;
        }
        let b = p.bands[i];
        *slot = match i {
            0 => BiquadCoeffs::highpass(sr, b.freq, b.q),
            4 => BiquadCoeffs::lowpass(sr, b.freq, b.q),
            _ => BiquadCoeffs::peak(sr, b.freq, b.gain_db, b.q),
        };
    }
    out
}

/// Exact combined magnitude response (in dB) of the 5-band EQ at `freq_hz`.
pub fn eval_eq5_response_db(eq: &Eq5Params, freq_hz: f32, sr: f32) -> f32 {
    if eq.is_flat() {
        return 0.0;
    }
    let sr = sr.max(8000.0);
    let coeffs = compute_coeffs(sr, eq);
    let w = TAU * freq_hz.clamp(15.0, sr * 0.49) / sr;
    let cw = w.cos();
    let sw = w.sin();
    let c2w = (2.0 * w).cos();
    let s2w = (2.0 * w).sin();
    let mut mag_sq = 1.0_f32;
    for c in &coeffs {
        mag_sq *= c.mag_sq(cw, sw, c2w, s2w);
    }
    (10.0 * mag_sq.max(1e-8).log10()).clamp(-36.0, 24.0)
}

/// Real-time 5-band stereo parametric EQ with fast flat bypass.
pub struct Eq5Fx {
    sample_rate: f32,
    coeffs: [BiquadCoeffs; EQ5_BAND_COUNT],
    state_l: [BiquadState; EQ5_BAND_COUNT],
    state_r: [BiquadState; EQ5_BAND_COUNT],
    last_params: Eq5Params,
    initialized: bool,
}

impl Eq5Fx {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sample_rate: sample_rate.max(8000.0),
            coeffs: [BiquadCoeffs::bypass(); EQ5_BAND_COUNT],
            state_l: [BiquadState::default(); EQ5_BAND_COUNT],
            state_r: [BiquadState::default(); EQ5_BAND_COUNT],
            last_params: Eq5Params::default(),
            initialized: false,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.initialized = false;
        self.reset();
    }

    pub fn reset(&mut self) {
        for s in self.state_l.iter_mut().chain(self.state_r.iter_mut()) {
            s.reset();
        }
    }

    #[inline]
    pub fn process_sample(&mut self, mut l: f32, mut r: f32, params: &Eq5Params) -> (f32, f32) {
        if params.is_flat() {
            return (l, r);
        }
        if !self.initialized || self.last_params != *params {
            self.coeffs = compute_coeffs(self.sample_rate, params);
            self.last_params = *params;
            self.initialized = true;
        }
        for i in 0..EQ5_BAND_COUNT {
            let c = &self.coeffs[i];
            if !c.active {
                continue;
            }
            l = self.state_l[i].process(l, c);
            r = self.state_r[i].process(r, c);
        }
        (l, r)
    }
}
