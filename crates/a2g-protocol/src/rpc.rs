use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// JSON-RPC 2.0 request id: string or number.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum RpcId {
    String(String),
    Number(i64),
}

impl From<&str> for RpcId {
    fn from(s: &str) -> Self {
        Self::String(s.to_string())
    }
}
impl From<String> for RpcId {
    fn from(s: String) -> Self {
        Self::String(s)
    }
}
impl From<i64> for RpcId {
    fn from(n: i64) -> Self {
        Self::Number(n)
    }
}

impl std::fmt::Display for RpcId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::String(s) => write!(f, "{s}"),
            Self::Number(n) => write!(f, "{n}"),
        }
    }
}

/// JSON-RPC 2.0 request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct RpcRequest {
    pub jsonrpc: String,
    pub id: RpcId,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown")]
    pub params: Option<serde_json::Value>,
}

/// JSON-RPC 2.0 notification (no id).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct RpcNotification {
    pub jsonrpc: String,
    pub method: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown")]
    pub params: Option<serde_json::Value>,
}

/// JSON-RPC 2.0 error object.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown")]
    pub data: Option<serde_json::Value>,
}

/// JSON-RPC 2.0 response (exactly one of result/error).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct RpcResponse {
    pub jsonrpc: String,
    pub id: RpcId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "unknown")]
    pub result: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<RpcError>,
}

/// Any single NDJSON line / WS text frame.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum RpcMessage {
    Request(RpcRequest),
    Notification(RpcNotification),
    Response(RpcResponse),
}

impl RpcRequest {
    pub fn new(id: impl Into<RpcId>, method: impl Into<String>, params: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: id.into(),
            method: method.into(),
            params: Some(params),
        }
    }
}

impl RpcNotification {
    pub fn new(method: impl Into<String>, params: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            method: method.into(),
            params: Some(params),
        }
    }
}

impl RpcResponse {
    pub fn ok(id: impl Into<RpcId>, result: serde_json::Value) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: id.into(),
            result: Some(result),
            error: None,
        }
    }
    pub fn err(id: impl Into<RpcId>, error: RpcError) -> Self {
        Self {
            jsonrpc: "2.0".into(),
            id: id.into(),
            result: None,
            error: Some(error),
        }
    }
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }
    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }

    // --- Standard A2G errors (§13), codes -32001…-32011 ---
    pub fn element_not_mounted(detail: impl Into<String>) -> Self {
        Self::new(-32001, "ElementNotMounted")
            .with_data(serde_json::json!({ "detail": detail.into() }))
    }
    pub fn user_rejected_action() -> Self {
        Self::new(-32002, "UserRejectedAction")
    }
    pub fn confirmation_timeout() -> Self {
        Self::new(-32003, "ConfirmationTimeout")
    }
    pub fn undo_unavailable(detail: impl Into<String>) -> Self {
        Self::new(-32004, "UndoUnavailable")
            .with_data(serde_json::json!({ "detail": detail.into() }))
    }
    pub fn instance_disconnected(instance: impl Into<String>) -> Self {
        Self::new(-32005, "InstanceDisconnected")
            .with_data(serde_json::json!({ "instance": instance.into() }))
    }
    pub fn permission_denied(detail: impl Into<String>) -> Self {
        Self::new(-32006, "PermissionDenied")
            .with_data(serde_json::json!({ "detail": detail.into() }))
    }
    pub fn emergency_stop() -> Self {
        Self::new(-32007, "EmergencyStop")
    }
    pub fn window_operation_failed(detail: impl Into<String>) -> Self {
        Self::new(-32008, "WindowOperationFailed")
            .with_data(serde_json::json!({ "detail": detail.into() }))
    }
    pub fn state_revision_conflict(expected: u64, actual: u64) -> Self {
        Self::new(-32009, "StateRevisionConflict")
            .with_data(serde_json::json!({ "expected": expected, "actual": actual }))
    }
    pub fn human_preempted() -> Self {
        Self::new(-32010, "HumanPreempted")
    }
    pub fn recording_failed(detail: impl Into<String>) -> Self {
        Self::new(-32011, "RecordingFailed")
            .with_data(serde_json::json!({ "detail": detail.into() }))
    }
}

/// (code, name) table for docs/tests.
pub const ERROR_CODES: [(i64, &str); 11] = [
    (-32001, "ElementNotMounted"),
    (-32002, "UserRejectedAction"),
    (-32003, "ConfirmationTimeout"),
    (-32004, "UndoUnavailable"),
    (-32005, "InstanceDisconnected"),
    (-32006, "PermissionDenied"),
    (-32007, "EmergencyStop"),
    (-32008, "WindowOperationFailed"),
    (-32009, "StateRevisionConflict"),
    (-32010, "HumanPreempted"),
    (-32011, "RecordingFailed"),
];
