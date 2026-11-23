//! Win32 display enumeration: `EnumDisplayMonitors` + `GetMonitorInfoW`
//! + per-monitor DPI (`GetDpiForMonitor`), converted to DIP `DisplayInfo`.

use a2g_protocol::window::{DisplayInfo, LogicalRect};
use windows::core::BOOL;
use windows::Win32::Foundation::{LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

use super::super::adapter::WindowError;

struct EnumCtx {
    mons: Vec<HMONITOR>,
}

unsafe extern "system" fn enum_cb(hmon: HMONITOR, _hdc: HDC, _rect: *mut RECT, lp: LPARAM) -> BOOL {
    let ctx = &mut *(lp.0 as *mut EnumCtx);
    ctx.mons.push(hmon);
    true.into()
}

fn rect_to_logical(rc: &RECT, scale: f64) -> LogicalRect {
    LogicalRect {
        x: rc.left as f64 / scale,
        y: rc.top as f64 / scale,
        width: (rc.right - rc.left) as f64 / scale,
        height: (rc.bottom - rc.top) as f64 / scale,
    }
}

fn device_name(raw: &[u16; 32]) -> String {
    let end = raw.iter().position(|c| *c == 0).unwrap_or(raw.len());
    String::from_utf16_lossy(&raw[..end])
}

/// Enumerate all monitors. Never fails closed on one bad monitor: skips
/// monitors whose info query fails, errors only when none survive.
pub fn list() -> Result<Vec<DisplayInfo>, WindowError> {
    let mut ctx = EnumCtx { mons: Vec::new() };
    unsafe {
        // Best-effort: ignore the return; per-monitor queries decide success.
        let _ = EnumDisplayMonitors(
            None,
            None,
            Some(enum_cb),
            LPARAM(&mut ctx as *mut EnumCtx as isize),
        );
    }
    if ctx.mons.is_empty() {
        return Err(WindowError::PlatformError(
            "EnumDisplayMonitors returned no monitors".into(),
        ));
    }
    struct Row {
        primary: bool,
        left: i32,
        info: DisplayInfo,
    }
    let mut rows: Vec<Row> = Vec::new();
    for hmon in ctx.mons {
        let mut ex = MONITORINFOEXW::default();
        ex.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        let ok = unsafe { GetMonitorInfoW(hmon, &mut ex as *mut _ as *mut MONITORINFO) };
        if !ok.as_bool() {
            continue;
        }
        // Per-monitor DPI; fall back to 96 when the query fails.
        let mut dpi_x = 96u32;
        let mut dpi_y = 96u32;
        let scale = unsafe {
            if GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y).is_ok() {
                tracing::debug!(dpi_x, dpi_y, "GetDpiForMonitor");
                dpi_x as f64 / 96.0
            } else {
                1.0
            }
        };
        let scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else {
            1.0
        };
        let primary = (ex.monitorInfo.dwFlags & 1) != 0; // MONITORINFOF_PRIMARY
        let left = ex.monitorInfo.rcMonitor.left;
        rows.push(Row {
            primary,
            left,
            info: DisplayInfo {
                display_id: String::new(), // filled after stable sort
                name: device_name(&ex.szDevice),
                is_primary: primary,
                scale_factor: scale,
                bounds: rect_to_logical(&ex.monitorInfo.rcMonitor, scale),
                work_area: rect_to_logical(&ex.monitorInfo.rcWork, scale),
            },
        });
    }
    if rows.is_empty() {
        return Err(WindowError::PlatformError(
            "GetMonitorInfoW failed for every monitor".into(),
        ));
    }
    // Stable order: primary first, then left-to-right.
    rows.sort_by(|a, b| b.primary.cmp(&a.primary).then_with(|| a.left.cmp(&b.left)));
    let mut unnamed = 0;
    for row in &mut rows {
        if row.primary && row.info.display_id.is_empty() {
            row.info.display_id = "display-primary".to_string();
        } else if row.info.display_id.is_empty() {
            unnamed += 1;
            row.info.display_id = format!("display-{unnamed}");
        }
    }
    Ok(rows.into_iter().map(|r| r.info).collect())
}
