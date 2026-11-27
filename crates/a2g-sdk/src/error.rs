use a2g_protocol::RpcError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum A2gSdkError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("RPC error (E{code}): {message}")]
    Rpc {
        code: i64,
        message: String,
        data: Option<serde_json::Value>,
    },

    #[error("Element not mounted: {0}")]
    ElementNotMounted(String),

    #[error("Action rejected by user: {0}")]
    UserRejected(String),

    #[error("Action timed out: {0}")]
    ActionTimeout(String),

    #[error("Undo unavailable: {0}")]
    UndoUnavailable(String),

    #[error("State revision conflict: expected {expected}, actual {actual}")]
    StateRevisionConflict { expected: u64, actual: u64 },

    #[error("Human preempted visual execution")]
    HumanPreempted,

    #[error("Emergency stop triggered: {0}")]
    EmergencyStop(String),

    #[error("Window operation failed: {0}")]
    WindowOperationFailed(String),

    #[error("Connection closed: {0}")]
    ConnectionClosed(String),

    #[error("Client not connected")]
    NotConnected,

    #[error("Request timed out")]
    Timeout,

    #[error("Internal SDK error: {0}")]
    Internal(String),
}

impl A2gSdkError {
    pub fn rpc_code(&self) -> i64 {
        match self {
            Self::ElementNotMounted(_) => -32001,
            Self::UserRejected(_) => -32002,
            Self::ActionTimeout(_) => -32003,
            Self::UndoUnavailable(_) => -32004,
            Self::EmergencyStop(_) => -32007,
            Self::WindowOperationFailed(_) => -32008,
            Self::StateRevisionConflict { .. } => -32009,
            Self::HumanPreempted => -32010,
            Self::Rpc { code, .. } => *code,
            _ => -32005,
        }
    }

    pub fn to_rpc_error(&self) -> RpcError {
        match self {
            Self::ElementNotMounted(msg) => RpcError::element_not_mounted(msg.clone()),
            Self::UserRejected(_) => RpcError::user_rejected_action(),
            Self::ActionTimeout(_) => RpcError::confirmation_timeout(),
            Self::UndoUnavailable(msg) => RpcError::undo_unavailable(msg.clone()),
            Self::EmergencyStop(_) => RpcError::emergency_stop(),
            Self::WindowOperationFailed(msg) => RpcError::window_operation_failed(msg.clone()),
            Self::StateRevisionConflict { expected, actual } => {
                RpcError::state_revision_conflict(*expected, *actual)
            }
            Self::HumanPreempted => RpcError::human_preempted(),
            Self::Rpc {
                code,
                message,
                data,
            } => RpcError {
                code: *code,
                message: message.clone(),
                data: data.clone(),
            },
            other => RpcError::new(-32005, other.to_string()),
        }
    }

    pub fn from_rpc_error(err: &RpcError) -> Self {
        match err.code {
            -32001 => Self::ElementNotMounted(err.message.clone()),
            -32002 => Self::UserRejected(err.message.clone()),
            -32003 => Self::ActionTimeout(err.message.clone()),
            -32004 => Self::UndoUnavailable(err.message.clone()),
            -32007 => Self::EmergencyStop(err.message.clone()),
            -32008 => Self::WindowOperationFailed(err.message.clone()),
            -32009 => {
                let exp = err
                    .data
                    .as_ref()
                    .and_then(|d| d.get("expected"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let act = err
                    .data
                    .as_ref()
                    .and_then(|d| d.get("actual"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                Self::StateRevisionConflict {
                    expected: exp,
                    actual: act,
                }
            }
            -32010 => Self::HumanPreempted,
            code => Self::Rpc {
                code,
                message: err.message.clone(),
                data: err.data.clone(),
            },
        }
    }
}
