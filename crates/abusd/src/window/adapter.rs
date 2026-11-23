//! Phase 5 window abstraction (§10). Wire types live in `a2g-protocol`;
//! this module owns the OS adapter trait and error mapping.
//!
//! Windows gets a live Win32 adapter (`win32/`); every other platform gets
//! `stub.rs`, which returns `-32008 WindowOperationFailed` with the exact
//! message below (never a panic, never fake success).

use a2g_protocol::window::{DisplayInfo, LogicalRect, WindowGeometryState, WindowLifecycleState};
use a2g_protocol::RpcError;

/// Errors from the OS window adapter. Every variant maps to JSON-RPC
/// `-32008 WindowOperationFailed` (router/tests rely on this).
#[derive(Debug, thiserror::Error)]
pub enum WindowError {
    #[error("Target window HWND/handle not found for pid {0}")]
    NotFound(u32),
    #[error("Display '{0}' not found")]
    DisplayNotFound(String),
    #[error("Win32 API call failed: {0}")]
    PlatformError(String),
    #[error("OS window management is not yet supported on this platform")]
    UnsupportedPlatform,
}

impl WindowError {
    pub fn to_rpc(&self) -> RpcError {
        match self {
            Self::UnsupportedPlatform => RpcError::window_operation_failed(
                "OS window management is not yet supported on this platform",
            ),
            Self::NotFound(pid) => RpcError::window_operation_failed(format!(
                "Target window HWND/handle not found for pid {pid}"
            )),
            Self::DisplayNotFound(d) => {
                RpcError::window_operation_failed(format!("Display '{d}' not found"))
            }
            Self::PlatformError(s) => RpcError::window_operation_failed(s.clone()),
        }
    }

    pub fn is_unsupported(&self) -> bool {
        matches!(self, Self::UnsupportedPlatform)
    }
}

/// Platform window operations. Implemented by `win32::Win32Adapter` on
/// Windows and `stub::StubWindowAdapter` everywhere else.
pub trait OsWindowAdapter: Send + Sync {
    /// Lists all connected physical/logical displays with usable workAreas
    /// (excluding taskbar/dock).
    fn list_displays(&self) -> Result<Vec<DisplayInfo>, WindowError>;

    /// Resolves an OS window handle from a process PID.
    fn resolve_window(&self, pid: u32) -> Result<usize, WindowError>;

    /// Reads the current window state, DIP bounds, display placement, and visibility.
    fn get_window_state(
        &self,
        handle: usize,
        instance_uri: &str,
    ) -> Result<WindowGeometryState, WindowError>;

    /// Modifies coordinates/dimensions and lifecycle state
    /// (normal/minimized/maximized).
    fn apply_geometry(
        &self,
        handle: usize,
        bounds: Option<&LogicalRect>,
        state: Option<WindowLifecycleState>,
        always_on_top: Option<bool>,
        animate: bool,
    ) -> Result<(), WindowError>;

    /// Surfaces the window according to SurfacePolicy.
    /// If `focus` is false: unminimizes and raises without stealing typing
    /// focus (SWP_NOACTIVATE). If `focus` is true: unminimizes, raises to top,
    /// and grants OS keyboard focus.
    fn raise_window(&self, handle: usize, focus: bool) -> Result<(), WindowError>;
}
