use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::window::WindowGeometryState;

/// Spec version string.
pub const PROTOCOL_VERSION: &str = "0.3.0";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum TrustTier {
    AttestedLocal,
    UnattestedWs,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CapabilityTier {
    Read,
    Mutate,
    Destructive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum VisualMode {
    Telegraph,
    Fast,
    Confirm,
    StepByStep,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum SurfacePolicy {
    EnsureVisible,
    FocusAndRaise,
    Background,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ExecutionMode {
    Sync,
    AsyncJob,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CursorHint {
    Default,
    Pointer,
    Text,
    Grab,
    Crosshair,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum CursorGestureType {
    None,
    Hover,
    Click,
    Circle,
    Underline,
    Drag,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct GuiToolSchema {
    pub name: String,
    pub description: String,
    pub tier: CapabilityTier,
    #[serde(rename = "defaultVisualMode")]
    pub default_visual_mode: VisualMode,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "defaultCursorHint"
    )]
    pub default_cursor_hint: Option<CursorHint>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "executionMode"
    )]
    pub execution_mode: Option<ExecutionMode>,
    pub undoable: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "targetElementHint"
    )]
    pub target_element_hint: Option<String>,
    #[serde(rename = "inputSchema")]
    #[ts(type = "Record<string, unknown>")]
    pub input_schema: serde_json::Value,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "outputSchema"
    )]
    #[ts(type = "Record<string, unknown>")]
    pub output_schema: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct StateMountSchema {
    pub name: String,
    pub uri: String,
    pub description: String,
    #[ts(type = "Record<string, unknown>")]
    pub schema: serde_json::Value,
    pub revision: u64,
    #[serde(rename = "initialSnapshot")]
    #[ts(type = "unknown")]
    pub initial_snapshot: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct EventTopicSchema {
    pub topic: String,
    pub description: String,
    #[serde(rename = "payloadSchema")]
    #[ts(type = "Record<string, unknown>")]
    pub payload_schema: serde_json::Value,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "defaultDebounceMs"
    )]
    pub default_debounce_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct ExecutionContext {
    #[serde(rename = "agentId")]
    pub agent_id: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "visualMode"
    )]
    pub visual_mode: Option<VisualMode>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "cursorGesture"
    )]
    pub cursor_gesture: Option<CursorGestureType>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "surfacePolicy"
    )]
    pub surface_policy: Option<SurfacePolicy>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct AppInstanceManifest {
    #[serde(rename = "protocolVersion")]
    pub protocol_version: String,
    #[serde(rename = "appId")]
    pub app_id: String,
    #[serde(rename = "appName")]
    pub app_name: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "appVersion"
    )]
    pub app_version: Option<String>,
    #[serde(rename = "instanceId")]
    pub instance_id: String,
    pub pid: u32,
    #[serde(rename = "windowTitle")]
    pub window_title: String,
    pub focused: bool,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "windowGeometry"
    )]
    pub window_geometry: Option<WindowGeometryState>,
    pub capabilities: Capabilities,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct Capabilities {
    #[serde(default)]
    pub tools: Vec<GuiToolSchema>,
    #[serde(default)]
    pub states: Vec<StateMountSchema>,
    #[serde(default)]
    pub events: Vec<EventTopicSchema>,
}
