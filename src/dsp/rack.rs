use crate::dsp::databend::{DatabendFx, DatabendParams};
use crate::dsp::eq5::{Eq5Fx, Eq5Params};
use crate::dsp::fx_extra::{
    DynamicsFx, DynamicsParams, MorphFilterFx, MorphFilterParams, PitchFreqFx, PitchFreqParams,
    ResonatorFx, ResonatorParams, VocoderFx, VocoderParams,
};
use crate::dsp::midi::MidiState;
use crate::dsp::post::{
    DelayFx, DelayParams, FurnaceFx, FurnaceParams, GrainDelayFx, GrainDelayParams, ModSpaceFx,
    ModSpaceParams, ReverbFx, ReverbParams, ShaperFx, ShaperParams,
};
use crate::telemetry::UiTelemetry;
use atomic_float::AtomicF32;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum FxKind {
    Databend,
    Furnace,
    Shaper,
    Reverb,
    Delay,
    GrainDelay,
    ModSpace,
    Resonator,
    MorphFilter,
    Vocoder,
    Dynamics,
    PitchFreq,
}

impl FxKind {
    pub const ALL: [FxKind; 12] = [
        FxKind::Databend,
        FxKind::Furnace,
        FxKind::Shaper,
        FxKind::Reverb,
        FxKind::Delay,
        FxKind::GrainDelay,
        FxKind::ModSpace,
        FxKind::Resonator,
        FxKind::MorphFilter,
        FxKind::Vocoder,
        FxKind::Dynamics,
        FxKind::PitchFreq,
    ];

