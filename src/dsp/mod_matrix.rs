//! Cycle-free universal modulation matrix supporting:
//! - 4 global DAW-automatable Macros (`M1`..`M4`)
//! - Live audio-input Envelope Follower (`ENV`)
//! - Arbitrary knob-to-knob modulation (`Param(source) -> Target`) with strict DAG cycle rejection
//!
//! Real-time audio threads read from a pre-allocated fixed array `[Option<ModRoute>; MAX_MOD_ROUTES]`
//! updated via non-blocking `try_lock()`, guaranteeing zero audio-thread allocations.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

pub const MAX_MOD_ROUTES: usize = 64;
pub const GLOBAL_MOD_COUNT: usize = 37;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[repr(u8)]
pub enum GlobalModParam {
    EngineMorph = 0,
    GrainMix = 1,
    PostMix = 2,
    SoftClip = 3,
    OutputDb = 4,

    CloudGrains = 5,
    CloudSize = 6,
    CloudPosition = 7,
    CloudSpray = 8,
    CloudPitch = 9,
    CloudPitchSpray = 10,
    CloudReverse = 11,
    CloudSpread = 12,
    CloudFeedback = 13,
    CloudTone = 14,

    QuanticPlayhead = 15,
    QuanticSpeed = 16,
    QuanticSize = 17,
    QuanticDensity = 18,
    QuanticJitter = 19,
    QuanticPitch = 20,
    QuanticPitchJitter = 21,
    QuanticReverse = 22,
    QuanticSpread = 23,
    QuanticTone = 24,

    StretchFactor = 25,
    StretchPosition = 26,
    StretchBlur = 27,
    StretchShift = 28,
    StretchShimmer = 29,
    StretchGate = 30,
    StretchTilt = 31,
    StretchWidth = 32,
    EngineMorphB = 33,
    CloudGain = 34,
    QuanticGain = 35,
    StretchGain = 36,
}

