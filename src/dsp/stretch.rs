use crate::dsp::buffer::StereoRingBuffer;
use crate::dsp::{semitones_to_ratio, FastRng};
use crate::params::OfvGrainParams;
use crate::telemetry::{UiTelemetry, SPECTRUM_BINS};
use rustfft::num_complex::Complex;
use rustfft::{Fft, FftPlanner};
use std::f32::consts::{PI, TAU};
use std::sync::atomic::Ordering;
use std::sync::Arc;

/// Windowed spectral time-stretch parameters:
/// Large 16384-sample window (~371 ms @ 44.1 kHz) with 50% overlap (clean 2-buffer `tail + ready` OLA).
pub const STRETCH_FFT_SIZE: usize = 16384;
pub const STRETCH_HOP_SIZE: usize = STRETCH_FFT_SIZE / 2;
pub const STRETCH_BINS: usize = STRETCH_FFT_SIZE / 2 + 1;

#[derive(Clone, Copy)]
pub struct StretchParamsSnapshot {
    pub factor: f32,
    pub position: f32,
    pub start: f32,
    pub end: f32,
    pub blur: f32,
    pub shift: f32,
    pub shimmer: f32,
    pub gate: f32,
    pub tilt: f32,
    pub width: f32,
    pub freeze: bool,
    pub capture: bool,
}

impl StretchParamsSnapshot {
    pub fn from_params(p: &OfvGrainParams) -> Self {
        Self {
            factor: p.stretch_factor.value(),
            position: p.stretch_position.smoothed.next(),
            start: p.stretch_start.value(),
            end: p.stretch_end.value(),
            blur: p.stretch_blur.value(),
            shift: p.stretch_shift.value(),
            shimmer: p.stretch_shimmer.value(),
            gate: p.stretch_gate.value(),
            tilt: p.stretch_tilt.value(),
            width: p.stretch_width.value(),
            freeze: p.stretch_freeze.value(),
            capture: p.stretch_capture.value(),
        }
    }
}

/// Real-time windowed spectral time-stretch engine:
/// - Large N=16384 polynomial window function: $w(x) = (1 - x^2)^{1.25}$ applied on analysis and synthesis
/// - 50% overlap-add with clean 2-buffer synthesis (`ready` + `tail`)
/// - Pure uniform random phases per FFT bin (dissolves transients into lush pad textures)
/// - Wide Capture (ON by default): blends analyzed magnitudes with sustained hold spectrum
/// - Independent playhead reading directly from the shared 12s `StereoRingBuffer`
pub struct StretchEngine {
    fft_fwd: Arc<dyn Fft<f32>>,
    fft_inv: Arc<dyn Fft<f32>>,
    window: Vec<f32>,
    ola_scale: f32,

    fft_buf_l: Vec<Complex<f32>>,
    fft_buf_r: Vec<Complex<f32>>,
    fft_scratch: Vec<Complex<f32>>,

    mag_l: Vec<f32>,
    mag_r: Vec<f32>,
    hold_mag_l: Vec<f32>,
    hold_mag_r: Vec<f32>,
    smooth_mag_l: Vec<f32>,
    smooth_mag_r: Vec<f32>,
    work_mag_l: Vec<f32>,
    work_mag_r: Vec<f32>,

    ready_l: Vec<f32>,
    ready_r: Vec<f32>,
    tail_l: Vec<f32>,
    tail_r: Vec<f32>,
    out_cursor: usize,

    read_norm: f64,
    last_param_pos: f32,
    prev_capture_active: bool,
    rng: FastRng,
}

