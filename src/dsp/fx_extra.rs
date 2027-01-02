//! Five modular real-time stereo FX engines with zero audio-thread allocations:
//! 1. `ResonatorFx`   — 32-stage cascaded all-pass phase disperser + 4-voice comb/modal bank
//! 2. `MorphFilterFx` — Drive + Env/LFO + 5-topology morphing stereo filter
//! 3. `VocoderFx`     — 32-band parallel analysis/synthesis vocoder with polyphonic MIDI carrier
//! 4. `DynamicsFx`    — 3-band LR4 (88.3 Hz / 2.5 kHz) upward/downward compressor + Over-Top
//! 5. `PitchFreqFx`   — Pitch/formant/hard-tune/robot + 16th-order Hilbert SSB shifter + ring mod

use crate::dsp::midi::{midi_note_to_hz, MidiState, MAX_MIDI_VOICES};
use crate::dsp::oversampling::StereoOversampler;
use crate::dsp::{
    hermite, semitones_to_ratio, soft_limit, sync_div_to_seconds, wrap_buffer_pos_f32,
    wrap_buffer_pos_f64, DcBlocker, FastRng, OnePoleLp, SvfStereo,
};
use crate::params::{
    DynamicsMode, MorphFilterType, OversamplingMode, PitchFreqMode, ResonatorChord, ResonatorMode,
    SyncDiv, VocoderCarSrc, VocoderCarrier, VocoderDist, VocoderModSrc, VocoderOrder,
};
use crate::telemetry::UiTelemetry;
use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, TAU};

// =========================================================================
// Shared denormal-safe biquad helpers
// =========================================================================

#[inline]
fn flush_denorm(x: f32) -> f32 {
    if !x.is_finite() || x.abs() < 1e-20 {
        0.0
    } else {
        x
    }
}

/// 2nd-order Transposed Direct Form II RBJ Biquad (stereo, denormal-safe).
#[derive(Clone, Copy, Default)]
struct Biquad2Stereo {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1_l: f32,
    z2_l: f32,
    z1_r: f32,
    z2_r: f32,
}

impl Biquad2Stereo {
    fn reset(&mut self) {
        self.z1_l = 0.0;
        self.z2_l = 0.0;
        self.z1_r = 0.0;
        self.z2_r = 0.0;
    }

    #[inline]
    fn set_allpass(&mut self, sr: f32, freq_hz: f32, q: f32) {
        let fc = freq_hz.clamp(25.0, (sr * 0.44).max(100.0));
        let w0 = TAU * fc / sr.max(8000.0);
        let cw = w0.cos();
        let alpha = w0.sin() / (2.0 * q.clamp(0.25, 12.0));
        let inv_a0 = 1.0 / (1.0 + alpha);
        self.b0 = (1.0 - alpha) * inv_a0;
        self.b1 = (-2.0 * cw) * inv_a0;
        self.b2 = 1.0;
        self.a1 = self.b1;
        self.a2 = self.b0;
    }

    #[inline]
    fn set_lp_butterworth(&mut self, sr: f32, freq_hz: f32) {
        let fc = freq_hz.clamp(25.0, (sr * 0.44).max(100.0));
        let w0 = TAU * fc / sr.max(8000.0);
        let cw = w0.cos();
        let alpha = w0.sin() * std::f32::consts::FRAC_1_SQRT_2;
        let inv_a0 = 1.0 / (1.0 + alpha);
        self.b0 = ((1.0 - cw) * 0.5) * inv_a0;
        self.b1 = (1.0 - cw) * inv_a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cw) * inv_a0;
        self.a2 = (1.0 - alpha) * inv_a0;
    }

    #[inline]
    fn set_hp_butterworth(&mut self, sr: f32, freq_hz: f32) {
        let fc = freq_hz.clamp(25.0, (sr * 0.44).max(100.0));
        let w0 = TAU * fc / sr.max(8000.0);
        let cw = w0.cos();
        let alpha = w0.sin() * std::f32::consts::FRAC_1_SQRT_2;
        let inv_a0 = 1.0 / (1.0 + alpha);
        self.b0 = ((1.0 + cw) * 0.5) * inv_a0;
        self.b1 = -(1.0 + cw) * inv_a0;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cw) * inv_a0;
        self.a2 = (1.0 - alpha) * inv_a0;
    }

    #[inline]
    fn copy_coeffs_from(&mut self, other: &Biquad2Stereo) {
        self.b0 = other.b0;
        self.b1 = other.b1;
        self.b2 = other.b2;
        self.a1 = other.a1;
        self.a2 = other.a2;
    }

    #[inline]
    fn process(&mut self, xl: f32, xr: f32) -> (f32, f32) {
        let yl = self.b0 * xl + self.z1_l;
        self.z1_l = flush_denorm(self.b1 * xl - self.a1 * yl + self.z2_l);
        self.z2_l = flush_denorm(self.b2 * xl - self.a2 * yl);

        let yr = self.b0 * xr + self.z1_r;
        self.z1_r = flush_denorm(self.b1 * xr - self.a1 * yr + self.z2_r);
        self.z2_r = flush_denorm(self.b2 * xr - self.a2 * yr);

        (flush_denorm(yl), flush_denorm(yr))
    }
}

/// PolyBLEP anti-aliased residual helper for crisp carrier oscillators.
#[inline]
fn poly_blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt.max(1e-6);
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt.max(1e-6);
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

// =========================================================================
// 1. RESONATOR + CASCADED ALL-PASS PHASE DISPERSER
// =========================================================================

pub const DISP_STAGES: usize = 32;
pub const RES_VOICES: usize = 4;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResonatorParams {
    pub mode: ResonatorMode,
    pub chord: ResonatorChord,
    pub note: f32,
    pub decay: f32,
    pub damp: f32,
    pub disp_freq: f32,
    pub disp_amt: f32,
    pub disp_pinch: f32,
    pub spread: f32,
}

impl Default for ResonatorParams {
    fn default() -> Self {
        Self {
            mode: ResonatorMode::Hybrid,
            chord: ResonatorChord::Fifth,
            note: 48.0,
            decay: 0.72,
            damp: 0.32,
            disp_freq: 320.0,
            disp_amt: 0.55,
            disp_pinch: 0.45,
            spread: 0.65,
        }
    }
}

fn resonator_chord_ratios(chord: ResonatorChord) -> [f32; RES_VOICES] {
    match chord {
        ResonatorChord::Unison => [1.0, 2.0, 0.5, 4.0],
        ResonatorChord::Fifth => [1.0, 1.498307, 2.0, 2.996614],
        ResonatorChord::Minor => [1.0, 1.189207, 1.498307, 2.0],
        ResonatorChord::Major => [1.0, 1.259921, 1.498307, 2.0],
        ResonatorChord::Sus4 => [1.0, 1.334840, 1.498307, 2.0],
        ResonatorChord::Min9 => [1.0, 1.189207, 1.781797, 2.244924],
        ResonatorChord::Inharm => [1.0, 1.414214, 2.275, 3.631],
    }
}

pub struct ResonatorFx {
    sample_rate: f32,
    disp_stages: [Biquad2Stereo; DISP_STAGES],
    last_disp_freq: f32,
    last_disp_pinch: f32,
    first_sample: bool,
    comb_l: [Vec<f32>; RES_VOICES],
    comb_r: [Vec<f32>; RES_VOICES],
    comb_len: usize,
    comb_write: usize,
    comb_lp: [OnePoleLp; RES_VOICES],
    modal_svf: [SvfStereo; RES_VOICES],
    dc: DcBlocker,
}