    pub fn display_name(self) -> &'static str {
        match self {
            FxKind::Databend => "DATABEND",
            FxKind::Furnace => "FURNACE",
            FxKind::Shaper => "SHAPER",
            FxKind::Reverb => "REVERB",
            FxKind::Delay => "DELAY",
            FxKind::GrainDelay => "GRAIN DLY",
            FxKind::ModSpace => "MOD / SPACE",
            FxKind::Resonator => "RESONATOR",
            FxKind::MorphFilter => "MORPH FILT",
            FxKind::Vocoder => "VOCODER",
            FxKind::Dynamics => "DYNAMICS",
            FxKind::PitchFreq => "VOICE / FREQ",
        }
    }

    pub fn default_mix(self) -> f32 {
        // Every FX card starts cleanly at 50% dry/wet by default.
        0.50
    }

    pub fn accent_rgb(self) -> [f32; 3] {
        match self {
            FxKind::Databend => [92.0, 206.0, 178.0],
            FxKind::Furnace => [244.0, 132.0, 74.0],
            FxKind::Shaper => [124.0, 168.0, 248.0],
            FxKind::Reverb => [146.0, 126.0, 246.0],
            FxKind::Delay => [86.0, 196.0, 232.0],
            FxKind::GrainDelay => [226.0, 118.0, 196.0],
            FxKind::ModSpace => [156.0, 212.0, 108.0],
            FxKind::Resonator => [238.0, 184.0, 78.0],
            FxKind::MorphFilter => [102.0, 224.0, 152.0],
            FxKind::Vocoder => [198.0, 122.0, 248.0],
            FxKind::Dynamics => [246.0, 104.0, 124.0],
            FxKind::PitchFreq => [78.0, 218.0, 214.0],
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum FxSlotParams {
    Databend(Box<DatabendParams>),
    Furnace(FurnaceParams),
    Shaper(ShaperParams),
    Reverb(ReverbParams),
    Delay(DelayParams),
    GrainDelay(GrainDelayParams),
    ModSpace(ModSpaceParams),
    Resonator(ResonatorParams),
    MorphFilter(MorphFilterParams),
    Vocoder(VocoderParams),
    Dynamics(DynamicsParams),
    PitchFreq(PitchFreqParams),
}

impl FxSlotParams {
    pub fn default_for(kind: FxKind) -> Self {
        match kind {
            FxKind::Databend => Self::Databend(Box::new(DatabendParams::default())),
            FxKind::Furnace => Self::Furnace(FurnaceParams::default()),
            FxKind::Shaper => Self::Shaper(ShaperParams::default()),
            FxKind::Reverb => Self::Reverb(ReverbParams::default()),
            FxKind::Delay => Self::Delay(DelayParams::default()),
            FxKind::GrainDelay => Self::GrainDelay(GrainDelayParams::default()),
            FxKind::ModSpace => Self::ModSpace(ModSpaceParams::default()),
            FxKind::Resonator => Self::Resonator(ResonatorParams::default()),
            FxKind::MorphFilter => Self::MorphFilter(MorphFilterParams::default()),
            FxKind::Vocoder => Self::Vocoder(VocoderParams::default()),
            FxKind::Dynamics => Self::Dynamics(DynamicsParams::default()),
            FxKind::PitchFreq => Self::PitchFreq(PitchFreqParams::default()),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FxSlotConfig {
    pub id: u64,
    pub kind: FxKind,
    pub enabled: bool,
    pub mix: f32,
    pub params: FxSlotParams,
    #[serde(default)]
    pub eq: Eq5Params,
}

pub enum FxInstance {
    Databend(Box<DatabendFx>),
    Furnace(Box<FurnaceFx>),
    Shaper(Box<ShaperFx>),
    Reverb(Box<ReverbFx>),
    Delay(Box<DelayFx>),
    GrainDelay(Box<GrainDelayFx>),
    ModSpace(Box<ModSpaceFx>),
    Resonator(Box<ResonatorFx>),
    MorphFilter(Box<MorphFilterFx>),
    Vocoder(Box<VocoderFx>),
    Dynamics(Box<DynamicsFx>),
    PitchFreq(Box<PitchFreqFx>),
}

impl FxInstance {
    pub fn new(kind: FxKind, sample_rate: f32) -> Self {
        let sr = sample_rate.max(8000.0);
        match kind {
            FxKind::Databend => Self::Databend(Box::new(DatabendFx::new(sr))),
            FxKind::Furnace => Self::Furnace(Box::new(FurnaceFx::new(sr))),
            FxKind::Shaper => Self::Shaper(Box::new(ShaperFx::new(sr))),
            FxKind::Reverb => Self::Reverb(Box::new(ReverbFx::new(sr))),
            FxKind::Delay => Self::Delay(Box::new(DelayFx::new(sr))),
            FxKind::GrainDelay => Self::GrainDelay(Box::new(GrainDelayFx::new(sr))),
            FxKind::ModSpace => Self::ModSpace(Box::new(ModSpaceFx::new(sr))),
            FxKind::Resonator => Self::Resonator(Box::new(ResonatorFx::new(sr))),
            FxKind::MorphFilter => Self::MorphFilter(Box::new(MorphFilterFx::new(sr))),
            FxKind::Vocoder => Self::Vocoder(Box::new(VocoderFx::new(sr))),
            FxKind::Dynamics => Self::Dynamics(Box::new(DynamicsFx::new(sr))),
            FxKind::PitchFreq => Self::PitchFreq(Box::new(PitchFreqFx::new(sr))),
        }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        match self {
            FxInstance::Databend(fx) => fx.set_sample_rate(sr),
            FxInstance::Furnace(fx) => fx.set_sample_rate(sr),
            FxInstance::Shaper(fx) => fx.set_sample_rate(sr),
            FxInstance::Reverb(fx) => fx.set_sample_rate(sr),
            FxInstance::Delay(fx) => fx.set_sample_rate(sr),
            FxInstance::GrainDelay(fx) => fx.set_sample_rate(sr),
            FxInstance::ModSpace(fx) => fx.set_sample_rate(sr),
            FxInstance::Resonator(fx) => fx.set_sample_rate(sr),
            FxInstance::MorphFilter(fx) => fx.set_sample_rate(sr),
            FxInstance::Vocoder(fx) => fx.set_sample_rate(sr),
            FxInstance::Dynamics(fx) => fx.set_sample_rate(sr),
            FxInstance::PitchFreq(fx) => fx.set_sample_rate(sr),
        }
    }

    pub fn reset(&mut self) {
        match self {
            FxInstance::Databend(fx) => fx.reset(),
            FxInstance::Furnace(fx) => fx.reset(),
            FxInstance::Shaper(fx) => fx.reset(),
            FxInstance::Reverb(fx) => fx.reset(),
            FxInstance::Delay(fx) => fx.reset(),
            FxInstance::GrainDelay(fx) => fx.reset(),
            FxInstance::ModSpace(fx) => fx.reset(),
            FxInstance::Resonator(fx) => fx.reset(),
            FxInstance::MorphFilter(fx) => fx.reset(),
            FxInstance::Vocoder(fx) => fx.reset(),
            FxInstance::Dynamics(fx) => fx.reset(),
            FxInstance::PitchFreq(fx) => fx.reset(),
        }
    }
}

pub enum RackCommand {
    Add {
        config: FxSlotConfig,
        dsp: FxInstance,
    },
    Remove {
        id: u64,
    },
    Move {
        from: usize,
        to: usize,
    },
    Update {
        id: u64,
        enabled: bool,
        mix: f32,
        params: FxSlotParams,
        eq: Eq5Params,
    },
    ReplaceAll {
        slots: Vec<(FxSlotConfig, FxInstance)>,
    },
}

/// Default initial rack: starts completely empty (0 FX cards) so users build their chain with `+`.
pub fn default_initial_slots() -> Vec<FxSlotConfig> {
    Vec::new()
}

/// Shared UI <-> Audio bridge. All DSP allocations happen on UI/init threads;
/// removed DSP instances are pushed to `garbage` and dropped on the UI thread
/// so the real-time audio thread never allocates, frees, or blocks.
pub struct RackBridge {
    cmd_queue: Mutex<VecDeque<RackCommand>>,
    garbage: Mutex<Vec<FxInstance>>,
    ui_slots: Mutex<Vec<FxSlotConfig>>,
    next_id: AtomicU64,
    sample_rate: AtomicF32,
}

impl RackBridge {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            cmd_queue: Mutex::new(VecDeque::with_capacity(16)),
            garbage: Mutex::new(Vec::with_capacity(8)),
            ui_slots: Mutex::new(default_initial_slots()),
            next_id: AtomicU64::new(2),
            sample_rate: AtomicF32::new(sample_rate.max(8000.0)),
        }
    }

    pub fn set_sample_rate(&self, sr: f32) {
        self.sample_rate.store(sr.max(8000.0), Ordering::Relaxed);
    }

    pub fn sample_rate(&self) -> f32 {
        self.sample_rate.load(Ordering::Relaxed).max(8000.0)
    }

    /// Reclaim removed DSP instances on the UI thread.
    pub fn drain_garbage(&self) {
        if let Ok(mut g) = self.garbage.try_lock() {
            g.clear();
        }
    }

    pub fn snapshot_ui_slots(&self) -> Vec<FxSlotConfig> {
        self.ui_slots.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn serialize_json(&self) -> String {
        let slots = self.snapshot_ui_slots();
        serde_json::to_string(&slots).unwrap_or_default()
    }

    pub fn add_slot(&self, kind: FxKind, enabled: bool) -> FxSlotConfig {
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let config = FxSlotConfig {
            id,
            kind,
            enabled,
            mix: kind.default_mix(),
            params: FxSlotParams::default_for(kind),
            eq: Eq5Params::default(),
        };
        let dsp = FxInstance::new(kind, self.sample_rate());
        if let Ok(mut slots) = self.ui_slots.lock() {
            slots.push(config.clone());
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Add {
                config: config.clone(),
                dsp,
            });
        }
        config
    }

    pub fn remove_slot(&self, id: u64) {
        if let Ok(mut slots) = self.ui_slots.lock() {
            slots.retain(|s| s.id != id);
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Remove { id });
        }
    }

    pub fn move_slot(&self, from: usize, to: usize) {
        if from == to {
            return;
        }
        if let Ok(mut slots) = self.ui_slots.lock() {
            if from < slots.len() && to < slots.len() {
                let item = slots.remove(from);
                slots.insert(to, item);
            }
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Move { from, to });
        }
    }

    pub fn update_slot(&self, slot: &FxSlotConfig) {
        if let Ok(mut slots) = self.ui_slots.lock() {
            if let Some(target) = slots.iter_mut().find(|s| s.id == slot.id) {
                *target = slot.clone();
            }
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::Update {
                id: slot.id,
                enabled: slot.enabled,
                mix: slot.mix,
                params: slot.params.clone(),
                eq: slot.eq,
            });
        }
    }

    pub fn replace_all(&self, configs: Vec<FxSlotConfig>) {
        let sr = self.sample_rate();
        let mut max_id = 0u64;
        let mut pairs = Vec::with_capacity(configs.len());
        let mut normalized = Vec::with_capacity(configs.len());
        for mut cfg in configs {
            if cfg.id == 0 {
                cfg.id = self.next_id.fetch_add(1, Ordering::Relaxed);
            }
            max_id = max_id.max(cfg.id);
            let dsp = FxInstance::new(cfg.kind, sr);
            normalized.push(cfg.clone());
            pairs.push((cfg, dsp));
        }
        let cur_next = self.next_id.load(Ordering::Relaxed);
        if max_id >= cur_next {
            self.next_id.store(max_id + 1, Ordering::Relaxed);
        }
        if let Ok(mut slots) = self.ui_slots.lock() {
            *slots = normalized;
        }
        if let Ok(mut q) = self.cmd_queue.lock() {
            q.push_back(RackCommand::ReplaceAll { slots: pairs });
        }
    }

    pub fn load_from_json(&self, json: &str) -> bool {
        if json.trim().is_empty() {
            return false;
        }
        if let Ok(parsed) = serde_json::from_str::<Vec<FxSlotConfig>>(json) {
            self.replace_all(parsed);
            return true;
        }
        false
    }

    pub fn new_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }

    #[inline]
    fn drain_into(&self, engine: &mut RackEngine) {
        if let Ok(mut q) = self.cmd_queue.try_lock() {
            while let Some(cmd) = q.pop_front() {
                match cmd {
                    RackCommand::Add { config, dsp } => {
                        let eq = Eq5Fx::new(self.sample_rate());
                        engine.slots.push(ActiveSlot { config, dsp, eq });
                    }
                    RackCommand::Remove { id } => {
                        if let Some(idx) = engine.slots.iter().position(|s| s.config.id == id) {
                            let removed = engine.slots.remove(idx);
                            if let Ok(mut g) = self.garbage.try_lock() {
                                g.push(removed.dsp);
                            }
                        }
                    }
                    RackCommand::Move { from, to } => {
                        if from < engine.slots.len() && to < engine.slots.len() && from != to {
                            let item = engine.slots.remove(from);
                            engine.slots.insert(to, item);
                        }
                    }
                    RackCommand::Update {
                        id,
                        enabled,
                        mix,
                        params,
                        eq,
                    } => {
                        if let Some(slot) = engine.slots.iter_mut().find(|s| s.config.id == id) {
                            slot.config.enabled = enabled;
                            slot.config.mix = mix.clamp(0.0, 1.0);
                            slot.config.params = params;
                            slot.config.eq = eq;
                        }
                    }
                    RackCommand::ReplaceAll { slots } => {
                        let old = std::mem::take(&mut engine.slots);
                        if let Ok(mut g) = self.garbage.try_lock() {
                            for s in old {
                                g.push(s.dsp);
                            }
                        }
                        let sr = self.sample_rate();
                        engine.slots = slots
                            .into_iter()
                            .map(|(config, dsp)| ActiveSlot {
                                config,
                                dsp,
                                eq: Eq5Fx::new(sr),
                            })
                            .collect();
                    }
                }
            }
        }
    }
}

