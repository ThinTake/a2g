//! Phase 5 window module (§10): adapter trait + live orchestration.
//!
//! - [`adapter::OsWindowAdapter`] is the platform seam (`win32/` live,
//!   `stub.rs` elsewhere returning `-32008`).
//! - [`engine`] is pure math (OS-agnostic, unit-tested everywhere).
//! - [`snapshots::SnapshotStore`] holds named pre-tile geometries.
//! - `execute_*` helpers are shared by the router (`a2g.window.*`,
//!   `a2g.workspace.*`) and the MCP bridge (`agentbus_arrange_workspace`)
//!   so both surfaces behave identically. `*_with` variants accept an
//!   injected adapter for tests with recording mocks.

pub mod adapter;
pub mod engine;
pub mod snapshots;
#[cfg(not(windows))]
pub mod stub;
#[cfg(windows)]
pub mod win32;

pub use adapter::{OsWindowAdapter, WindowError};
pub use snapshots::SnapshotStore;

use std::sync::Arc;

use a2g_protocol::{
    RpcError, WindowConfigureParams, WindowSnapParams, WorkspaceRestoreParams, WorkspaceTileParams,
};

use crate::broker::Broker;

/// Exact stub message every non-Windows window RPC returns (via `-32008`).
pub const STUB_MESSAGE: &str = "OS window management is not yet supported on this platform";

/// Process-wide adapter: live Win32 on Windows, stub everywhere else.
pub fn window_adapter() -> Arc<dyn OsWindowAdapter> {
    #[cfg(windows)]
    {
        Arc::new(win32::Win32Adapter)
    }
    #[cfg(not(windows))]
    {
        Arc::new(stub::StubWindowAdapter)
    }
}

/// Resolve an instance argument (`a2g://app/instance`, `a2g://app/@focused`,
/// or bare `appId`) to a canonical `a2g://app/instance` registry key.
pub fn resolve_instance_uri(broker: &Broker, input: &str) -> Result<String, RpcError> {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix("a2g://") {
        let mut parts = rest.split('/');
        let app_id = parts.next().unwrap_or("");
        if app_id.is_empty() {
            return Err(RpcError::element_not_mounted(format!(
                "bad instance uri {input}"
            )));
        }
        let instance_id = parts.next().unwrap_or("");
        if instance_id.is_empty() {
            return broker.focus.get(app_id).map(|v| v.clone()).ok_or_else(|| {
                RpcError::element_not_mounted(format!("no focused instance for {app_id}"))
            });
        }
        return broker.resolve_instance(app_id, instance_id).ok_or_else(|| {
            RpcError::element_not_mounted(format!("no focused instance for {app_id}"))
        });
    }
    if !s.is_empty() {
        if let Some(v) = broker.focus.get(s) {
            return Ok(v.clone());
        }
        return broker
            .registry
            .iter()
            .find(|e| e.value().manifest.app_id == s)
            .map(|e| e.key().clone())
            .ok_or_else(|| RpcError::element_not_mounted(format!("unknown app {s}")));
    }
    Err(RpcError::element_not_mounted("empty instance uri"))
}

/// Pick a display: named (id or device name) or the primary/first.
fn pick_display(
    adapter: &dyn OsWindowAdapter,
    display_id: Option<&str>,
) -> Result<a2g_protocol::DisplayInfo, RpcError> {
    let displays = adapter.list_displays().map_err(|e| e.to_rpc())?;
    if displays.is_empty() {
        return Err(RpcError::window_operation_failed("no displays enumerated"));
    }
    match display_id {
        None => Ok(displays
            .iter()
            .find(|d| d.is_primary)
            .or(displays.first())
            .cloned()
            .unwrap()),
        Some(want) => displays
            .into_iter()
            .find(|d| d.display_id == want || d.name == want)
            .ok_or_else(|| WindowError::DisplayNotFound(want.to_string()).to_rpc()),
    }
}

fn engine_err(e: engine::EngineError) -> RpcError {
    RpcError::new(-32602, e.to_string())
}

