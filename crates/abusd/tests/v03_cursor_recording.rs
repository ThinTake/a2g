//! Integration tests for A2G v0.3.0:
//! - Screen-space locate (`a2g.ui.locate`) + 500ms timeout / null fallback (§11.1)
//! - 2-Phase Tool Execution Handshake (Locate -> Animate -> Execute, §11.2)
//! - Standalone synthetic cursor gestures (`a2g.cursor.gesture`, §11.3)
//! - Hybrid Screen Recording & Timeline Sidecar (`a2g.recording.*`, §11.4, -32011)
//! - `unattested_ws` security boundary for `a2g.workspace.*` & `a2g.recording.*` (§12)
//! - MCP Meta-tools `agentbus_cursor_gesture` & `agentbus_recording` (§9.1)

use std::sync::Arc;
use std::time::Duration;

use a2g_protocol::*;
use abusd::broker::router::handle_line;
use abusd::broker::Broker;
use abusd::mcp::tools;
use abusd::recording::backend::MockCaptureBackend;
use serde_json::json;
use tokio::sync::mpsc;

async fn recv_value(rx: &mut mpsc::Receiver<String>) -> serde_json::Value {
    let line = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for line")
        .expect("sender dropped");
    serde_json::from_str(&line).expect("valid JSON line")
}

fn sample_manifest() -> AppInstanceManifest {
    AppInstanceManifest {
        protocol_version: PROTOCOL_VERSION.into(),
        app_id: "studio.j2v.editor".into(),
        app_name: "J2V".into(),
        app_version: Some("0.9.0".into()),
        instance_id: "win-1".into(),
        pid: 34912,
        window_title: "Launch".into(),
        focused: true,
        window_geometry: None,
        capabilities: Capabilities {
            tools: vec![GuiToolSchema {
                name: "timeline.seek".into(),
                description: "seek".into(),
                tier: CapabilityTier::Mutate,
                default_visual_mode: VisualMode::Telegraph,
                default_cursor_hint: Some(CursorHint::Pointer),
                execution_mode: Some(ExecutionMode::Sync),
                undoable: true,
                target_element_hint: None,
                input_schema: json!({"type": "object", "required": ["timestampMs"],
                    "properties": {"timestampMs": {"type": "number"}}}),
                output_schema: None,
            }],
            states: vec![],
            events: vec![],
        },
    }
}

async fn setup_app_and_ctrl(
    broker: &Arc<Broker>,
) -> (mpsc::Receiver<String>, mpsc::Receiver<String>) {
    let (app_tx, mut app_rx) = mpsc::channel::<String>(64);
    let (ctrl_tx, ctrl_rx) = mpsc::channel::<String>(64);
    broker.senders.insert("app".into(), app_tx);
    broker.senders.insert("ctrl".into(), ctrl_tx);
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcRequest::new(
            "reg-01",
            "a2g.session.register",
            json!({"manifest": sample_manifest()}),
        ))
        .unwrap(),
    )
    .await;
    let reg = recv_value(&mut app_rx).await;
    assert_eq!(reg["result"]["brokerVersion"], json!("0.3.0"));
    (app_rx, ctrl_rx)
}

#[tokio::test]
async fn two_phase_invoke_locates_animates_and_executes() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    broker.set_cursor_mode(true);
    let (mut app_rx, mut ctrl_rx) = setup_app_and_ctrl(&broker).await;

    let b = broker.clone();
    let line = serde_json::to_string(&RpcRequest::new(
        "call-1",
        "a2g.tool.invoke",
        json!({
            "target": "a2g://studio.j2v.editor/@focused/tools/timeline.seek",
            "arguments": {"timestampMs": 2400},
            "executionContext": {"agentId": "test-agent", "cursorGesture": "click"}
        }),
    ))
    .unwrap();
    let driver = tokio::spawn(async move {
        handle_line(b, "ctrl".into(), line).await;
    });

    // Phase 1: Broker MUST issue `a2g.ui.locate` first.
    let locate_req = recv_value(&mut app_rx).await;
    assert_eq!(locate_req["method"], json!("a2g.ui.locate"));
    assert_eq!(
        locate_req["params"]["target"],
        json!("a2g://studio.j2v.editor/win-1/tools/timeline.seek")
    );
    let loc_resp = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": locate_req["id"],
        "result": {
            "targetRect": {"x": 420.0, "y": 680.0, "width": 140.0, "height": 36.0},
            "cursorHint": "pointer"
        }
    }))
    .unwrap();
    handle_line(broker.clone(), "app".into(), loc_resp).await;

    // Phase 3: After Fitts's Law Bezier animation (~200-650ms), broker sends `a2g.tool.invoke`.
    let invoke_req = recv_value(&mut app_rx).await;
    assert_eq!(invoke_req["method"], json!("a2g.tool.invoke"));
    let inv_resp = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": invoke_req["id"],
        "result": {
            "status": "completed",
            "resolvedInstance": "a2g://studio.j2v.editor/win-1",
            "actionId": "act-100",
            "undoAvailable": true,
            "durationMs": 4,
            "data": {"ok": true}
        }
    }))
    .unwrap();
    handle_line(broker.clone(), "app".into(), inv_resp).await;

    driver.await.unwrap();
    let ctrl_resp = recv_value(&mut ctrl_rx).await;
    assert_eq!(ctrl_resp["result"]["status"], json!("completed"));
    // Last cursor position moved to center of targetRect (420+70=490, 680+18=698).
    let pos = *broker.last_cursor_pos.lock().await;
    assert!((pos.0 - 490.0).abs() < 1e-6);
    assert!((pos.1 - 698.0).abs() < 1e-6);
}

