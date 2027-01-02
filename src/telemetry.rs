use atomic_float::AtomicF32;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

pub const WAVEFORM_BARS: usize = 384;
pub const MAX_VIS_GRAINS: usize = 32;
pub const SPECTRUM_BINS: usize = 64;
pub const PAINT_COLS: usize = 24;
pub const PAINT_ROWS: usize = 12;
pub const SHAPER_POINTS: usize = 16;
pub const MAX_VIS_FX_SLOTS: usize = 32;

/// Lock-free telemetry bridge between audio thread and editor UI thread.
/// No allocations and no mutex locks on the real-time audio path.
pub struct UiTelemetry {
    pub waveform_peaks: [AtomicF32; WAVEFORM_BARS],
    pub write_head_norm: AtomicF32,

    /// Strictly independent per-engine waveform peak buffers & write heads.
    pub cloud_waveform_peaks: [AtomicF32; WAVEFORM_BARS],
    pub quantic_waveform_peaks: [AtomicF32; WAVEFORM_BARS],
    pub stretch_waveform_peaks: [AtomicF32; WAVEFORM_BARS],
    pub cloud_write_head_norm: AtomicF32,
    pub quantic_write_head_norm: AtomicF32,
    pub stretch_write_head_norm: AtomicF32,
    pub cloud_frozen: AtomicBool,
    pub quantic_frozen: AtomicBool,
    pub stretch_frozen: AtomicBool,

    pub grain_pos: [AtomicF32; MAX_VIS_GRAINS],
    pub grain_amp: [AtomicF32; MAX_VIS_GRAINS],
    pub grain_pitch: [AtomicF32; MAX_VIS_GRAINS],
    pub grain_active: [AtomicBool; MAX_VIS_GRAINS],
    pub grain_rev: [AtomicBool; MAX_VIS_GRAINS],

    pub spectrum_bins: [AtomicF32; SPECTRUM_BINS],

    pub energy_bass: AtomicF32,
    pub energy_mid: AtomicF32,
    pub energy_treble: AtomicF32,

    pub in_peak: AtomicF32,
    pub out_peak_l: AtomicF32,
    pub out_peak_r: AtomicF32,
    pub out_rms_l: AtomicF32,
    pub out_rms_r: AtomicF32,
    pub limiter_hit: AtomicF32,

    /// Strictly independent per-engine playhead indicators (0.0..=1.0).
    pub cloud_playhead_norm: AtomicF32,
    pub quantic_playhead_norm: AtomicF32,
    pub stretch_playhead_norm: AtomicF32,

    /// Exact count of Cloud grains currently sounding right now.
    pub cloud_active_grains: AtomicU32,

    /// Animated visual telemetry for dynamic FX cards.
    pub shaper_phase: AtomicF32,
    pub paint_col_phase: AtomicF32,
    pub furnace_in_level: AtomicF32,
    pub slot_levels: [AtomicF32; MAX_VIS_FX_SLOTS],
    pub slot_pulse_seq: [AtomicU32; MAX_VIS_FX_SLOTS],
    pub slot_pulse_amp: [AtomicF32; MAX_VIS_FX_SLOTS],
    pub slot_delay_sec: [AtomicF32; MAX_VIS_FX_SLOTS],
    pub slot_mod_phase: [AtomicF32; MAX_VIS_FX_SLOTS],

    /// Polyphonic MIDI, external sidechain (4 stereo buses), and live FX visualizer telemetry.
    pub midi_active_voices: AtomicU32,
    pub main_in_active: AtomicBool,
    pub sidechain_active: AtomicBool,
    pub aux_active_mask: AtomicU32,
    pub vocoder_bands: [AtomicF32; 40],
    pub dyn_band_in: [AtomicF32; 3],
    pub dyn_band_gr: [AtomicF32; 3],

    /// Envelope follower, master soft clipper glow, and live host-automated FX slot values.
    pub env_follow_val: AtomicF32,
    pub soft_clip_activity: AtomicF32,
    pub fx_live_norm: [[AtomicF32; 10]; 8],
    pub fx_live_rev: [AtomicU32; 8],
    pub fx_live_dirty_mask: [AtomicU32; 8],