/// Best-effort surface raise for one registered instance. Never fails the
/// caller: headless/WS apps have no HWND (`NotFound` → debug skip) and
/// platform failures only warn.
pub fn surface_raise_for_instance(broker: &Broker, canonical: &str, focus: bool) {
    let Some(app) = broker.registry.get(canonical) else {
        return;
    };
    let pid = app.verified_pid;
    drop(app);
    let adapter = window_adapter();
    let handle = match adapter.resolve_window(pid) {
        Ok(h) => h,
        Err(e) if e.is_unsupported() => {
            tracing::debug!(%canonical, "surface raise skipped: {e}");
            return;
        }
        Err(WindowError::NotFound(_)) => {
            tracing::debug!(%canonical, pid, "surface raise skipped: no HWND (headless app?)");
            return;
        }
        Err(e) => {
            tracing::warn!(%canonical, "surface raise lookup failed: {e}");
            return;
        }
    };
    if let Err(e) = adapter.raise_window(handle, focus) {
        tracing::warn!(%canonical, "surface raise failed: {e}");
    }
}

/// Apply a `surfacePolicy` to one instance: `ensure_visible` raises without
/// stealing focus, `focus_and_raise` activates, `background`/`None` skips.
pub fn apply_surface_policy(
    broker: &Broker,
    canonical: &str,
    policy: Option<a2g_protocol::SurfacePolicy>,
) {
    use a2g_protocol::SurfacePolicy;
    match policy {
        Some(SurfacePolicy::EnsureVisible) => surface_raise_for_instance(broker, canonical, false),
        Some(SurfacePolicy::FocusAndRaise) => surface_raise_for_instance(broker, canonical, true),
        _ => {}
    }
}

// ---------- single-window ops ----------

pub fn execute_list_displays_with(
    adapter: &dyn OsWindowAdapter,
) -> Result<serde_json::Value, RpcError> {
    let displays = adapter.list_displays().map_err(|e| e.to_rpc())?;
    Ok(serde_json::json!({"displays": displays}))
}

pub fn execute_snap_with(
    broker: &Broker,
    adapter: &dyn OsWindowAdapter,
    params: &WindowSnapParams,
) -> Result<serde_json::Value, RpcError> {
    let zone = engine::parse_zone(&params.zone).map_err(engine_err)?;
    let canonical = resolve_instance_uri(broker, &params.target_instance)?;
    let app = broker
        .registry
        .get(&canonical)
        .ok_or_else(|| RpcError::instance_disconnected(canonical.clone()))?;
    let pid = app.verified_pid;
    drop(app);
    let display = pick_display(adapter, params.display_id.as_deref())?;
    let rect = engine::calculate_snap_rect(&display.work_area, zone, params.gap_px);
    let handle = adapter.resolve_window(pid).map_err(|e| e.to_rpc())?;
    adapter
        .apply_geometry(handle, Some(&rect), None, None, params.animate)
        .map_err(|e| e.to_rpc())?;
    // Snap implies "show me": unminimize always, focus only on request.
    // A denied focus request still leaves the window moved + visible.
    if let Err(e) = adapter.raise_window(handle, params.focus) {
        tracing::warn!(%canonical, "snap raise failed: {e}");
    }
    Ok(serde_json::json!({
        "moved": true,
        "targetInstance": canonical,
        "displayId": display.display_id,
        "bounds": rect,
    }))
}

