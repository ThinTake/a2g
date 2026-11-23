use a2g_protocol::*;
use serde_json::json;

#[test]
fn spec_register_fixture_round_trip() {
    let raw = json!({
        "protocolVersion": "0.2.0",
        "appId": "studio.j2v.editor",
        "appName": "J2V Video Editor",
        "appVersion": "0.9.0",
        "instanceId": "win-1",
        "pid": 34912,
        "windowTitle": "Launch_Promo.j2v — J2V Editor",
        "focused": true,
        "capabilities": { "tools": [], "states": [], "events": [] }
    });
    let m: AppInstanceManifest = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(m.app_id, "studio.j2v.editor");
    let back = serde_json::to_value(&m).unwrap();
    assert_eq!(back["appId"], "studio.j2v.editor");
    assert_eq!(back["capabilities"]["tools"], json!([]));
}

#[test]
fn invoke_params_with_guards_round_trip() {
    let raw = json!({
        "target": "a2g://studio.j2v.editor/@focused/tools/timeline.add_keyframe",
        "arguments": { "layerId": "layer-title-card", "timeMs": 2400, "easing": "spring" },
        "expectedStateRevisions": { "timeline.selection": 14 },
        "executionContext": {
            "agentId": "opencode-agent",
            "visualMode": "telegraph",
            "surfacePolicy": "ensure_visible",
            "reason": "Inserting spring bounce keyframe at 2.40s on title card"
        }
    });
    let p: ToolInvokeParams = serde_json::from_value(raw).unwrap();
    assert_eq!(
        p.expected_state_revisions.unwrap()["timeline.selection"],
        14
    );
    assert_eq!(p.execution_context.unwrap().agent_id, "opencode-agent");
}

#[test]
fn delta_origin_human_parses() {
    let raw = json!({
        "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
        "baseRevision": 14,
        "revision": 15,
        "origin": "human",
        "patch": [
            { "op": "replace", "path": "/playheadMs", "value": 4150 }
        ]
    });
    let d: StateDeltaParams = serde_json::from_value(raw).unwrap();
    assert_eq!(d.base_revision, 14);
    assert_eq!(d.revision, 15);
}

#[test]
fn all_ten_error_codes_constructible() {
    assert_eq!(RpcError::element_not_mounted("x").code, -32001);
    assert_eq!(RpcError::user_rejected_action().code, -32002);
    assert_eq!(RpcError::confirmation_timeout().code, -32003);
    assert_eq!(RpcError::undo_unavailable("x").code, -32004);
    assert_eq!(RpcError::instance_disconnected("x").code, -32005);
    assert_eq!(RpcError::permission_denied("x").code, -32006);
    assert_eq!(RpcError::emergency_stop().code, -32007);
    assert_eq!(RpcError::window_operation_failed("x").code, -32008);
    assert_eq!(RpcError::state_revision_conflict(1, 2).code, -32009);
    assert_eq!(RpcError::human_preempted().code, -32010);
    assert_eq!(ERROR_CODES.len(), 10);
}

#[test]
fn ndjson_compact_no_embedded_newline() {
    let req = RpcRequest::new("call-902", "a2g.tool.invoke", json!({"target": "x"}));
    let line = serde_json::to_string(&req).unwrap();
    assert!(!line.contains('\n'));
    // One 0x0A-terminated object per message.
    let framed = format!("{line}\n");
    assert!(framed.ends_with('\n'));
    let back: RpcRequest = serde_json::from_str(line.trim_end()).unwrap();
    assert_eq!(back.method, "a2g.tool.invoke");
}