    pub latency_samples: AtomicU32,
    pub sample_rate: AtomicF32,
    pub is_frozen: AtomicBool,
}

impl Default for UiTelemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl UiTelemetry {
    pub fn new() -> Self {
        Self {
            waveform_peaks: std::array::from_fn(|_| AtomicF32::new(0.0)),
            write_head_norm: AtomicF32::new(0.0),

            cloud_waveform_peaks: std::array::from_fn(|_| AtomicF32::new(0.0)),
            quantic_waveform_peaks: std::array::from_fn(|_| AtomicF32::new(0.0)),
            stretch_waveform_peaks: std::array::from_fn(|_| AtomicF32::new(0.0)),
            cloud_write_head_norm: AtomicF32::new(0.0),
            quantic_write_head_norm: AtomicF32::new(0.0),
            stretch_write_head_norm: AtomicF32::new(0.0),
            cloud_frozen: AtomicBool::new(false),
            quantic_frozen: AtomicBool::new(false),
            stretch_frozen: AtomicBool::new(false),

            grain_pos: std::array::from_fn(|_| AtomicF32::new(0.0)),
            grain_amp: std::array::from_fn(|_| AtomicF32::new(0.0)),
            grain_pitch: std::array::from_fn(|_| AtomicF32::new(0.0)),
            grain_active: std::array::from_fn(|_| AtomicBool::new(false)),
            grain_rev: std::array::from_fn(|_| AtomicBool::new(false)),

            spectrum_bins: std::array::from_fn(|_| AtomicF32::new(0.0)),

            energy_bass: AtomicF32::new(0.0),
            energy_mid: AtomicF32::new(0.0),
            energy_treble: AtomicF32::new(0.0),

            in_peak: AtomicF32::new(0.0),
            out_peak_l: AtomicF32::new(0.0),
            out_peak_r: AtomicF32::new(0.0),
            out_rms_l: AtomicF32::new(0.0),
            out_rms_r: AtomicF32::new(0.0),
            limiter_hit: AtomicF32::new(0.0),

            cloud_playhead_norm: AtomicF32::new(0.15),
            quantic_playhead_norm: AtomicF32::new(0.25),
            stretch_playhead_norm: AtomicF32::new(0.25),

            cloud_active_grains: AtomicU32::new(0),

            shaper_phase: AtomicF32::new(0.0),
            paint_col_phase: AtomicF32::new(0.0),
            furnace_in_level: AtomicF32::new(0.0),
            slot_levels: std::array::from_fn(|_| AtomicF32::new(0.0)),
            slot_pulse_seq: std::array::from_fn(|_| AtomicU32::new(0)),
            slot_pulse_amp: std::array::from_fn(|_| AtomicF32::new(0.0)),
            slot_delay_sec: std::array::from_fn(|_| AtomicF32::new(0.25)),
            slot_mod_phase: std::array::from_fn(|_| AtomicF32::new(0.0)),

            midi_active_voices: AtomicU32::new(0),
            main_in_active: AtomicBool::new(false),
            sidechain_active: AtomicBool::new(false),
            aux_active_mask: AtomicU32::new(0),
            vocoder_bands: std::array::from_fn(|_| AtomicF32::new(0.0)),
            dyn_band_in: std::array::from_fn(|_| AtomicF32::new(0.0)),
            dyn_band_gr: std::array::from_fn(|_| AtomicF32::new(0.0)),

            env_follow_val: AtomicF32::new(0.0),
            soft_clip_activity: AtomicF32::new(0.0),
            fx_live_norm: std::array::from_fn(|_| std::array::from_fn(|_| AtomicF32::new(0.0))),
            fx_live_rev: std::array::from_fn(|_| AtomicU32::new(0)),
            fx_live_dirty_mask: std::array::from_fn(|_| AtomicU32::new(0)),

            latency_samples: AtomicU32::new(0),
            sample_rate: AtomicF32::new(44100.0),
            is_frozen: AtomicBool::new(false),
        }
    }

