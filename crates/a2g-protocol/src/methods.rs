use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use ts_rs::TS;

use crate::manifest::{
    AppInstanceManifest, EventTopicSchema, ExecutionContext, GuiToolSchema, StateMountSchema,
};
use crate::state::Rfc6902PatchOperation;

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

// ---------- a2g.window.* / a2g.workspace.* (Phase 5 deferred stubs) ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WindowSnapParams {
    pub instance: String,
    pub zone: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WorkspaceTileParams {
    pub preset: String,
    pub instances: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WorkspaceRestoreParams {
    pub snapshot: String,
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