pub fn execute_configure_with(
    broker: &Broker,
    adapter: &dyn OsWindowAdapter,
    params: &WindowConfigureParams,
) -> Result<serde_json::Value, RpcError> {
    if params.bounds.is_none()
        && params.state.is_none()
        && params.always_on_top.is_none()
        && params.focused.is_none()
    {
        return Err(RpcError::new(
            -32602,
            "nothing to configure (need bounds, state, focused, or alwaysOnTop)",
        ));
    }
    let canonical = resolve_instance_uri(broker, &params.target_instance)?;
    let app = broker
        .registry
        .get(&canonical)
        .ok_or_else(|| RpcError::instance_disconnected(canonical.clone()))?;
    let pid = app.verified_pid;
    drop(app);
    let display_id = match pick_display(adapter, params.display_id.as_deref()) {
        Ok(d) => Some(d.display_id),
        Err(_) if params.display_id.is_none() => None,
        Err(e) => return Err(e),
    };
    let handle = adapter.resolve_window(pid).map_err(|e| e.to_rpc())?;
    adapter
        .apply_geometry(
            handle,
            params.bounds.as_ref(),
            params.state,
            params.always_on_top,
            params.animate,
        )
        .map_err(|e| e.to_rpc())?;
    if let Some(focus) = params.focused {
        if let Err(e) = adapter.raise_window(handle, focus) {
            tracing::warn!(%canonical, "configure raise failed: {e}");
        }
    }
    let mut out = serde_json::json!({
        "moved": true,
        "targetInstance": canonical,
    });
    if let Some(id) = display_id {
        out["displayId"] = serde_json::json!(id);
    }
    if let Some(b) = &params.bounds {
        out["bounds"] = serde_json::to_value(b).unwrap_or_default();
    }
    if let Some(s) = params.state {
        out["state"] = serde_json::json!(format!("{s:?}").to_lowercase());
    }
    Ok(out)
}

// ---------- workspace ops ----------

/// Tile result slot entry.
fn slot_json(target: &str, bounds: &a2g_protocol::LogicalRect) -> serde_json::Value {
    serde_json::json!({"targetInstance": target, "bounds": bounds})
}

#[allow(clippy::too_many_arguments)]
pub fn execute_tile_with(
    broker: &Broker,
    adapter: &dyn OsWindowAdapter,
    params: &WorkspaceTileParams,
) -> Result<serde_json::Value, RpcError> {
    let preset = engine::parse_preset(params.effective_layout()).map_err(engine_err)?;
    let proto_slots = params.normalized_slots();
    if proto_slots.is_empty() {
        return Err(RpcError::new(
            -32602,
            "workspace.tile needs at least one slot (slots[] or legacy instances[])",
        ));
    }
    // Resolve every slot first (caller bugs fail the whole RPC, not partially).
    let mut canonicals: Vec<String> = Vec::with_capacity(proto_slots.len());
    for s in &proto_slots {
        canonicals.push(resolve_instance_uri(broker, &s.target_instance)?);
    }
    if broker.registry.iter().all(|_| true)
        && canonicals.iter().any(|c| !broker.registry.contains_key(c))
    {
        let missing = canonicals
            .iter()
            .find(|c| !broker.registry.contains_key(*c))
            .cloned()
            .unwrap();
        return Err(RpcError::instance_disconnected(missing));
    }
    let display = pick_display(adapter, params.display_id.as_deref())?;
    let engine_slots: Vec<engine::TilingSlot> = proto_slots
        .iter()
        .zip(&canonicals)
        .map(|(s, c)| engine::TilingSlot::new(c, s.role.clone().unwrap_or_default(), s.focus))
        .collect();
    let layout = engine::calculate_tiling_layout(
        &display.work_area,
        preset,
        &engine_slots,
        params.ratios.as_deref(),
        params.gap_px,
    )
    .map_err(engine_err)?;

    // Snapshot BEFORE any move (save-then-arrange). Capture failures for one
    // window don't block the others; the snapshot still saves.
    let snapshot_id = params.save_snapshot_as.clone().unwrap_or_else(|| {
        let epoch = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        format!("auto-{epoch}")
    });
    let mut captured = Vec::new();
    for c in &canonicals {
        let pid = broker.registry.get(c).map(|a| a.verified_pid);
        let Some(pid) = pid else { continue };
        let state = adapter
            .resolve_window(pid)
            .ok()
            .and_then(|h| adapter.get_window_state(h, c).ok());
        if let Some(mut st) = state {
            st.instance_uri = c.clone();
            captured.push(st);
        }
    }
    broker.snapshots.save(&snapshot_id, captured);

    // Apply per slot; collect partial failures instead of rolling back.
    let mut slots_out = Vec::new();
    let mut failed = Vec::new();
    for (canonical, rect) in &layout {
        let pid = broker.registry.get(canonical).map(|a| a.verified_pid);
        let Some(pid) = pid else {
            failed.push(serde_json::json!({
                "targetInstance": canonical, "code": -32005,
                "message": "InstanceDisconnected",
            }));
            continue;
        };
        let step: Result<(), WindowError> = (|| {
            let handle = adapter.resolve_window(pid)?;
            adapter.apply_geometry(handle, Some(rect), None, None, true)?;
            let want_focus = proto_slots
                .iter()
                .zip(&canonicals)
                .find(|(_, c)| *c == canonical)
                .map(|(s, _)| s.focus)
                .unwrap_or(false);
            if want_focus {
                adapter.raise_window(handle, true)?;
            }
            Ok(())
        })();
        match step {
            Ok(()) => slots_out.push(slot_json(canonical, rect)),
            Err(e) => failed.push(serde_json::json!({
                "targetInstance": canonical, "code": -32008,
                "message": e.to_string(),
            })),
        }
    }

    // minimizeOthers: best-effort, failures never fatal.
    if params.minimize_others {
        let in_layout: std::collections::HashSet<&str> =
            canonicals.iter().map(|s| s.as_str()).collect();
        for entry in broker.registry.iter() {
            if in_layout.contains(entry.key().as_str()) {
                continue;
            }
            let pid = entry.value().verified_pid;
            if let Ok(h) = adapter.resolve_window(pid) {
                let _ = adapter.apply_geometry(
                    h,
                    None,
                    Some(a2g_protocol::WindowLifecycleState::Minimized),
                    None,
                    false,
                );
            }
        }
    }

    Ok(serde_json::json!({
        "tiled": slots_out.len(),
        "snapshotId": snapshot_id,
        "displayId": display.display_id,
        "slots": slots_out,
        "failed": failed,
    }))
}

