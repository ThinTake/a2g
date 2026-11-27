//! Reactive State synchronization engine utilizing RFC 6902 JSON Patch (§6, §13).

use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::RwLock;

use a2g_protocol::manifest::StateMountSchema;
use a2g_protocol::methods::{StateDeltaOrigin, StateDeltaParams, StateSnapshotResult};
use a2g_protocol::state::Rfc6902PatchOperation;

use crate::error::A2gSdkError;

/// Recorded state slice.
#[derive(Clone)]
pub struct ManagedState {
    pub uri: String,
    pub name: String,
    pub description: Option<String>,
    pub schema: Option<serde_json::Value>,
    pub revision: u64,
    pub last_snapshot: serde_json::Value,
}

#[derive(Clone, Default)]
pub struct StateSync {
    states: Arc<RwLock<HashMap<String, ManagedState>>>,
}

impl StateSync {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a state mount with an initial snapshot (§6.1).
    pub async fn register_state(
        &self,
        uri: impl Into<String>,
        name: impl Into<String>,
        initial_snapshot: serde_json::Value,
        description: Option<String>,
        schema: Option<serde_json::Value>,
    ) -> Result<StateMountSchema, A2gSdkError> {
        let uri = uri.into();
        let name = name.into();
        let revision = 1;

        let mount = StateMountSchema {
            name: name.clone(),
            uri: uri.clone(),
            description: description.clone().unwrap_or_else(|| name.clone()),
            schema: schema
                .clone()
                .unwrap_or_else(|| serde_json::json!({ "type": "object" })),
            revision,
            initial_snapshot: initial_snapshot.clone(),
        };

        let mut map = self.states.write().await;
        map.insert(
            uri.clone(),
            ManagedState {
                uri,
                name,
                description,
                schema,
                revision,
                last_snapshot: initial_snapshot,
            },
        );

        Ok(mount)
    }

    /// Updates state and returns `Some(StateDeltaParams)` if a non-empty RFC 6902 patch was computed (§6.2).
    pub async fn set_state(
        &self,
        uri: &str,
        next_snapshot: serde_json::Value,
        origin: StateDeltaOrigin,
    ) -> Result<Option<StateDeltaParams>, A2gSdkError> {
        let mut map = self.states.write().await;
        let entry = map
            .get_mut(uri)
            .ok_or_else(|| A2gSdkError::ElementNotMounted(format!("State not found: {uri}")))?;

        let patch = json_patch::diff(&entry.last_snapshot, &next_snapshot);
        if patch.is_empty() {
            return Ok(None);
        }

        let base_revision = entry.revision;
        let target_revision = base_revision + 1;
        entry.revision = target_revision;
        entry.last_snapshot = next_snapshot;

        // Convert json_patch operations to a2g_protocol::state::Rfc6902PatchOperation
        let raw_patch: Vec<Rfc6902PatchOperation> =
            serde_json::from_value(serde_json::to_value(&patch)?)?;

        Ok(Some(StateDeltaParams {
            uri: uri.to_string(),
            base_revision,
            revision: target_revision,
            origin: Some(origin),
            patch: raw_patch,
        }))
    }

    /// Retrieves current state snapshot for `a2g.state.snapshot` resync RPC (§6.3).
    pub async fn snapshot_of(&self, uri: &str) -> Option<StateSnapshotResult> {
        let map = self.states.read().await;
        map.get(uri).map(|e| StateSnapshotResult {
            uri: uri.to_string(),
            revision: e.revision,
            snapshot: e.last_snapshot.clone(),
        })
    }

    /// Lists all mounted states.
    pub async fn list_states(&self) -> Vec<StateMountSchema> {
        let map = self.states.read().await;
        map.values()
            .map(|e| StateMountSchema {
                name: e.name.clone(),
                uri: e.uri.clone(),
                description: e.description.clone().unwrap_or_else(|| e.name.clone()),
                schema: e
                    .schema
                    .clone()
                    .unwrap_or_else(|| serde_json::json!({ "type": "object" })),
                revision: e.revision,
                initial_snapshot: e.last_snapshot.clone(),
            })
            .collect()
    }
}

/// Ergonomic typed state container that automatically coordinates with `StateSync`.
pub struct A2gState<T> {
    uri: String,
    sync: StateSync,
    value: Arc<RwLock<T>>,
    notifier: Option<tokio::sync::mpsc::UnboundedSender<StateDeltaParams>>,
}

impl<T: serde::Serialize + serde::de::DeserializeOwned + Clone + Send + Sync + 'static>
    A2gState<T>
{
    pub fn new(
        uri: impl Into<String>,
        sync: StateSync,
        initial: T,
        notifier: Option<tokio::sync::mpsc::UnboundedSender<StateDeltaParams>>,
    ) -> Self {
        Self {
            uri: uri.into(),
            sync,
            value: Arc::new(RwLock::new(initial)),
            notifier,
        }
    }

    pub async fn get(&self) -> T {
        self.value.read().await.clone()
    }

    pub async fn update<F>(&self, mutate: F, origin: StateDeltaOrigin) -> Result<(), A2gSdkError>
    where
        F: FnOnce(&mut T),
    {
        let mut val = self.value.write().await;
        mutate(&mut val);
        let next_json = serde_json::to_value(&*val)?;

        if let Some(delta) = self.sync.set_state(&self.uri, next_json, origin).await? {
            if let Some(ref tx) = self.notifier {
                let _ = tx.send(delta);
            }
        }
        Ok(())
    }
}
