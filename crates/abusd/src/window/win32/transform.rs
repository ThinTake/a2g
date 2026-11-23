//! Win32 write path: `SetWindowPos` / `ShowWindow` / `SetForegroundWindow`.
//!
//! - `ensure_visible` (`focus=false`) never steals typing focus: it uses
//!   `SW_SHOWNOACTIVATE` + `SWP_NOACTIVATE` only.
//! - `focus_and_raise` (`focus=true`) attaches input threads to work around
//!   the foreground-lock timeout, then detaches. Only this path may take focus.
//!
//! `animate` is accepted and ignored (Win32 has no per-move animation API worth
//! blocking on); the flag stays in the wire shape for future backends.

use a2g_protocol::window::{LogicalRect, WindowLifecycleState};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow, SetWindowPos, ShowWindow,
    HWND_NOTOPMOST, HWND_TOP, HWND_TOPMOST, SET_WINDOW_POS_FLAGS, SHOW_WINDOW_CMD,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE,
    SW_SHOWNOACTIVATE,
};

use super::super::adapter::WindowError;

fn dpi_scale(hwnd: HWND) -> f64 {
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 {
        1.0
    } else {
        dpi as f64 / 96.0
    }
}

/// Apply geometry / lifecycle / always-on-top to `handle`.
pub fn apply(
    handle: usize,
    bounds: Option<&LogicalRect>,
    state: Option<WindowLifecycleState>,
    always_on_top: Option<bool>,
    _animate: bool,
) -> Result<(), WindowError> {
    let hwnd = HWND(handle as *mut _);
    if let Some(s) = state {
        let cmd: SHOW_WINDOW_CMD = match s {
            WindowLifecycleState::Minimized | WindowLifecycleState::Hidden => SW_MINIMIZE,
            WindowLifecycleState::Maximized | WindowLifecycleState::Fullscreen => SW_MAXIMIZE,
            _ => SW_RESTORE,
        };
        unsafe {
            if !ShowWindow(hwnd, cmd).as_bool() {
                // ShowWindow reports "previously invisible" — not a failure.
            }
        }
    }
    if let Some(b) = bounds {
        let scale = dpi_scale(hwnd);
        let x = (b.x * scale).round() as i32;
        let y = (b.y * scale).round() as i32;
        let w = (b.width * scale).round().max(1.0) as i32;
        let h = (b.height * scale).round().max(1.0) as i32;
        // Insert-after: keep Z-order stable during moves; raise is separate.
        unsafe {
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                x,
                y,
                w,
                h,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            )
        }
        .map_err(|e| WindowError::PlatformError(format!("SetWindowPos failed: {e}")))?;
    }
    if let Some(top) = always_on_top {
        let pos = if top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        unsafe {
            SetWindowPos(
                hwnd,
                Some(pos),
                0,
                0,
                0,
                0,
                SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0),
            )
        }
        .map_err(|e| WindowError::PlatformError(format!("SetWindowPos(topmost) failed: {e}")))?;
    }
    Ok(())
}

/// Surface the window: `focus=false` raises without stealing typing focus,
/// `focus=true` activates it (thread-attach workaround for the foreground lock).
pub fn raise(handle: usize, focus: bool) -> Result<(), WindowError> {
    let hwnd = HWND(handle as *mut _);
    if !focus {
        unsafe {
            // Unminimize without activation, then raise without moving/resizing.
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(
                hwnd,
                Some(HWND_TOP),
                0,
                0,
                0,
                0,
                SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0 | SWP_NOACTIVATE.0),
            )
            .map_err(|e| WindowError::PlatformError(format!("raise failed: {e}")))?;
        }
        return Ok(());
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let fg = GetForegroundWindow();
        let mut fg_pid = 0u32;
        let fg_tid = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        let cur_tid = GetCurrentThreadId();
        let attached = fg_tid != 0 && AttachThreadInput(fg_tid, cur_tid, true).as_bool();
        let ok = SetForegroundWindow(hwnd).as_bool();
        if attached {
            let _ = AttachThreadInput(fg_tid, cur_tid, false);
        }
        if !ok {
            // Window is at least unminimized and on top; report honestly.
            return Err(WindowError::PlatformError(
                "SetForegroundWindow was denied by the OS (foreground lock)".into(),
            ));
        }
        Ok(())
    }
}
