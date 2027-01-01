use atomic_float::AtomicF32;
use crossbeam::queue::ArrayQueue;
use parking_lot::Mutex;
use std::fs;
use std::io::Write;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_CAPTURE_SECS: u32 = 300; // 5 minutes max (Edison-style expanding buffer)
pub const CAPTURE_PEAKS: usize = 192;
const RING_CAPACITY: usize = 65_536; // ~512 KB fixed lock-free SPSC transfer queue

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum CaptureState {
    Idle = 0,
    Recording = 1,
    Ready = 2,
}

impl CaptureState {
    #[inline]
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Recording,
            2 => Self::Ready,
            _ => Self::Idle,
        }
    }
}

pub fn captures_dir() -> PathBuf {
    std::env::temp_dir().join("ofv_grain_captures")
}

/// Lock-free real-time stereo output recorder for Edison-style expanding capture (up to 5 min)
/// & drag-to-playlist 24-bit WAV export. Audio thread only performs a non-blocking push into
/// a fixed SPSC `ArrayQueue`; UI thread lazily grows `storage` and rescales `peaks`.
pub struct CaptureRecorder {
    state: AtomicU8,
    audio_frames_pushed: AtomicUsize,
    recorded_frames: AtomicUsize,
    target_frames: AtomicUsize,
    duration_secs: AtomicU32,
    sample_rate: AtomicF32,
    capture_gen: AtomicU64,
    ring: ArrayQueue<(f32, f32)>,
    storage: Mutex<(Vec<f32>, Vec<f32>)>,
    pub peaks: [AtomicF32; CAPTURE_PEAKS],
}

impl Default for CaptureRecorder {
    fn default() -> Self {
        Self::new(44100.0)
    }
}