    #[inline]
    pub fn clear_vis_grains(&self) {
        for i in 0..MAX_VIS_GRAINS {
            self.grain_active[i].store(false, Ordering::Relaxed);
        }
        self.cloud_active_grains.store(0, Ordering::Relaxed);
    }

    #[inline]
    pub fn load_slot_level(&self, idx: usize) -> f32 {
        if idx < MAX_VIS_FX_SLOTS {
            self.slot_levels[idx].load(Ordering::Relaxed).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    #[inline]
    pub fn store_slot_level(&self, idx: usize, v: f32) {
        if idx < MAX_VIS_FX_SLOTS {
            let prev = self.slot_levels[idx].load(Ordering::Relaxed);
            self.slot_levels[idx].store(prev.max(v.clamp(0.0, 1.0)), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn trigger_slot_pulse(&self, idx: usize, amp: f32) {
        if idx < MAX_VIS_FX_SLOTS {
            self.slot_pulse_amp[idx].store(amp.clamp(0.0, 1.0), Ordering::Relaxed);
            self.slot_pulse_seq[idx].fetch_add(1, Ordering::Release);
        }
    }

    #[inline]
    pub fn load_slot_pulse(&self, idx: usize) -> (u32, f32) {
        if idx < MAX_VIS_FX_SLOTS {
            let seq = self.slot_pulse_seq[idx].load(Ordering::Acquire);
            let amp = self.slot_pulse_amp[idx].load(Ordering::Relaxed).clamp(0.0, 1.0);
            (seq, amp)
        } else {
            (0, 0.0)
        }
    }

    #[inline]
    pub fn store_slot_delay_sec(&self, idx: usize, sec: f32) {
        if idx < MAX_VIS_FX_SLOTS {
            self.slot_delay_sec[idx].store(sec.clamp(0.01, 2.0), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn load_slot_delay_sec(&self, idx: usize) -> f32 {
        if idx < MAX_VIS_FX_SLOTS {
            self.slot_delay_sec[idx].load(Ordering::Relaxed).clamp(0.01, 2.0)
        } else {
            0.25
        }
    }

    #[inline]
    pub fn store_slot_mod_phase(&self, idx: usize, phase: f32) {
        if idx < MAX_VIS_FX_SLOTS {
            self.slot_mod_phase[idx].store(phase.rem_euclid(1.0), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn load_slot_mod_phase(&self, idx: usize) -> f32 {
        if idx < MAX_VIS_FX_SLOTS {
            self.slot_mod_phase[idx].load(Ordering::Relaxed).rem_euclid(1.0)
        } else {
            0.0
        }
    }

    #[inline]
    pub fn store_vocoder_band(&self, idx: usize, v: f32) {
        if idx < 40 {
            self.vocoder_bands[idx].store(v.clamp(0.0, 1.0), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn load_vocoder_band(&self, idx: usize) -> f32 {
        if idx < 40 {
            self.vocoder_bands[idx].load(Ordering::Relaxed).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    #[inline]
    pub fn store_dyn_band_in(&self, band: usize, v: f32) {
        if band < 3 {
            self.dyn_band_in[band].store(v.clamp(0.0, 1.0), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn load_dyn_band_in(&self, band: usize) -> f32 {
        if band < 3 {
            self.dyn_band_in[band].load(Ordering::Relaxed).clamp(0.0, 1.0)
        } else {
            0.0
        }
    }

    #[inline]
    pub fn store_dyn_band_gr(&self, band: usize, v: f32) {
        if band < 3 {
            self.dyn_band_gr[band].store(v.clamp(-1.0, 1.0), Ordering::Relaxed);
        }
    }

    #[inline]
    pub fn load_dyn_band_gr(&self, band: usize) -> f32 {
        if band < 3 {
            self.dyn_band_gr[band].load(Ordering::Relaxed).clamp(-1.0, 1.0)
        } else {
            0.0
        }
    }
}

pub fn default_shaper_curve() -> [f32; SHAPER_POINTS] {
    [
        0.06, 0.14, 0.30, 0.52, 0.74, 0.88, 0.96, 1.0,
        1.0, 1.0, 1.0, 1.0, 1.0, 0.95, 0.62, 0.18,
    ]
}
