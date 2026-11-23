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
    let snap: WindowSnapParams =
        serde_json::from_value(json!({"instance": "a2g://a/b", "zone": "left-half"})).unwrap();
    assert_eq!(snap.zone, "left-half");
    let tile: WorkspaceTileParams =
        serde_json::from_value(json!({"preset": "main-and-stack", "instances": ["a2g://a/b"]}))
            .unwrap();
    assert_eq!(tile.instances.len(), 1);
    let restore: WorkspaceRestoreParams =
        serde_json::from_value(json!({"snapshot": "pre-agent-session"})).unwrap();
    assert_eq!(restore.snapshot, "pre-agent-session");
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
