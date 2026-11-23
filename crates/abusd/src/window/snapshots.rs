//! Named workspace snapshot store (M5.5). Captures each participating
//! window's geometry BEFORE any move so `a2g.workspace.restore` can put the
//! user's layout back. In-memory `DashMap`, mirroring `undo_stacks`.

use a2g_protocol::window::WindowGeometryState;
use dashmap::DashMap;

/// In-memory snapshot id → window geometries.
#[derive(Debug, Default)]
pub struct SnapshotStore {
    inner: DashMap<String, Vec<WindowGeometryState>>,
}

impl SnapshotStore {
    pub fn new() -> Self {
        Self {
            inner: DashMap::new(),
        }
    }

    /// Save (overwrite) a snapshot. Always succeeds — callers capture before
    /// mutating so a mid-tile failure never leaves a half-written snapshot.
    pub fn save(&self, id: &str, states: Vec<WindowGeometryState>) {
        self.inner.insert(id.to_string(), states);
    }

    pub fn get(&self, id: &str) -> Option<Vec<WindowGeometryState>> {
        self.inner.get(id).map(|v| v.clone())
    }

    pub fn list(&self) -> Vec<String> {
        let mut ids: Vec<String> = self.inner.iter().map(|e| e.key().clone()).collect();
        ids.sort();
        ids
    }

    pub fn remove(&self, id: &str) -> bool {
        self.inner.remove(id).is_some()
    }

    pub fn len(&self) -> usize {
        self.inner.len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }
}
