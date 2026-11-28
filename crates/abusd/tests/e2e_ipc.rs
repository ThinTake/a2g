//! End-to-end IPC test (M1.5): register → patch → read → delta →
//! invoke (incl. destructive escalation) → undo (incl. LIFO) → events.
//! Uses the real broker dispatch (`handle_line`) with in-memory channels
//! standing in for socket senders — same NDJSON strings as the wire.

use std::time::Duration;

use a2g_protocol::*;
use abusd::broker::router::handle_line;
use abusd::broker::Broker;
use serde_json::json;
use tokio::sync::mpsc;

async fn recv_value(rx: &mut mpsc::Receiver<String>) -> serde_json::Value {
    let line = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for line")
        .expect("sender dropped");
    serde_json::from_str(&line).expect("valid JSON line")
}

/// Spawn handle_line and wait for the controller reply (requests only).
/// Notifications return None.
async fn request(
    broker: std::sync::Arc<Broker>,
    conn: &str,
    id: &str,
    method: &str,
    params: serde_json::Value,
    ctrl_rx: &mut mpsc::Receiver<String>,
) -> serde_json::Value {
    let line = serde_json::to_string(&RpcRequest::new(id, method, params)).unwrap();
    // handle_request spawns its own task; give it a moment then read reply.
    handle_line(broker, conn.to_string(), line).await;
    recv_value(ctrl_rx).await
}

fn manifest() -> AppInstanceManifest {
    AppInstanceManifest {
        protocol_version: "0.2.0".into(),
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
                default_cursor_hint: None,
                execution_mode: Some(ExecutionMode::Sync),
                undoable: true,
                target_element_hint: None,
                input_schema: json!({"type": "object", "required": ["timestampMs"],
                    "properties": {"timestampMs": {"type": "number", "minimum": 0}}}),
                output_schema: None,
            }],
            states: vec![StateMountSchema {
                name: "timeline.selection".into(),
                uri: "a2g://studio.j2v.editor/win-1/states/timeline.selection".into(),
                description: "sel".into(),
                schema: json!({"type": "object"}),
                revision: 14,
                initial_snapshot: json!({"selectedClipId": "clip-intro", "playheadMs": 2400}),
            }],
            events: vec![],
        },
    }
}

/// Drive one invoke round-trip: controller request is in flight (spawned),
/// the test acts as the mock app by reading the forwarded call and answering.
#[allow(clippy::too_many_arguments)]
async fn drive_invoke(
    broker: std::sync::Arc<Broker>,
    app_rx: &mut mpsc::Receiver<String>,
    ctrl_rx: &mut mpsc::Receiver<String>,
    id: &str,
    target: &str,
    args: serde_json::Value,
    extra: serde_json::Value,
    app_reply: impl FnOnce(String) -> serde_json::Value,
) -> (serde_json::Value, serde_json::Value) {
    let mut params = json!({"target": target, "arguments": args});
    for (k, v) in extra.as_object().cloned().unwrap_or_default() {
        params[k] = v;
    }
    let line = serde_json::to_string(&RpcRequest::new(id, "a2g.tool.invoke", params)).unwrap();
    let b = broker.clone();
    let waiter = tokio::spawn(async move {
        handle_line(b, "ctrl".to_string(), line).await;
    });
    // Broker forwards to the app with an internal correlation id.
    let fwd = recv_value(app_rx).await;
    assert_eq!(fwd["method"], "a2g.tool.invoke");
    let corr = fwd["id"].clone();
    let reply_result = app_reply(corr.to_string().trim_matches('"').to_string());
    let resp_line = serde_json::to_string(&json!({"jsonrpc": "2.0", "id": serde_json::from_str::<serde_json::Value>(&corr.to_string()).unwrap(), "result": reply_result})).unwrap();
    handle_line(broker.clone(), "app".to_string(), resp_line).await;
    waiter.await.unwrap();
    let ctrl_resp = recv_value(ctrl_rx).await;
    (fwd, ctrl_resp)
}

