use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

use crate::manifest::{
    AppInstanceManifest, EventTopicSchema, ExecutionContext, GuiToolSchema, StateMountSchema,
};
use crate::state::Rfc6902PatchOperation;

/// Back-compat normalization for pre-0.2 payloads that used legacy keys
/// (`instance` → `targetInstance`, `preset` → `layout`,
/// `snapshot` → `snapshotId`). Called before `serde_json::from_value` so the
/// wire structs stay clean (ts-rs has no `alias` support and warns on it).
pub fn normalize_compat_keys(value: &mut serde_json::Value) {
    let Some(obj) = value.as_object_mut() else {
        return;
    };
    if !obj.contains_key("targetInstance") {
        if let Some(v) = obj.get("instance").cloned() {
            obj.insert("targetInstance".into(), v);
        }
    }
    if !obj.contains_key("layout") {
        if let Some(v) = obj.get("preset").cloned() {
            obj.insert("layout".into(), v);
        }
    }
    if !obj.contains_key("snapshotId") {
        if let Some(v) = obj.get("snapshot").cloned() {
            obj.insert("snapshotId".into(), v);
        }
    }
    if let Some(slots) = obj.get_mut("slots").and_then(|s| s.as_array_mut()) {
        for s in slots.iter_mut() {
            if let Some(so) = s.as_object_mut() {
                if !so.contains_key("targetInstance") {
                    if let Some(v) = so.get("instance").cloned() {
                        so.insert("targetInstance".into(), v);
                    }
                }
            }
        }
    }
}

// ---------- a2g.session.register (§5.1) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct SessionRegisterParams {
    pub manifest: AppInstanceManifest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct SessionRegisterResult {
    pub registered: bool,
    #[serde(rename = "canonicalInstanceUri")]
    pub canonical_instance_uri: String,
    #[serde(rename = "trustTier")]
    pub trust_tier: String,
    #[serde(rename = "verifiedPid")]
    pub verified_pid: u32,
    #[serde(rename = "brokerVersion")]
    pub broker_version: String,
}

// ---------- a2g.capabilities.patch (§5.2) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct CapabilitiesPatchParams {
    #[serde(rename = "instanceUri")]
    pub instance_uri: String,
    #[serde(default, rename = "toolsAdded")]
    pub tools_added: Vec<GuiToolSchema>,
    #[serde(default, rename = "toolsRemoved")]
    pub tools_removed: Vec<String>,
    #[serde(default, rename = "statesAdded")]
    pub states_added: Vec<StateMountSchema>,
    #[serde(default, rename = "statesRemoved")]
    pub states_removed: Vec<String>,
    #[serde(default, rename = "eventsAdded")]
    pub events_added: Vec<EventTopicSchema>,
    #[serde(default, rename = "eventsRemoved")]
    pub events_removed: Vec<String>,
}

// ---------- a2g.tool.invoke (§5.3) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ToolInvokeParams {
    pub target: String,
    #[ts(type = "unknown")]
    pub arguments: serde_json::Value,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "expectedStateRevisions"
    )]
    pub expected_state_revisions: Option<HashMap<String, u64>>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "executionContext"
    )]
    pub execution_context: Option<ExecutionContext>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ToolInvokeStatus {
    Completed,
    Accepted,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ToolInvokeResult {
    pub status: ToolInvokeStatus,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "resolvedInstance"
    )]
    pub resolved_instance: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "actionId")]
    pub action_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "jobId")]
    pub job_id: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "completionTopic"
    )]
    pub completion_topic: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "undoAvailable"
    )]
    pub undo_available: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "durationMs"
    )]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown")]
    pub data: Option<serde_json::Value>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "stateDelta"
    )]
    pub state_delta: Option<Vec<Rfc6902PatchOperation>>,
}

// ---------- a2g.tool.undo (§5.4) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ToolUndoParams {
    #[serde(rename = "targetInstance")]
    pub target_instance: String,
    #[serde(rename = "actionId")]
    pub action_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ToolUndoResult {
    pub reverted: bool,
    #[serde(rename = "actionId")]
    pub action_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "stateDelta"
    )]
    pub state_delta: Option<Vec<Rfc6902PatchOperation>>,
}

// ---------- a2g.tool.progress / cancel (§5.5) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ToolProgressParams {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "jobId")]
    pub job_id: Option<String>,
    pub progress: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ToolCancelParams {
    #[serde(rename = "requestId")]
    pub request_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "jobId")]
    pub job_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

