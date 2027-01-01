use crate::dsp::hermite;
use crate::telemetry::{UiTelemetry, WAVEFORM_BARS};
use std::sync::atomic::Ordering;

pub const BUFFER_SECONDS: usize = 12;

/// Buffer source mode — structured cleanly so v2 can add `LoadedSample(Arc<...>)`
/// for WAV drag-and-drop without rewriting the granular engines.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BufferMode {
    Live,
    Frozen,
}

/// 12-second stereo circular buffer with Hermite interpolation and lock-free UI waveform peaks.
pub struct StereoRingBuffer {
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    len: usize,
    write_idx: usize,
    filled_samples: usize,
    mode: BufferMode,
    peak_acc: f32,
    samples_since_peak: usize,
    last_bar_idx: usize,
}

impl StereoRingBuffer {
    pub fn new(sample_rate: f32) -> Self {
        let len = ((sample_rate.max(8000.0) as usize) * BUFFER_SECONDS).max(16384);
        Self {
            buf_l: vec![0.0; len],
            buf_r: vec![0.0; len],
            len,
            write_idx: 0,
            filled_samples: 0,
            mode: BufferMode::Live,
            peak_acc: 0.0,
            samples_since_peak: 0,
            last_bar_idx: 0,
        }
    }

    pub fn resize(&mut self, sample_rate: f32) {
        let new_len = ((sample_rate.max(8000.0) as usize) * BUFFER_SECONDS).max(16384);
        if new_len != self.len {
            self.buf_l.resize(new_len, 0.0);
            self.buf_r.resize(new_len, 0.0);
            self.len = new_len;
        }
        self.clear();
    }

    pub fn clear(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write_idx = 0;
        self.filled_samples = 0;
        self.peak_acc = 0.0;
        self.samples_since_peak = 0;
        self.last_bar_idx = 0;
    }

    #[inline]
    pub fn len(&self) -> usize {
        self.len
    }

    #[inline]
    pub fn write_idx(&self) -> usize {
        self.write_idx
    }

    #[inline]
    pub fn filled_samples(&self) -> usize {
        self.filled_samples
    }

    #[inline]
    pub fn mode(&self) -> BufferMode {
        self.mode
    }

    #[inline]
    pub fn set_mode(&mut self, mode: BufferMode) {
        self.mode = mode;
    }

    #[inline]
    pub fn push(&mut self, l: f32, r: f32) {
        if self.mode == BufferMode::Frozen {
            return;
        }
        let idx = self.write_idx;
        self.buf_l[idx] = if l.is_finite() { l } else { 0.0 };
        self.buf_r[idx] = if r.is_finite() { r } else { 0.0 };
        self.write_idx = (idx + 1) % self.len;
        if self.filled_samples < self.len {
            self.filled_samples += 1;
        }

        let mag = l.abs().max(r.abs());
        if mag > self.peak_acc {
            self.peak_acc = mag;
        }
        self.samples_since_peak += 1;
    }

    /// Mix subtle feedback back into the latest live buffer slot (no-op when frozen).
    #[inline]
    pub fn add_feedback(&mut self, l: f32, r: f32, amount: f32) {
        if self.mode == BufferMode::Frozen || amount <= 0.0005 {
            return;
        }
        let prev = if self.write_idx == 0 {
            self.len - 1
        } else {
            self.write_idx - 1
        };
        let fl = self.buf_l[prev] + l * amount;
        let fr = self.buf_r[prev] + r * amount;
        // Soft clamp feedback energy to guarantee eternal stability
        self.buf_l[prev] = fl.clamp(-2.0, 2.0);
        self.buf_r[prev] = fr.clamp(-2.0, 2.0);
    }

    /// Update the lock-free UI waveform display peak array periodically.
    #[inline]
    pub fn update_telemetry(&mut self, telemetry: &UiTelemetry) {
        self.update_telemetry_target(
            &telemetry.waveform_peaks,
            &telemetry.write_head_norm,
            &telemetry.is_frozen,
        );
    }

    /// Update an arbitrary per-engine waveform peak buffer + write head + frozen indicator.
    #[inline]
    pub fn update_telemetry_target(
        &mut self,
        peaks: &[atomic_float::AtomicF32; WAVEFORM_BARS],
        write_head: &atomic_float::AtomicF32,
        frozen_flag: &std::sync::atomic::AtomicBool,
    ) {
        frozen_flag.store(self.mode == BufferMode::Frozen, Ordering::Relaxed);
        let head_norm = self.write_idx as f32 / self.len as f32;
        write_head.store(head_norm, Ordering::Relaxed);

        if self.mode == BufferMode::Live && self.samples_since_peak >= 64 {
            let bar = ((self.write_idx * WAVEFORM_BARS) / self.len).min(WAVEFORM_BARS - 1);
            let peak = self.peak_acc.min(1.0);
            if bar != self.last_bar_idx {
                peaks[bar].store(peak, Ordering::Relaxed);
                self.last_bar_idx = bar;
            } else {
                let prev = peaks[bar].load(Ordering::Relaxed);
                peaks[bar].store(prev.max(peak), Ordering::Relaxed);
            }
            self.peak_acc *= 0.25;
            self.samples_since_peak = 0;
        }
    }

    #[inline]
    pub fn read_abs_hermite(&self, abs_pos: f64) -> (f32, f32) {
        let len = self.len;
        if len == 0 {
            return (0.0, 0.0);
        }
        let (i0, t) = crate::dsp::wrap_buffer_pos_f64(abs_pos, len);

        let im1 = if i0 == 0 { len - 1 } else { i0 - 1 };
        let i1 = (i0 + 1) % len;
        let i2 = (i0 + 2) % len;

        let l = hermite(self.buf_l[im1], self.buf_l[i0], self.buf_l[i1], self.buf_l[i2], t);
        let r = hermite(self.buf_r[im1], self.buf_r[i0], self.buf_r[i1], self.buf_r[i2], t);
        (l, r)
    }

    #[inline]
    pub fn read_delay_hermite(&self, delay_samples: f64) -> (f32, f32) {
        if self.len < 5 {
            return (0.0, 0.0);
        }
        let d = if delay_samples.is_finite() {
            delay_samples
        } else {
            1.0
        };
        let abs_pos = self.write_idx as f64 - d.clamp(1.0, (self.len - 4) as f64);
        self.read_abs_hermite(abs_pos)
    }
}
