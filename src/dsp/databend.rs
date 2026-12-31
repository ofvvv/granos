use crate::dsp::{
    hann_window, hermite, semitones_to_ratio, shaper_rate_to_beats, soft_limit, FastRng,
    OnePoleLp, SvfStereo, TiltFilter,
};
use crate::params::ShaperRate;
use crate::telemetry::{UiTelemetry, PAINT_COLS, PAINT_ROWS};
use serde::{Deserialize, Serialize};
use std::f32::consts::TAU;
use std::sync::atomic::Ordering;

const PITCH_BUF_LEN: usize = 4096;
const BITROT_BUF_SECS: f32 = 0.14;

/// 12 logarithmic bandpass frequencies for the 2D spectral paint filter matrix (low→high).
const PAINT_FREQS: [f32; PAINT_ROWS] = [
    110.0, 165.0, 250.0, 380.0, 580.0, 880.0,
    1320.0, 1980.0, 2950.0, 4400.0, 6600.0, 10200.0,
];

pub type PaintGrid = [[bool; PAINT_COLS]; PAINT_ROWS];

pub fn paint_grid_full() -> PaintGrid {
    [[true; PAINT_COLS]; PAINT_ROWS]
}

pub fn paint_grid_wave() -> PaintGrid {
    let mut g = [[false; PAINT_COLS]; PAINT_ROWS];
    for c in 0..PAINT_COLS {
        let t = c as f32 / PAINT_COLS as f32 * TAU;
        let center = ((t.sin() * 0.42 + 0.5) * (PAINT_ROWS - 1) as f32).round() as isize;
        for dr in -1..=1 {
            let r = (center + dr).clamp(0, PAINT_ROWS as isize - 1) as usize;
            g[r][c] = true;
        }
    }
    g
}

pub fn paint_grid_diag() -> PaintGrid {
    let mut g = [[false; PAINT_COLS]; PAINT_ROWS];
    for c in 0..PAINT_COLS {
        let r_base = (c * PAINT_ROWS) / PAINT_COLS;
        for dr in 0..3 {
            let r = (r_base + dr) % PAINT_ROWS;
            g[r][c] = true;
        }
    }
    g
}

pub fn paint_grid_checker() -> PaintGrid {
    let mut g = [[false; PAINT_COLS]; PAINT_ROWS];
    for r in 0..PAINT_ROWS {
        for c in 0..PAINT_COLS {
            g[r][c] = ((r / 2) + (c / 2)) & 1 == 0;
        }
    }
    g
}