pub fn execute_restore_with(
    broker: &Broker,
    adapter: &dyn OsWindowAdapter,
    params: &WorkspaceRestoreParams,
) -> Result<serde_json::Value, RpcError> {
    let saved = broker.snapshots.get(&params.snapshot_id).ok_or_else(|| {
        RpcError::element_not_mounted(format!("unknown snapshot {}", params.snapshot_id))
    })?;
    let mut restored = 0usize;
    let mut failed = Vec::new();
    for st in &saved {
        let canonical = st.instance_uri.clone();
        let pid = broker.registry.get(&canonical).map(|a| a.verified_pid);
        let Some(pid) = pid else {
            failed.push(serde_json::json!({
                "targetInstance": canonical, "code": -32005,
                "message": "InstanceDisconnected",
            }));
            continue;
        };
        let step: Result<(), WindowError> = (|| {
            let handle = adapter.resolve_window(pid)?;
            adapter.apply_geometry(
                handle,
                Some(&st.bounds),
                Some(st.state),
                Some(st.always_on_top),
                false,
            )?;
            if st.focused {
                adapter.raise_window(handle, true)?;
            }
            Ok(())
        })();
        match step {
            Ok(()) => restored += 1,
            Err(e) => failed.push(serde_json::json!({
                "targetInstance": canonical, "code": -32008,
                "message": e.to_string(),
            })),
        }
    }
    Ok(serde_json::json!({
        "restored": restored,
        "snapshotId": params.snapshot_id,
        "failed": failed,
    }))
}

// ---------- live-adapter entry points (router / MCP) ----------

pub fn execute_list_displays() -> Result<serde_json::Value, RpcError> {
    execute_list_displays_with(&*window_adapter())
}

pub fn execute_snap(
    broker: &Broker,
    params: &WindowSnapParams,
) -> Result<serde_json::Value, RpcError> {
    execute_snap_with(broker, &*window_adapter(), params)
}

pub fn execute_configure(
    broker: &Broker,
    params: &WindowConfigureParams,
) -> Result<serde_json::Value, RpcError> {
    execute_configure_with(broker, &*window_adapter(), params)
}

pub fn execute_tile(
    broker: &Broker,
    params: &WorkspaceTileParams,
) -> Result<serde_json::Value, RpcError> {
    execute_tile_with(broker, &*window_adapter(), params)
}

pub fn execute_restore(
    broker: &Broker,
    params: &WorkspaceRestoreParams,
) -> Result<serde_json::Value, RpcError> {
    execute_restore_with(broker, &*window_adapter(), params)
}
