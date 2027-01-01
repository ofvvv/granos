//! Bounded Undo / Redo snapshot history for `granos` (max 64 checkpoints).

use crate::ui::user_store::FullPluginSnapshot;

pub const MAX_UNDO_STEPS: usize = 64;

#[derive(Clone)]
struct HistoryEntry {
    preset_name: String,
    snapshot: FullPluginSnapshot,
    fingerprint: String,
}

#[derive(Default)]
pub struct UndoHistory {
    entries: Vec<HistoryEntry>,
    cursor: usize,
    initialized: bool,
    suppress_record_frames: u8,
}

impl UndoHistory {
    pub fn new() -> Self {
        Self::default()
    }

    #[inline]
    pub fn can_undo(&self) -> bool {
        self.initialized && self.cursor > 0
    }

    #[inline]
    pub fn can_redo(&self) -> bool {
        self.initialized && self.cursor + 1 < self.entries.len()
    }

    /// Push a new snapshot checkpoint only if it differs from the current entry.
    /// Safely preserves the Redo stack if the DAW/host intercepted Ctrl+Z and reverted
    /// state back to an adjacent entry.
    pub fn record_if_changed(&mut self, preset_name: &str, snap: FullPluginSnapshot) {
        if self.suppress_record_frames > 0 {
            self.suppress_record_frames -= 1;
            return;
        }
        let Ok(fp) = serde_json::to_string(&snap) else {
            return;
        };
        if !self.initialized {
            self.entries.push(HistoryEntry {
                preset_name: preset_name.to_string(),
                snapshot: snap,
                fingerprint: fp,
            });
            self.cursor = 0;
            self.initialized = true;
            return;
        }
        if let Some(cur) = self.entries.get(self.cursor) {
            if cur.fingerprint == fp && cur.preset_name == preset_name {
                return;
            }
        }
        // Detect host-initiated Undo / Redo matching an adjacent checkpoint without wiping Redo!
        if self.cursor > 0 {
            if let Some(prev) = self.entries.get(self.cursor - 1) {
                if prev.fingerprint == fp {
                    self.cursor -= 1;
                    return;
                }
            }
        }
        if self.cursor + 1 < self.entries.len() {
            if let Some(next) = self.entries.get(self.cursor + 1) {
                if next.fingerprint == fp {
                    self.cursor += 1;
                    return;
                }
            }
        }
        self.entries.truncate(self.cursor + 1);
        self.entries.push(HistoryEntry {
            preset_name: preset_name.to_string(),
            snapshot: snap,
            fingerprint: fp,
        });
        if self.entries.len() > MAX_UNDO_STEPS {
            self.entries.remove(0);
        }
        self.cursor = self.entries.len() - 1;
    }

    /// Sync the current cursor entry to the exact post-apply snapshot (avoiding float
    /// roundtrip drift from accidentally recording a new branch and truncating Redo).
    pub fn sync_current_entry(&mut self, preset_name: &str, snap: FullPluginSnapshot) {
        if let Ok(fp) = serde_json::to_string(&snap) {
            if let Some(cur) = self.entries.get_mut(self.cursor) {
                cur.preset_name = preset_name.to_string();
                cur.snapshot = snap;
                cur.fingerprint = fp;
            }
        }
        self.suppress_record_frames = 4;
    }

    /// Force-sync current baseline after an undo/redo or preset apply so it isn't double-pushed.
    pub fn reset_baseline(&mut self, preset_name: &str, snap: FullPluginSnapshot) {
        self.entries.clear();
        self.initialized = false;
        self.suppress_record_frames = 0;
        self.record_if_changed(preset_name, snap);
    }

    pub fn undo(&mut self) -> Option<(String, FullPluginSnapshot)> {
        if !self.can_undo() {
            return None;
        }
        self.cursor -= 1;
        let e = self.entries.get(self.cursor)?;
        Some((e.preset_name.clone(), e.snapshot.clone()))
    }

    pub fn redo(&mut self) -> Option<(String, FullPluginSnapshot)> {
        if !self.can_redo() {
            return None;
        }
        self.cursor += 1;
        let e = self.entries.get(self.cursor)?;
        Some((e.preset_name.clone(), e.snapshot.clone()))
    }
}
