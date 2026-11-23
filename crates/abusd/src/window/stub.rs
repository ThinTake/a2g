//! Non-Windows fallback: every operation returns `-32008` with the
//! exact human-readable stub message. Zero Win32 imports here.

use a2g_protocol::window::{DisplayInfo, LogicalRect, WindowGeometryState, WindowLifecycleState};

use super::adapter::{OsWindowAdapter, WindowError};

pub struct StubWindowAdapter;

impl OsWindowAdapter for StubWindowAdapter {
    fn list_displays(&self) -> Result<Vec<DisplayInfo>, WindowError> {
        Err(WindowError::UnsupportedPlatform)
    }
    fn resolve_window(&self, _pid: u32) -> Result<usize, WindowError> {
        Err(WindowError::UnsupportedPlatform)
    }
    fn get_window_state(
        &self,
        _handle: usize,
        _uri: &str,
    ) -> Result<WindowGeometryState, WindowError> {
        Err(WindowError::UnsupportedPlatform)
    }
    fn apply_geometry(
        &self,
        _handle: usize,
        _bounds: Option<&LogicalRect>,
        _state: Option<WindowLifecycleState>,
        _always_on_top: Option<bool>,
        _animate: bool,
    ) -> Result<(), WindowError> {
        Err(WindowError::UnsupportedPlatform)
    }
    fn raise_window(&self, _handle: usize, _focus: bool) -> Result<(), WindowError> {
        Err(WindowError::UnsupportedPlatform)
    }
}
