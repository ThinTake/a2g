//! PID → top-level HWND resolution + window state inspection.
//!
//! Filters (`IsWindowVisible`, `GW_OWNER == null`, non-zero area) select the
//! primary top-level window and reject tooltips, hidden helpers, and
//! off-screen shells. Multiple candidates: first in Z-order (EnumWindows
//! order) wins — documented, deterministic.

use a2g_protocol::window::{DisplayInfo, LogicalRect, WindowGeometryState, WindowLifecycleState};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, GWL_EXSTYLE, GW_OWNER,
    WINDOW_EX_STYLE,
};

use super::super::adapter::WindowError;

struct FindCtx {
    pid: u32,
    found: Vec<HWND>,
}

unsafe extern "system" fn enum_cb(hwnd: HWND, lp: LPARAM) -> BOOL {
    let ctx = &mut *(lp.0 as *mut FindCtx);
    let mut wpid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut wpid));
    if wpid != ctx.pid {
        return true.into();
    }
    if !IsWindowVisible(hwnd).as_bool() {
        return true.into();
    }
    // Primary top-level windows have no owner.
    if let Ok(h) = GetWindow(hwnd, GW_OWNER) {
        if !h.0.is_null() {
            return true.into();
        }
    }
    let mut rc = RECT::default();
    if GetWindowRect(hwnd, &mut rc).is_err() {
        return true.into();
    }
    if rc.right - rc.left <= 0 || rc.bottom - rc.top <= 0 {
        return true.into();
    }
    ctx.found.push(hwnd);
    true.into()
}

/// Resolve `pid` to its primary top-level HWND (as `usize`).
pub fn resolve(pid: u32) -> Result<usize, WindowError> {
    let mut ctx = FindCtx {
        pid,
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut FindCtx as isize));
    }
    ctx.found
        .first()
        .map(|h| h.0 as usize)
        .ok_or(WindowError::NotFound(pid))
}

/// Read live window state for `handle` (a value from [`resolve`]).
pub fn state(handle: usize, instance_uri: &str) -> Result<WindowGeometryState, WindowError> {
    let hwnd = HWND(handle as *mut _);
    let mut rc = RECT::default();
    unsafe { GetWindowRect(hwnd, &mut rc) }.map_err(|e| {
        WindowError::PlatformError(format!("GetWindowRect failed for {handle:#x}: {e}"))
    })?;
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let scale = if dpi == 0 { 1.0 } else { dpi as f64 / 96.0 };
    let scale = if scale.is_finite() && scale > 0.0 {
        1.0f64.max(scale)
    } else {
        1.0
    };
    let bounds = LogicalRect {
        x: rc.left as f64 / scale,
        y: rc.top as f64 / scale,
        width: (rc.right - rc.left) as f64 / scale,
        height: (rc.bottom - rc.top) as f64 / scale,
    };
    let win_state = unsafe {
        if IsIconic(hwnd).as_bool() {
            WindowLifecycleState::Minimized
        } else if IsZoomed(hwnd).as_bool() {
            WindowLifecycleState::Maximized
        } else {
            WindowLifecycleState::Normal
        }
    };
    let focused = unsafe { GetForegroundWindow() == hwnd };
    let always_on_top = unsafe {
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        (ex & WINDOW_EX_STYLE(0x8).0 as isize) != 0
    };
    let display_id = display_for_window(hwnd).unwrap_or_else(|| "display-primary".to_string());
    let visible =
        bounds.width > 0.0 && bounds.height > 0.0 && win_state != WindowLifecycleState::Minimized;
    Ok(WindowGeometryState {
        instance_uri: instance_uri.to_string(),
        os_window_handle: Some(format!("{handle:#x}")),
        display_id,
        state: win_state,
        focused,
        visible,
        always_on_top,
        bounds,
        min_size: None,
        max_size: None,
        snap_zone: None,
    })
}

/// Owning display id for `hwnd` (nearest monitor).
fn display_for_window(hwnd: HWND) -> Option<String> {
    let hmon = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
    let mut ex = MONITORINFOEXW::default();
    ex.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let ok = unsafe { GetMonitorInfoW(hmon, &mut ex as *mut _ as *mut MONITORINFO) };
    if !ok.as_bool() {
        return None;
    }
    // Match against the enumerated list by device name; fall back to primary.
    let name_end = ex
        .szDevice
        .iter()
        .position(|c| *c == 0)
        .unwrap_or(ex.szDevice.len());
    let name = String::from_utf16_lossy(&ex.szDevice[..name_end]);
    let displays: Vec<DisplayInfo> = super::displays::list().ok()?;
    if let Some(d) = displays.iter().find(|d| d.name == name) {
        return Some(d.display_id.clone());
    }
    displays
        .iter()
        .find(|d| d.is_primary)
        .map(|d| d.display_id.clone())
}
