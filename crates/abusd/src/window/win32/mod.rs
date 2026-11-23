//! Live Win32 adapter: read path + write path over the Win32 API.

use a2g_protocol::window::{DisplayInfo, LogicalRect, WindowGeometryState, WindowLifecycleState};

use super::adapter::{OsWindowAdapter, WindowError};

pub mod displays;
pub mod hwnd;
pub mod transform;

pub struct Win32Adapter;

impl OsWindowAdapter for Win32Adapter {
    fn list_displays(&self) -> Result<Vec<DisplayInfo>, WindowError> {
        displays::list()
    }
    fn resolve_window(&self, pid: u32) -> Result<usize, WindowError> {
        hwnd::resolve(pid)
    }
    fn get_window_state(
        &self,
        handle: usize,
        instance_uri: &str,
    ) -> Result<WindowGeometryState, WindowError> {
        hwnd::state(handle, instance_uri)
    }
    fn apply_geometry(
        &self,
        handle: usize,
        bounds: Option<&LogicalRect>,
        state: Option<WindowLifecycleState>,
        always_on_top: Option<bool>,
        animate: bool,
    ) -> Result<(), WindowError> {
        transform::apply(handle, bounds, state, always_on_top, animate)
    }
    fn raise_window(&self, handle: usize, focus: bool) -> Result<(), WindowError> {
        transform::raise(handle, focus)
    }
}
