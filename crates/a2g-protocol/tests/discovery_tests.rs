//! Phase 2 discovery + deferred-stub wire types (M2.1 gap closure).

use a2g_protocol::*;
use serde_json::json;

#[test]
fn apps_list_result_round_trip() {
    let raw = json!({
        "apps": [{
            "instanceUri": "a2g://studio.j2v.editor/win-1",
            "appId": "studio.j2v.editor",
            "trustTier": "attested_local",
            "pid": 34912,
            "windowTitle": "Launch",
            "focused": true,
            "toolCount": 2,
            "stateCount": 1,
            "eventCount": 1,
            "windowBounds": {"x": 0.0, "y": 0.0, "width": 1920.0, "height": 1080.0}
        }]
    });
    let r: AppsListResult = serde_json::from_value(raw).unwrap();
    assert_eq!(r.apps.len(), 1);
    assert_eq!(r.apps[0].instance_uri, "a2g://studio.j2v.editor/win-1");
    assert_eq!(r.apps[0].pid, 34912);
    // camelCase wire names survive the round trip.
    let back = serde_json::to_value(&r).unwrap();
    assert_eq!(
        back["apps"][0]["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );
    assert_eq!(back["apps"][0]["toolCount"], json!(2));
}

#[test]
fn apps_list_result_omits_empty_optionals() {
    let r = AppsListResult {
        apps: vec![AppSummary {
            instance_uri: "a2g://t.app/w1".into(),
            app_id: None,
            trust_tier: "attested_local".into(),
            pid: 1,
            window_title: "T".into(),
            focused: false,
            tool_count: 0,
            state_count: 0,
            event_count: 0,
            window_bounds: None,
        }],
    };
    let back = serde_json::to_value(&r).unwrap();
    assert!(back["apps"][0].get("appId").is_none());
    assert!(back["apps"][0].get("windowBounds").is_none());
}

#[test]
fn apps_inspect_params_and_result_round_trip() {
    // Broker resolves `@focused`; the CLI passes the alias through verbatim.
    let p: AppsInspectParams =
        serde_json::from_value(json!({"instanceUri": "a2g://studio.j2v.editor/@focused"})).unwrap();
    assert_eq!(p.instance_uri, "a2g://studio.j2v.editor/@focused");

    let tool = GuiToolSchema {
        name: "timeline.seek".into(),
        description: "seek".into(),
        tier: CapabilityTier::Mutate,
        default_visual_mode: VisualMode::Telegraph,
        default_cursor_hint: None,
        execution_mode: None,
        undoable: true,
        target_element_hint: None,
        input_schema: json!({"type": "object"}),
        output_schema: None,
    };
    let r = AppsInspectResult {
        instance_uri: "a2g://studio.j2v.editor/win-1".into(),
        tools: vec![tool],
        states: vec![],
        events: vec![],
    };
    let back = serde_json::to_value(&r).unwrap();
    assert_eq!(back["instanceUri"], json!("a2g://studio.j2v.editor/win-1"));
    assert_eq!(back["tools"][0]["name"], json!("timeline.seek"));
}

#[test]
fn window_workspace_params_round_trip() {
    let mut legacy = json!({"instance": "a2g://a/b", "zone": "left-half"});
    normalize_compat_keys(&mut legacy);
    let snap: WindowSnapParams = serde_json::from_value(legacy).unwrap();
    assert_eq!(snap.zone, "left-half");
    assert_eq!(snap.target_instance, "a2g://a/b");
    assert_eq!(snap.gap_px, 8.0);
    assert!(snap.focus);
    // New shape with explicit options.
    let snap2: WindowSnapParams = serde_json::from_value(json!({
        "targetInstance": "a2g://a/b", "zone": "right-half",
        "displayId": "display-primary", "gapPx": 10.0,
        "focus": false, "animate": false,
    }))
    .unwrap();
    assert_eq!(snap2.display_id.as_deref(), Some("display-primary"));
    assert!(!snap2.focus);
    let mut legacy_tile = json!({"preset": "main-and-stack", "instances": ["a2g://a/b"]});
    normalize_compat_keys(&mut legacy_tile);
    let tile: WorkspaceTileParams = serde_json::from_value(legacy_tile).unwrap();
    assert_eq!(tile.effective_layout(), "main-and-stack");
    assert_eq!(tile.normalized_slots().len(), 1);
    // New shape passes through.
    let tile2: WorkspaceTileParams = serde_json::from_value(json!({
        "layout": "split-horizontal", "gapPx": 10.0,
        "slots": [{"role": "left", "targetInstance": "a2g://a/b", "focus": true}],
    }))
    .unwrap();
    assert_eq!(tile2.normalized_slots()[0].target_instance, "a2g://a/b");
    let mut legacy_restore = json!({"snapshot": "pre-agent-session"});
    normalize_compat_keys(&mut legacy_restore);
    let restore: WorkspaceRestoreParams = serde_json::from_value(legacy_restore).unwrap();
    assert_eq!(restore.snapshot_id, "pre-agent-session");
    let restore2: WorkspaceRestoreParams =
        serde_json::from_value(json!({"snapshotId": "pre-agent-session"})).unwrap();
    assert_eq!(restore2.snapshot_id, "pre-agent-session");
    // Configure params accept the spec shape.
    let cfg: WindowConfigureParams = serde_json::from_value(json!({
        "targetInstance": "a2g://a/b", "state": "minimized", "focused": true,
    }))
    .unwrap();
    assert_eq!(cfg.state, Some(WindowLifecycleState::Minimized));
}

#[test]
fn deferred_result_phase5_shape() {
    let d = DeferredResult::phase5("window snapping lands in Phase 5; no window was moved");
    assert!(d.deferred);
    assert_eq!(d.phase, "Phase 5");
    let back = serde_json::to_value(&d).unwrap();
    assert_eq!(back["deferred"], json!(true));
    assert_eq!(back["phase"], json!("Phase 5"));
}