impl StretchEngine {
    pub fn new() -> Self {
        let mut planner = FftPlanner::<f32>::new();
        let fft_fwd = planner.plan_fft_forward(STRETCH_FFT_SIZE);
        let fft_inv = planner.plan_fft_inverse(STRETCH_FFT_SIZE);
        let scratch_len = fft_fwd
            .get_inplace_scratch_len()
            .max(fft_inv.get_inplace_scratch_len());

        // Raised-polynomial analysis/synthesis window: (1 - x^2)^1.25
        let mut window = vec![0.0_f32; STRETCH_FFT_SIZE];
        let denom = (STRETCH_FFT_SIZE - 1) as f32;
        for (i, w) in window.iter_mut().enumerate() {
            let x = 2.0 * i as f32 / denom - 1.0;
            *w = (1.0 - x * x).max(0.0).powf(1.25);
        }

        // Exact empirical 50% OLA energy compensation
        let mut energy_sum = 0.0_f32;
        for i in 0..STRETCH_HOP_SIZE {
            let w0 = window[i];
            let w1 = window[i + STRETCH_HOP_SIZE];
            energy_sum += w0 * w0 + w1 * w1;
        }
        let avg_energy = (energy_sum / STRETCH_HOP_SIZE as f32).max(0.1);
        let ola_scale = (1.0 / avg_energy.sqrt()) / STRETCH_FFT_SIZE as f32;

        Self {
            fft_fwd,
            fft_inv,
            window,
            ola_scale,
            fft_buf_l: vec![Complex::new(0.0, 0.0); STRETCH_FFT_SIZE],
            fft_buf_r: vec![Complex::new(0.0, 0.0); STRETCH_FFT_SIZE],
            fft_scratch: vec![Complex::new(0.0, 0.0); scratch_len],
            mag_l: vec![0.0; STRETCH_BINS],
            mag_r: vec![0.0; STRETCH_BINS],
            hold_mag_l: vec![0.0; STRETCH_BINS],
            hold_mag_r: vec![0.0; STRETCH_BINS],
            smooth_mag_l: vec![0.0; STRETCH_BINS],
            smooth_mag_r: vec![0.0; STRETCH_BINS],
            work_mag_l: vec![0.0; STRETCH_BINS],
            work_mag_r: vec![0.0; STRETCH_BINS],
            ready_l: vec![0.0; STRETCH_HOP_SIZE],
            ready_r: vec![0.0; STRETCH_HOP_SIZE],
            tail_l: vec![0.0; STRETCH_HOP_SIZE],
            tail_r: vec![0.0; STRETCH_HOP_SIZE],
            out_cursor: 0,
            read_norm: 0.25,
            last_param_pos: 0.25,
            prev_capture_active: true,
            rng: FastRng::new(0x57E7_C412_CAFE_BABE),
        }
    }

    pub fn reset(&mut self) {
        self.ready_l.fill(0.0);
        self.ready_r.fill(0.0);
        self.tail_l.fill(0.0);
        self.tail_r.fill(0.0);
        self.out_cursor = 0;
        self.mag_l.fill(0.0);
        self.mag_r.fill(0.0);
        self.hold_mag_l.fill(0.0);
        self.hold_mag_r.fill(0.0);
    }

    #[inline]
    pub fn current_head_norm(&self) -> f64 {
        self.read_norm
    }

    #[inline]
    pub fn sync_head_to(&mut self, norm: f64) {
        self.read_norm = norm.rem_euclid(1.0);
        self.last_param_pos = self.read_norm as f32;
    }