impl GlobalModParam {
    #[inline]
    pub fn index(self) -> usize {
        self as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::EngineMorph => "Morph",
            Self::EngineMorphB => "Morph B",
            Self::CloudGain => "C.Vol",
            Self::QuanticGain => "Q.Vol",
            Self::StretchGain => "S.Vol",
            Self::GrainMix => "Grain Mix",
            Self::PostMix => "FX Mix",
            Self::SoftClip => "Soft Clip",
            Self::OutputDb => "Output",
            Self::CloudGrains => "Grains",
            Self::CloudSize => "Size",
            Self::CloudPosition => "Position",
            Self::CloudSpray => "Spray",
            Self::CloudPitch => "Pitch",
            Self::CloudPitchSpray => "P.Spray",
            Self::CloudReverse => "Reverse",
            Self::CloudSpread => "Spread",
            Self::CloudFeedback => "Fdbk",
            Self::CloudTone => "Tone",
            Self::QuanticPlayhead => "Playhead",
            Self::QuanticSpeed => "Speed",
            Self::QuanticSize => "Q.Size",
            Self::QuanticDensity => "Density",
            Self::QuanticJitter => "Jitter",
            Self::QuanticPitch => "Q.Pitch",
            Self::QuanticPitchJitter => "P.Jitter",
            Self::QuanticReverse => "Q.Rev",
            Self::QuanticSpread => "Q.Spread",
            Self::QuanticTone => "Q.Tone",
            Self::StretchFactor => "Stretch",
            Self::StretchPosition => "S.Pos",
            Self::StretchBlur => "Blur",
            Self::StretchShift => "S.Pitch",
            Self::StretchShimmer => "Sub/Shim",
            Self::StretchGate => "Gate",
            Self::StretchTilt => "Tilt",
            Self::StretchWidth => "Width",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ModTarget {
    Global(GlobalModParam),
    FxMix { slot_id: u64 },
    FxParam { slot_id: u64, param_idx: u8 },
}

impl ModTarget {
    pub fn slot_id(self) -> Option<u64> {
        match self {
            ModTarget::Global(_) => None,
            ModTarget::FxMix { slot_id } | ModTarget::FxParam { slot_id, .. } => Some(slot_id),
        }
    }

    pub fn short_label(self) -> String {
        match self {
            ModTarget::Global(g) => g.label().to_string(),
            ModTarget::FxMix { .. } => "FX Mix".to_string(),
            ModTarget::FxParam { param_idx, .. } => format!("P{}", param_idx + 1),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
pub enum ModSource {
    Macro(u8),
    EnvFollow,
    Param(ModTarget),
}

impl ModSource {
    pub fn short_tag(self) -> String {
        match self {
            ModSource::Macro(i) => format!("M{}", (i.min(3)) + 1),
            ModSource::EnvFollow => "ENV".to_string(),
            ModSource::Param(_) => "->".to_string(),
        }
    }

    pub fn display_name(self) -> String {
        match self {
            ModSource::Macro(i) => format!("Macro {}", (i.min(3)) + 1),
            ModSource::EnvFollow => "ENV Follow".to_string(),
            ModSource::Param(t) => format!("Knob: {}", t.short_label()),
        }
    }

    pub fn accent_rgb(self) -> [f32; 3] {
        match self {
            ModSource::Macro(0) => [74.0, 186.0, 248.0],  // Cyan
            ModSource::Macro(1) => [184.0, 118.0, 250.0], // Violet
            ModSource::Macro(2) => [248.0, 134.0, 82.0],  // Coral
            ModSource::Macro(_) => [82.0, 222.0, 168.0],  // Mint
            ModSource::EnvFollow => [244.0, 198.0, 76.0], // Amber
            ModSource::Param(_) => [164.0, 198.0, 246.0], // Sky-silver
        }
    }

    pub fn slot_id(self) -> Option<u64> {
        match self {
            ModSource::Param(t) => t.slot_id(),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub struct ModRoute {
    pub source: ModSource,
    pub target: ModTarget,
    /// Bipolar normalized modulation depth in `[-1.0, 1.0]`.
    pub depth: f32,
}

/// Checks if adding `source -> target` would form a cycle (including self-loop `A -> A`).
pub fn would_create_cycle(routes: &[ModRoute], source: ModSource, target: ModTarget) -> bool {
    let ModSource::Param(start_src) = source else {
        return false;
    };
    if start_src == target {
        return true;
    }
    // DFS forward from `target`: if we can reach `start_src`, adding `start_src -> target` closes a loop.
    let mut stack = [ModTarget::Global(GlobalModParam::EngineMorph); MAX_MOD_ROUTES];
    let mut sp = 0usize;
    stack[sp] = target;
    sp += 1;
    let mut visited = [ModTarget::Global(GlobalModParam::EngineMorph); MAX_MOD_ROUTES];
    let mut vp = 0usize;

    while sp > 0 {
        sp -= 1;
        let cur = stack[sp];
        if cur == start_src {
            return true;
        }
        if visited[..vp].contains(&cur) {
            continue;
        }
        if vp < MAX_MOD_ROUTES {
            visited[vp] = cur;
            vp += 1;
        }
        for r in routes {
            if r.source == ModSource::Param(cur) && sp < MAX_MOD_ROUTES {
                stack[sp] = r.target;
                sp += 1;
            }
        }
    }
    false
}

/// Thread-safe UI <-> Audio bridge for the modulation matrix.
pub struct ModMatrixBridge {
    routes: Mutex<Vec<ModRoute>>,
    revision: AtomicU64,
}

impl Default for ModMatrixBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl ModMatrixBridge {
    pub fn new() -> Self {
        Self {
            routes: Mutex::new(Vec::with_capacity(16)),
            revision: AtomicU64::new(1),
        }
    }

    pub fn snapshot_routes(&self) -> Vec<ModRoute> {
        self.routes.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Acquire)
    }

    /// Adds or updates a route. Returns `false` if rejected (cycle or capacity full).
    pub fn add_or_update_route(&self, source: ModSource, target: ModTarget, depth: f32) -> bool {
        let d = depth.clamp(-1.0, 1.0);
        if let Ok(mut list) = self.routes.lock() {
            if let Some(existing) = list
                .iter_mut()
                .find(|r| r.source == source && r.target == target)
            {
                existing.depth = d;
                self.revision.fetch_add(1, Ordering::Release);
                return true;
            }
            if would_create_cycle(&list, source, target) || list.len() >= MAX_MOD_ROUTES {
                return false;
            }
            list.push(ModRoute {
                source,
                target,
                depth: d,
            });
            self.revision.fetch_add(1, Ordering::Release);
            return true;
        }
        false
    }

    pub fn set_route_depth(&self, source: ModSource, target: ModTarget, depth: f32) {
        let d = depth.clamp(-1.0, 1.0);
        if let Ok(mut list) = self.routes.lock() {
            if let Some(existing) = list
                .iter_mut()
                .find(|r| r.source == source && r.target == target)
            {
                existing.depth = d;
                self.revision.fetch_add(1, Ordering::Release);
            }
        }
    }

    pub fn remove_route(&self, source: ModSource, target: ModTarget) {
        if let Ok(mut list) = self.routes.lock() {
            let before = list.len();
            list.retain(|r| !(r.source == source && r.target == target));
            if list.len() != before {
                self.revision.fetch_add(1, Ordering::Release);
            }
        }
    }

    pub fn clear_target(&self, target: ModTarget) {
        if let Ok(mut list) = self.routes.lock() {
            let before = list.len();
            list.retain(|r| r.target != target);
            if list.len() != before {
                self.revision.fetch_add(1, Ordering::Release);
            }
        }
    }

    pub fn prune_missing_slots(&self, valid_ids: &[u64]) {
        if let Ok(mut list) = self.routes.lock() {
            let before = list.len();
            list.retain(|r| {
                let tgt_ok = r.target.slot_id().map_or(true, |id| valid_ids.contains(&id));
                let src_ok = r.source.slot_id().map_or(true, |id| valid_ids.contains(&id));
                tgt_ok && src_ok
            });
            if list.len() != before {
                self.revision.fetch_add(1, Ordering::Release);
            }
        }
    }

    pub fn replace_all(&self, new_routes: Vec<ModRoute>) {
        if let Ok(mut list) = self.routes.lock() {
            list.clear();
            for r in new_routes.into_iter().take(MAX_MOD_ROUTES) {
                if !would_create_cycle(&list, r.source, r.target) {
                    list.push(ModRoute {
                        source: r.source,
                        target: r.target,
                        depth: r.depth.clamp(-1.0, 1.0),
                    });
                }
            }
            self.revision.fetch_add(1, Ordering::Release);
        }
    }

    pub fn serialize_json(&self) -> String {
        let list = self.snapshot_routes();
        serde_json::to_string(&list).unwrap_or_default()
    }

    pub fn load_from_json(&self, json: &str) -> bool {
        if json.trim().is_empty() {
            return false;
        }
        if let Ok(parsed) = serde_json::from_str::<Vec<ModRoute>>(json) {
            self.replace_all(parsed);
            return true;
        }
        false
    }

    /// Real-time audio-thread sync: copies routes only when revision changed (zero alloc, non-blocking).
    #[inline]
    pub fn sync_into(
        &self,
        dst: &mut [Option<ModRoute>; MAX_MOD_ROUTES],
        dst_len: &mut usize,
        last_rev: &mut u64,
    ) {
        let rev = self.revision.load(Ordering::Acquire);
        if rev == *last_rev {
            return;
        }
        if let Ok(list) = self.routes.try_lock() {
            let n = list.len().min(MAX_MOD_ROUTES);
            for (i, r) in list.iter().take(n).enumerate() {
                dst[i] = Some(*r);
            }
            for item in &mut dst[n..] {
                *item = None;
            }
            *dst_len = n;
            *last_rev = rev;
        }
    }
}

#[inline]
pub fn read_source_value(
    src: ModSource,
    macros: &[f32; 4],
    env_val: f32,
    global_norms: &[f32; GLOBAL_MOD_COUNT],
    fx_norms: &[(u64, f32, [f32; 8])],
) -> f32 {
    match src {
        ModSource::Macro(i) => macros[(i as usize).min(3)].clamp(0.0, 1.0),
        ModSource::EnvFollow => env_val.clamp(0.0, 1.0),
        ModSource::Param(ModTarget::Global(g)) => global_norms[g.index()].clamp(0.0, 1.0),
        ModSource::Param(ModTarget::FxMix { slot_id }) => fx_norms
            .iter()
            .find(|&&(id, _, _)| id == slot_id)
            .map(|&(_, mix, _)| mix.clamp(0.0, 1.0))
            .unwrap_or(0.0),
        ModSource::Param(ModTarget::FxParam { slot_id, param_idx }) => fx_norms
            .iter()
            .find(|&&(id, _, _)| id == slot_id)
            .and_then(|&(_, _, ps)| ps.get(param_idx as usize).copied())
            .unwrap_or(0.0)
            .clamp(0.0, 1.0),
    }
}

/// Evaluate total bipolar normalized offset targeting a `ModTarget`.
#[inline]
pub fn eval_target_offset_slice(
    routes: &[ModRoute],
    target: ModTarget,
    macros: &[f32; 4],
    env_val: f32,
    global_norms: &[f32; GLOBAL_MOD_COUNT],
    fx_norms: &[(u64, f32, [f32; 8])],
) -> f32 {
    let mut sum = 0.0_f32;
    for r in routes {
        if r.target == target {
            sum += read_source_value(r.source, macros, env_val, global_norms, fx_norms) * r.depth;
        }
    }
    sum.clamp(-1.0, 1.0)
}

#[inline]
pub fn eval_target_offset_arr(
    routes: &[Option<ModRoute>; MAX_MOD_ROUTES],
    len: usize,
    target: ModTarget,
    macros: &[f32; 4],
    env_val: f32,
    global_norms: &[f32; GLOBAL_MOD_COUNT],
    fx_norms: &[(u64, f32, [f32; 8])],
) -> f32 {
    let mut sum = 0.0_f32;
    for r in routes.iter().take(len.min(MAX_MOD_ROUTES)).flatten() {
        if r.target == target {
            sum += read_source_value(r.source, macros, env_val, global_norms, fx_norms) * r.depth;
        }
    }
    sum.clamp(-1.0, 1.0)
}

#[inline]
pub fn eval_global_offset(
    routes: &[Option<ModRoute>; MAX_MOD_ROUTES],
    len: usize,
    target: GlobalModParam,
    macros: &[f32; 4],
    env_val: f32,
    global_norms: &[f32; GLOBAL_MOD_COUNT],
    fx_norms: &[(u64, f32, [f32; 8])],
) -> f32 {
    if len == 0 {
        return 0.0;
    }
    eval_target_offset_arr(
        routes,
        len,
        ModTarget::Global(target),
        macros,
        env_val,
        global_norms,
        fx_norms,
    )
}
