//! Request payload builders. Every payload is assembled by serializing the
//! real `a2g-protocol` struct, so Studio can never drift from the wire
//! contract. The only hand-written JSON is the empty `{}` for list-style
//! calls that take no params.

use a2g_protocol::{
    AppsInspectParams, EventsSubscribeParams, ExecutionContext, StateReadParams,
    StateSnapshotParams, TileSlot, ToolInvokeParams, ToolUndoParams, WindowConfigureParams,
    WindowSnapParams, WorkspaceRestoreParams, WorkspaceTileParams,
};

/// `(method, params)` pair for a `StudioCmd`-equivalent request.
pub fn list_apps() -> (&'static str, serde_json::Value) {
    ("a2g.apps.list", serde_json::json!({}))
}

pub fn inspect_app(instance_uri: &str) -> (&'static str, serde_json::Value) {
    let p = AppsInspectParams {
        instance_uri: instance_uri.to_string(),
    };
    (
        "a2g.apps.inspect",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn invoke_tool(
    target: &str,
    arguments: serde_json::Value,
    execution_context: ExecutionContext,
) -> (&'static str, serde_json::Value) {
    let p = ToolInvokeParams {
        target: target.to_string(),
        arguments,
        expected_state_revisions: None,
        execution_context: Some(execution_context),
    };
    (
        "a2g.tool.invoke",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn undo_action(target_instance: &str, action_id: &str) -> (&'static str, serde_json::Value) {
    let p = ToolUndoParams {
        target_instance: target_instance.to_string(),
        action_id: action_id.to_string(),
    };
    ("a2g.tool.undo", serde_json::to_value(p).unwrap_or_default())
}

pub fn subscribe_events(
    patterns: Vec<String>,
    debounce_ms: Option<u64>,
) -> (&'static str, serde_json::Value) {
    let p = EventsSubscribeParams {
        patterns,
        debounce_ms,
        delivery_mode: None,
    };
    (
        "a2g.events.subscribe",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn read_state(uri: &str) -> (&'static str, serde_json::Value) {
    let p = StateReadParams {
        uri: uri.to_string(),
    };
    (
        "a2g.state.read",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn snapshot_state(uri: &str) -> (&'static str, serde_json::Value) {
    let p = StateSnapshotParams {
        uri: uri.to_string(),
        reason: Some("studio-inspect".into()),
    };
    (
        "a2g.state.snapshot",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn list_displays() -> (&'static str, serde_json::Value) {
    ("a2g.window.list_displays", serde_json::json!({}))
}

pub fn snap_window(
    target_instance: &str,
    zone: &str,
    display_id: Option<String>,
    gap_px: f64,
    focus: bool,
) -> (&'static str, serde_json::Value) {
    let p = WindowSnapParams {
        target_instance: target_instance.to_string(),
        zone: zone.to_string(),
        display_id,
        gap_px,
        focus,
        animate: true,
    };
    (
        "a2g.window.snap",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn configure_window(
    target_instance: &str,
    bounds: Option<a2g_protocol::LogicalRect>,
    state: Option<a2g_protocol::WindowLifecycleState>,
    focused: Option<bool>,
) -> (&'static str, serde_json::Value) {
    let p = WindowConfigureParams {
        target_instance: target_instance.to_string(),
        bounds,
        state,
        focused,
        always_on_top: None,
        display_id: None,
        animate: true,
    };
    (
        "a2g.window.configure",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn tile_workspace(
    layout: &str,
    slots: Vec<(String, String, bool)>,
    display_id: Option<String>,
    ratios: Option<Vec<f64>>,
    gap_px: f64,
    minimize_others: bool,
    save_snapshot_as: Option<String>,
) -> (&'static str, serde_json::Value) {
    let p = WorkspaceTileParams {
        layout: layout.to_string(),
        display_id,
        ratios,
        gap_px,
        minimize_others,
        save_snapshot_as,
        slots: slots
            .into_iter()
            .map(|(role, target_instance, focus)| TileSlot {
                role: Some(role),
                target_instance,
                focus,
            })
            .collect(),
        instances: None,
    };
    (
        "a2g.workspace.tile",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn restore_workspace(snapshot_id: &str) -> (&'static str, serde_json::Value) {
    let p = WorkspaceRestoreParams {
        snapshot_id: snapshot_id.to_string(),
    };
    (
        "a2g.workspace.restore",
        serde_json::to_value(p).unwrap_or_default(),
    )
}

pub fn list_snapshots() -> (&'static str, serde_json::Value) {
    ("a2g.workspace.list_snapshots", serde_json::json!({}))
}

pub fn emergency_stop() -> (&'static str, serde_json::Value) {
    ("a2g.broker.emergency_stop", serde_json::json!({}))
}

pub fn resume() -> (&'static str, serde_json::Value) {
    ("a2g.broker.resume", serde_json::json!({}))
}

/// Studio always sends the NEW field names (`targetInstance`, `layout`,
/// `snapshotId`) — legacy aliases exist only for reading old payloads.
#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn invoke_uses_new_names() {
        let (_, params) = invoke_tool(
            "a2g://a/b",
            serde_json::json!({"x": 1}),
            ExecutionContext {
                agent_id: "studio".into(),
                visual_mode: None,
                cursor_gesture: None,
                surface_policy: None,
                reason: Some("hi".into()),
            },
        );
        assert_eq!(params["target"], "a2g://a/b");
        assert!(params.get("executionContext").is_some());
        assert!(params.get("instance").is_none());
    }

    #[test]
    fn tile_and_restore_use_new_names() {
        let (_, tile) = tile_workspace(
            "split-horizontal",
            vec![("main".into(), "a2g://a/1".into(), true)],
            None,
            None,
            8.0,
            false,
            Some("s".into()),
        );
        assert_eq!(tile["layout"], "split-horizontal");
        assert!(tile.get("preset").is_none());
        let (_, restore) = restore_workspace("s");
        assert_eq!(restore["snapshotId"], "s");
        assert!(restore.get("snapshot").is_none());
    }

    #[test]
    fn stop_resume_methods_exact() {
        assert_eq!(emergency_stop().0, "a2g.broker.emergency_stop");
        assert_eq!(resume().0, "a2g.broker.resume");
    }
}
