//! Studio message enums. Frozen early (M6.2): M6.3–M6.6 build on these names.
//!
//! `StudioCmd` flows UI → worker (background IPC thread).
//! `StudioMsg` flows worker → UI (drained in `poll`, never blocking).

use a2g_protocol::{
    AppSummary, BusEvent, DisplayInfo, EventTopicSchema, GuiToolSchema, StateMountSchema,
    ToolInvokeResult, ToolUndoResult,
};

use crate::state::AuditRow;

/// Connection lifecycle shown in the status bar.
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionState {
    Offline {
        socket: String,
        error: Option<String>,
    },
    Connecting {
        socket: String,
    },
    Live {
        socket: String,
        broker_version: String,
    },
}

impl ConnectionState {
    pub fn socket(&self) -> &str {
        match self {
            Self::Offline { socket, .. }
            | Self::Connecting { socket, .. }
            | Self::Live { socket, .. } => socket,
        }
    }

    pub fn is_live(&self) -> bool {
        matches!(self, Self::Live { .. })
    }
}

/// UI → worker requests. Every variant carries a correlation id so async
/// replies render in the right drawer even when out of order.
#[derive(Debug, Clone)]
pub enum StudioCmd {
    ListApps {
        req_id: String,
    },
    InspectApp {
        req_id: String,
        instance_uri: String,
    },
    InvokeTool {
        req_id: String,
        target: String,
        arguments: serde_json::Value,
        execution_context: serde_json::Value,
    },
    UndoAction {
        req_id: String,
        target_instance: String,
        action_id: String,
    },
    SubscribeEvents {
        req_id: String,
        patterns: Vec<String>,
    },
    ReadState {
        req_id: String,
        uri: String,
    },
    SnapshotState {
        req_id: String,
        uri: String,
    },
    ListDisplays {
        req_id: String,
    },
    SnapWindow {
        req_id: String,
        params: serde_json::Value,
    },
    ConfigureWindow {
        req_id: String,
        params: serde_json::Value,
    },
    TileWorkspace {
        req_id: String,
        params: serde_json::Value,
    },
    RestoreWorkspace {
        req_id: String,
        params: serde_json::Value,
    },
    ListSnapshots {
        req_id: String,
    },
    EmergencyStop {
        req_id: String,
    },
    Resume {
        req_id: String,
    },
    /// Internal (never sent to the broker): re-tail the audit file now.
    RefreshAudit {
        req_id: String,
    },
}

impl StudioCmd {
    pub fn req_id(&self) -> &str {
        match self {
            Self::ListApps { req_id }
            | Self::InspectApp { req_id, .. }
            | Self::InvokeTool { req_id, .. }
            | Self::UndoAction { req_id, .. }
            | Self::SubscribeEvents { req_id, .. }
            | Self::ReadState { req_id, .. }
            | Self::SnapshotState { req_id, .. }
            | Self::ListDisplays { req_id }
            | Self::SnapWindow { req_id, .. }
            | Self::ConfigureWindow { req_id, .. }
            | Self::TileWorkspace { req_id, .. }
            | Self::RestoreWorkspace { req_id, .. }
            | Self::ListSnapshots { req_id }
            | Self::EmergencyStop { req_id }
            | Self::Resume { req_id }
            | Self::RefreshAudit { req_id } => req_id,
        }
    }

    /// JSON-RPC method name for this command.
    pub fn method(&self) -> &'static str {
        match self {
            Self::ListApps { .. } => "a2g.apps.list",
            Self::InspectApp { .. } => "a2g.apps.inspect",
            Self::InvokeTool { .. } => "a2g.tool.invoke",
            Self::UndoAction { .. } => "a2g.tool.undo",
            Self::SubscribeEvents { .. } => "a2g.events.subscribe",
            Self::ReadState { .. } => "a2g.state.read",
            Self::SnapshotState { .. } => "a2g.state.snapshot",
            Self::ListDisplays { .. } => "a2g.window.list_displays",
            Self::SnapWindow { .. } => "a2g.window.snap",
            Self::ConfigureWindow { .. } => "a2g.window.configure",
            Self::TileWorkspace { .. } => "a2g.workspace.tile",
            Self::RestoreWorkspace { .. } => "a2g.workspace.restore",
            Self::ListSnapshots { .. } => "a2g.workspace.list_snapshots",
            Self::EmergencyStop { .. } => "a2g.broker.emergency_stop",
            Self::Resume { .. } => "a2g.broker.resume",
            // Internal: intercepted by the worker, never sent on the socket.
            Self::RefreshAudit { .. } => "studio.audit.refresh",
        }
    }
}

/// Worker → UI updates.
#[derive(Debug, Clone)]
pub enum StudioMsg {
    ConnectionChanged(ConnectionState),
    AppsListed {
        req_id: String,
        apps: Vec<AppSummary>,
    },
    AppInspected {
        req_id: String,
        instance_uri: String,
        tools: Vec<GuiToolSchema>,
        states: Vec<StateMountSchema>,
        events: Vec<EventTopicSchema>,
    },
    ToolResult {
        req_id: String,
        result: Result<ToolInvokeResult, RpcFailure>,
    },
    UndoResult {
        req_id: String,
        result: Result<ToolUndoResult, RpcFailure>,
    },
    AuditRows(Vec<AuditRow>),
    EventBatch {
        subscription_id: String,
        events: Vec<BusEvent>,
    },
    StateSnapshot {
        req_id: String,
        uri: String,
        revision: u64,
        snapshot: serde_json::Value,
    },
    StateDelta {
        uri: String,
        base_revision: u64,
        revision: u64,
        patch: Vec<a2g_protocol::Rfc6902PatchOperation>,
    },
    StateError {
        req_id: String,
        failure: RpcFailure,
    },
    DisplaysListed {
        req_id: String,
        displays: Vec<DisplayInfo>,
    },
    SnapshotsListed {
        req_id: String,
        snapshots: Vec<String>,
    },
    TileResult {
        req_id: String,
        result: Result<serde_json::Value, RpcFailure>,
    },
    WindowResult {
        req_id: String,
        result: Result<serde_json::Value, RpcFailure>,
    },
    Frozen {
        req_id: String,
        frozen: bool,
    },
    RequestFailed {
        req_id: String,
        failure: RpcFailure,
    },
}

/// A JSON-RPC error surfaced to the UI with a human explanation.
#[derive(Debug, Clone, PartialEq)]
pub struct RpcFailure {
    pub code: i64,
    pub message: String,
    pub detail: Option<String>,
}

impl RpcFailure {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            detail: None,
        }
    }

    /// One-line, non-technical explanation per error code (§12).
    pub fn explain(&self) -> &'static str {
        match self.code {
            -32001 => "Not found — the target no longer exists. Refresh the app list.",
            -32002 => "Bad request — Studio sent something the broker rejects. This is a Studio bug; please report it.",
            -32003 => "Unknown method — the broker is older than Studio expects.",
            -32004 => "Superseded — something newer already undid or replaced this action.",
            -32005 => "Disconnected — the app went away. It may have been closed.",
            -32006 => "Denied by policy — the allowlist blocks this call.",
            -32007 => "Broker is frozen (Emergency Stop). Resume first, then retry.",
            -32008 => "Window operation failed — no visible window, stub platform, or OS denial.",
            -32009 => "State changed under you — re-read the state and retry.",
            -32010 => "A human took over during the visual telegraph and preempted the call.",
            _ => "Unexpected error — see the detail line.",
        }
    }
}