    fn synthesize_next_hop(
        &mut self,
        buffer: &StereoRingBuffer,
        p: &StretchParamsSnapshot,
        telemetry: &UiTelemetry,
    ) {
        let n = STRETCH_FFT_SIZE;
        let hop = STRETCH_HOP_SIZE;
        let len_f = buffer.len() as f64;

        let lo = p.start.clamp(0.0, 0.98) as f64;
        let hi = p.end.clamp((lo + 0.02).min(1.0) as f32, 1.0) as f64;
        let span = (hi - lo).max(0.01);

        // Track user waveform scrub (clamped inside active [start, end] loop slice)
        if (p.position - self.last_param_pos).abs() > 0.002 {
            self.read_norm = (p.position.clamp(0.0, 1.0) as f64).clamp(lo, hi);
            self.last_param_pos = p.position;
        } else if self.read_norm < lo || self.read_norm > hi {
            self.read_norm = self.read_norm.clamp(lo, hi);
        }

        // Advance read pointer according to stretch hop ratio (down to 1.0x real-time speed!)
        let stretch = p.factor.clamp(1.0, 100.0) as f64;
        let effective_start_abs = if p.freeze {
            // Parked on exact frozen position inside [lo, hi]!
            self.read_norm * len_f
        } else {
            let filled = buffer.filled_samples() as f64;
            if filled < n as f64 {
                // Warmup: pull most recent live window
                let pos = (buffer.write_idx() as f64 - filled.max(1.0)).rem_euclid(len_f);
                self.read_norm = pos / len_f;
                pos
            } else {
                // Genuinely advance read head slowly at HOP / stretch strictly inside [lo, hi]!
                if stretch < 99.5 {
                    let displace = (hop as f64 / stretch) / len_f;
                    self.read_norm = lo + (self.read_norm + displace - lo).rem_euclid(span);
                }
                let filled_norm = (filled / len_f).clamp(0.0, 1.0);
                if filled_norm < 0.999 && lo < 0.001 && hi > 0.999 {
                    let max_start = ((filled - n as f64).max(0.0)) / len_f;
                    if max_start > 0.001 && self.read_norm > max_start {
                        self.read_norm = self.read_norm.rem_euclid(max_start);
                    }
                }
                let read_abs = self.read_norm * len_f;
                // Keep window slightly behind write head if live audio is still coming in across full buffer
                if p.capture && buffer.filled_samples() >= buffer.len() && lo < 0.001 && hi > 0.999 {
                    let behind = (buffer.write_idx() as f64 - read_abs).rem_euclid(len_f);
                    if behind < n as f64 {
                        let safe = (buffer.write_idx() as f64 - n as f64 * 1.15).rem_euclid(len_f);
                        self.read_norm = safe / len_f;
                        safe
                    } else {
                        read_abs
                    }
                } else {
                    read_abs
                }
            }
        };

        // 1. Slice N samples from shared 12s ring buffer & apply analysis window
        for i in 0..n {
            let (sl, sr) = buffer.read_abs_hermite(effective_start_abs + i as f64);
            let w = self.window[i];
            self.fft_buf_l[i] = Complex::new(sl * w, 0.0);
            self.fft_buf_r[i] = Complex::new(sr * w, 0.0);
        }

        // 2. Forward FFT
        self.fft_fwd
            .process_with_scratch(&mut self.fft_buf_l, &mut self.fft_scratch);
        self.fft_fwd
            .process_with_scratch(&mut self.fft_buf_r, &mut self.fft_scratch);

        // 3. Extract pure magnitude spectrum + Wide Capture exponential sustain!
        let mut raw_peak = 0.0_f32;
        for k in 0..STRETCH_BINS {
            let cl = self.fft_buf_l[k];
            let cr = self.fft_buf_r[k];
            let ml = (cl.re * cl.re + cl.im * cl.im).sqrt();
            let mr = (cr.re * cr.re + cr.im * cr.im).sqrt();
            self.mag_l[k] = ml;
            self.mag_r[k] = mr;
            raw_peak = raw_peak.max(ml.max(mr));
        }

        let capture_active = p.capture && !p.freeze;
        let sustain = (0.35 + ((stretch as f32) / 100.0).sqrt() * 0.56).clamp(0.35, 0.92);
        let fresh_w = 1.0 - sustain;
        let mut frame_peak = 0.0001_f32;

        if capture_active {
            if !self.prev_capture_active || self.hold_mag_l.iter().all(|&v| v == 0.0) {
                self.hold_mag_l.copy_from_slice(&self.mag_l);
                self.hold_mag_r.copy_from_slice(&self.mag_r);
            } else {
                // Keep velvety wash alive even on short notes/chords when Wide Capture is active
                let hold_decay = if raw_peak > 0.002 { sustain } else { 0.965 };
                let inject = if raw_peak > 0.002 { fresh_w } else { 0.0 };
                for k in 0..STRETCH_BINS {
                    self.hold_mag_l[k] =
                        (self.hold_mag_l[k] * hold_decay + self.mag_l[k] * inject).max(self.mag_l[k] * 0.72);
                    self.hold_mag_r[k] =
                        (self.hold_mag_r[k] * hold_decay + self.mag_r[k] * inject).max(self.mag_r[k] * 0.72);
                }
            }
            self.mag_l.copy_from_slice(&self.hold_mag_l);
            self.mag_r.copy_from_slice(&self.hold_mag_r);
        } else if !p.freeze {
            // Non-capture loop mode: keep stretching stored buffer + subtle hold blend without dry refill drop
            for k in 0..STRETCH_BINS {
                let bl = self.hold_mag_l[k] * 0.55 + self.mag_l[k] * 0.45;
                let br = self.hold_mag_r[k] * 0.55 + self.mag_r[k] * 0.45;
                self.hold_mag_l[k] = bl;
                self.hold_mag_r[k] = br;
                self.mag_l[k] = bl;
                self.mag_r[k] = br;
            }
        }
        self.prev_capture_active = capture_active;

        for k in 0..STRETCH_BINS {
            frame_peak = frame_peak.max(self.mag_l[k].max(self.mag_r[k]));
        }

        // 4. Optional frequency-domain bin smoothing (Blur) via O(N) prefix-free sliding boxcar
        let radius = (p.blur.clamp(0.0, 1.0) * 8.0).round() as usize;
        if radius == 0 {
            self.smooth_mag_l.copy_from_slice(&self.mag_l);
            self.smooth_mag_r.copy_from_slice(&self.mag_r);
        } else {
            let inv = 1.0 / (radius * 2 + 1) as f32;
            let mut acc_l = self.mag_l[0] * (radius + 1) as f32;
            let mut acc_r = self.mag_r[0] * (radius + 1) as f32;
            for j in 1..=radius {
                acc_l += self.mag_l[j.min(STRETCH_BINS - 1)];
                acc_r += self.mag_r[j.min(STRETCH_BINS - 1)];
            }
            for k in 0..STRETCH_BINS {
                self.smooth_mag_l[k] = acc_l * inv;
                self.smooth_mag_r[k] = acc_r * inv;
                let rem_idx = k.saturating_sub(radius);
                let add_idx = (k + radius + 1).min(STRETCH_BINS - 1);
                acc_l += self.mag_l[add_idx] - self.mag_l[rem_idx];
                acc_r += self.mag_r[add_idx] - self.mag_r[rem_idx];
            }
        }

        // 5. Pitch Shift + Shimmer/Sub + Spectral Gate + Tilt
        let shift_ratio = semitones_to_ratio(p.shift.clamp(-12.0, 12.0)).max(0.25);
        let shimmer = p.shimmer.clamp(-1.0, 1.0);
        let gate_thresh = p.gate.powi(2) * frame_peak * 0.42;
        let tilt = p.tilt.clamp(-1.0, 1.0);

        for k in 0..STRETCH_BINS {
            let src_k = k as f32 / shift_ratio;
            let (mut ml, mut mr) = if src_k >= 0.0 && src_k < (STRETCH_BINS - 1) as f32 {
                let i0 = (src_k as usize).min(STRETCH_BINS - 2);
                let frac = (src_k - i0 as f32).clamp(0.0, 1.0);
                (
                    self.smooth_mag_l[i0] * (1.0 - frac) + self.smooth_mag_l[i0 + 1] * frac,
                    self.smooth_mag_r[i0] * (1.0 - frac) + self.smooth_mag_r[i0 + 1] * frac,
                )
            } else {
                (0.0, 0.0)
            };

            if shimmer > 0.01 {
                let half = k / 2;
                ml += self.smooth_mag_l[half] * shimmer * 0.55;
                mr += self.smooth_mag_r[half] * shimmer * 0.55;
            } else if shimmer < -0.01 {
                let dbl = k * 2;
                if dbl < STRETCH_BINS {
                    let amt = -shimmer * 0.65;
                    ml += self.smooth_mag_l[dbl] * amt;
                    mr += self.smooth_mag_r[dbl] * amt;
                }
            }

            if gate_thresh > 0.0001 {
                let avg = 0.5 * (ml + mr);
                if avg < gate_thresh {
                    let atten = (avg / gate_thresh).powi(2);
                    ml *= atten;
                    mr *= atten;
                }
            }

            let norm_f = (k as f32 / STRETCH_BINS as f32).sqrt();
            let tilt_gain = (1.0 + tilt * (norm_f * 2.0 - 0.85)).clamp(0.15, 2.6);
            self.work_mag_l[k] = ml * tilt_gain;
            self.work_mag_r[k] = mr * tilt_gain;
        }

        // Publish 64 log-spaced spectral bars + independent stretch playhead
        telemetry
            .stretch_playhead_norm
            .store(self.read_norm as f32, Ordering::Relaxed);
        for b in 0..SPECTRUM_BINS {
            let t0 = b as f32 / SPECTRUM_BINS as f32;
            let t1 = (b + 1) as f32 / SPECTRUM_BINS as f32;
            let k0 = ((t0 * t0 * (STRETCH_BINS - 2) as f32) as usize).clamp(1, STRETCH_BINS - 2);
            let k1 = ((t1 * t1 * (STRETCH_BINS - 2) as f32) as usize).clamp(k0 + 1, STRETCH_BINS - 1);
            let mut acc = 0.0_f32;
            for k in k0..k1 {
                acc = acc.max(0.5 * (self.work_mag_l[k] + self.work_mag_r[k]));
            }
            let norm = (acc / frame_peak.max(0.001)).sqrt().clamp(0.0, 1.0);
            let prev = telemetry.spectrum_bins[b].load(Ordering::Relaxed);
            telemetry.spectrum_bins[b].store(prev * 0.45 + norm * 0.55, Ordering::Relaxed);
        }

        // 6. 100% pure uniform random phase scrambling for smooth spectral wash
        // Stereo decorrelation controlled smoothly by `width`
        let width = p.width.clamp(0.0, 1.0);
        self.fft_buf_l[0] = Complex::new(0.0, 0.0);
        self.fft_buf_r[0] = Complex::new(0.0, 0.0);
        for k in 1..(STRETCH_BINS - 1) {
            let phi_l = self.rng.next_f32() * TAU;
            let phi_r = phi_l + self.rng.next_bipolar() * PI * width;
            let ml = self.work_mag_l[k];
            let mr = self.work_mag_r[k];
            let cl = Complex::new(ml * phi_l.cos(), ml * phi_l.sin());
            let cr = Complex::new(mr * phi_r.cos(), mr * phi_r.sin());
            self.fft_buf_l[k] = cl;
            self.fft_buf_r[k] = cr;
            self.fft_buf_l[n - k] = cl.conj();
            self.fft_buf_r[n - k] = cr.conj();
        }
        self.fft_buf_l[STRETCH_BINS - 1] = Complex::new(0.0, 0.0);
        self.fft_buf_r[STRETCH_BINS - 1] = Complex::new(0.0, 0.0);

        // 7. Inverse FFT
        self.fft_inv
            .process_with_scratch(&mut self.fft_buf_l, &mut self.fft_scratch);
        self.fft_inv
            .process_with_scratch(&mut self.fft_buf_r, &mut self.fft_scratch);

        // 8. Synthesis window + clean 50% Overlap-Add (`ready = tail + first_half`)
        for i in 0..hop {
            let w0 = self.window[i] * self.ola_scale;
            let w1 = self.window[i + hop] * self.ola_scale;
            self.ready_l[i] = self.tail_l[i] + self.fft_buf_l[i].re * w0;
            self.ready_r[i] = self.tail_r[i] + self.fft_buf_r[i].re * w0;
            self.tail_l[i] = self.fft_buf_l[i + hop].re * w1;
            self.tail_r[i] = self.fft_buf_r[i + hop].re * w1;
        }
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        buffer: &StereoRingBuffer,
        p: &StretchParamsSnapshot,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        if self.out_cursor == 0 {
            self.synthesize_next_hop(buffer, p, telemetry);
        }
        let idx = self.out_cursor % STRETCH_HOP_SIZE;
        let ol = self.ready_l[idx];
        let or = self.ready_r[idx];
        self.out_cursor += 1;
        if self.out_cursor >= STRETCH_HOP_SIZE {
            self.out_cursor = 0;
        }
        // Calibrated makeup gain so Stretch matches Cloud/Quantic RMS loudness at 0.0 dB
        (ol * 0.78, or * 0.78)
    }
}