pub fn paint_grid_bands() -> PaintGrid {
    let mut g = [[false; PAINT_COLS]; PAINT_ROWS];
    for r in 0..PAINT_ROWS {
        let on = r == 1 || r == 2 || r == 5 || r == 6 || r == 9 || r == 10;
        for c in 0..PAINT_COLS {
            g[r][c] = on;
        }
    }
    g
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DatabendParams {
    // 1. Data — Spectral Paint (24×12 2D pixel grid swept at tempo-synced rate)
    pub paint_amt: f32,
    pub paint_rate: ShaperRate,
    pub paint_grid: PaintGrid,

    // 2. Data — Telecom (low-bandwidth codec slush + packet loss)
    pub telecom_amt: f32,
    pub telecom_loss: f32,

    // 3. Data — Pitch (stepped pitch shift, formant resonance & pitch quantization)
    pub pitch_st: f32,
    pub pitch_formant: f32,
    pub pitch_quantize: f32,

    // 4. Corruption — Decimate (+ smooth), Dynamic Bitcrush (+ futility fizz), Bitrot
    pub decimate: f32,
    pub decimate_smooth: f32,
    pub bitcrush: f32,
    pub futility: f32,
    pub bitrot: f32,
}

impl Default for DatabendParams {
    fn default() -> Self {
        Self {
            paint_amt: 0.72,
            paint_rate: ShaperRate::Bar1,
            paint_grid: paint_grid_wave(),
            telecom_amt: 0.25,
            telecom_loss: 0.10,
            pitch_st: 0.0,
            pitch_formant: 0.0,
            pitch_quantize: 0.15,
            decimate: 0.18,
            decimate_smooth: 0.25,
            bitcrush: 0.18,
            futility: 0.14,
            bitrot: 0.12,
        }
    }
}

/// 0-latency digital degradation & spectral paint processor:
/// - **Paint**: literal 24×12 2D pixel-art spectral filter matrix swept left-to-right
/// - **Telecom**: narrowband low-bitrate slush & packet dropouts
/// - **Pitch**: dual-tap pitch shifter with formant coloration & stepped quantization
/// - **Corruption**: downsampling + smoothing, dynamic bitcrush + futility fizz, media bitrot
pub struct DatabendFx {
    sample_rate: f32,
    rng: FastRng,

    // 1. Paint (12-band SVF bank swept across 24 columns)
    paint_filters: [SvfStereo; PAINT_ROWS],
    paint_free_phase: f64,
    paint_band_gain: [f32; PAINT_ROWS],

    // 2. Telecom
    tel_hp: SvfStereo,
    tel_lp: SvfStereo,
    tel_bands: [SvfStereo; 4],
    tel_env_l: [f32; 4],
    tel_env_r: [f32; 4],
    tel_hold_l: [f32; 4],
    tel_hold_r: [f32; 4],
    tel_tick: usize,
    tel_drop_rem: usize,

    // 3. Pitch
    pitch_buf_l: Vec<f32>,
    pitch_buf_r: Vec<f32>,
    pitch_write: usize,
    pitch_phase: f32,
    pitch_quant_hold: f32,
    pitch_quant_tick: usize,
    formant_a: SvfStereo,
    formant_b: SvfStereo,
    formant_tilt: TiltFilter,

    // 4. Corruption
    dec_phase: f32,
    dec_l: f32,
    dec_r: f32,
    dec_smooth_lp: OnePoleLp,
    crush_env: f32,
    rot_buf_l: Vec<f32>,
    rot_buf_r: Vec<f32>,
    rot_write: usize,
    rot_skip_rem: usize,
    rot_skip_start: usize,
    rot_skip_len: usize,
    rot_skip_pos: usize,
}

impl DatabendFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let rot_len = ((sr * BITROT_BUF_SECS) as usize).max(2048);
        let mut formant_tilt = TiltFilter::default();
        formant_tilt.set_sample_rate(sr, 950.0);

        let mut fx = Self {
            sample_rate: sr,
            rng: FastRng::new(0xDA7A_BE4D_5000_BEEF),
            paint_filters: [SvfStereo::default(); PAINT_ROWS],
            paint_free_phase: 0.0,
            paint_band_gain: [1.0; PAINT_ROWS],
            tel_hp: SvfStereo::default(),
            tel_lp: SvfStereo::default(),
            tel_bands: [SvfStereo::default(); 4],
            tel_env_l: [0.0; 4],
            tel_env_r: [0.0; 4],
            tel_hold_l: [1.0; 4],
            tel_hold_r: [1.0; 4],
            tel_tick: 0,
            tel_drop_rem: 0,
            pitch_buf_l: vec![0.0; PITCH_BUF_LEN],
            pitch_buf_r: vec![0.0; PITCH_BUF_LEN],
            pitch_write: 0,
            pitch_phase: 0.0,
            pitch_quant_hold: 0.0,
            pitch_quant_tick: 0,
            formant_a: SvfStereo::default(),
            formant_b: SvfStereo::default(),
            formant_tilt,
            dec_phase: 0.0,
            dec_l: 0.0,
            dec_r: 0.0,
            dec_smooth_lp: OnePoleLp::default(),
            crush_env: 0.0,
            rot_buf_l: vec![0.0; rot_len],
            rot_buf_r: vec![0.0; rot_len],
            rot_write: 0,
            rot_skip_rem: 0,
            rot_skip_start: 0,
            rot_skip_len: 512,
            rot_skip_pos: 0,
        };
        fx.configure_filters();
        fx
    }

    fn configure_filters(&mut self) {
        let sr = self.sample_rate;
        for (i, &freq) in PAINT_FREQS.iter().enumerate() {
            self.paint_filters[i].set_params(sr, freq.min(sr * 0.42), 0.28);
        }
        let tel_freqs: [f32; 4] = [420.0, 950.0, 1950.0, 3400.0];
        for (i, &f) in tel_freqs.iter().enumerate() {
            self.tel_bands[i].set_params(sr, f.min(sr * 0.42), 0.18);
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let rot_len = ((self.sample_rate * BITROT_BUF_SECS) as usize).max(2048);
        self.rot_buf_l.resize(rot_len, 0.0);
        self.rot_buf_r.resize(rot_len, 0.0);
        self.formant_tilt.set_sample_rate(self.sample_rate, 950.0);
        self.configure_filters();
        self.reset();
    }

    pub fn reset(&mut self) {
        for f in self.paint_filters.iter_mut() {
            f.reset();
        }
        self.paint_free_phase = 0.0;
        self.paint_band_gain = [1.0; PAINT_ROWS];
        self.tel_hp.reset();
        self.tel_lp.reset();
        for f in self.tel_bands.iter_mut() {
            f.reset();
        }
        self.tel_env_l = [0.0; 4];
        self.tel_env_r = [0.0; 4];
        self.tel_hold_l = [1.0; 4];
        self.tel_hold_r = [1.0; 4];
        self.tel_tick = 0;
        self.tel_drop_rem = 0;
        self.pitch_buf_l.fill(0.0);
        self.pitch_buf_r.fill(0.0);
        self.pitch_write = 0;
        self.pitch_phase = 0.0;
        self.pitch_quant_hold = 0.0;
        self.pitch_quant_tick = 0;
        self.formant_a.reset();
        self.formant_b.reset();
        self.formant_tilt.reset();
        self.dec_phase = 0.0;
        self.dec_l = 0.0;
        self.dec_r = 0.0;
        self.dec_smooth_lp.reset();
        self.crush_env = 0.0;
        self.rot_buf_l.fill(0.0);
        self.rot_buf_r.fill(0.0);
        self.rot_write = 0;
        self.rot_skip_rem = 0;
    }

    #[inline]
    fn read_pitch_tap(&self, delay_samples: f32) -> (f32, f32) {
        let len_f = PITCH_BUF_LEN as f32;
        let mask = PITCH_BUF_LEN - 1;
        let d = if delay_samples.is_finite() {
            delay_samples
        } else {
            4.0
        };
        let (i0, t) = crate::dsp::wrap_buffer_pos_f32(
            self.pitch_write as f32 - d.clamp(4.0, len_f - 8.0),
            PITCH_BUF_LEN,
        );
        let im1 = i0.wrapping_sub(1) & mask;
        let i1 = (i0 + 1) & mask;
        let i2 = (i0 + 2) & mask;
        (
            hermite(
                self.pitch_buf_l[im1],
                self.pitch_buf_l[i0],
                self.pitch_buf_l[i1],
                self.pitch_buf_l[i2],
                t,
            ),
            hermite(
                self.pitch_buf_r[im1],
                self.pitch_buf_r[i0],
                self.pitch_buf_r[i1],
                self.pitch_buf_r[i2],
                t,
            ),
        )
    }

    #[inline]
    fn process_paint(
        &mut self,
        l: f32,
        r: f32,
        p: &DatabendParams,
        bpm: f64,
        pos_samples: Option<i64>,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let cycle_beats = shaper_rate_to_beats(p.paint_rate);
        let cycle_samples = (60.0 / bpm.clamp(20.0, 400.0) * cycle_beats * self.sample_rate as f64).max(256.0);
        let phase = if let Some(pos) = pos_samples {
            ((pos.max(0) as f64 % cycle_samples) / cycle_samples) as f32
        } else {
            self.paint_free_phase += 1.0 / cycle_samples;
            if self.paint_free_phase >= 1.0 {
                self.paint_free_phase -= 1.0;
            }
            self.paint_free_phase as f32
        };
        telemetry.paint_col_phase.store(phase, Ordering::Relaxed);

        if p.paint_amt <= 0.005 {
            return (l, r);
        }

        let fcol = if phase.is_finite() {
            (phase * PAINT_COLS as f32).rem_euclid(PAINT_COLS as f32)
        } else {
            0.0
        };
        let c0 = (fcol as usize) % PAINT_COLS;
        let c1 = (c0 + 1) % PAINT_COLS;
        let frac = (fcol - fcol.floor()).clamp(0.0, 1.0);

        let mut sl = 0.0_f32;
        let mut sr = 0.0_f32;
        for row in 0..PAINT_ROWS {
            // Row 0 in grid = top (high frequency), row PAINT_ROWS-1 = bottom (low frequency)
            let grid_r = PAINT_ROWS - 1 - row;
            let v0 = if p.paint_grid[grid_r][c0] { 1.0 } else { 0.0 };
            let v1 = if p.paint_grid[grid_r][c1] { 1.0 } else { 0.0 };
            let target = v0 + (v1 - v0) * frac;
            // Smooth transition eliminates zipper noise between painted pixels
            self.paint_band_gain[row] += 0.018 * (target - self.paint_band_gain[row]);
            let (bl, br) = self.paint_filters[row].process_bp(l, r);
            let g = self.paint_band_gain[row] * 1.15;
            sl += bl * g;
            sr += br * g;
        }
        sl *= 0.34;
        sr *= 0.34;
        let m = p.paint_amt.clamp(0.0, 1.0);
        (l * (1.0 - m) + sl * m, r * (1.0 - m) + sr * m)
    }

    #[inline]
    fn process_telecom(&mut self, l: f32, r: f32, amt: f32, loss: f32) -> (f32, f32) {
        if amt <= 0.005 && loss <= 0.005 {
            return (l, r);
        }
        let mut tl = l;
        let mut tr = r;

        if amt > 0.005 {
            let hp_hz = 40.0 + amt * amt * 460.0;
            let lp_hz = 16500.0 * (2500.0_f32 / 16500.0).powf(amt);
            self.tel_hp.set_params(self.sample_rate, hp_hz, 0.08);
            self.tel_lp.set_params(self.sample_rate, lp_hz, 0.14 + amt * 0.22);
            (tl, tr) = self.tel_hp.process_hp(tl, tr);
            (tl, tr) = self.tel_lp.process_lp(tl, tr);

            let frame_len = ((0.010 + amt * 0.024) * self.sample_rate) as usize;
            self.tel_tick += 1;
            let refresh = self.tel_tick >= frame_len.max(64);
            if refresh {
                self.tel_tick = 0;
            }

            let mut slush_l = 0.0_f32;
            let mut slush_r = 0.0_f32;
            let levels = (16.0 - amt * 12.0).max(2.5);
            for b in 0..4 {
                let (bl, br) = self.tel_bands[b].process_bp(tl, tr);
                self.tel_env_l[b] = self.tel_env_l[b] * 0.92 + bl.abs() * 0.08;
                self.tel_env_r[b] = self.tel_env_r[b] * 0.92 + br.abs() * 0.08;
                if refresh {
                    let ql = (self.tel_env_l[b] * levels).round() / levels;
                    let qr = (self.tel_env_r[b] * levels).round() / levels;
                    self.tel_hold_l[b] = (ql / (self.tel_env_l[b] + 0.008)).clamp(0.0, 2.2);
                    self.tel_hold_r[b] = (qr / (self.tel_env_r[b] + 0.008)).clamp(0.0, 2.2);
                }
                slush_l += bl * self.tel_hold_l[b];
                slush_r += br * self.tel_hold_r[b];
            }
            let sw = amt * 0.58;
            tl = tl * (1.0 - sw) + slush_l * sw * 0.55;
            tr = tr * (1.0 - sw) + slush_r * sw * 0.55;
        }

        if loss > 0.005 {
            if self.tel_drop_rem > 0 {
                self.tel_drop_rem -= 1;
                tl *= 0.12;
                tr *= 0.12;
            } else if self.rng.next_f32() < loss * loss * 0.00055 {
                self.tel_drop_rem = ((0.008 + self.rng.next_f32() * 0.036) * self.sample_rate) as usize;
            }
        }
        (tl, tr)
    }

    #[inline]
    fn process_pitch(
        &mut self,
        l: f32,
        r: f32,
        st: f32,
        formant: f32,
        quantize: f32,
    ) -> (f32, f32) {
        self.pitch_buf_l[self.pitch_write] = l;
        self.pitch_buf_r[self.pitch_write] = r;

        let active = st.abs() > 0.05 || formant.abs() > 0.02 || quantize > 0.02;
        if !active {
            self.pitch_write = (self.pitch_write + 1) & (PITCH_BUF_LEN - 1);
            return (l, r);
        }

        let mut pl = l;
        let mut pr = r;

        // Quantized pitch stepping creates lo-fi chromatic/stepped shift artifacts
        let eff_st = if quantize > 0.05 {
            self.pitch_quant_tick += 1;
            let hold_len = ((0.015 + quantize * 0.065) * self.sample_rate) as usize;
            if self.pitch_quant_tick >= hold_len.max(128) {
                self.pitch_quant_tick = 0;
                let jitter = self.rng.next_bipolar() * quantize * 3.0;
                self.pitch_quant_hold = (st + jitter).round();
            }
            st * (1.0 - quantize) + self.pitch_quant_hold * quantize
        } else {
            st
        };

        if eff_st.abs() > 0.05 {
            let ratio = semitones_to_ratio(eff_st.clamp(-12.0, 12.0));
            let win_samps = (1800.0 - quantize * 1300.0).clamp(320.0, 2000.0);
            let step = (1.0 - ratio) / win_samps;
            self.pitch_phase = (self.pitch_phase + step).rem_euclid(1.0);
            let p2 = (self.pitch_phase + 0.5).rem_euclid(1.0);

            let (a_l, a_r) = self.read_pitch_tap(8.0 + self.pitch_phase * win_samps);
            let (b_l, b_r) = self.read_pitch_tap(8.0 + p2 * win_samps);
            let wa = hann_window(self.pitch_phase);
            let wb = hann_window(p2);
            pl = a_l * wa + b_l * wb;
            pr = a_r * wa + b_r * wb;
        }

        if formant.abs() > 0.02 {
            let f1 = (540.0 * 2.0_f32.powf(formant * 0.9)).clamp(200.0, 2200.0);
            let f2 = (1650.0 * 2.0_f32.powf(formant * 0.85)).clamp(600.0, 6200.0);
            self.formant_a.set_params(self.sample_rate, f1, 0.28);
            self.formant_b.set_params(self.sample_rate, f2, 0.30);
            let (a1, a2) = self.formant_a.process_bp(pl, pr);
            let (b1, b2) = self.formant_b.process_bp(pl, pr);
            let mix = formant.abs().clamp(0.0, 1.0) * 0.65;
            pl = pl * (1.0 - mix) + (a1 + b1 * 0.7) * mix;
            pr = pr * (1.0 - mix) + (a2 + b2 * 0.7) * mix;
            (pl, pr) = self.formant_tilt.process(pl, pr, formant * 0.55);
        }

        self.pitch_write = (self.pitch_write + 1) & (PITCH_BUF_LEN - 1);
        (pl, pr)
    }

    #[inline]
    fn process_corruption(
        &mut self,
        l: f32,
        r: f32,
        decimate: f32,
        dec_smooth: f32,
        bitcrush: f32,
        futility: f32,
        bitrot: f32,
    ) -> (f32, f32) {
        let mut cl = l;
        let mut cr = r;

        // 1. Decimate (downsampling) + Smooth low-pass reconstruction filter
        if decimate > 0.01 {
            let sr_div = 1.0 + decimate * decimate * 34.0;
            self.dec_phase += 1.0;
            if self.dec_phase >= sr_div {
                self.dec_phase -= sr_div;
                self.dec_l = cl;
                self.dec_r = cr;
            }
            let smooth_c = (1.0 - dec_smooth.clamp(0.0, 0.95) * 0.90).clamp(0.05, 1.0);
            let (sl, sr) = self.dec_smooth_lp.process(self.dec_l, self.dec_r, smooth_c);
            let dm = (decimate * 1.15).clamp(0.0, 1.0);
            cl = cl * (1.0 - dm) + sl * dm;
            cr = cr * (1.0 - dm) + sr * dm;
        }

        // 2. Dynamic Bitcrush + Futility (adds wild fizz & harmonic breakdown)
        if bitcrush > 0.01 || futility > 0.01 {
            let mag = cl.abs().max(cr.abs());
            self.crush_env = self.crush_env * 0.992 + mag * 0.008;
            let dyn_crush = (bitcrush * (0.45 + self.crush_env * 1.4)).clamp(0.0, 1.0);
            let bits = (14.0 - dyn_crush * 11.2).max(2.0);
            let steps = 2.0_f32.powf(bits);
            cl = (cl * steps).round() / steps;
            cr = (cr * steps).round() / steps;

            if futility > 0.01 {
                let noise = self.rng.next_bipolar() * (self.crush_env + 0.02) * futility * 0.28;
                let warp = (TAU * (cl * 1.5 * futility)).sin() * futility * 0.14;
                cl = (cl + noise + warp).clamp(-1.3, 1.3);
                cr = (cr - noise * 0.85 + warp).clamp(-1.3, 1.3);
            }
        }

        // 3. Bitrot (scratched optical media dropouts / micro-skips)
        let rlen = self.rot_buf_l.len();
        self.rot_buf_l[self.rot_write] = cl;
        self.rot_buf_r[self.rot_write] = cr;
        if bitrot > 0.01 {
            if self.rot_skip_rem > 0 {
                let idx = (self.rot_skip_start + self.rot_skip_pos) % rlen;
                cl = self.rot_buf_l[idx];
                cr = self.rot_buf_r[idx];
                self.rot_skip_pos = (self.rot_skip_pos + 1) % self.rot_skip_len.max(64);
                self.rot_skip_rem -= 1;
            } else if self.rng.next_f32() < bitrot * bitrot * 0.00075 {
                let slen = ((0.006 + self.rng.next_f32() * 0.026) * self.sample_rate) as usize;
                self.rot_skip_len = slen.clamp(128, rlen / 2);
                self.rot_skip_start = (self.rot_write + rlen - self.rot_skip_len) % rlen;
                self.rot_skip_pos = 0;
                self.rot_skip_rem = self.rot_skip_len * (1 + (self.rng.next_f32() * 3.0) as usize);
            }
            if self.rng.next_f32() < bitrot * 0.0014 {
                let crack = self.rng.next_bipolar() * bitrot * 0.24;
                cl += crack;
                cr -= crack * 0.7;
            }
        }
        self.rot_write = (self.rot_write + 1) % rlen;

        (soft_limit(cl).0, soft_limit(cr).0)
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &DatabendParams,
        bpm: f64,
        pos_samples: Option<i64>,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let (mut xl, mut xr) = self.process_paint(l, r, p, bpm, pos_samples, telemetry);
        (xl, xr) = self.process_telecom(xl, xr, p.telecom_amt, p.telecom_loss);
        (xl, xr) = self.process_pitch(xl, xr, p.pitch_st, p.pitch_formant, p.pitch_quantize);
        (xl, xr) = self.process_corruption(
            xl,
            xr,
            p.decimate,
            p.decimate_smooth,
            p.bitcrush,
            p.futility,
            p.bitrot,
        );
        (xl, xr)
    }
}