#[tokio::test]
async fn locate_timeout_falls_back_cleanly_to_tool_invoke() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    broker.set_cursor_mode(true);
    let (mut app_rx, mut ctrl_rx) = setup_app_and_ctrl(&broker).await;

    let b = broker.clone();
    let line = serde_json::to_string(&RpcRequest::new(
        "call-timeout",
        "a2g.tool.invoke",
        json!({
            "target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
            "arguments": {"timestampMs": 100}
        }),
    ))
    .unwrap();
    tokio::spawn(async move {
        handle_line(b, "ctrl".into(), line).await;
    });

    // Drop/ignore the locate request so 500ms timeout triggers.
    let locate_req = recv_value(&mut app_rx).await;
    assert_eq!(locate_req["method"], json!("a2g.ui.locate"));

    // Within ~500ms, broker proceeds directly to `a2g.tool.invoke`!
    let invoke_req = recv_value(&mut app_rx).await;
    assert_eq!(invoke_req["method"], json!("a2g.tool.invoke"));
    let inv_resp = serde_json::to_string(&json!({
        "jsonrpc": "2.0",
        "id": invoke_req["id"],
        "result": {
            "status": "completed",
            "data": {"ok": true}
        }
    }))
    .unwrap();
    handle_line(broker.clone(), "app".into(), inv_resp).await;
    let ctrl_resp = recv_value(&mut ctrl_rx).await;
    assert_eq!(ctrl_resp["result"]["status"], json!("completed"));
}