impl ResonatorFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let comb_len = ((sr * 0.14) as usize).max(2048);
        let mut dc = DcBlocker::default();
        dc.set_sample_rate(sr);
        let mut fx = Self {
            sample_rate: sr,
            disp_stages: [Biquad2Stereo::default(); DISP_STAGES],
            last_disp_freq: -1.0,
            last_disp_pinch: -1.0,
            first_sample: true,
            comb_l: std::array::from_fn(|_| vec![0.0; comb_len]),
            comb_r: std::array::from_fn(|_| vec![0.0; comb_len]),
            comb_len,
            comb_write: 0,
            comb_lp: [OnePoleLp::default(); RES_VOICES],
            modal_svf: [SvfStereo::default(); RES_VOICES],
            dc,
        };
        fx.update_disp_coeffs(320.0, 0.45);
        fx
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let comb_len = ((self.sample_rate * 0.14) as usize).max(2048);
        for v in 0..RES_VOICES {
            self.comb_l[v].resize(comb_len, 0.0);
            self.comb_r[v].resize(comb_len, 0.0);
        }
        self.comb_len = comb_len;
        self.dc.set_sample_rate(self.sample_rate);
        self.last_disp_freq = -1.0;
        self.reset();
    }

    pub fn reset(&mut self) {
        for st in &mut self.disp_stages {
            st.reset();
        }
        for v in 0..RES_VOICES {
            self.comb_l[v].fill(0.0);
            self.comb_r[v].fill(0.0);
            self.comb_lp[v].reset();
            self.modal_svf[v].reset();
        }
        self.comb_write = 0;
        self.first_sample = true;
        self.dc.reset();
    }

    #[inline]
    fn update_disp_coeffs(&mut self, freq_hz: f32, pinch: f32) {
        if (freq_hz - self.last_disp_freq).abs() < 0.5 && (pinch - self.last_disp_pinch).abs() < 0.002
        {
            return;
        }
        self.last_disp_freq = freq_hz;
        self.last_disp_pinch = pinch;
        let q = 0.5 + pinch.clamp(0.0, 1.0).powf(1.5) * 6.0;
        self.disp_stages[0].set_allpass(self.sample_rate, freq_hz, q);
        let proto = self.disp_stages[0];
        for i in 1..DISP_STAGES {
            self.disp_stages[i].copy_coeffs_from(&proto);
        }
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &ResonatorParams,
        midi: &MidiState,
    ) -> (f32, f32) {
        let in_l = flush_denorm(l);
        let in_r = flush_denorm(r);

        // Stage 1: Cascaded all-pass phase dispersion
        let use_disp = matches!(p.mode, ResonatorMode::DisperseOnly | ResonatorMode::Hybrid);
        let (dl, dr) = if use_disp && p.disp_amt > 0.002 {
            if self.first_sample {
                self.last_disp_freq = -1.0;
                self.first_sample = false;
            }
            self.update_disp_coeffs(p.disp_freq, p.disp_pinch);
            let f_stages = (p.disp_amt.clamp(0.0, 1.0) * DISP_STAGES as f32).clamp(0.0, DISP_STAGES as f32);
            let full = (f_stages as usize).min(DISP_STAGES);
            let frac = f_stages - full as f32;
            let mut xl = in_l;
            let mut xr = in_r;
            for i in 0..full {
                (xl, xr) = self.disp_stages[i].process(xl, xr);
            }
            if frac > 0.001 && full < DISP_STAGES {
                let (nl, nr) = self.disp_stages[full].process(xl, xr);
                xl = xl * (1.0 - frac) + nl * frac;
                xr = xr * (1.0 - frac) + nr * frac;
            }
            (xl, xr)
        } else {
            (in_l, in_r)
        };

        if p.mode == ResonatorMode::DisperseOnly {
            return (dl, dr);
        }

        // Compute 4 resonant voice frequencies (follow live MIDI chord if held!)
        let base_hz = midi_note_to_hz(p.note.clamp(24.0, 84.0));
        let ratios = resonator_chord_ratios(p.chord);
        let bend = midi.bend_ratio();
        let mut freqs = [base_hz; RES_VOICES];
        if midi.any_active {
            let mut collected = [0.0_f32; RES_VOICES];
            let mut cnt = 0usize;
            for v in &midi.voices {
                if v.active && cnt < RES_VOICES {
                    collected[cnt] = v.freq_hz * bend;
                    cnt += 1;
                }
            }
            for i in 0..RES_VOICES {
                freqs[i] = if i < cnt {
                    collected[i]
                } else {
                    collected[i % cnt.max(1)] * (if i >= 2 { 2.0 } else { 1.0 })
                };
            }
        } else {
            for i in 0..RES_VOICES {
                freqs[i] = base_hz * ratios[i];
            }
        }

        let decay = p.decay.clamp(0.05, 0.96);
        let damp_c = (1.0 - p.damp.clamp(0.0, 0.95) * 0.88).clamp(0.06, 1.0);
        let spread = p.spread.clamp(0.0, 1.0);
        let mut out_l = 0.0_f32;
        let mut out_r = 0.0_f32;

        if p.mode == ResonatorMode::ModalBank {
            let res_q = (0.68 + decay * 0.255).clamp(0.5, 0.935);
            let exc_l = dl * 0.45;
            let exc_r = dr * 0.45;
            for i in 0..RES_VOICES {
                let fc = freqs[i].clamp(40.0, (self.sample_rate * 0.42).max(200.0));
                self.modal_svf[i].set_params(self.sample_rate, fc, res_q);
                let (bl, br) = self.modal_svf[i].process_bp(exc_l, exc_r);
                let pan = (0.5 + (if i & 1 == 0 { -1.0 } else { 1.0 }) * spread * 0.42) * FRAC_PI_2;
                let gl = pan.cos();
                let gr = pan.sin();
                out_l += (bl * gl + br * (1.0 - gl) * 0.3) * 0.55;
                out_r += (br * gr + bl * (1.0 - gr) * 0.3) * 0.55;
            }
        } else {
            // 4-voice stereo comb resonator bank
            let fb_gain = (0.38 + decay * 0.56).clamp(0.1, 0.965);
            let len = self.comb_len;
            let wr = self.comb_write;
            for i in 0..RES_VOICES {
                let fc = freqs[i].clamp(30.0, (self.sample_rate * 0.4).max(200.0));
                let delay_samps = (self.sample_rate / fc).clamp(8.0, (len - 8) as f32);
                let (i0, t) = wrap_buffer_pos_f64(wr as f64 - delay_samps as f64, len);
                let im1 = if i0 == 0 { len - 1 } else { i0 - 1 };
                let i1 = (i0 + 1) % len;
                let i2 = (i0 + 2) % len;
                let bl = &self.comb_l[i];
                let br = &self.comb_r[i];
                let rl = hermite(bl[im1], bl[i0], bl[i1], bl[i2], t);
                let rr = hermite(br[im1], br[i0], br[i1], br[i2], t);
                let (fl, fr) = self.comb_lp[i].process(rl, rr, damp_c);
                let wl = soft_limit(dl * 0.36 + fl * fb_gain).0;
                let wr_v = soft_limit(dr * 0.36 + fr * fb_gain).0;
                self.comb_l[i][wr] = flush_denorm(wl);
                self.comb_r[i][wr] = flush_denorm(wr_v);

                let pan = (0.5 + (if i & 1 == 0 { -1.0 } else { 1.0 }) * spread * 0.42) * FRAC_PI_2;
                let g_l = pan.cos();
                let g_r = pan.sin();
                out_l += fl * g_l * 0.55;
                out_r += fr * g_r * 0.55;
            }
            self.comb_write = (wr + 1) % len;
        }

        let (ol, or) = self.dc.process(out_l, out_r);
        (flush_denorm(ol).clamp(-3.0, 3.0), flush_denorm(or).clamp(-3.0, 3.0))
    }
}

// =========================================================================
// 2. MORPH FILTER (Dual SVF / Formant / Comb / Dual Peak + Env + LFO)
// =========================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MorphFilterParams {
    pub mode: MorphFilterType,
    pub cutoff: f32,
    pub morph: f32,
    pub resonance: f32,
    pub env_amt: f32,
    pub lfo_rate: SyncDiv,
    pub lfo_depth: f32,
    pub drive: f32,
}

impl Default for MorphFilterParams {
    fn default() -> Self {
        Self {
            mode: MorphFilterType::LpBpHp,
            cutoff: 1200.0,
            morph: 0.35,
            resonance: 0.42,
            env_amt: 0.35,
            lfo_rate: SyncDiv::D1_4,
            lfo_depth: 0.25,
            drive: 0.22,
        }
    }
}

// Classic vocal tract formant centers (Hz) for morphing A → E → I → O → U
const VOWEL_F1: [f32; 5] = [730.0, 530.0, 270.0, 570.0, 300.0];
const VOWEL_F2: [f32; 5] = [1090.0, 1840.0, 2290.0, 840.0, 870.0];
const VOWEL_F3: [f32; 5] = [2440.0, 2480.0, 3010.0, 2410.0, 2240.0];

#[inline]
fn eval_vowel(tbl: &[f32; 5], u: f32) -> f32 {
    let x = u.clamp(0.0, 1.0) * 4.0;
    let i0 = (x.floor() as usize).min(3);
    let f = x - i0 as f32;
    tbl[i0] + (tbl[i0 + 1] - tbl[i0]) * f
}

pub struct MorphFilterFx {
    sample_rate: f32,
    env: f32,
    lfo_phase: f32,
    svf_a: SvfStereo,
    svf_b: SvfStereo,
    svf_c: SvfStereo,
    comb_l: Vec<f32>,
    comb_r: Vec<f32>,
    comb_write: usize,
    comb_len: usize,
    smooth_fc: f32,
    smooth_morph: f32,
    first_sample: bool,
    tel_ctr: u32,
}

