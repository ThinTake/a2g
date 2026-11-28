//! `a2g-protocol`: pure wire types for A2G v0.3.0.
//!
//! Dependency-light by design: no tokio, no OS APIs.
//! All broker/SDK crates must reuse these types (never redefine them).

pub mod error;
pub mod manifest;
pub mod methods;
pub mod rpc;
pub mod state;
pub mod uri;
pub mod window;

pub use error::{A2gError, UriParseError};
pub use manifest::{
    AppInstanceManifest, Capabilities, CapabilityTier, CursorGestureType, CursorHint,
    EventTopicSchema, ExecutionContext, ExecutionMode, GuiToolSchema, StateMountSchema,
    SurfacePolicy, TrustTier, VisualMode, PROTOCOL_VERSION,
};
pub use methods::*;
pub use rpc::{RpcError, RpcId, RpcMessage, RpcNotification, RpcRequest, RpcResponse, ERROR_CODES};
pub use state::Rfc6902PatchOperation;
pub use uri::{A2gNamespace, A2gUri};
pub use window::{
    DisplayInfo, LogicalRect, MinMaxSize, SnapZone, WindowGeometryState, WindowLifecycleState,
    WorkspaceLayoutPreset,
};