#[tokio::test]
async fn recording_lifecycle_sidecar_prune_and_security() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    broker
        .recording
        .set_backend(Arc::new(MockCaptureBackend))
        .await;
    let (mut app_rx, mut ctrl_rx) = setup_app_and_ctrl(&broker).await;

    let dir = tempfile::tempdir().unwrap();
    let out_mp4 = dir.path().join("demo.mp4");

    // 1. unattested_ws controller cannot call a2g.recording.* or a2g.workspace.* (§12).
    let (ws_tx, mut ws_rx) = mpsc::channel::<String>(16);
    broker.senders.insert("ws-ctrl".into(), ws_tx);
    broker
        .conn_trust
        .insert("ws-ctrl".into(), "unattested_ws".into());
    handle_line(
        broker.clone(),
        "ws-ctrl".into(),
        serde_json::to_string(&RpcRequest::new(
            "rec-ws",
            "a2g.recording.start",
            json!({"outputPath": out_mp4}),
        ))
        .unwrap(),
    )
    .await;
    let ws_err = recv_value(&mut ws_rx).await;
    assert_eq!(ws_err["error"]["code"], json!(-32006));

    // 2. Stopping before start returns -32011 RecordingFailed.
    handle_line(
        broker.clone(),
        "ctrl".into(),
        serde_json::to_string(&RpcRequest::new(
            "rec-stop-none",
            "a2g.recording.stop",
            json!({}),
        ))
        .unwrap(),
    )
    .await;
    let stop_none = recv_value(&mut ctrl_rx).await;
    assert_eq!(stop_none["error"]["code"], json!(-32011));

    // 3. Start recording over attested ctrl connection.
    handle_line(
        broker.clone(),
        "ctrl".into(),
        serde_json::to_string(&RpcRequest::new(
            "rec-start",
            "a2g.recording.start",
            json!({
                "outputPath": out_mp4,
                "cursorRenderMode": "post_composite",
                "autoZoom": true,
                "trimDeadAir": true,
                "pruneUndoneActions": true
            }),
        ))
        .unwrap(),
    )
    .await;
    let start_res = recv_value(&mut ctrl_rx).await;
    assert!(start_res["result"]["recordingId"].as_str().is_some());

    // 4. Duplicate start -> -32011.
    handle_line(
        broker.clone(),
        "ctrl".into(),
        serde_json::to_string(&RpcRequest::new(
            "rec-dup",
            "a2g.recording.start",
            json!({"outputPath": out_mp4}),
        ))
        .unwrap(),
    )
    .await;
    let dup_err = recv_value(&mut ctrl_rx).await;
    assert_eq!(dup_err["error"]["code"], json!(-32011));

    // 5. Invoke a tool + undo it (recorded then marked undone!), plus standalone cursor gesture + chapter.
    let inv_line = serde_json::to_string(&RpcRequest::new(
        "inv-u",
        "a2g.tool.invoke",
        json!({
            "target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
            "arguments": {"timestampMs": 500}
        }),
    ))
    .unwrap();
    let b = broker.clone();
    tokio::spawn(async move {
        handle_line(b, "ctrl".into(), inv_line).await;
    });
    let fwd = recv_value(&mut app_rx).await;
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": fwd["id"],
            "result": {
                "status": "completed",
                "actionId": "act-undo-me",
                "undoAvailable": true,
                "data": {}
            }
        }))
        .unwrap(),
    )
    .await;
    let _ = recv_value(&mut ctrl_rx).await;

    let undo_line = serde_json::to_string(&RpcRequest::new(
        "undo-1",
        "a2g.tool.undo",
        json!({"targetInstance": "a2g://studio.j2v.editor/win-1", "actionId": "act-undo-me"}),
    ))
    .unwrap();
    let b = broker.clone();
    tokio::spawn(async move {
        handle_line(b, "ctrl".into(), undo_line).await;
    });
    let fwd_undo = recv_value(&mut app_rx).await;
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&json!({
            "jsonrpc": "2.0",
            "id": fwd_undo["id"],
            "result": {"reverted": true, "actionId": "act-undo-me"}
        }))
        .unwrap(),
    )
    .await;
    let _ = recv_value(&mut ctrl_rx).await;

    // 6. Standalone gesture & chapter via MCP bridge too.
    let g_res = tools::call_tool(
        broker.clone(),
        json!({
            "name": "agentbus_cursor_gesture",
            "arguments": {
                "gesture": "circle",
                "targetRect": {"x": 100, "y": 100, "width": 80, "height": 30},
                "loops": 1,
                "durationMs": 50,
                "inkTrail": true
            }
        }),
    )
    .await
    .unwrap();
    assert_eq!(g_res["performed"], json!(true));

    let ch_res = tools::call_tool(
        broker.clone(),
        json!({
            "name": "agentbus_recording",
            "arguments": {"action": "mark_chapter", "title": "Intro"}
        }),
    )
    .await
    .unwrap();
    assert_eq!(ch_res["title"], json!("Intro"));

    let st_res = tools::call_tool(
        broker.clone(),
        json!({
            "name": "agentbus_recording",
            "arguments": {"action": "status"}
        }),
    )
    .await
    .unwrap();
    assert_eq!(st_res["active"], json!(true));

    let stop_res = tools::call_tool(
        broker.clone(),
        json!({
            "name": "agentbus_recording",
            "arguments": {"action": "stop"}
        }),
    )
    .await
    .unwrap();
    assert_eq!(stop_res["prunedActionCount"], json!(1));
    let timeline_path = stop_res["timelinePath"].as_str().unwrap();
    let sidecar: RecordingTimelineSidecar =
        serde_json::from_str(&std::fs::read_to_string(timeline_path).unwrap()).unwrap();
    assert_eq!(sidecar.events.len(), 3);
    assert!(out_mp4.exists());
}

#[tokio::test]
async fn locate_timeout_returns_element_not_mounted() {
    // §11.1: direct `a2g.ui.locate` timeout must be `-32001`, not `-32005`,
    // so callers don't confuse "no visual target" with "app disconnected".
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let (mut app_rx, mut ctrl_rx) = setup_app_and_ctrl(&broker).await;

    let b = broker.clone();
    tokio::spawn(async move {
        handle_line(
            b,
            "ctrl".into(),
            serde_json::to_string(&RpcRequest::new(
                "loc-direct",
                "a2g.ui.locate",
                json!({"target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek", "scrollIntoView": true}),
            ))
            .unwrap(),
        )
        .await;
    });

    // Never answer the forwarded locate; let the 500ms budget expire.
    let fwd = recv_value(&mut app_rx).await;
    assert_eq!(fwd["method"], json!("a2g.ui.locate"));
    let err = recv_value(&mut ctrl_rx).await;
    assert_eq!(err["error"]["code"], json!(-32001));
}