impl MorphFilterFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let comb_len = ((sr * 0.04) as usize).max(1024);
        Self {
            sample_rate: sr,
            env: 0.0,
            lfo_phase: 0.0,
            svf_a: SvfStereo::default(),
            svf_b: SvfStereo::default(),
            svf_c: SvfStereo::default(),
            comb_l: vec![0.0; comb_len],
            comb_r: vec![0.0; comb_len],
            comb_write: 0,
            comb_len,
            smooth_fc: 1200.0,
            smooth_morph: 0.35,
            first_sample: true,
            tel_ctr: 0,
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let comb_len = ((self.sample_rate * 0.04) as usize).max(1024);
        self.comb_l.resize(comb_len, 0.0);
        self.comb_r.resize(comb_len, 0.0);
        self.comb_len = comb_len;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.env = 0.0;
        self.lfo_phase = 0.0;
        self.svf_a.reset();
        self.svf_b.reset();
        self.svf_c.reset();
        self.comb_l.fill(0.0);
        self.comb_r.fill(0.0);
        self.comb_write = 0;
        self.first_sample = true;
        self.tel_ctr = 0;
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &MorphFilterParams,
        bpm: f64,
        slot_idx: usize,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let in_l = flush_denorm(l);
        let in_r = flush_denorm(r);

        // Envelope follower (4 ms attack, 110 ms release)
        let mag = in_l.abs().max(in_r.abs());
        let att_c = 1.0 - (-1.0 / (0.004 * self.sample_rate)).exp();
        let rel_c = 1.0 - (-1.0 / (0.110 * self.sample_rate)).exp();
        if mag > self.env {
            self.env += att_c * (mag - self.env);
        } else {
            self.env += rel_c * (mag - self.env);
        }
        self.env = flush_denorm(self.env);

        // BPM-synced sine LFO
        let lfo_sec = sync_div_to_seconds(p.lfo_rate, bpm, 0.5).max(0.05);
        self.lfo_phase = (self.lfo_phase + 1.0 / (lfo_sec * self.sample_rate)) % 1.0;
        let lfo = (self.lfo_phase * TAU).sin();

        // Octave-scaled cutoff modulation (snaps cleanly on first sample — zero startup sweep)
        let oct = p.env_amt.clamp(-1.0, 1.0) * (self.env * 2.2).clamp(0.0, 1.5) * 3.2
            + p.lfo_depth.clamp(0.0, 1.0) * lfo * 2.4;
        let target_fc = (p.cutoff.clamp(40.0, 18000.0) * 2.0_f32.powf(oct))
            .clamp(40.0, (self.sample_rate * 0.44).min(18000.0));
        let target_morph = p.morph.clamp(0.0, 1.0);
        if self.first_sample {
            self.smooth_fc = target_fc;
            self.smooth_morph = target_morph;
            self.first_sample = false;
        } else {
            let fc_c = 1.0 - (-1.0 / (0.008 * self.sample_rate)).exp();
            self.smooth_fc += fc_c * (target_fc - self.smooth_fc);
            self.smooth_morph += fc_c * (target_morph - self.smooth_morph);
        }
        let mod_fc = self.smooth_fc;

        self.tel_ctr = self.tel_ctr.wrapping_add(1);
        if (self.tel_ctr & 31) == 0 {
            let norm_fc = ((mod_fc.ln() - 40.0_f32.ln()) / (18000.0_f32.ln() - 40.0_f32.ln()))
                .clamp(0.0, 1.0);
            telemetry.store_slot_mod_phase(slot_idx, norm_fc);
        }

        // Pre-filter warm tanh drive
        let drv = p.drive.clamp(0.0, 1.0);
        let gain = 1.0 + drv * 4.2;
        let comp = 1.0 / (1.0 + drv * 0.9);
        let xl = (in_l * gain).tanh() * comp;
        let xr = (in_r * gain).tanh() * comp;

        let res = p.resonance.clamp(0.0, 0.93);
        let morph = self.smooth_morph;

        let (ol, or) = match p.mode {
            MorphFilterType::LpBpHp => {
                self.svf_a.set_params(self.sample_rate, mod_fc, res);
                let (lp_l, lp_r) = self.svf_a.process_lp(xl, xr);
                // Re-derive BP and HP cleanly from separate SVF instances to keep exact TPT state
                self.svf_b.set_params(self.sample_rate, mod_fc, res);
                let (bp_l, bp_r) = self.svf_b.process_bp(xl, xr);
                self.svf_c.set_params(self.sample_rate, mod_fc, res);
                let (hp_l, hp_r) = self.svf_c.process_hp(xl, xr);
                if morph < 0.5 {
                    let t = morph * 2.0;
                    (
                        lp_l * (1.0 - t) + bp_l * 1.15 * t,
                        lp_r * (1.0 - t) + bp_r * 1.15 * t,
                    )
                } else {
                    let t = (morph - 0.5) * 2.0;
                    (
                        bp_l * 1.15 * (1.0 - t) + hp_l * t,
                        bp_r * 1.15 * (1.0 - t) + hp_r * t,
                    )
                }
            }
            MorphFilterType::LpNotchHp => {
                self.svf_a.set_params(self.sample_rate, mod_fc, res);
                let (lp_l, lp_r) = self.svf_a.process_lp(xl, xr);
                self.svf_b.set_params(self.sample_rate, mod_fc, res);
                let (hp_l, hp_r) = self.svf_b.process_hp(xl, xr);
                let g_lp = ((1.0 - morph) * 2.0).clamp(0.0, 1.0);
                let g_hp = (morph * 2.0).clamp(0.0, 1.0);
                (lp_l * g_lp + hp_l * g_hp, lp_r * g_lp + hp_r * g_hp)
            }
            MorphFilterType::VocalFormant => {
                let scale_f = (mod_fc / 1000.0).clamp(0.35, 2.8);
                let q_f = (0.58 + res * 0.30).clamp(0.45, 0.89);
                let f1 = (eval_vowel(&VOWEL_F1, morph) * scale_f)
                    .clamp(120.0, (self.sample_rate * 0.42).max(400.0));
                let f2 = (eval_vowel(&VOWEL_F2, morph) * scale_f)
                    .clamp(250.0, (self.sample_rate * 0.42).max(600.0));
                let f3 = (eval_vowel(&VOWEL_F3, morph) * scale_f)
                    .clamp(400.0, (self.sample_rate * 0.42).max(900.0));
                self.svf_a.set_params(self.sample_rate, f1, q_f);
                self.svf_b.set_params(self.sample_rate, f2, q_f);
                self.svf_c.set_params(self.sample_rate, f3, (q_f * 0.92).min(0.85));
                let (a_l, a_r) = self.svf_a.process_bp(xl, xr);
                let (b_l, b_r) = self.svf_b.process_bp(xl, xr);
                let (c_l, c_r) = self.svf_c.process_bp(xl, xr);
                (
                    (a_l * 1.15 + b_l * 0.95 + c_l * 0.65) * 0.95,
                    (a_r * 1.15 + b_r * 0.95 + c_r * 0.65) * 0.95,
                )
            }
            MorphFilterType::CombNotch => {
                let delay_samps = (self.sample_rate / mod_fc.max(50.0))
                    .clamp(4.0, (self.comb_len - 8) as f32);
                let (i0, t) = wrap_buffer_pos_f64(self.comb_write as f64 - delay_samps as f64, self.comb_len);
                let im1 = if i0 == 0 { self.comb_len - 1 } else { i0 - 1 };
                let i1 = (i0 + 1) % self.comb_len;
                let i2 = (i0 + 2) % self.comb_len;
                let dl = hermite(self.comb_l[im1], self.comb_l[i0], self.comb_l[i1], self.comb_l[i2], t);
                let dr = hermite(self.comb_r[im1], self.comb_r[i0], self.comb_r[i1], self.comb_r[i2], t);
                let sign = if morph >= 0.5 { 1.0 } else { -1.0 };
                let fb = sign * (0.20 + res * 0.70);
                self.comb_l[self.comb_write] = flush_denorm(soft_limit(xl + dl * fb).0);
                self.comb_r[self.comb_write] = flush_denorm(soft_limit(xr + dr * fb).0);
                self.comb_write = (self.comb_write + 1) % self.comb_len;
                (xl * 0.65 + dl * 0.55 * sign, xr * 0.65 + dr * 0.55 * sign)
            }
            MorphFilterType::DualPeak => {
                let sep_oct = morph * 2.0;
                let fc1 = (mod_fc * 2.0_f32.powf(-sep_oct * 0.5))
                    .clamp(40.0, (self.sample_rate * 0.43).max(200.0));
                let fc2 = (mod_fc * 2.0_f32.powf(sep_oct * 0.5))
                    .clamp(60.0, (self.sample_rate * 0.43).max(300.0));
                self.svf_a.set_params(self.sample_rate, fc1, res);
                self.svf_b.set_params(self.sample_rate, fc2, res);
                let (a_l, a_r) = self.svf_a.process_bp(xl, xr);
                let (b_l, b_r) = self.svf_b.process_bp(xl, xr);
                (a_l * 0.95 + b_l * 0.85, a_r * 0.85 + b_r * 0.95)
            }
        };

        (flush_denorm(ol).clamp(-3.0, 3.0), flush_denorm(or).clamp(-3.0, 3.0))
    }
}

// =========================================================================
// 3. 40-BAND SPECTRAL COLORIZER + EXTERNAL SIDECHAIN / MIDI VOCODER
// =========================================================================

pub const VOC_BANDS: usize = 40;
pub const VOC_GAIN_BARS: usize = 40;
const VOC_UNI_BUF_LEN: usize = 2048;

pub fn default_voc_band_gains() -> [f32; VOC_GAIN_BARS] {
    [1.0; VOC_GAIN_BARS]
}

/// Resample a 16-point band curve cleanly onto all 40 vocoder gain points.
pub fn voc_curve_from_16(src: &[f32; 16]) -> [f32; VOC_GAIN_BARS] {
    let mut out = [1.0_f32; VOC_GAIN_BARS];
    for (i, dst) in out.iter_mut().enumerate() {
        let u = (i as f32 / (VOC_GAIN_BARS - 1) as f32) * 15.0;
        let i0 = (u.floor() as usize).min(14);
        let f = u - i0 as f32;
        *dst = (src[i0] * (1.0 - f) + src[i0 + 1] * f).clamp(0.0, 2.0);
    }
    out
}

