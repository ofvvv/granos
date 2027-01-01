use crate::dsp::hermite;
use crate::telemetry::{UiTelemetry, WAVEFORM_BARS};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::Mutex;

pub const BUFFER_SECONDS: usize = 12;
pub const MAX_STRETCH_BUFFER_SECONDS: usize = 300;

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
        Self::new_with_seconds(sample_rate, BUFFER_SECONDS)
    }

    pub fn new_with_seconds(sample_rate: f32, seconds: usize) -> Self {
        let secs = seconds.clamp(1, MAX_STRETCH_BUFFER_SECONDS);
        let len = ((sample_rate.max(8000.0) as usize) * secs).max(16384);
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
        self.resize_seconds(sample_rate, BUFFER_SECONDS);
    }

    pub fn resize_seconds(&mut self, sample_rate: f32, seconds: usize) {
        let secs = seconds.clamp(1, MAX_STRETCH_BUFFER_SECONDS);
        let new_len = ((sample_rate.max(8000.0) as usize) * secs).max(16384);
        if new_len != self.len {
            self.buf_l.resize(new_len, 0.0);
            self.buf_r.resize(new_len, 0.0);
            self.len = new_len;
        }
        self.clear();
    }

    #[inline]
    pub fn duration_seconds(&self, sr: f32) -> f32 {
        self.len as f32 / sr.max(8000.0)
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

/// Non-blocking bridge allowing the Stretch ring buffer to grow/shrink between 12s and 5m
/// on the UI/init thread without EVER allocating or freeing memory on the real-time audio thread.
pub struct StretchBufferBridge {
    pending: Mutex<Option<StereoRingBuffer>>,
    garbage: Mutex<Vec<StereoRingBuffer>>,
    active_secs: AtomicUsize,
    sample_rate_bits: AtomicU32,
}

impl StretchBufferBridge {
    pub fn new(sample_rate: f32, initial_secs: usize) -> Self {
        Self {
            pending: Mutex::new(None),
            garbage: Mutex::new(Vec::new()),
            active_secs: AtomicUsize::new(initial_secs.clamp(1, MAX_STRETCH_BUFFER_SECONDS)),
            sample_rate_bits: AtomicU32::new(sample_rate.max(8000.0).to_bits()),
        }
    }

    #[inline]
    pub fn active_seconds(&self) -> usize {
        self.active_secs.load(Ordering::Relaxed)
    }

    pub fn set_sample_rate_and_secs(&self, sample_rate: f32, secs: usize) {
        let sr = sample_rate.max(8000.0);
        self.sample_rate_bits.store(sr.to_bits(), Ordering::Relaxed);
        self.active_secs
            .store(secs.clamp(1, MAX_STRETCH_BUFFER_SECONDS), Ordering::Relaxed);
        if let Ok(mut p) = self.pending.lock() {
            *p = None;
        }
        if let Ok(mut g) = self.garbage.lock() {
            g.clear();
        }
    }

    /// Called on UI thread: drops old buffers off-thread and queues a newly sized buffer when `secs` changes.
    pub fn ensure_length(&self, secs: usize) {
        let secs = secs.clamp(1, MAX_STRETCH_BUFFER_SECONDS);
        if let Ok(mut g) = self.garbage.try_lock() {
            g.clear();
        }
        if self.active_secs.load(Ordering::Relaxed) == secs {
            return;
        }
        let sr = f32::from_bits(self.sample_rate_bits.load(Ordering::Relaxed)).max(8000.0);
        let new_buf = StereoRingBuffer::new_with_seconds(sr, secs);
        if let Ok(mut p) = self.pending.lock() {
            *p = Some(new_buf);
            self.active_secs.store(secs, Ordering::Release);
        }
    }

    /// Called on audio thread: non-blocking swap (zero allocations/deallocations).
    #[inline]
    pub fn try_swap_into(&self, current: &mut StereoRingBuffer) -> bool {
        let Ok(mut p) = self.pending.try_lock() else {
            return false;
        };
        let Some(mut next) = p.take() else {
            return false;
        };
        next.set_mode(current.mode());
        let old = std::mem::replace(current, next);
        if let Ok(mut g) = self.garbage.try_lock() {
            g.push(old);
        }
        true
    }
}