#[tokio::test]
async fn none_gesture_is_noop_without_timeline_pollution() {
    // §11.3: `gesture: "none"` must not sleep, move, or record a timeline event.
    use abusd::cursor::execute_gesture;
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    broker
        .recording
        .set_backend(Arc::new(MockCaptureBackend))
        .await;
    let (_app_rx, _ctrl_rx) = setup_app_and_ctrl(&broker).await;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("noop.mp4");
    broker
        .recording
        .start(RecordingStartParams {
            display_id: None,
            output_path: out.to_string_lossy().to_string(),
            cursor_render_mode: None,
            auto_zoom: true,
            trim_dead_air: true,
            prune_undone_actions: true,
            fps: None,
        })
        .await
        .unwrap();
    let before = *broker.last_cursor_pos.lock().await;
    let res = execute_gesture(
        &broker,
        CursorGestureParams {
            target: None,
            gesture: CursorGestureType::None,
            target_rect: Some(LogicalRect {
                x: 10.0,
                y: 10.0,
                width: 80.0,
                height: 30.0,
            }),
            from_rect: None,
            to_rect: None,
            loops: None,
            duration_ms: None,
            padding_px: None,
            ink_trail: false,
            reason: None,
            cursor_hint: None,
            agent_id: None,
        },
        true,
    )
    .await
    .unwrap();
    assert!(!res.performed);
    assert_eq!(res.duration_ms, 0);
    assert!(res.keyframes.is_empty());
    assert_eq!(*broker.last_cursor_pos.lock().await, before);
    let status = broker.recording.status().await;
    assert_eq!(status.event_count, Some(0));
    broker
        .recording
        .stop(RecordingStopParams::default())
        .await
        .unwrap();
}

#[tokio::test]
async fn mcp_http_cannot_invoke_recording_or_workspace_admin() {
    // §12: unattested transports (WS + MCP HTTP) cannot invoke admin `recording.*` / `workspace.*`.
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let (_app_rx, _ctrl_rx) = setup_app_and_ctrl(&broker).await;

    let err = tools::call_tool_full(
        broker.clone(),
        json!({"name": "agentbus_recording", "arguments": {"action": "status"}}),
        false,
        "mcp-http",
    )
    .await
    .unwrap_err();
    assert_eq!(err["code"], json!(-32006));

    let err = tools::call_tool_full(
        broker.clone(),
        json!({"name": "agentbus_recording", "arguments": {"action": "start", "outputPath": "./x.mp4"}}),
        false,
        "mcp-http",
    )
    .await
    .unwrap_err();
    assert_eq!(err["code"], json!(-32006));

    let err = tools::call_tool_full(
        broker.clone(),
        json!({"name": "agentbus_arrange_workspace", "arguments": {"layout": "grid-2x2", "slots": []}}),
        false,
        "mcp-http",
    )
    .await
    .unwrap_err();
    assert_eq!(err["code"], json!(-32006));

    // Same calls over trusted stdio succeed (status) or fail with non-auth errors.
    let ok = tools::call_tool_full(
        broker.clone(),
        json!({"name": "agentbus_recording", "arguments": {"action": "status"}}),
        false,
        "mcp-stdio",
    )
    .await
    .unwrap();
    assert_eq!(ok["active"], json!(false));
}

#[tokio::test]
async fn live_overlay_tracks_cursor_without_post_overlays() {
    // §11.4: `live_overlay` mirrors the cursor in real time (tracked) and skips post overlays/zoom.
    use abusd::cursor::execute_gesture;
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    broker
        .recording
        .set_backend(Arc::new(MockCaptureBackend))
        .await;
    let (_app_rx, _ctrl_rx) = setup_app_and_ctrl(&broker).await;
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("live.mp4");
    let started = broker
        .recording
        .start(RecordingStartParams {
            display_id: None,
            output_path: out.to_string_lossy().to_string(),
            cursor_render_mode: Some(CursorRenderMode::LiveOverlay),
            auto_zoom: true,
            trim_dead_air: true,
            prune_undone_actions: true,
            fps: None,
        })
        .await
        .unwrap();
    assert_eq!(started.cursor_render_mode, CursorRenderMode::LiveOverlay);

    let res = execute_gesture(
        &broker,
        CursorGestureParams {
            target: None,
            gesture: CursorGestureType::Hover,
            target_rect: Some(LogicalRect {
                x: 100.0,
                y: 100.0,
                width: 80.0,
                height: 30.0,
            }),
            from_rect: None,
            to_rect: None,
            loops: None,
            duration_ms: Some(20),
            padding_px: None,
            ink_trail: false,
            reason: None,
            cursor_hint: None,
            agent_id: None,
        },
        true,
    )
    .await
    .unwrap();
    assert!(res.performed);
    let live = broker
        .recording
        .live_cursor_pos()
        .await
        .expect("live tracked");
    assert!((live.0 - 140.0).abs() < 1e-6);
    assert!((live.1 - 115.0).abs() < 1e-6);
}