mod serde_band_gains {
    use super::VOC_GAIN_BARS;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(arr: &[f32; VOC_GAIN_BARS], ser: S) -> Result<S::Ok, S::Error> {
        ser.collect_seq(arr.iter())
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(de: D) -> Result<[f32; VOC_GAIN_BARS], D::Error> {
        let v = Vec::<f32>::deserialize(de)?;
        if v.is_empty() {
            return Ok([1.0; VOC_GAIN_BARS]);
        }
        let mut out = [1.0_f32; VOC_GAIN_BARS];
        if v.len() == VOC_GAIN_BARS {
            for (i, val) in v.into_iter().enumerate() {
                out[i] = if val.is_finite() { val.clamp(0.0, 2.0) } else { 1.0 };
            }
        } else {
            let max_i = (v.len() - 1) as f32;
            for (i, dst) in out.iter_mut().enumerate() {
                let u = (i as f32 / (VOC_GAIN_BARS - 1) as f32) * max_i;
                let i0 = (u.floor() as usize).min(v.len() - 1);
                let i1 = (i0 + 1).min(v.len() - 1);
                let f = u - i0 as f32;
                let raw = v[i0] * (1.0 - f) + v[i1] * f;
                *dst = if raw.is_finite() { raw.clamp(0.0, 2.0) } else { 1.0 };
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VocoderParams {
    pub carrier: VocoderCarrier,
    pub order: VocoderOrder,
    pub dist: VocoderDist,
    pub mod_src: VocoderModSrc,
    pub car_src: VocoderCarSrc,
    pub ext_carrier: bool,
    pub bands: f32,
    pub bandwidth: f32,
    pub formant: f32,
    pub hold: f32,
    pub release: f32,
    pub unvoiced: f32,
    pub unison: f32,
    pub stereo_width: f32,
    pub freeze: bool,
    #[serde(default = "default_voc_band_gains", with = "serde_band_gains")]
    pub band_gains: [f32; VOC_GAIN_BARS],
}

impl Default for VocoderParams {
    fn default() -> Self {
        Self {
            carrier: VocoderCarrier::Spectral,
            order: VocoderOrder::Crisp2x,
            dist: VocoderDist::Log,
            mod_src: VocoderModSrc::Main,
            car_src: VocoderCarSrc::Internal,
            ext_carrier: false,
            bands: 24.0,
            bandwidth: 0.55,
            formant: 2.5,
            hold: 0.12,
            release: 0.24,
            unvoiced: 0.35,
            unison: 0.55,
            stereo_width: 0.85,
            freeze: false,
            band_gains: default_voc_band_gains(),
        }
    }
}

pub struct VocoderFx {
    sample_rate: f32,
    ana_svf: [SvfStereo; VOC_BANDS],
    syn_svf_a: [SvfStereo; VOC_BANDS],
    syn_svf_b: [SvfStereo; VOC_BANDS],
    syn_svf_c: [SvfStereo; VOC_BANDS],
    env: [f32; VOC_BANDS],
    hold_ctr: [f32; VOC_BANDS],
    osc_phase: [f32; MAX_MIDI_VOICES],
    osc_phase_b: [f32; MAX_MIDI_VOICES],
    osc_phase_c: [f32; MAX_MIDI_VOICES],
    uni_buf_l: Vec<f32>,
    uni_buf_r: Vec<f32>,
    uni_write: usize,
    uni_phase: f32,
    sc_env: f32,
    mod_rms: f32,
    car_rms: f32,
    unv_hp: SvfStereo,
    unv_env: f32,
    low_env: f32,
    inv_q_norm: f32,
    rng: FastRng,
    last_cfg: (usize, i32, i32, u8, u8),
    tel_ctr: u32,
}

impl VocoderFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let mut unv_hp = SvfStereo::default();
        unv_hp.set_params(sr, 4800.0, 0.15);
        let mut fx = Self {
            sample_rate: sr,
            ana_svf: [SvfStereo::default(); VOC_BANDS],
            syn_svf_a: [SvfStereo::default(); VOC_BANDS],
            syn_svf_b: [SvfStereo::default(); VOC_BANDS],
            syn_svf_c: [SvfStereo::default(); VOC_BANDS],
            env: [0.0; VOC_BANDS],
            hold_ctr: [0.0; VOC_BANDS],
            osc_phase: [0.0; MAX_MIDI_VOICES],
            osc_phase_b: [0.25; MAX_MIDI_VOICES],
            osc_phase_c: [0.5; MAX_MIDI_VOICES],
            uni_buf_l: vec![0.0; VOC_UNI_BUF_LEN],
            uni_buf_r: vec![0.0; VOC_UNI_BUF_LEN],
            uni_write: 0,
            uni_phase: 0.0,
            sc_env: 0.0,
            mod_rms: 0.0,
            car_rms: 0.0,
            unv_hp,
            unv_env: 0.0,
            low_env: 0.0,
            inv_q_norm: 0.2,
            rng: FastRng::new(0x70C0_DE12_3456_789A),
            last_cfg: (0, -999, -999, 255, 255),
            tel_ctr: 0,
        };
        fx.update_filterbank(32, 0.0, 0.50, VocoderOrder::Crisp2x, VocoderDist::Log);
        fx
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.unv_hp.set_params(self.sample_rate, 4800.0, 0.15);
        self.last_cfg = (0, -999, -999, 255, 255);
        self.reset();
    }

    pub fn reset(&mut self) {
        for i in 0..VOC_BANDS {
            self.ana_svf[i].reset();
            self.syn_svf_a[i].reset();
            self.syn_svf_b[i].reset();
            self.syn_svf_c[i].reset();
            self.env[i] = 0.0;
            self.hold_ctr[i] = 0.0;
        }
        self.uni_buf_l.fill(0.0);
        self.uni_buf_r.fill(0.0);
        self.uni_write = 0;
        self.uni_phase = 0.0;
        self.sc_env = 0.0;
        self.mod_rms = 0.0;
        self.car_rms = 0.0;
        self.unv_hp.reset();
        self.unv_env = 0.0;
        self.low_env = 0.0;
        self.osc_phase = [0.0; MAX_MIDI_VOICES];
        self.osc_phase_b = [0.25; MAX_MIDI_VOICES];
        self.osc_phase_c = [0.5; MAX_MIDI_VOICES];
        self.tel_ctr = 0;
    }

    fn update_filterbank(
        &mut self,
        n_bands: usize,
        formant_st: f32,
        bandwidth: f32,
        order: VocoderOrder,
        dist: VocoderDist,
    ) {
        let key = (
            n_bands,
            (formant_st * 20.0).round() as i32,
            (bandwidth * 100.0).round() as i32,
            order as u8,
            dist as u8,
        );
        if key == self.last_cfg {
            return;
        }
        self.last_cfg = key;
        let bw = bandwidth.clamp(0.15, 1.0);
        let res = match order {
            VocoderOrder::Soft1x => 0.72 - bw * 0.44,
            VocoderOrder::Crisp2x => 0.80 - bw * 0.44,
            VocoderOrder::Sharp3x => 0.87 - bw * 0.40,
        }
        .clamp(0.28, 0.88);
        // Exact unity-peak bandpass calibration per SVF stage (`BP(wc) = Q * IN`)
        self.inv_q_norm = 1.0 / (0.55 + res * 7.5);

        let shift = semitones_to_ratio(formant_st);
        let max_fc = (self.sample_rate * 0.43).max(400.0);
        let log_lo = 85.0_f32.ln();
        let log_hi = (13500.0_f32.min(max_fc)).ln();
        let mel_lo = 2595.0 * (1.0 + 100.0_f32 / 700.0).log10();
        let mel_hi = 2595.0 * (1.0 + (11500.0_f32.min(max_fc)) / 700.0).log10();
        let lin_lo = 160.0_f32;
        let lin_hi = 12000.0_f32.min(max_fc);

        for i in 0..n_bands {
            let u = if n_bands > 1 {
                i as f32 / (n_bands - 1) as f32
            } else {
                0.5
            };
            let ana_fc = match dist {
                VocoderDist::Log => (log_lo + u * (log_hi - log_lo)).exp(),
                VocoderDist::Vocal => {
                    let m = mel_lo + u * (mel_hi - mel_lo);
                    700.0 * (10.0_f32.powf(m / 2595.0) - 1.0)
                }
                VocoderDist::Linear => lin_lo + u * (lin_hi - lin_lo),
            }
            .clamp(60.0, max_fc);
            let syn_fc = (ana_fc * shift).clamp(60.0, max_fc);
            self.ana_svf[i].set_params(self.sample_rate, ana_fc, res);
            self.syn_svf_a[i].set_params(self.sample_rate, syn_fc, res);
            self.syn_svf_b[i].set_params(self.sample_rate, syn_fc, res);
            self.syn_svf_c[i].set_params(self.sample_rate, syn_fc, res);
        }
    }

    #[inline]
    fn apply_unison_shimmer(&mut self, xl: f32, xr: f32, amount: f32) -> (f32, f32) {
        let mask = VOC_UNI_BUF_LEN - 1;
        self.uni_buf_l[self.uni_write] = flush_denorm(xl);
        self.uni_buf_r[self.uni_write] = flush_denorm(xr);
        self.uni_write = (self.uni_write + 1) & mask;
        if amount <= 0.01 {
            return (xl, xr);
        }
        self.uni_phase = (self.uni_phase + (0.65 + amount * 1.4) / self.sample_rate) % 1.0;
        let ms = self.sample_rate * 0.001;
        let dl = (7.0 + (self.uni_phase * TAU).sin() * 4.5 * amount) * ms;
        let dr = (7.0 + (self.uni_phase * TAU).cos() * 4.5 * amount) * ms;
        // Safe wrap guaranteed strictly `< VOC_UNI_BUF_LEN` (prevents sub-ULP negative wrap OOB panic)
        let (il0, tl) = wrap_buffer_pos_f32(
            self.uni_write as f32 - dl.clamp(1.0, (VOC_UNI_BUF_LEN - 4) as f32),
            VOC_UNI_BUF_LEN,
        );
        let (ir0, tr) = wrap_buffer_pos_f32(
            self.uni_write as f32 - dr.clamp(1.0, (VOC_UNI_BUF_LEN - 4) as f32),
            VOC_UNI_BUF_LEN,
        );
        let dl_s = self.uni_buf_r[il0] * (1.0 - tl) + self.uni_buf_r[(il0 + 1) & mask] * tl;
        let dr_s = self.uni_buf_l[ir0] * (1.0 - tr) + self.uni_buf_l[(ir0 + 1) & mask] * tr;
        let mix = (amount * 0.52).clamp(0.0, 0.55);
        (xl * (1.0 - mix) + dl_s * mix, xr * (1.0 - mix) + dr_s * mix)
    }

    #[inline]
    fn synth_midi_carrier(&mut self, unison: f32, midi: &MidiState) -> (f32, f32) {
        if !midi.any_active {
            return (0.0, 0.0);
        }
        let bend = midi.bend_ratio();
        let det = unison.clamp(0.0, 1.0) * 0.018;
        let inv_sr = 1.0 / self.sample_rate;
        let mut car_l = 0.0_f32;
        let mut car_r = 0.0_f32;
        let mut active_cnt = 0.0_f32;

        for v in 0..MAX_MIDI_VOICES {
            let mv = midi.voices[v];
            if !mv.active {
                continue;
            }
            let freq = mv.freq_hz * bend;
            let vel = 0.35 + mv.velocity * 0.65;
            let dt = (freq * inv_sr).clamp(0.0001, 0.45);
            let dt_b = (freq * (1.0 + det) * inv_sr).clamp(0.0001, 0.45);
            let dt_c = (freq * (1.0 - det) * inv_sr).clamp(0.0001, 0.45);

            let pa = self.osc_phase[v];
            let pb = self.osc_phase_b[v];
            let pc = self.osc_phase_c[v];

            let sa = 2.0 * pa - 1.0 - poly_blep(pa, dt);
            let sb = 2.0 * pb - 1.0 - poly_blep(pb, dt_b);
            let sc = 2.0 * pc - 1.0 - poly_blep(pc, dt_c);

            self.osc_phase[v] = (pa + dt) % 1.0;
            self.osc_phase_b[v] = (pb + dt_b) % 1.0;
            self.osc_phase_c[v] = (pc + dt_c) % 1.0;

            car_l += (sa * 0.50 + sb * 0.38 + sc * 0.18) * vel;
            car_r += (sa * 0.50 + sb * 0.18 + sc * 0.38) * vel;
            active_cnt += 1.0;
        }
        if active_cnt > 0.0 {
            let norm = 0.72 / active_cnt.sqrt();
            (car_l * norm, car_r * norm)
        } else {
            (0.0, 0.0)
        }
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        aux: &[(f32, f32); 4],
        p: &VocoderParams,
        midi: &MidiState,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let main_l = flush_denorm(l);
        let main_r = flush_denorm(r);

        // Select Modulator bus (analysis side: e.g. voice / drums)
        let (mod_l, mod_r) = match p.mod_src {
            VocoderModSrc::Main => (main_l, main_r),
            VocoderModSrc::Aux1 => (flush_denorm(aux[0].0), flush_denorm(aux[0].1)),
            VocoderModSrc::Aux2 => (flush_denorm(aux[1].0), flush_denorm(aux[1].1)),
            VocoderModSrc::Aux3 => (flush_denorm(aux[2].0), flush_denorm(aux[2].1)),
            VocoderModSrc::Aux4 => (flush_denorm(aux[3].0), flush_denorm(aux[3].1)),
        };

        // Resolve optional explicit external Carrier bus
        let explicit_car_bus = match p.car_src {
            VocoderCarSrc::Internal => None,
            VocoderCarSrc::Main => Some((main_l, main_r)),
            VocoderCarSrc::Aux1 => Some((flush_denorm(aux[0].0), flush_denorm(aux[0].1))),
            VocoderCarSrc::Aux2 => Some((flush_denorm(aux[1].0), flush_denorm(aux[1].1))),
            VocoderCarSrc::Aux3 => Some((flush_denorm(aux[2].0), flush_denorm(aux[2].1))),
            VocoderCarSrc::Aux4 => Some((flush_denorm(aux[3].0), flush_denorm(aux[3].1))),
        };

        let n_bands = (p.bands.round() as usize).clamp(8, VOC_BANDS);
        self.update_filterbank(n_bands, p.formant, p.bandwidth, p.order, p.dist);

        // Track Aux 1 fallback activity when MIDI toggle is on with CAR = Internal
        let aux1_l = flush_denorm(aux[0].0);
        let aux1_r = flush_denorm(aux[0].1);
        let sc_mag = explicit_car_bus
            .map(|(cl, cr)| cl.abs().max(cr.abs()))
            .unwrap_or_else(|| aux1_l.abs().max(aux1_r.abs()));
        if sc_mag > self.sc_env {
            self.sc_env = sc_mag;
        } else {
            self.sc_env = flush_denorm(self.sc_env * 0.9990);
        }

        // Fast modulator RMS envelope follower (2ms att / 35ms rel) for strict zero-bleed gating
        let mod_mag = mod_l.abs().max(mod_r.abs());
        let mod_c = if mod_mag > self.mod_rms {
            1.0 - (-1.0 / (0.002 * self.sample_rate)).exp()
        } else {
            1.0 - (-1.0 / (0.035 * self.sample_rate)).exp()
        };
        self.mod_rms = flush_denorm(self.mod_rms + mod_c * (mod_mag - self.mod_rms));

        // Resolve external Carrier (explicit CAR bus and/or MIDI polyphonic synth)
        let (ext_sig, using_external_carrier) = if let Some((cl, cr)) = explicit_car_bus {
            let (bl, br) = if p.ext_carrier && midi.any_active {
                let (ml, mr) = self.synth_midi_carrier(p.unison, midi);
                (cl * 0.65 + ml * 0.65, cr * 0.65 + mr * 0.65)
            } else {
                (cl, cr)
            };
            (Some(self.apply_unison_shimmer(bl, br, p.unison)), true)
        } else if p.ext_carrier {
            // CAR = Internal + MIDI pill ON: live MIDI notes take priority, else Aux 1 if active
            if midi.any_active {
                (Some(self.synth_midi_carrier(p.unison, midi)), true)
            } else if self.sc_env > 1e-4 {
                (Some(self.apply_unison_shimmer(aux1_l, aux1_r, p.unison)), true)
            } else {
                (None, true)
            }
        } else {
            (None, false)
        };

        let (mut car_l, mut car_r) = match p.carrier {
            VocoderCarrier::Spectral => {
                if using_external_carrier {
                    ext_sig.unwrap_or((0.0, 0.0))
                } else {
                    let (ul, ur) = self.apply_unison_shimmer(mod_l, mod_r, p.unison);
                    let sheen = p.unison.clamp(0.0, 1.0) * 0.25;
                    (
                        ul * (1.0 - sheen) + (ul * 2.2).tanh() * sheen,
                        ur * (1.0 - sheen) + (ur * 2.2).tanh() * sheen,
                    )
                }
            }
            VocoderCarrier::Whisper => {
                let nl = self.rng.next_bipolar() * 0.65;
                let nr = self.rng.next_bipolar() * 0.65;
                if using_external_carrier {
                    if let Some((el, er)) = ext_sig {
                        (nl * 0.35 + el * 0.65, nr * 0.35 + er * 0.65)
                    } else {
                        (0.0, 0.0)
                    }
                } else {
                    (nl, nr)
                }
            }
            VocoderCarrier::SelfRobot => {
                let (bl, br) = if using_external_carrier {
                    ext_sig.unwrap_or((0.0, 0.0))
                } else {
                    (mod_l, mod_r)
                };
                if using_external_carrier && ext_sig.is_none() {
                    (0.0, 0.0)
                } else {
                    let drv = 3.0 + p.unison.clamp(0.0, 1.0) * 5.0;
                    let rect_l = bl.abs() * 2.0 - bl.abs().min(0.35);
                    let rect_r = br.abs() * 2.0 - br.abs().min(0.35);
                    (
                        (bl * drv).tanh() * 0.68 + rect_l * 0.22,
                        (br * drv).tanh() * 0.68 + rect_r * 0.22,
                    )
                }
            }
        };

        // Soft carrier AGC/leveling so external synths of any loudness drive the synthesis bank strongly
        let car_mag = car_l.abs().max(car_r.abs());
        let car_c = if car_mag > self.car_rms {
            1.0 - (-1.0 / (0.004 * self.sample_rate)).exp()
        } else {
            1.0 - (-1.0 / (0.065 * self.sample_rate)).exp()
        };
        self.car_rms = flush_denorm(self.car_rms + car_c * (car_mag - self.car_rms));
        if using_external_carrier && self.car_rms > 1e-4 {
            let car_agc = (0.52 / (self.car_rms + 0.055)).clamp(0.45, 5.5);
            car_l *= car_agc;
            car_r *= car_agc;
        }
        let car_mono = 0.5 * (car_l + car_r);

        let att_c = 1.0 - (-1.0 / (0.0025 * self.sample_rate)).exp();
        let hold_samps = p.hold.clamp(0.0, 1.0) * 0.18 * self.sample_rate;
        let rel_s = 0.008 + p.release.clamp(0.0, 1.0).powf(1.6) * 0.450;
        let rel_c = 1.0 - (-1.0 / (rel_s * self.sample_rate)).exp();
        let width = p.stereo_width.clamp(0.0, 1.0);
        let inv_q = self.inv_q_norm;
        let stages = match p.order {
            VocoderOrder::Soft1x => 1u8,
            VocoderOrder::Crisp2x => 2u8,
            VocoderOrder::Sharp3x => 3u8,
        };
        let is_spectral = p.carrier == VocoderCarrier::Spectral;
        let order_makeup = match p.order {
            VocoderOrder::Soft1x => 1.0_f32,
            VocoderOrder::Crisp2x => 1.75_f32,
            VocoderOrder::Sharp3x => 2.75_f32,
        };
        let band_scale = 5.6 * (n_bands as f32).sqrt() * order_makeup;

        let mut out_l = 0.0_f32;
        let mut out_r = 0.0_f32;

        for i in 0..n_bands {
            if !p.freeze {
                // Stereo-linked peak analysis so wide signals never cancel out
                let (al, ar) = self.ana_svf[i].process_bp(mod_l, mod_r);
                let lvl = al.abs().max(ar.abs()) * inv_q;
                if lvl > self.env[i] {
                    self.env[i] = flush_denorm(self.env[i] + att_c * (lvl - self.env[i]));
                    self.hold_ctr[i] = hold_samps;
                } else if self.hold_ctr[i] > 0.0 {
                    self.hold_ctr[i] -= 1.0;
                } else {
                    self.env[i] = flush_denorm(self.env[i] + rel_c * (lvl - self.env[i]));
                }
            }

            let in_cl = if width > 0.01 { car_l } else { car_mono };
            let in_cr = if width > 0.01 { car_r } else { car_mono };
            let (mut sl, mut sr) = self.syn_svf_a[i].process_bp(in_cl, in_cr);
            sl *= inv_q;
            sr *= inv_q;
            if stages >= 2 {
                let (bl, br) = self.syn_svf_b[i].process_bp(sl, sr);
                sl = bl * inv_q;
                sr = br * inv_q;
            }
            if stages >= 3 {
                let (cl, cr) = self.syn_svf_c[i].process_bp(sl, sr);
                sl = cl * inv_q;
                sr = cr * inv_q;
            }

            let g_idx = if n_bands > 1 {
                (i * (VOC_GAIN_BARS - 1)) / (n_bands - 1)
            } else {
                0
            };
            let band_gain = p.band_gains[g_idx].clamp(0.0, 2.0);
            let mod_env = if is_spectral && !using_external_carrier {
                let raw_e = 0.40 + self.env[i] * band_scale * 0.65;
                (raw_e / (1.0 + 0.25 * raw_e)).min(2.6)
            } else {
                let raw_e = self.env[i] * band_scale;
                (raw_e / (1.0 + 0.22 * raw_e)).min(3.4)
            };

            let pan_sign = if i & 1 == 0 { -1.0 } else { 1.0 };
            let gl = (0.5 + pan_sign * width * 0.44).clamp(0.05, 0.95);
            let gr = 1.0 - gl;
            out_l += sl * mod_env * band_gain * (gl * 1.65);
            out_r += sr * mod_env * band_gain * (gr * 1.65);
        }

        // Strict modulator silence gate so an external synth NEVER bleeds when MOD is silent
        if using_external_carrier && !p.freeze {
            let mod_gate = ((self.mod_rms - 0.00012) / 0.00075).clamp(0.0, 1.0);
            out_l *= mod_gate;
            out_r *= mod_gate;
        }

        // Unvoiced sibilance detector (4.8 kHz HP vs modulator body)
        let unv_amt = p.unvoiced.clamp(0.0, 1.0);
        if unv_amt > 0.01 {
            let (uh_l, uh_r) = self.unv_hp.process_hp(mod_l, mod_r);
            let hi_lvl = uh_l.abs().max(uh_r.abs());
            let lo_lvl = mod_l.abs().max(mod_r.abs());
            self.unv_env = flush_denorm(self.unv_env * 0.992 + hi_lvl * 0.008);
            self.low_env = flush_denorm(self.low_env * 0.992 + lo_lvl * 0.008);
            let sibilance = ((self.unv_env - self.low_env * 0.25) / (self.low_env + 0.02))
                .clamp(0.0, 1.0);
            let blend = sibilance * unv_amt * 1.25;
            out_l += uh_l * blend;
            out_r += uh_r * blend;
        }

        let norm = (5.4 / (n_bands as f32).sqrt()).clamp(0.95, 2.35);
        out_l = soft_limit(flush_denorm(out_l * norm)).0;
        out_r = soft_limit(flush_denorm(out_r * norm)).0;

        self.tel_ctr = self.tel_ctr.wrapping_add(1);
        if (self.tel_ctr & 31) == 0 {
            for b in 0..VOC_BANDS {
                if b < n_bands {
                    telemetry.store_vocoder_band(b, (self.env[b] * band_scale * 0.22).clamp(0.0, 1.0));
                } else {
                    telemetry.store_vocoder_band(b, 0.0);
                }
            }
        }

        (out_l, out_r)
    }
}

// =========================================================================
// 4. 3-BAND LINKWITZ-RILEY (LR4) UPWARD / DOWNWARD DYNAMICS ("OVER-TOP")
// =========================================================================

pub fn default_dyn_dn_thresh() -> [f32; 3] {
    [-22.0, -18.0, -20.0]
}

pub fn default_dyn_up_thresh() -> [f32; 3] {
    [-30.0, -28.0, -30.0]
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DynamicsParams {
    pub mode: DynamicsMode,
    pub depth: f32,
    pub time: f32,
    pub upward: f32,
    pub downward: f32,
    pub low_gain: f32,
    pub mid_gain: f32,
    pub high_gain: f32,
    pub punch: f32,
    #[serde(default = "default_dyn_dn_thresh")]
    pub band_dn_thresh: [f32; 3],
    #[serde(default = "default_dyn_up_thresh")]
    pub band_up_thresh: [f32; 3],
}

impl Default for DynamicsParams {
    fn default() -> Self {
        Self {
            mode: DynamicsMode::OverTop,
            depth: 0.80,
            time: 0.35,
            upward: 0.72,
            downward: 0.78,
            low_gain: 2.0,
            mid_gain: 1.5,
            high_gain: 2.5,
            punch: 0.0,
            band_dn_thresh: default_dyn_dn_thresh(),
            band_up_thresh: default_dyn_up_thresh(),
        }
    }
}

const LR4_LOW_HZ: f32 = 88.3;
const LR4_HIGH_HZ: f32 = 2500.0;

pub struct DynamicsFx {
    sample_rate: f32,
    lp1_a: Biquad2Stereo,
    lp1_b: Biquad2Stereo,
    hp1_a: Biquad2Stereo,
    hp1_b: Biquad2Stereo,
    lp2_a: Biquad2Stereo,
    lp2_b: Biquad2Stereo,
    hp2_a: Biquad2Stereo,
    hp2_b: Biquad2Stereo,
    low_ap: Biquad2Stereo,
    env: [f32; 3],
    env_fast: [f32; 3],
    env_slow: [f32; 3],
    gain_smooth: [f32; 3],
    tel_ctr: u32,
}

impl DynamicsFx {
    pub fn new(sample_rate: f32) -> Self {
        let mut fx = Self {
            sample_rate: sample_rate.max(8000.0),
            lp1_a: Biquad2Stereo::default(),
            lp1_b: Biquad2Stereo::default(),
            hp1_a: Biquad2Stereo::default(),
            hp1_b: Biquad2Stereo::default(),
            lp2_a: Biquad2Stereo::default(),
            lp2_b: Biquad2Stereo::default(),
            hp2_a: Biquad2Stereo::default(),
            hp2_b: Biquad2Stereo::default(),
            low_ap: Biquad2Stereo::default(),
            env: [0.0; 3],
            env_fast: [0.0; 3],
            env_slow: [0.0; 3],
            gain_smooth: [1.0; 3],
            tel_ctr: 0,
        };
        fx.update_crossovers();
        fx
    }

    fn update_crossovers(&mut self) {
        let sr = self.sample_rate;
        self.lp1_a.set_lp_butterworth(sr, LR4_LOW_HZ);
        self.lp1_b.copy_coeffs_from(&self.lp1_a);
        self.hp1_a.set_hp_butterworth(sr, LR4_LOW_HZ);
        self.hp1_b.copy_coeffs_from(&self.hp1_a);

        self.lp2_a.set_lp_butterworth(sr, LR4_HIGH_HZ);
        self.lp2_b.copy_coeffs_from(&self.lp2_a);
        self.hp2_a.set_hp_butterworth(sr, LR4_HIGH_HZ);
        self.hp2_b.copy_coeffs_from(&self.hp2_a);

        // Phase-matching allpass for exact flat unity summing across LR4 split 2
        self.low_ap.set_allpass(sr, LR4_HIGH_HZ, std::f32::consts::FRAC_1_SQRT_2);
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        self.update_crossovers();
        self.reset();
    }

    pub fn reset(&mut self) {
        self.lp1_a.reset();
        self.lp1_b.reset();
        self.hp1_a.reset();
        self.hp1_b.reset();
        self.lp2_a.reset();
        self.lp2_b.reset();
        self.hp2_a.reset();
        self.hp2_b.reset();
        self.low_ap.reset();
        self.env = [0.0; 3];
        self.env_fast = [0.0; 3];
        self.env_slow = [0.0; 3];
        self.gain_smooth = [1.0; 3];
        self.tel_ctr = 0;
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &DynamicsParams,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        let in_l = flush_denorm(l);
        let in_r = flush_denorm(r);

        // LR4 3-band crossover (88.3 Hz / 2500 Hz)
        let (l1_l, l1_r) = self.lp1_a.process(in_l, in_r);
        let (low_raw_l, low_raw_r) = self.lp1_b.process(l1_l, l1_r);
        let (low_l, low_r) = self.low_ap.process(low_raw_l, low_raw_r);

        let (h1_l, h1_r) = self.hp1_a.process(in_l, in_r);
        let (mh_l, mh_r) = self.hp1_b.process(h1_l, h1_r);

        let (m2_l, m2_r) = self.lp2_a.process(mh_l, mh_r);
        let (mid_l, mid_r) = self.lp2_b.process(m2_l, m2_r);

        let (hi2_l, hi2_r) = self.hp2_a.process(mh_l, mh_r);
        let (hi_l, hi_r) = self.hp2_b.process(hi2_l, hi2_r);

        let mut bands = [(low_l, low_r), (mid_l, mid_r), (hi_l, hi_r)];
        let makeups = [
            10.0_f32.powf(p.low_gain.clamp(-12.0, 12.0) * 0.05),
            10.0_f32.powf(p.mid_gain.clamp(-12.0, 12.0) * 0.05),
            10.0_f32.powf(p.high_gain.clamp(-12.0, 12.0) * 0.05),
        ];

        // Mode-specific authentic thresholds, ratios, soft knees & ballistics
        let time_n = p.time.clamp(0.0, 1.0);
        let time_scale = (0.18 + time_n.powf(1.4) * 3.2).clamp(0.18, 3.4);
        let att_ms = match p.mode {
            DynamicsMode::OverTop => (1.5 + time_n * 23.5) * 0.001,
            DynamicsMode::Opto => (9.0 + time_n * 11.0) * 0.001,
            DynamicsMode::Glue => (3.0 + time_n * 27.0) * 0.001,
            DynamicsMode::Clean3B => (6.0 + time_n * 28.0) * 0.001,
            DynamicsMode::Transient => 0.005 * time_scale,
        };
        let rel_ms = match p.mode {
            DynamicsMode::OverTop => (60.0 + time_n * 220.0) * 0.001,
            DynamicsMode::Opto => (450.0 + time_n * 450.0) * 0.001,
            DynamicsMode::Glue => (90.0 + time_n * 310.0) * 0.001,
            DynamicsMode::Clean3B => (85.0 + time_n * 240.0) * 0.001,
            DynamicsMode::Transient => 0.095 * time_scale,
        };
        let att_c = 1.0 - (-1.0 / (att_ms * self.sample_rate)).exp();
        let rel_c = 1.0 - (-1.0 / (rel_ms * self.sample_rate)).exp();
        let opto_fast_rel_c = 1.0 - (-1.0 / (0.060 * self.sample_rate)).exp();
        let fast_att = 1.0 - (-1.0 / (0.002 * self.sample_rate)).exp();
        let fast_rel = 1.0 - (-1.0 / (0.040 * self.sample_rate)).exp();
        let slow_att = 1.0 - (-1.0 / (0.035 * self.sample_rate)).exp();
        let slow_rel = 1.0 - (-1.0 / (0.180 * self.sample_rate)).exp();

        let dn_amt = p.downward.clamp(0.0, 1.0);
        let up_amt = p.upward.clamp(0.0, 1.0);
        let depth = p.depth.clamp(0.0, 1.0);
        let punch = p.punch.clamp(-1.0, 1.0);

        let mut tel_in = [0.0_f32; 3];
        let mut tel_gr = [0.0_f32; 3];

        for b in 0..3 {
            let (mut bl, mut br) = bands[b];
            // Stereo-linked detector (Glue gently reduces sub weight to avoid pumping)
            let raw_det = bl.abs().max(br.abs());
            let det = if p.mode == DynamicsMode::Glue && b == 0 {
                raw_det * 0.55
            } else {
                raw_det
            };

            let c = if det > self.env[b] {
                att_c
            } else if p.mode == DynamicsMode::Opto {
                // Program-dependent dual-stage optical release: fast first ~50%, slow tail
                let rel_mix = ((self.env[b] * 2.4).clamp(0.0, 1.0)).powf(0.7);
                opto_fast_rel_c * rel_mix + rel_c * (1.0 - rel_mix)
            } else {
                rel_c
            };
            self.env[b] = flush_denorm(self.env[b] + c * (det - self.env[b]));

            let fc = if raw_det > self.env_fast[b] { fast_att } else { fast_rel };
            let sc = if raw_det > self.env_slow[b] { slow_att } else { slow_rel };
            self.env_fast[b] = flush_denorm(self.env_fast[b] + fc * (raw_det - self.env_fast[b]));
            self.env_slow[b] = flush_denorm(self.env_slow[b] + sc * (raw_det - self.env_slow[b]));

            let e = self.env[b];
            let db = if e > 1e-4 {
                (20.0 * e.log10()).clamp(-60.0, 12.0)
            } else {
                -60.0
            };
            tel_in[b] = ((db + 60.0) / 60.0).clamp(0.0, 1.0);

            let dn_thr = p.band_dn_thresh[b].clamp(-48.0, 0.0);
            let up_thr = p.band_up_thresh[b].clamp(-60.0, (dn_thr - 3.0).max(-60.0));

            let mut gain_db = 0.0_f32;
            match p.mode {
                DynamicsMode::OverTop => {
                    // Steep downward hyper-compression (4:1 -> inf:1) with 3 dB soft knee
                    let dn_slope = 0.75 + dn_amt * 0.25;
                    let dn_over = db - dn_thr;
                    if dn_over > -1.5 && dn_amt > 0.005 {
                        let k = if dn_over < 1.5 {
                            ((dn_over + 1.5) * (dn_over + 1.5)) / 6.0
                        } else {
                            dn_over
                        };
                        gain_db -= k * dn_slope * dn_amt;
                    }
                    // Aggressive upward lift (1:2 -> 1:5) gated smoothly above -58 dB noise floor
                    if db > -58.0 && db < up_thr && up_amt > 0.005 {
                        let ratio_slope = 0.50 + up_amt * 0.30; // up to 1:5 upward
                        let lift = (up_thr - db) * ratio_slope * (0.45 + up_amt * 0.85);
                        let gate_fade = ((db + 58.0) / 10.0).clamp(0.0, 1.0);
                        gain_db += (lift * gate_fade).min(18.0);
                    }
                    // Presence auto-makeup proportional to active squash
                    gain_db += dn_amt * 2.4;
                }
                DynamicsMode::Opto => {
                    // Smooth optical electro-luminescent leveling: 10 dB soft knee + 3.5:1..10:1
                    let slope = 0.714 + dn_amt * 0.186;
                    let over = db - dn_thr;
                    if over > -5.0 && dn_amt > 0.005 {
                        let k = if over < 5.0 {
                            ((over + 5.0) * (over + 5.0)) / 20.0
                        } else {
                            over
                        };
                        gain_db -= k * slope * (0.55 + dn_amt * 0.65);
                    }
                    // Classic optical auto makeup + subtle 2nd-harmonic tube warmth
                    gain_db += dn_amt * 3.8;
                    let warm = 0.035 * depth;
                    bl = bl + warm * bl * bl;
                    br = br + warm * br * br;
                }
                DynamicsMode::Glue => {
                    // Punchy VCA bus compression: 2:1..10:1 with crisp 4 dB knee
                    let slope = 0.50 + dn_amt * 0.40;
                    let over = db - dn_thr;
                    if over > -2.0 && dn_amt > 0.005 {
                        let k = if over < 2.0 {
                            ((over + 2.0) * (over + 2.0)) / 8.0
                        } else {
                            over
                        };
                        gain_db -= k * slope * (0.45 + dn_amt * 0.65);
                    }
                    gain_db += dn_amt * 2.8;
                }
                DynamicsMode::Clean3B => {
                    // Transparent 3-band mastering leveling with 6 dB knee
                    let over = db - dn_thr;
                    if over > -3.0 && dn_amt > 0.005 {
                        let k = if over < 3.0 {
                            ((over + 3.0) * (over + 3.0)) / 12.0
                        } else {
                            over
                        };
                        gain_db -= k * 0.65 * dn_amt;
                    }
                    if db > -58.0 && db < up_thr && up_amt > 0.005 {
                        let lift = (up_thr - db) * 0.45 * up_amt;
                        let gate_fade = ((db + 58.0) / 12.0).clamp(0.0, 1.0);
                        gain_db += (lift * gate_fade).min(12.0);
                    }
                }
                DynamicsMode::Transient => {
                    // Dual-envelope per-band transient shaper: downward = attack, upward = sustain
                    if self.env_slow[b] > 0.0005 {
                        let diff = ((self.env_fast[b] - self.env_slow[b])
                            / (self.env_slow[b] + 0.012))
                            .clamp(-1.0, 1.5);
                        let atk_db = (dn_amt - 0.5) * 24.0;
                        let sus_db = (up_amt - 0.5) * 24.0;
                        if diff >= 0.0 {
                            gain_db += diff * atk_db;
                        } else {
                            gain_db += (-diff) * sus_db * 0.65;
                        }
                    }
                }
            }

            if punch.abs() > 0.01 && self.env_slow[b] > 0.0005 {
                let diff = ((self.env_fast[b] - self.env_slow[b]) / (self.env_slow[b] + 0.015))
                    .clamp(-1.0, 1.5);
                gain_db += diff * punch * 9.0;
            }

            gain_db = gain_db.clamp(-24.0, 24.0);
            let target_g = 10.0_f32.powf(gain_db * 0.05) * makeups[b];
            self.gain_smooth[b] = flush_denorm(self.gain_smooth[b] * 0.90 + target_g * 0.10);

            bands[b] = (bl * self.gain_smooth[b], br * self.gain_smooth[b]);
            tel_gr[b] = (gain_db / 24.0).clamp(-1.0, 1.0);
        }

        let (mut wet_l, mut wet_r) = (
            bands[0].0 + bands[1].0 + bands[2].0,
            bands[0].1 + bands[1].1 + bands[2].1,
        );
        if p.mode == DynamicsMode::Glue {
            wet_l = soft_limit(wet_l).0;
            wet_r = soft_limit(wet_r).0;
        }
        let out_l = flush_denorm(in_l * (1.0 - depth) + wet_l * depth).clamp(-4.0, 4.0);
        let out_r = flush_denorm(in_r * (1.0 - depth) + wet_r * depth).clamp(-4.0, 4.0);

        self.tel_ctr = self.tel_ctr.wrapping_add(1);
        if (self.tel_ctr & 31) == 0 {
            for b in 0..3 {
                telemetry.store_dyn_band_in(b, tel_in[b]);
                telemetry.store_dyn_band_gr(b, tel_gr[b]);
            }
        }
        (out_l, out_r)
    }
}

// =========================================================================
// 5. UNIFIED VOICE / FREQ (Pitch + Formant + Hard-Tune + Robot + Hilbert SSB + Ring + Drive)
// =========================================================================

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PitchFreqParams {
    pub mode: PitchFreqMode,
    pub pitch_st: f32,
    pub formant_st: f32,
    pub link: bool,
    pub freq_hz: f32,
    pub ring_amt: f32,
    pub drive: f32,
    pub stereo_shift: f32,
}

impl Default for PitchFreqParams {
    fn default() -> Self {
        Self {
            mode: PitchFreqMode::Hybrid,
            pitch_st: 0.0,
            formant_st: -3.5,
            link: false,
            freq_hz: 14.0,
            ring_amt: 0.0,
            drive: 0.28,
            stereo_shift: 0.55,
        }
    }
}

// Exact 16th-order (two 4-section 2nd-order z^-2 allpass branches) quadrature Hilbert transform
const HILBERT_A: [f32; 4] = [
    0.692_387_8 * 0.692_387_8,
    0.936_065_44 * 0.936_065_44,
    0.988_229_5 * 0.988_229_5,
    0.998_748_84 * 0.998_748_84,
];
const HILBERT_B: [f32; 4] = [
    0.402_192_12 * 0.402_192_12,
    0.856_171_1 * 0.856_171_1,
    0.972_290_93 * 0.972_290_93,
    0.995_288_5 * 0.995_288_5,
];

#[derive(Clone, Copy, Default)]
struct HilbertSection {
    k: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}

impl HilbertSection {
    fn new(k: f32) -> Self {
        Self {
            k,
            x1: 0.0,
            x2: 0.0,
            y1: 0.0,
            y2: 0.0,
        }
    }

    #[inline]
    fn process(&mut self, x: f32) -> f32 {
        let y = flush_denorm(self.k * (x - self.y2) + self.x2);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }

    fn reset(&mut self) {
        self.x1 = 0.0;
        self.x2 = 0.0;
        self.y1 = 0.0;
        self.y2 = 0.0;
    }
}

#[derive(Clone, Copy)]
struct HilbertChan {
    a: [HilbertSection; 4],
    b: [HilbertSection; 4],
    b_delay: f32,
}

impl Default for HilbertChan {
    fn default() -> Self {
        Self {
            a: std::array::from_fn(|i| HilbertSection::new(HILBERT_A[i])),
            b: std::array::from_fn(|i| HilbertSection::new(HILBERT_B[i])),
            b_delay: 0.0,
        }
    }
}

impl HilbertChan {
    fn reset(&mut self) {
        for s in &mut self.a {
            s.reset();
        }
        for s in &mut self.b {
            s.reset();
        }
        self.b_delay = 0.0;
    }

    #[inline]
    fn process(&mut self, x: f32) -> (f32, f32) {
        let mut ya = x;
        for s in &mut self.a {
            ya = s.process(ya);
        }
        let mut yb = self.b_delay;
        self.b_delay = x;
        for s in &mut self.b {
            yb = s.process(yb);
        }
        (flush_denorm(ya), flush_denorm(yb))
    }
}

const FORMANT_BANDS: usize = 10;

pub struct PitchFreqFx {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    len: usize,
    write: usize,
    ps_phase: f32,
    // Monophonic zero-crossing pitch tracker
    track_lp: f32,
    prev_sign: bool,
    period_ctr: f32,
    est_hz: f32,
    // 10-band independent formant envelope shifter
    fmt_ana: [SvfStereo; FORMANT_BANDS],
    fmt_syn: [SvfStereo; FORMANT_BANDS],
    fmt_env: [f32; FORMANT_BANDS],
    last_fmt_key: i32,
    // True 16th-order IIR Hilbert SSB frequency shifter
    hilb_l: HilbertChan,
    hilb_r: HilbertChan,
    ssb_phase_l: f32,
    ssb_phase_r: f32,
    ring_phase: f32,
    os: StereoOversampler,
}

impl PitchFreqFx {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        let len = ((sr * 0.16) as usize).max(4096);
        let mut fx = Self {
            sample_rate: sr,
            buf_l: vec![0.0; len],
            buf_r: vec![0.0; len],
            len,
            write: 0,
            ps_phase: 0.0,
            track_lp: 0.0,
            prev_sign: false,
            period_ctr: 0.0,
            est_hz: 220.0,
            fmt_ana: [SvfStereo::default(); FORMANT_BANDS],
            fmt_syn: [SvfStereo::default(); FORMANT_BANDS],
            fmt_env: [0.0; FORMANT_BANDS],
            last_fmt_key: -9999,
            hilb_l: HilbertChan::default(),
            hilb_r: HilbertChan::default(),
            ssb_phase_l: 0.0,
            ssb_phase_r: 0.0,
            ring_phase: 0.0,
            os: StereoOversampler::new(),
        };
        fx.update_formant_bank(0.0);
        fx
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        self.sample_rate = sr.max(8000.0);
        let len = ((self.sample_rate * 0.16) as usize).max(4096);
        self.buf_l.resize(len, 0.0);
        self.buf_r.resize(len, 0.0);
        self.len = len;
        self.last_fmt_key = -9999;
        self.reset();
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.write = 0;
        self.ps_phase = 0.0;
        self.track_lp = 0.0;
        self.prev_sign = false;
        self.period_ctr = 0.0;
        self.est_hz = 220.0;
        for i in 0..FORMANT_BANDS {
            self.fmt_ana[i].reset();
            self.fmt_syn[i].reset();
            self.fmt_env[i] = 0.0;
        }
        self.hilb_l.reset();
        self.hilb_r.reset();
        self.ssb_phase_l = 0.0;
        self.ssb_phase_r = 0.0;
        self.ring_phase = 0.0;
        self.os.reset();
    }

    fn update_formant_bank(&mut self, formant_st: f32) {
        let key = (formant_st * 20.0).round() as i32;
        if key == self.last_fmt_key {
            return;
        }
        self.last_fmt_key = key;
        let lo = 160.0_f32.ln();
        let hi = (7200.0_f32.min(self.sample_rate * 0.38)).ln();
        let max_fc = (self.sample_rate * 0.42).max(400.0);
        let shift = semitones_to_ratio(formant_st);
        for i in 0..FORMANT_BANDS {
            let u = i as f32 / (FORMANT_BANDS - 1) as f32;
            let ana_fc = (lo + u * (hi - lo)).exp().clamp(100.0, max_fc);
            let syn_fc = (ana_fc * shift).clamp(100.0, max_fc);
            self.fmt_ana[i].set_params(self.sample_rate, ana_fc, 0.52);
            self.fmt_syn[i].set_params(self.sample_rate, syn_fc, 0.52);
        }
    }

    #[inline]
    fn read_tap(&self, delay_samps: f32) -> (f32, f32) {
        let d = delay_samps.clamp(2.0, (self.len - 6) as f32);
        let (i0, t) = wrap_buffer_pos_f64(self.write as f64 - d as f64, self.len);
        let im1 = if i0 == 0 { self.len - 1 } else { i0 - 1 };
        let i1 = (i0 + 1) % self.len;
        let i2 = (i0 + 2) % self.len;
        (
            hermite(self.buf_l[im1], self.buf_l[i0], self.buf_l[i1], self.buf_l[i2], t),
            hermite(self.buf_r[im1], self.buf_r[i0], self.buf_r[i1], self.buf_r[i2], t),
        )
    }

    #[inline]
    pub fn process_sample(
        &mut self,
        l: f32,
        r: f32,
        p: &PitchFreqParams,
        midi: &MidiState,
    ) -> (f32, f32) {
        self.process_sample_os(l, r, p, midi, OversamplingMode::Off1x)
    }

    #[inline]
    pub fn process_sample_os(
        &mut self,
        l: f32,
        r: f32,
        p: &PitchFreqParams,
        midi: &MidiState,
        os_mode: OversamplingMode,
    ) -> (f32, f32) {
        let in_l = flush_denorm(l);
        let in_r = flush_denorm(r);

        self.buf_l[self.write] = in_l;
        self.buf_r[self.write] = in_r;

        // Lightweight monophonic fundamental tracker (~650 Hz LP + zero crossing)
        let mono = 0.5 * (in_l + in_r);
        let lp_c = 1.0 - (-TAU * 650.0 / self.sample_rate).exp();
        self.track_lp = flush_denorm(self.track_lp + lp_c * (mono - self.track_lp));
        self.period_ctr += 1.0;
        let cur_sign = self.track_lp >= 0.0;
        if cur_sign && !self.prev_sign && self.track_lp.abs() < 0.8 {
            if self.period_ctr > (self.sample_rate / 1200.0)
                && self.period_ctr < (self.sample_rate / 55.0)
            {
                let meas = (self.sample_rate / self.period_ctr).clamp(55.0, 1200.0);
                self.est_hz = self.est_hz * 0.82 + meas * 0.18;
            }
            self.period_ctr = 0.0;
        }
        self.prev_sign = cur_sign;

        // Determine pitch shift ratio by mode
        let use_pitch = matches!(
            p.mode,
            PitchFreqMode::Transpose | PitchFreqMode::Quantize | PitchFreqMode::Robot | PitchFreqMode::Hybrid
        );
        let pitch_st = match p.mode {
            PitchFreqMode::Quantize => {
                let midi_est = 69.0 + 12.0 * (self.est_hz.max(40.0) / 440.0).log2();
                let snapped = midi_est.round();
                ((snapped - midi_est) + p.pitch_st).clamp(-24.0, 24.0)
            }
            PitchFreqMode::Robot => {
                let target_hz = midi
                    .highest_active_hz()
                    .unwrap_or(261.6256)
                    * semitones_to_ratio(p.pitch_st);
                let ratio = (target_hz / self.est_hz.max(40.0)).clamp(0.25, 4.0);
                (12.0 * ratio.log2()).clamp(-24.0, 24.0)
            }
            _ => p.pitch_st.clamp(-24.0, 24.0),
        };

        let (mut xl, mut xr) = if use_pitch && pitch_st.abs() > 0.02 {
            let ratio = semitones_to_ratio(pitch_st);
            let win_samps = (0.024 * self.sample_rate).clamp(256.0, (self.len / 2) as f32);
            let rate = (1.0 - ratio) / win_samps;
            self.ps_phase = (self.ps_phase + rate).rem_euclid(1.0);
            let ph_a = self.ps_phase;
            let ph_b = (ph_a + 0.5).rem_euclid(1.0);
            let w_a = 0.5 - 0.5 * (TAU * ph_a).cos();
            let w_b = 0.5 - 0.5 * (TAU * ph_b).cos();
            let (al, ar) = self.read_tap(ph_a * win_samps + 4.0);
            let (bl, br) = self.read_tap(ph_b * win_samps + 4.0);
            (al * w_a + bl * w_b, ar * w_a + br * w_b)
        } else {
            (in_l, in_r)
        };

        self.write = (self.write + 1) % self.len;

        // Independent vocal formant envelope shifter (linked = varispeed-like shift)
        let eff_formant = if p.link { pitch_st } else { p.formant_st };
        if use_pitch && eff_formant.abs() > 0.05 {
            self.update_formant_bank(eff_formant.clamp(-12.0, 12.0));
            let att_c = 1.0 - (-1.0 / (0.004 * self.sample_rate)).exp();
            let rel_c = 1.0 - (-1.0 / (0.045 * self.sample_rate)).exp();
            let mut fl = 0.0_f32;
            let mut fr = 0.0_f32;
            for i in 0..FORMANT_BANDS {
                let (al, ar) = self.fmt_ana[i].process_bp(xl, xr);
                let lvl = al.abs().max(ar.abs());
                let c = if lvl > self.fmt_env[i] { att_c } else { rel_c };
                self.fmt_env[i] = flush_denorm(self.fmt_env[i] + c * (lvl - self.fmt_env[i]));
                let (sl, sr) = self.fmt_syn[i].process_bp(xl, xr);
                let g = (0.45 + self.fmt_env[i] * 2.2).clamp(0.4, 2.2);
                fl += sl * g;
                fr += sr * g;
            }
            let fmt_blend = (eff_formant.abs() / 12.0).clamp(0.15, 0.85);
            xl = xl * (1.0 - fmt_blend) + fl * 0.48 * fmt_blend;
            xr = xr * (1.0 - fmt_blend) + fr * 0.48 * fmt_blend;
        }

        // True 16th-order IIR Hilbert SSB Frequency Shifter (barberpole stereo offset)
        let use_ssb = matches!(p.mode, PitchFreqMode::FreqShift | PitchFreqMode::Hybrid);
        if use_ssb && p.freq_hz.abs() > 0.05 {
            let spread_hz = p.stereo_shift.clamp(0.0, 1.0) * p.freq_hz * 0.5;
            let f_l = p.freq_hz - spread_hz;
            let f_r = p.freq_hz + spread_hz;
            self.ssb_phase_l = (self.ssb_phase_l + f_l / self.sample_rate).rem_euclid(1.0);
            self.ssb_phase_r = (self.ssb_phase_r + f_r / self.sample_rate).rem_euclid(1.0);
            let (il, ql) = self.hilb_l.process(xl);
            let (ir, qr) = self.hilb_r.process(xr);
            let ang_l = self.ssb_phase_l * TAU;
            let ang_r = self.ssb_phase_r * TAU;
            xl = il * ang_l.cos() - ql * ang_l.sin();
            xr = ir * ang_r.cos() - qr * ang_r.sin();
        }

        // Ring Modulator (tracks live MIDI note when active)
        let ring_mix = if p.mode == PitchFreqMode::RingMod {
            1.0
        } else {
            p.ring_amt.clamp(0.0, 1.0)
        };
        if ring_mix > 0.005 {
            let rm_hz = midi
                .highest_active_hz()
                .unwrap_or_else(|| p.freq_hz.abs().max(20.0));
            self.ring_phase = (self.ring_phase + rm_hz / self.sample_rate) % 1.0;
            let c_l = (self.ring_phase * TAU).sin();
            let c_r = ((self.ring_phase + p.stereo_shift * 0.25) * TAU).sin();
            xl = xl * (1.0 - ring_mix) + (xl * c_l) * ring_mix;
            xr = xr * (1.0 - ring_mix) + (xr * c_r) * ring_mix;
        }

        // Warm asymmetric tube Drive stage (with optional 1x/2x/4x oversampling)
        let drv = p.drive.clamp(0.0, 1.0);
        if drv > 0.005 {
            let g = 1.0 + drv * 4.5;
            let comp = 1.0 / (1.0 + drv * 0.95);
            let bias = (drv * 0.08).tanh();
            let (dl, dr) = self.os.process(os_mode, xl, xr, |sl, sr| {
                (
                    ((sl * g + drv * 0.08).tanh() - bias) * comp,
                    ((sr * g + drv * 0.08).tanh() - bias) * comp,
                )
            });
            xl = dl;
            xr = dr;
        }

        (flush_denorm(xl).clamp(-3.0, 3.0), flush_denorm(xr).clamp(-3.0, 3.0))
    }
}