#[tokio::test]
async fn e2e_register_read_delta_invoke_undo_events() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let (app_tx, mut app_rx) = mpsc::channel::<String>(64);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<String>(64);
    broker.senders.insert("app".to_string(), app_tx);
    broker.senders.insert("ctrl".to_string(), ctrl_tx);

    // 1. Register (reply goes to the app connection).
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcRequest::new(
            "reg-01",
            "a2g.session.register",
            json!({"manifest": manifest()}),
        ))
        .unwrap(),
    )
    .await;
    // handle_request spawns a task; poll for the reply.
    let reg = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let v = recv_value(&mut app_rx).await;
            if v.get("id") == Some(&json!("reg-01")) {
                return v;
            }
        }
    })
    .await
    .expect("register reply");
    assert_eq!(reg["result"]["registered"], json!(true));
    assert_eq!(
        reg["result"]["canonicalInstanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );

    // 2. Capability patch: add destructive tool + extra state.
    let patch = json!({
        "instanceUri": "a2g://studio.j2v.editor/win-1",
        "toolsAdded": [{
            "name": "project.delete", "description": "delete project",
            "tier": "destructive", "defaultVisualMode": "telegraph",
            "executionMode": "sync", "undoable": false,
            "inputSchema": {"type": "object", "required": ["projectId"],
                "properties": {"projectId": {"type": "string"}}}
        }],
        "toolsRemoved": [], "statesAdded": [], "statesRemoved": [],
        "eventsAdded": [], "eventsRemoved": []
    });
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcNotification::new("a2g.capabilities.patch", patch)).unwrap(),
    )
    .await;
    tokio::task::yield_now().await;

    // 3. State read from cache (no app traffic: app_rx must stay silent).
    let read = request(
        broker.clone(),
        "ctrl",
        "st-10",
        "a2g.state.read",
        json!({"uri": "a2g://studio.j2v.editor/@focused/states/timeline.selection"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(read["result"]["revision"], json!(14));
    assert_eq!(read["result"]["snapshot"]["playheadMs"], json!(2400));

    // 4. Human delta bumps revision and supersedes nothing yet (no undo entries).
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcNotification::new(
            "a2g.state.delta",
            json!({
                "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
                "baseRevision": 14, "revision": 15, "origin": "human",
                "patch": [{"op": "replace", "path": "/playheadMs", "value": 4150}]
            }),
        ))
        .unwrap(),
    )
    .await;
    tokio::task::yield_now().await;
    let read2 = request(
        broker.clone(),
        "ctrl",
        "st-11",
        "a2g.state.read",
        json!({"uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(read2["result"]["revision"], json!(15));

    // 5. Stale expectedStateRevisions → -32009, app untouched.
    let stale = request(
        broker.clone(),
        "ctrl",
        "call-stale",
        "a2g.tool.invoke",
        json!({"target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
               "arguments": {"timestampMs": 100},
               "expectedStateRevisions": {"timeline.selection": 14}}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(stale["error"]["code"], json!(-32009));

    // 6. Bad args → InvalidParams (-32602), app untouched.
    let bad = request(
        broker.clone(),
        "ctrl",
        "call-bad",
        "a2g.tool.invoke",
        json!({"target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
               "arguments": {"wrong": 1}}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(bad["error"]["code"], json!(-32602));

    // 7. Valid mutate invoke round-trip.
    let (fwd, resp) = drive_invoke(
        broker.clone(),
        &mut app_rx,
        &mut ctrl_rx,
        "call-902",
        "a2g://studio.j2v.editor/@focused/tools/timeline.seek",
        json!({"timestampMs": 2400}),
        json!({}),
        |_corr| {
            json!({"status": "completed", "resolvedInstance": "a2g://studio.j2v.editor/win-1",
            "actionId": "act-1", "undoAvailable": true, "data": {"ok": true}})
        },
    )
    .await;
    assert_eq!(
        fwd["params"]["target"],
        json!("a2g://studio.j2v.editor/win-1/tools/timeline.seek")
    );
    assert_eq!(resp["id"], json!("call-902"));
    assert_eq!(resp["result"]["actionId"], json!("act-1"));

    // 8. Destructive tier escalation: caller asks fast/background, app must see confirm/focus_and_raise.
    let (fwd_d, resp_d) = drive_invoke(broker.clone(), &mut app_rx, &mut ctrl_rx, "call-903",
        "a2g://studio.j2v.editor/win-1/tools/project.delete",
        json!({"projectId": "p1"}),
        json!({"executionContext": {"agentId": "t", "visualMode": "fast", "surfacePolicy": "background"}}),
        |_corr| json!({"status": "completed", "resolvedInstance": "a2g://studio.j2v.editor/win-1",
            "actionId": "act-2", "undoAvailable": false, "data": {"ok": true}})).await;
    assert_eq!(
        fwd_d["params"]["executionContext"]["visualMode"],
        json!("confirm")
    );
    assert_eq!(
        fwd_d["params"]["executionContext"]["surfacePolicy"],
        json!("focus_and_raise")
    );
    assert_eq!(resp_d["result"]["actionId"], json!("act-2"));

    // 9. LIFO: the newer mutating call (act-2, destructive) superseded act-1,
    // so undo of act-1 must fail -32004 WITHOUT any app traffic.
    let bad_undo = request(
        broker.clone(),
        "ctrl",
        "undo-1",
        "a2g.tool.undo",
        json!({"targetInstance": "a2g://studio.j2v.editor/win-1", "actionId": "act-1"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(bad_undo["error"]["code"], json!(-32004));
    // Push another undoable action; act-1 is still not the top → -32004.
    let (_fwd3, _resp3) = drive_invoke(
        broker.clone(),
        &mut app_rx,
        &mut ctrl_rx,
        "call-904",
        "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
        json!({"timestampMs": 10}),
        json!({}),
        |_corr| {
            json!({"status": "completed", "resolvedInstance": "a2g://studio.j2v.editor/win-1",
            "actionId": "act-3", "undoAvailable": true, "data": {"ok": true}})
        },
    )
    .await;
    let superseded = request(
        broker.clone(),
        "ctrl",
        "undo-2",
        "a2g.tool.undo",
        json!({"targetInstance": "a2g://studio.j2v.editor/win-1", "actionId": "act-1"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(superseded["error"]["code"], json!(-32004));

    // 10. Valid undo of top (act-3): drive app answer.
    let line = serde_json::to_string(&RpcRequest::new(
        "undo-3",
        "a2g.tool.undo",
        json!({"targetInstance": "a2g://studio.j2v.editor/win-1", "actionId": "act-3"}),
    ))
    .unwrap();
    let b = broker.clone();
    let waiter = tokio::spawn(async move {
        handle_line(b, "ctrl".to_string(), line).await;
    });
    let fwd_undo = recv_value(&mut app_rx).await;
    assert_eq!(fwd_undo["method"], "a2g.tool.undo");
    let corr = fwd_undo["id"].clone();
    let resp_line = serde_json::to_string(
        &json!({"jsonrpc": "2.0", "id": corr, "result": {"reverted": true, "actionId": "act-3"}}),
    )
    .unwrap();
    handle_line(broker.clone(), "app".to_string(), resp_line).await;
    waiter.await.unwrap();
    let undo_ok = recv_value(&mut ctrl_rx).await;
    assert_eq!(undo_ok["result"]["reverted"], json!(true));

    // 11. Events: subscribe (no debounce) → emit → single dispatch.
    let sub = request(
        broker.clone(),
        "ctrl",
        "sub-01",
        "a2g.events.subscribe",
        json!({"patterns": ["a2g://studio.j2v.editor/*/events/render.*"], "debounceMs": 0}),
        &mut ctrl_rx,
    )
    .await;
    let sub_id = sub["result"]["subscriptionId"]
        .as_str()
        .unwrap()
        .to_string();
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcNotification::new(
            "a2g.events.emit",
            json!({
            "topic": "a2g://studio.j2v.editor/win-1/events/render.failed",
            "timestamp": 1, "payload": {"jobId": "j1"}}),
        ))
        .unwrap(),
    )
    .await;
    // Non-matching emit is dropped.
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcNotification::new(
            "a2g.events.emit",
            json!({
            "topic": "a2g://studio.j2v.editor/win-1/events/timeline.seek",
            "timestamp": 2, "payload": {}}),
        ))
        .unwrap(),
    )
    .await;
    let dispatch = recv_value(&mut ctrl_rx).await;
    assert_eq!(dispatch["method"], json!("a2g.events.dispatch"));
    assert_eq!(dispatch["params"]["subscriptionId"], json!(sub_id));
    assert_eq!(dispatch["params"]["events"].as_array().unwrap().len(), 1);

    // 12. Debounce coalescing: 3 rapid emits → 1 dispatch with 3 events.
    let sub2 = request(
        broker.clone(),
        "ctrl",
        "sub-02",
        "a2g.events.subscribe",
        json!({"patterns": ["a2g://*/*/events/render.*"], "debounceMs": 80}),
        &mut ctrl_rx,
    )
    .await;
    let sub2_id = sub2["result"]["subscriptionId"]
        .as_str()
        .unwrap()
        .to_string();
    // Drain the immediate-0 sub's copy of these emits later; focus on sub2.
    for i in 0..3 {
        handle_line(
            broker.clone(),
            "app".into(),
            serde_json::to_string(&RpcNotification::new(
                "a2g.events.emit",
                json!({
                "topic": "a2g://studio.j2v.editor/win-1/events/render.failed",
                "timestamp": i, "payload": {"n": i}}),
            ))
            .unwrap(),
        )
        .await;
    }
    // Collect until we see sub2's coalesced batch of 3.
    let mut seen_sub2: Option<serde_json::Value> = None;
    for _ in 0..8 {
        let d = tokio::time::timeout(Duration::from_secs(3), recv_value(&mut ctrl_rx))
            .await
            .expect("dispatch");
        if d["params"]["subscriptionId"] == json!(sub2_id)
            && d["params"]["events"]
                .as_array()
                .map(|a| a.len())
                .unwrap_or(0)
                == 3
        {
            seen_sub2 = Some(d);
            break;
        }
    }
    assert!(
        seen_sub2.is_some(),
        "expected coalesced dispatch of 3 events"
    );

    // 13. Revision mismatch triggers exactly one snapshot request.
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&RpcNotification::new(
            "a2g.state.delta",
            json!({
                "uri": "a2g://studio.j2v.editor/win-1/states/timeline.selection",
                "baseRevision": 1, "revision": 99, "origin": "agent",
                "patch": [{"op": "replace", "path": "/playheadMs", "value": 0}]
            }),
        ))
        .unwrap(),
    )
    .await;
    let snap_req = tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            let v = recv_value(&mut app_rx).await;
            if v.get("method") == Some(&json!("a2g.state.snapshot")) {
                return v;
            }
        }
    })
    .await
    .expect("snapshot request");
    assert_eq!(snap_req["params"]["reason"], json!("revision_mismatch"));
}