struct ActiveSlot {
    config: FxSlotConfig,
    dsp: FxInstance,
    eq: Eq5Fx,
}

/// Real-time serial modular FX engine supporting unlimited user-ordered cards.
pub struct RackEngine {
    slots: Vec<ActiveSlot>,
}

impl RackEngine {
    pub fn new(sample_rate: f32) -> Self {
        let slots = default_initial_slots()
            .into_iter()
            .map(|config| {
                let dsp = FxInstance::new(config.kind, sample_rate);
                let eq = Eq5Fx::new(sample_rate);
                ActiveSlot { config, dsp, eq }
            })
            .collect();
        Self { slots }
    }

    pub fn set_sample_rate(&mut self, sr: f32) {
        for slot in &mut self.slots {
            slot.dsp.set_sample_rate(sr);
            slot.eq.set_sample_rate(sr);
        }
    }

    pub fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.dsp.reset();
            slot.eq.reset();
        }
    }

    #[inline]
    pub fn sync_commands(&mut self, bridge: &RackBridge) {
        bridge.drain_into(self);
    }

    #[inline]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    #[inline]
    #[allow(clippy::too_many_arguments)]
    pub fn process_sample(
        &mut self,
        mut l: f32,
        mut r: f32,
        sc_l: f32,
        sc_r: f32,
        bpm: f64,
        pos_samples: Option<i64>,
        midi: &MidiState,
        telemetry: &UiTelemetry,
    ) -> (f32, f32) {
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            let mix = slot.config.mix.clamp(0.0, 1.0);
            if !slot.config.enabled || mix <= 0.002 {
                continue;
            }
            let (wl, wr) = match (&mut slot.dsp, &slot.config.params) {
                (FxInstance::Databend(fx), FxSlotParams::Databend(p)) => {
                    fx.process_sample(l, r, p, bpm, pos_samples, telemetry)
                }
                (FxInstance::Furnace(fx), FxSlotParams::Furnace(p)) => {
                    fx.process_sample(l, r, p, telemetry)
                }
                (FxInstance::Shaper(fx), FxSlotParams::Shaper(p)) => {
                    fx.process_sample(l, r, p, bpm, pos_samples, idx, telemetry)
                }
                (FxInstance::Reverb(fx), FxSlotParams::Reverb(p)) => fx.process_sample(l, r, p),
                (FxInstance::Delay(fx), FxSlotParams::Delay(p)) => {
                    fx.process_sample(l, r, p, bpm, idx, telemetry)
                }
                (FxInstance::GrainDelay(fx), FxSlotParams::GrainDelay(p)) => {
                    fx.process_sample(l, r, p, bpm, idx, telemetry)
                }
                (FxInstance::ModSpace(fx), FxSlotParams::ModSpace(p)) => {
                    fx.process_sample(l, r, p, idx, telemetry)
                }
                (FxInstance::Resonator(fx), FxSlotParams::Resonator(p)) => {
                    fx.process_sample(l, r, p, midi)
                }
                (FxInstance::MorphFilter(fx), FxSlotParams::MorphFilter(p)) => {
                    fx.process_sample(l, r, p, bpm, idx, telemetry)
                }
                (FxInstance::Vocoder(fx), FxSlotParams::Vocoder(p)) => {
                    fx.process_sample(l, r, sc_l, sc_r, p, midi, telemetry)
                }
                (FxInstance::Dynamics(fx), FxSlotParams::Dynamics(p)) => {
                    fx.process_sample(l, r, p, telemetry)
                }
                (FxInstance::PitchFreq(fx), FxSlotParams::PitchFreq(p)) => {
                    fx.process_sample(l, r, p, midi)
                }
                _ => (l, r),
            };
            let (wl, wr) = slot.eq.process_sample(wl, wr, &slot.config.eq);
            let dl = wl - l;
            let dr = wr - r;
            let act = (dl.abs().max(dr.abs()) * 2.5).clamp(0.0, 1.0);
            telemetry.store_slot_level(idx, act);

            l = l * (1.0 - mix) + wl * mix;
            r = r * (1.0 - mix) + wr * mix;
        }
        (l, r)
    }
}
