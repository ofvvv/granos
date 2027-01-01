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
    pub fn record_if_changed(&mut self, preset_name: &str, snap: FullPluginSnapshot) {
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

    /// Force-sync current baseline after an undo/redo or preset apply so it isn't double-pushed.
    pub fn reset_baseline(&mut self, preset_name: &str, snap: FullPluginSnapshot) {
        self.entries.clear();
        self.initialized = false;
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