// ---------- a2g.state.* (§6) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct StateReadParams {
    pub uri: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct StateReadResult {
    pub uri: String,
    pub revision: u64,
    #[ts(type = "unknown")]
    pub snapshot: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct StateDeltaParams {
    pub uri: String,
    #[serde(rename = "baseRevision")]
    pub base_revision: u64,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<StateDeltaOrigin>,
    pub patch: Vec<Rfc6902PatchOperation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum StateDeltaOrigin {
    Human,
    Agent,
    System,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct StateSnapshotParams {
    pub uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct StateSnapshotResult {
    pub uri: String,
    pub revision: u64,
    #[ts(type = "unknown")]
    pub snapshot: serde_json::Value,
}

// ---------- a2g.events.* (§7) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct EventsSubscribeParams {
    pub patterns: Vec<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "debounceMs"
    )]
    pub debounce_ms: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "deliveryMode"
    )]
    pub delivery_mode: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct EventsSubscribeResult {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct EventsEmitParams {
    pub topic: String,
    pub timestamp: i64,
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct BusEvent {
    pub topic: String,
    pub timestamp: i64,
    #[ts(type = "unknown")]
    pub payload: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct EventsDispatchParams {
    #[serde(rename = "subscriptionId")]
    pub subscription_id: String,
    pub events: Vec<BusEvent>,
}

// ---------- a2g.session.ping (§3.4) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct SessionPingResult {
    pub ok: bool,
}

// ---------- a2g.apps.list / a2g.apps.inspect (controller discovery, Phase 2) ----------

/// One row of `a2g.apps.list`: projected from the live `ConnectedApp` registry.
/// `state` mirrors the app lifecycle label (`connected` while registered);
/// `windowBounds` carries the manifest geometry bounds when known.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct AppSummary {
    #[serde(rename = "instanceUri")]
    pub instance_uri: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "appId")]
    pub app_id: Option<String>,
    #[serde(default, rename = "trustTier")]
    pub trust_tier: String,
    pub pid: u32,
    #[serde(default, rename = "windowTitle")]
    pub window_title: String,
    pub focused: bool,
    #[serde(default, rename = "toolCount")]
    pub tool_count: usize,
    #[serde(default, rename = "stateCount")]
    pub state_count: usize,
    #[serde(default, rename = "eventCount")]
    pub event_count: usize,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "windowBounds"
    )]
    #[ts(type = "unknown")]
    pub window_bounds: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct AppsListResult {
    pub apps: Vec<AppSummary>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct AppsInspectParams {
    #[serde(rename = "instanceUri")]
    pub instance_uri: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct AppsInspectResult {
    #[serde(rename = "instanceUri")]
    pub instance_uri: String,
    pub tools: Vec<GuiToolSchema>,
    pub states: Vec<StateMountSchema>,
    pub events: Vec<EventTopicSchema>,
}

// ---------- a2g.window.* / a2g.workspace.* (Phase 5 live) ----------

/// Semantic snap request (§10.3). Accepts both `targetInstance` (preferred)
/// and legacy `instance`; old `{instance, zone}` payloads still parse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WindowSnapParams {
    #[serde(rename = "targetInstance")]
    pub target_instance: String,
    pub zone: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "displayId")]
    pub display_id: Option<String>,
    #[serde(default = "default_gap", rename = "gapPx")]
    pub gap_px: f64,
    #[serde(default = "default_true")]
    pub focus: bool,
    #[serde(default = "default_true")]
    pub animate: bool,
}

fn default_gap() -> f64 {
    8.0
}

fn default_true() -> bool {
    true
}

/// Explicit geometry / lifecycle request (§10.3).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WindowConfigureParams {
    #[serde(rename = "targetInstance")]
    pub target_instance: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bounds: Option<crate::window::LogicalRect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<crate::window::WindowLifecycleState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<bool>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "alwaysOnTop"
    )]
    pub always_on_top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "displayId")]
    pub display_id: Option<String>,
    #[serde(default = "default_true")]
    pub animate: bool,
}

/// One tiling slot (§10.4).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct TileSlot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(rename = "targetInstance")]
    pub target_instance: String,
    #[serde(default)]
    pub focus: bool,
}

/// Tile request (§10.4). Accepts both `layout` (preferred) and legacy
/// `preset`; legacy `{preset, instances[]}` maps each instance to a slot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WorkspaceTileParams {
    #[serde(default)]
    pub layout: String,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "displayId")]
    pub display_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratios: Option<Vec<f64>>,
    #[serde(default = "default_gap", rename = "gapPx")]
    pub gap_px: f64,
    #[serde(default, rename = "minimizeOthers")]
    pub minimize_others: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "saveSnapshotAs"
    )]
    pub save_snapshot_as: Option<String>,
    #[serde(default)]
    pub slots: Vec<TileSlot>,
    /// Legacy shape: `{preset, instances[]}`. Kept for back-compat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub instances: Option<Vec<String>>,
}

impl WorkspaceTileParams {
    /// Normalized slots: explicit `slots` win; legacy `instances` map to
    /// `slot-i` roles in order.
    pub fn normalized_slots(&self) -> Vec<TileSlot> {
        if !self.slots.is_empty() {
            return self.slots.clone();
        }
        self.instances
            .clone()
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .map(|(i, target_instance)| TileSlot {
                role: Some(format!("slot-{i}")),
                target_instance,
                focus: false,
            })
            .collect()
    }

    /// Effective layout name (legacy callers pass `preset`).
    pub fn effective_layout(&self) -> &str {
        &self.layout
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WorkspaceRestoreParams {
    #[serde(rename = "snapshotId")]
    pub snapshot_id: String,
}

/// Deferred Phase-5 shape: never a fake success. Real tiling lands in Phase 5.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct DeferredResult {
    pub deferred: bool,
    pub phase: String,
    pub reason: String,
}

impl DeferredResult {
    pub fn phase5(reason: impl Into<String>) -> Self {
        Self {
            deferred: true,
            phase: "Phase 5".into(),
            reason: reason.into(),
        }
    }
}