impl CaptureRecorder {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let max_f = (MAX_CAPTURE_SECS as f32 * sr) as usize;
        Self {
            state: AtomicU8::new(CaptureState::Idle as u8),
            audio_frames_pushed: AtomicUsize::new(0),
            recorded_frames: AtomicUsize::new(0),
            target_frames: AtomicUsize::new(max_f.max(4096)),
            duration_secs: AtomicU32::new(MAX_CAPTURE_SECS),
            sample_rate: AtomicF32::new(sr),
            capture_gen: AtomicU64::new(0),
            ring: ArrayQueue::new(RING_CAPACITY),
            storage: Mutex::new((Vec::new(), Vec::new())),
            peaks: std::array::from_fn(|_| AtomicF32::new(0.0)),
        }
    }

    pub fn set_sample_rate(&self, sr: f32) {
        self.sample_rate.store(sr.max(8000.0), Ordering::Relaxed);
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate.load(Ordering::Relaxed).max(8000.0)
    }

    pub fn set_duration_secs(&self, secs: u32) {
        self.duration_secs
            .store(secs.clamp(2, MAX_CAPTURE_SECS), Ordering::Relaxed);
    }

    pub fn duration_secs(&self) -> u32 {
        self.duration_secs
            .load(Ordering::Relaxed)
            .clamp(2, MAX_CAPTURE_SECS)
    }

    #[inline]
    pub fn state(&self) -> CaptureState {
        CaptureState::from_u8(self.state.load(Ordering::Acquire))
    }

    #[inline]
    pub fn recorded_frames(&self) -> usize {
        self.recorded_frames.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn target_frames(&self) -> usize {
        self.target_frames.load(Ordering::Relaxed).max(1)
    }

    #[inline]
    pub fn capture_gen(&self) -> u64 {
        self.capture_gen.load(Ordering::Acquire)
    }

    pub fn recorded_seconds(&self) -> f32 {
        self.recorded_frames() as f32 / self.sample_rate()
    }

    pub fn start_recording(&self) {
        // Disarm first so audio thread stops appending while resetting counters
        self.state.store(CaptureState::Idle as u8, Ordering::Release);
        while self.ring.pop().is_some() {}
        if let Some(mut st) = self.storage.try_lock() {
            st.0.clear();
            st.1.clear();
        } else {
            let mut st = self.storage.lock();
            st.0.clear();
            st.1.clear();
        }
        let sr = self.sample_rate();
        let secs = self.duration_secs();
        let target = ((secs as f32 * sr) as usize).max(4096);
        self.audio_frames_pushed.store(0, Ordering::Relaxed);
        self.recorded_frames.store(0, Ordering::Relaxed);
        self.target_frames.store(target, Ordering::Relaxed);
        for p in &self.peaks {
            p.store(0.0, Ordering::Relaxed);
        }
        self.capture_gen.fetch_add(1, Ordering::AcqRel);
        self.state
            .store(CaptureState::Recording as u8, Ordering::Release);
    }

    /// UI-thread drain: pulls queued audio frames into lazily grown stereo storage
    /// and rescales `peaks` across `0..recorded_frames` (Edison-style expanding waveform).
    pub fn drain_into_storage(&self) {
        let max_frames = self.target_frames.load(Ordering::Relaxed).max(1);
        let mut st = self.storage.lock();
        let mut added = false;
        while st.0.len() < max_frames {
            match self.ring.pop() {
                Some((l, r)) => {
                    st.0.push(l);
                    st.1.push(r);
                    added = true;
                }
                None => break,
            }
        }
        // Discard any surplus frames past cap
        if st.0.len() >= max_frames {
            while self.ring.pop().is_some() {}
        }
        let len = st.0.len();
        self.recorded_frames.store(len, Ordering::Relaxed);

        if added && len > 0 {
            for bar in 0..CAPTURE_PEAKS {
                let s0 = (bar * len) / CAPTURE_PEAKS;
                let s1 = (((bar + 1) * len) / CAPTURE_PEAKS).max(s0 + 1).min(len);
                let step = ((s1 - s0) / 128).max(1);
                let mut peak = 0.0_f32;
                let mut i = s0;
                while i < s1 {
                    let m = st.0[i].abs().max(st.1[i].abs());
                    if m > peak {
                        peak = m;
                    }
                    i += step;
                }
                self.peaks[bar].store(peak.clamp(0.0, 1.0), Ordering::Relaxed);
            }
        }

        if len >= max_frames && self.state() == CaptureState::Recording {
            self.capture_gen.fetch_add(1, Ordering::AcqRel);
            self.state
                .store(CaptureState::Ready as u8, Ordering::Release);
        }
    }

    pub fn stop_recording(&self) {
        if self.state() == CaptureState::Recording {
            self.state.store(CaptureState::Idle as u8, Ordering::Release);
            self.drain_into_storage();
            let n = self.recorded_frames.load(Ordering::Relaxed);
            let next = if n > 512 {
                self.capture_gen.fetch_add(1, Ordering::AcqRel);
                CaptureState::Ready
            } else {
                CaptureState::Idle
            };
            self.state.store(next as u8, Ordering::Release);
        }
    }

    pub fn clear(&self) {
        self.state.store(CaptureState::Idle as u8, Ordering::Release);
        while self.ring.pop().is_some() {}
        let mut st = self.storage.lock();
        st.0.clear();
        st.1.clear();
        st.0.shrink_to_fit();
        st.1.shrink_to_fit();
        drop(st);
        self.audio_frames_pushed.store(0, Ordering::Relaxed);
        self.recorded_frames.store(0, Ordering::Relaxed);
        for p in &self.peaks {
            p.store(0.0, Ordering::Relaxed);
        }
        self.capture_gen.fetch_add(1, Ordering::AcqRel);
    }

    /// Real-time audio-thread capture hook. Costs 1 relaxed atomic load when idle;
    /// zero allocations and zero locks when recording.
    #[inline]
    pub fn push_sample(&self, l: f32, r: f32) {
        if self.state.load(Ordering::Relaxed) != CaptureState::Recording as u8 {
            return;
        }
        let pushed = self.audio_frames_pushed.load(Ordering::Relaxed);
        let target = self.target_frames.load(Ordering::Relaxed).max(1);
        if pushed >= target {
            self.capture_gen.fetch_add(1, Ordering::AcqRel);
            self.state
                .store(CaptureState::Ready as u8, Ordering::Release);
            return;
        }

        let sl = if l.is_finite() { l.clamp(-1.0, 1.0) } else { 0.0 };
        let sr = if r.is_finite() { r.clamp(-1.0, 1.0) } else { 0.0 };
        let _ = self.ring.push((sl, sr));

        let next = pushed + 1;
        self.audio_frames_pushed.store(next, Ordering::Relaxed);
        if next >= target {
            self.capture_gen.fetch_add(1, Ordering::AcqRel);
            self.state
                .store(CaptureState::Ready as u8, Ordering::Release);
        }
    }

    /// Export captured audio to a valid 24-bit signed stereo PCM WAV file with 10 ms fade-in/out.
    pub fn export_wav(&self) -> Result<PathBuf, String> {
        self.drain_into_storage();
        let st = self.storage.lock();
        let frames = st.0.len().min(st.1.len());
        if frames == 0 {
            return Err("No captured audio yet".to_string());
        }
        let sr = self.sample_rate().round().clamp(8000.0, 192000.0) as u32;
        let dir = captures_dir();
        fs::create_dir_all(&dir).map_err(|e| format!("Could not create capture dir: {e}"))?;
        prune_old_captures(&dir, 20);

        static EXPORT_SEQ: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        let seq = EXPORT_SEQ.fetch_add(1, Ordering::Relaxed);
        let path = dir.join(format!("ofv_grain_{stamp}_{seq}.wav"));
        let mut file =
            fs::File::create(&path).map_err(|e| format!("Could not create WAV file: {e}"))?;

        let channels: u16 = 2;
        let bits_per_sample: u16 = 24;
        let bytes_per_sample: u32 = 3;
        let block_align: u16 = channels * (bits_per_sample / 8);
        let byte_rate: u32 = sr * block_align as u32;
        let data_bytes: u32 = (frames as u32) * (block_align as u32);
        let riff_size: u32 = 36 + data_bytes;

        let mut header = [0u8; 44];
        header[0..4].copy_from_slice(b"RIFF");
        header[4..8].copy_from_slice(&riff_size.to_le_bytes());
        header[8..12].copy_from_slice(b"WAVE");
        header[12..16].copy_from_slice(b"fmt ");
        header[16..20].copy_from_slice(&16u32.to_le_bytes());
        header[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
        header[22..24].copy_from_slice(&channels.to_le_bytes());
        header[24..28].copy_from_slice(&sr.to_le_bytes());
        header[28..32].copy_from_slice(&byte_rate.to_le_bytes());
        header[32..34].copy_from_slice(&block_align.to_le_bytes());
        header[34..36].copy_from_slice(&bits_per_sample.to_le_bytes());
        header[36..40].copy_from_slice(b"data");
        header[40..44].copy_from_slice(&data_bytes.to_le_bytes());
        file.write_all(&header)
            .map_err(|e| format!("WAV header write failed: {e}"))?;

        let fade_len = ((sr as f32 * 0.010) as usize).min(frames / 2).max(1);
        let mut chunk = Vec::with_capacity(4096 * bytes_per_sample as usize * 2);
        for i in 0..frames {
            let mut env = 1.0_f32;
            if i < fade_len {
                env = i as f32 / fade_len as f32;
            } else if i + fade_len >= frames {
                env = (frames - 1 - i) as f32 / fade_len as f32;
            }
            let l = (st.0[i] * env).clamp(-1.0, 1.0);
            let r = (st.1[i] * env).clamp(-1.0, 1.0);
            let li = (l * 8_388_607.0).round() as i32;
            let ri = (r * 8_388_607.0).round() as i32;
            let lb = li.to_le_bytes();
            let rb = ri.to_le_bytes();
            chunk.extend_from_slice(&lb[0..3]);
            chunk.extend_from_slice(&rb[0..3]);
            if chunk.len() >= 24_576 {
                file.write_all(&chunk)
                    .map_err(|e| format!("WAV write failed: {e}"))?;
                chunk.clear();
            }
        }
        if !chunk.is_empty() {
            file.write_all(&chunk)
                .map_err(|e| format!("WAV final write failed: {e}"))?;
        }
        file.flush()
            .map_err(|e| format!("WAV flush failed: {e}"))?;
        Ok(path)
    }
}

fn prune_old_captures(dir: &std::path::Path, max_keep: usize) {
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    let mut wavs: Vec<(SystemTime, PathBuf)> = rd
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("wav"))
        .filter_map(|p| {
            let modified = fs::metadata(&p).ok()?.modified().ok()?;
            Some((modified, p))
        })
        .collect();
    if wavs.len() <= max_keep {
        return;
    }
    wavs.sort_by_key(|(t, _)| *t);
    let to_remove = wavs.len() - max_keep;
    for (_, p) in wavs.into_iter().take(to_remove) {
        let _ = fs::remove_file(p);
    }
}
