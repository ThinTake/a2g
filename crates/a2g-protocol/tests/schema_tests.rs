use a2g_protocol::*;
use serde_json::json;

#[test]
fn spec_register_fixture_round_trip() {
    let raw = json!({
        "protocolVersion": "0.3.0",
        "appId": "studio.j2v.editor",
        "appName": "J2V Video Editor",
        "appVersion": "0.9.0",
        "instanceId": "win-1",
        "pid": 34912,
        "windowTitle": "Launch_Promo.j2v — J2V Editor",
        "focused": true,
        "capabilities": {
            "tools": [{
                "name": "timeline.add_keyframe",
                "description": "Inserts an animation keyframe",
                "tier": "mutate",
                "defaultVisualMode": "telegraph",
                "defaultCursorHint": "pointer",
                "executionMode": "sync",
                "undoable": true,
                "targetElementHint": "Keyframe Dope Sheet",
                "inputSchema": { "type": "object" }
            }],
            "states": [],
            "events": []
        }
    });
    let m: AppInstanceManifest = serde_json::from_value(raw.clone()).unwrap();
    assert_eq!(m.app_id, "studio.j2v.editor");
    assert_eq!(m.protocol_version, "0.3.0");
    assert_eq!(
        m.capabilities.tools[0].default_cursor_hint,
        Some(CursorHint::Pointer)
    );
    let back = serde_json::to_value(&m).unwrap();
    assert_eq!(back["appId"], "studio.j2v.editor");
    assert_eq!(
        back["capabilities"]["tools"][0]["defaultCursorHint"],
        "pointer"
    );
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
            "cursorGesture": "click",
            "surfacePolicy": "ensure_visible",
            "reason": "Inserting spring bounce keyframe at 2.40s on title card"
        }
    });
    let p: ToolInvokeParams = serde_json::from_value(raw).unwrap();
    assert_eq!(
        p.expected_state_revisions.unwrap()["timeline.selection"],
        14
    );
    let ctx = p.execution_context.unwrap();
    assert_eq!(ctx.agent_id, "opencode-agent");
    assert_eq!(ctx.cursor_gesture, Some(CursorGestureType::Click));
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
fn all_eleven_error_codes_constructible() {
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
    assert_eq!(RpcError::recording_failed("x").code, -32011);
    assert_eq!(ERROR_CODES.len(), 11);
}

#[test]
fn locate_cursor_and_recording_schemas_round_trip() {
    let loc: UiLocateParams = serde_json::from_value(json!({
        "target": "a2g://studio.j2v.editor/win-1/tools/timeline.add_keyframe",
        "arguments": { "layerId": "layer-title-card", "timeMs": 2400 },
        "scrollIntoView": true
    }))
    .unwrap();
    assert!(loc.scroll_into_view);

    let loc_res: UiLocateResult = serde_json::from_value(json!({
        "targetRect": { "x": 420, "y": 680, "width": 140, "height": 36 },
        "cursorHint": "pointer"
    }))
    .unwrap();
    assert_eq!(loc_res.cursor_hint, Some(CursorHint::Pointer));
    assert_eq!(loc_res.target_rect.unwrap().x, 420.0);

    let gesture: CursorGestureParams = serde_json::from_value(json!({
        "target": "a2g://studio.j2v.editor/@focused/states/timeline.selection",
        "gesture": "circle",
        "loops": 2,
        "durationMs": 900,
        "paddingPx": 12,
        "inkTrail": true,
        "reason": "Highlighting the active playhead timestamp"
    }))
    .unwrap();
    assert_eq!(gesture.gesture, CursorGestureType::Circle);
    assert!(gesture.ink_trail);

    let rec_start: RecordingStartParams = serde_json::from_value(json!({
        "displayId": "display-primary",
        "outputPath": "./tutorials/keyframe_guide.mp4",
        "cursorRenderMode": "post_composite",
        "autoZoom": true,
        "trimDeadAir": true,
        "pruneUndoneActions": true
    }))
    .unwrap();
    assert_eq!(
        rec_start.cursor_render_mode,
        Some(CursorRenderMode::PostComposite)
    );
    assert!(rec_start.trim_dead_air);

    let sidecar: RecordingTimelineSidecar = serde_json::from_value(json!({
        "recordingId": "rec-01",
        "startedAtUnixMs": 1732000000000i64,
        "display": {
            "displayId": "display-primary",
            "name": "DISPLAY1",
            "isPrimary": true,
            "scaleFactor": 1.0,
            "bounds": { "x": 0, "y": 0, "width": 1920, "height": 1080 },
            "workArea": { "x": 0, "y": 0, "width": 1920, "height": 1040 }
        },
        "fps": 60,
        "events": [
            {
                "kind": "tool_action",
                "actionId": "act-1",
                "targetUri": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
                "startOffsetMs": 400,
                "endOffsetMs": 750,
                "targetRect": { "x": 100, "y": 200, "width": 80, "height": 32 },
                "cursorHint": "pointer",
                "cursorGesture": "click",
                "reason": "Seek",
                "outcome": "completed"
            },
            {
                "kind": "cursor_gesture",
                "startOffsetMs": 1000,
                "endOffsetMs": 1900,
                "gesture": "circle",
                "targetRect": { "x": 420, "y": 680, "width": 140, "height": 36 },
                "inkTrail": true
            },
            {
                "kind": "chapter",
                "offsetMs": 2000,
                "title": "Adding Spring Keyframes"
            }
        ]
    }))
    .unwrap();
    assert_eq!(sidecar.events.len(), 3);
    assert_eq!(PROTOCOL_VERSION, "0.3.0");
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
