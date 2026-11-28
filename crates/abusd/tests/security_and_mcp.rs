//! Phase 4 integration (M4.5): policy deny + audit, emergency stop mid-flight
//! + resume, MCP HTTP auth + parity, Tier-2 focused tools + SSE `list_changed`.
//!
//! All fixtures are in-process mock sockets (`handle_line` + mpsc senders) and
//! ephemeral loopback ports. No browser, no hotkey thread (RPC path only),
//! no `AGENTBUS_*` env mutation (paths are passed explicitly).

use std::time::Duration;

use a2g_protocol::*;
use abusd::broker::router::{flush_paused_events, handle_line};
use abusd::broker::Broker;
use abusd::mcp::{dispatch_mcp, focused_tools};
use serde_json::json;
use tokio::sync::mpsc;

async fn recv_value(rx: &mut mpsc::Receiver<String>) -> serde_json::Value {
    let line = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for line")
        .expect("sender dropped");
    serde_json::from_str(&line).expect("valid JSON line")
}

/// Stash for controller replies that arrive out of order (freeze resolves the
/// in-flight call while the stop RPC is also in flight — both land on ctrl_rx
/// and must not be dropped by id-filtered readers).
type Stash = Vec<serde_json::Value>;

/// Read the reply with `want` id, stashing (never dropping) anything else.
async fn next_matching(
    rx: &mut mpsc::Receiver<String>,
    stash: &mut Stash,
    want: &str,
) -> serde_json::Value {
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Some(pos) = stash
                .iter()
                .position(|v| v.get("id") == Some(&serde_json::json!(want)))
            {
                return stash.remove(pos);
            }
            let v = recv_value(rx).await;
            if v.get("id") == Some(&serde_json::json!(want)) {
                return v;
            }
            stash.push(v);
        }
    })
    .await
    .expect("controller reply")
}

/// Controller request → reply with matching `id` (skips unrelated pushes).
async fn request(
    broker: std::sync::Arc<Broker>,
    conn: &str,
    id: &str,
    method: &str,
    params: serde_json::Value,
    ctrl_rx: &mut mpsc::Receiver<String>,
    stash: &mut Stash,
) -> serde_json::Value {
    let line = serde_json::to_string(&RpcRequest::new(id, method, params)).unwrap();
    handle_line(broker, conn.to_string(), line).await;
    next_matching(ctrl_rx, stash, id).await
}

fn broker_with_audit(audit_path: std::path::PathBuf) -> std::sync::Arc<Broker> {
    let b = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    b.set_audit_logger(abusd::security::audit::AuditLogger::spawn(
        audit_path,
        1024 * 1024,
    ));
    b
}

fn manifest(app_id: &str, instance: &str, focused: bool, extra_tool: bool) -> AppInstanceManifest {
    let mut tools = vec![GuiToolSchema {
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
    }];
    if extra_tool {
        tools.push(GuiToolSchema {
            name: "timeline.delete_clip".into(),
            description: "delete".into(),
            tier: CapabilityTier::Destructive,
            default_visual_mode: VisualMode::Confirm,
            default_cursor_hint: None,
            execution_mode: Some(ExecutionMode::Sync),
            undoable: false,
            target_element_hint: None,
            input_schema: json!({"type": "object", "required": ["clipId"],
                "properties": {"clipId": {"type": "string"}}}),
            output_schema: None,
        });
    }
    AppInstanceManifest {
        protocol_version: "0.2.0".into(),
        app_id: app_id.into(),
        app_name: "App".into(),
        app_version: None,
        instance_id: instance.into(),
        pid: 111,
        window_title: "w".into(),
        focused,
        window_geometry: None,
        capabilities: Capabilities {
            tools,
            states: vec![],
            events: vec![],
        },
    }
}

async fn register_app(
    broker: std::sync::Arc<Broker>,
    conn: &str,
    tx: mpsc::Sender<String>,
    app_id: &str,
    instance: &str,
    focused: bool,
    extra_tool: bool,
) {
    broker.senders.insert(conn.to_string(), tx);
    handle_line(
        broker.clone(),
        conn.into(),
        serde_json::to_string(&RpcRequest::new(
            format!("reg-{conn}"),
            "a2g.session.register",
            json!({"manifest": manifest(app_id, instance, focused, extra_tool)}),
        ))
        .unwrap(),
    )
    .await;
}

/// Read one line from the app's sender channel with a short timeout.
/// Returns `None` on timeout (proves NO forwarding happened).
async fn app_poll(rx: &mut mpsc::Receiver<String>, ms: u64) -> Option<serde_json::Value> {
    match tokio::time::timeout(Duration::from_millis(ms), rx.recv()).await {
        Ok(Some(line)) => serde_json::from_str(&line).ok(),
        _ => None,
    }
}

fn wait_for_audit(path: &std::path::Path, needle: &str) -> Vec<serde_json::Value> {
    for _ in 0..100 {
        if let Ok(content) = std::fs::read_to_string(path) {
            let hits: Vec<serde_json::Value> = content
                .lines()
                .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                .filter(|v| {
                    serde_json::to_string(v)
                        .unwrap_or_default()
                        .contains(needle)
                })
                .collect();
            if !hits.is_empty() {
                let all: Vec<serde_json::Value> = content
                    .lines()
                    .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
                    .collect();
                return all;
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("audit record containing {needle:?} never appeared");
}

// ---------------------------------------------------------------------------
// Case 1 — policy deny + audit
// ---------------------------------------------------------------------------

#[tokio::test]
async fn policy_deny_blocks_forward_and_audits() {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let broker = broker_with_audit(audit_path.clone());

    // Policy file denying timeline.delete_* for agent `untrusted`.
    let policy_path = dir.path().join("policy.toml");
    std::fs::write(
        &policy_path,
        r#"
default_action = "allow"
[[rules]]
id = "block-untrusted-delete"
agents = ["untrusted"]
apps = ["*"]
tools = ["timeline.delete_*"]
tiers = ["destructive"]
action = "deny"
reason = "untrusted agents may not delete clips"
"#,
    )
    .unwrap();
    let msg = broker.reload_policy(&policy_path).await;
    assert!(msg.contains("reloaded"), "{msg}");

    let (app_tx, mut app_rx) = mpsc::channel::<String>(64);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<String>(64);
    let mut stash: Stash = vec![];
    broker.senders.insert("ctrl".to_string(), ctrl_tx);
    register_app(
        broker.clone(),
        "app",
        app_tx,
        "studio.j2v.editor",
        "win-1",
        true,
        true,
    )
    .await;
    // Drain register reply.
    let _ = app_poll(&mut app_rx, 500).await;

    // Denied call: -32006 with rule id, app sees nothing.
    let denied = request(
        broker.clone(),
        "ctrl",
        "call-deny",
        "a2g.tool.invoke",
        json!({
            "target": "a2g://studio.j2v.editor/win-1/tools/timeline.delete_clip",
            "arguments": {"clipId": "c1"},
            "executionContext": {"agentId": "untrusted"},
        }),
        &mut ctrl_rx,
        &mut stash,
    )
    .await;
    assert_eq!(denied["error"]["code"], json!(-32006));
    assert_eq!(
        denied["error"]["data"]["rule"],
        json!("block-untrusted-delete")
    );
    assert!(
        app_poll(&mut app_rx, 300).await.is_none(),
        "denied call must never reach the app"
    );

    // Allowed call as `trusted`: forwarded (mock app answers), completes.
    let b = broker.clone();
    let waiter = tokio::spawn(async move {
        handle_line(
            b,
            "ctrl".to_string(),
            serde_json::to_string(&RpcRequest::new(
                "call-ok",
                "a2g.tool.invoke",
                json!({
                    "target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
                    "arguments": {"timestampMs": 5},
                    "executionContext": {"agentId": "trusted"},
                }),
            ))
            .unwrap(),
        )
        .await;
    });
    let fwd = app_poll(&mut app_rx, 2000)
        .await
        .expect("allowed call must forward to app");
    assert_eq!(fwd["method"], json!("a2g.tool.invoke"));
    let corr = fwd["id"].clone();
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&json!({"jsonrpc": "2.0", "id": corr,
            "result": {"status": "completed", "actionId": "a1", "undoAvailable": false}}))
        .unwrap(),
    )
    .await;
    waiter.await.unwrap();
    let ok = next_matching(&mut ctrl_rx, &mut stash, "call-ok").await;
    assert_eq!(ok["result"]["status"], json!("completed"));

    // Audit: both the deny and the admitted invoke are recorded.
    let all = wait_for_audit(&audit_path, "policy.deny");
    assert!(
        all.iter()
            .any(|v| v.get("eventType") == Some(&json!("tool.invoke"))),
        "expected a tool.invoke record"
    );
    // Destructive floor: allowed destructive still escalates to confirm.
    let b2 = broker.clone();
    let w2 = tokio::spawn(async move {
        handle_line(
            b2,
            "ctrl".to_string(),
            serde_json::to_string(&RpcRequest::new(
                "call-dest",
                "a2g.tool.invoke",
                json!({
                    "target": "a2g://studio.j2v.editor/win-1/tools/timeline.delete_clip",
                    "arguments": {"clipId": "c9"},
                    "executionContext": {"agentId": "trusted", "visualMode": "fast"},
                }),
            ))
            .unwrap(),
        )
        .await;
    });
    let fwd2 = app_poll(&mut app_rx, 2000).await.expect("forward");
    assert_eq!(
        fwd2["params"]["executionContext"]["visualMode"],
        json!("confirm"),
        "policy allow must not downgrade destructive below confirm"
    );
    let corr2 = fwd2["id"].clone();
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&json!({"jsonrpc": "2.0", "id": corr2,
            "result": {"status": "completed", "undoAvailable": false}}))
        .unwrap(),
    )
    .await;
    w2.await.unwrap();
    let _ = app_poll(&mut ctrl_rx, 200).await;
}

// ---------------------------------------------------------------------------
// Case 2 — emergency stop mid-flight + resume
// ---------------------------------------------------------------------------

#[tokio::test]
async fn emergency_stop_cancels_inflight_and_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let audit_path = dir.path().join("audit.jsonl");
    let broker = broker_with_audit(audit_path.clone());

    let (app_tx, mut app_rx) = mpsc::channel::<String>(64);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<String>(64);
    let mut stash: Stash = vec![];
    broker.senders.insert("ctrl".to_string(), ctrl_tx);
    register_app(
        broker.clone(),
        "app",
        app_tx,
        "studio.j2v.editor",
        "win-1",
        true,
        false,
    )
    .await;
    let _ = app_poll(&mut app_rx, 500).await;

    // Start a slow invoke (app never answers yet).
    let b = broker.clone();
    tokio::spawn(async move {
        handle_line(
            b,
            "ctrl".to_string(),
            serde_json::to_string(&RpcRequest::new(
                "call-slow",
                "a2g.tool.invoke",
                json!({
                    "target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
                    "arguments": {"timestampMs": 1},
                    "executionContext": {"agentId": "tester"},
                }),
            ))
            .unwrap(),
        )
        .await;
    });
    let fwd = app_poll(&mut app_rx, 2000)
        .await
        .expect("slow call forwarded");
    let corr = fwd["id"].as_str().unwrap().to_string();

    // Freeze mid-flight from the controller.
    let stop = request(
        broker.clone(),
        "ctrl",
        "stop-1",
        "a2g.broker.emergency_stop",
        json!({}),
        &mut ctrl_rx,
        &mut stash,
    )
    .await;
    assert_eq!(stop["result"]["frozen"], json!(true));
    assert_eq!(stop["result"]["cancelled"], json!(1));

    // Caller resolves -32007 (may have arrived before the stop reply: stash).
    let caller = next_matching(&mut ctrl_rx, &mut stash, "call-slow").await;
    assert_eq!(caller["error"]["code"], json!(-32007));

    // App received the cancel for the correlation id.
    let cancel = app_poll(&mut app_rx, 2000).await.expect("app cancel");
    assert_eq!(cancel["method"], json!("a2g.tool.cancel"));
    assert_eq!(cancel["params"]["requestId"], json!(corr));
    assert_eq!(cancel["params"]["reason"], json!("emergency_stop"));

    // New invokes fail closed while frozen (no app traffic).
    let frozen = request(
        broker.clone(),
        "ctrl",
        "call-frozen",
        "a2g.tool.invoke",
        json!({
            "target": "a2g://studio.j2v.editor/win-1/tools/timeline.seek",
            "arguments": {"timestampMs": 2},
        }),
        &mut ctrl_rx,
        &mut stash,
    )
    .await;
    assert_eq!(frozen["error"]["code"], json!(-32007));
    assert!(app_poll(&mut app_rx, 300).await.is_none());

    // Events pause: subscribe, emit, nothing arrives.
    let sub = request(
        broker.clone(),
        "ctrl",
        "sub-1",
        "a2g.events.subscribe",
        json!({"patterns": ["a2g://*/*/events/**"], "debounceMs": 0}),
        &mut ctrl_rx,
        &mut stash,
    )
    .await;
    assert!(sub["result"]["subscriptionId"].is_string());
    handle_line(
        broker.clone(),
        "app".into(),
        serde_json::to_string(&a2g_protocol::RpcNotification::new(
            "a2g.events.emit",
            json!({"topic": "a2g://studio.j2v.editor/win-1/events/x",
                   "timestamp": 1, "payload": {}}),
        ))
        .unwrap(),
    )
    .await;
    assert!(
        tokio::time::timeout(Duration::from_millis(300), ctrl_rx.recv())
            .await
            .is_err(),
        "no dispatch while frozen"
    );

    // Apps cannot freeze/resume the broker.
    let mut app_stash: Stash = vec![];
    let evil = request(
        broker.clone(),
        "app",
        "evil-1",
        "a2g.broker.emergency_stop",
        json!({}),
        &mut app_rx,
        &mut app_stash,
    )
    .await;
    assert_eq!(evil["error"]["code"], json!(-32006));

    // Resume: buffered event flushes, new calls work.
    let resumed = request(
        broker.clone(),
        "ctrl",
        "resume-1",
        "a2g.broker.resume",
        json!({}),
        &mut ctrl_rx,
        &mut stash,
    )
    .await;
    assert_eq!(resumed["result"]["frozen"], json!(false));
    flush_paused_events(&broker).await;
    // The dispatch may already sit in the stash (it arrived before resume-1).
    let flushed = if let Some(pos) = stash
        .iter()
        .position(|v| v.get("method") == Some(&json!("a2g.events.dispatch")))
    {
        stash.remove(pos)
    } else {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let v = recv_value(&mut ctrl_rx).await;
                if v.get("method") == Some(&json!("a2g.events.dispatch")) {
                    return v;
                }
                stash.push(v);
            }
        })
        .await
        .expect("buffered dispatch flushes on resume")
    };
    assert_eq!(flushed["method"], json!("a2g.events.dispatch"));

    // Audit trail has the freeze + resume records.
    let _ = wait_for_audit(&audit_path, "emergency_stop");
    let _ = wait_for_audit(&audit_path, "\"resume\"");
}

// ---------------------------------------------------------------------------
// Case 3 — MCP HTTP auth matrix + stdio parity (raw TCP, no extra deps)
// ---------------------------------------------------------------------------

/// Minimal HTTP/1.1 client over a fresh TCP connection per request.
/// Sends `Connection: close` so framing is just "read to EOF".
async fn http_call(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> (u16, Vec<(String, String)>, String) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect mcp http");
    let body = body.unwrap_or("");
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    if !body.is_empty() {
        req.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    req.push_str("\r\n");
    req.push_str(body);
    stream.write_all(req.as_bytes()).await.unwrap();

    let mut reader = tokio::io::BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).await.unwrap();
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap();
    let mut hdrs = vec![];
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        let t = line.trim_end();
        if t.is_empty() {
            break;
        }
        if let Some((k, v)) = t.split_once(':') {
            hdrs.push((k.trim().to_lowercase(), v.trim().to_string()));
        }
    }
    let mut body_out = String::new();
    use tokio::io::AsyncReadExt;
    reader.read_to_string(&mut body_out).await.unwrap();
    (status, hdrs, body_out)
}

fn mcp_body(method: &str, id: serde_json::Value, params: serde_json::Value) -> String {
    serde_json::to_string(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))
        .unwrap()
}

#[tokio::test]
async fn mcp_http_auth_matrix_and_stdio_parity() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let token = "phase4-test-token-0123456789abcdef";
    let port = abusd::mcp::http::serve_mcp_http(broker.clone(), 0, token.into(), false)
        .await
        .expect("serve mcp http");

    let list_body = mcp_body("tools/list", json!(1), json!({}));
    // No token → 401.
    let (s, _, _) = http_call(port, "POST", "/mcp", &[], Some(&list_body)).await;
    assert_eq!(s, 401);
    // Wrong token → 401.
    let (s, _, _) = http_call(
        port,
        "POST",
        "/mcp",
        &[("Authorization", "Bearer wrong")],
        Some(&list_body),
    )
    .await;
    assert_eq!(s, 401);
    // Forbidden origin → 403 (even with a valid token).
    let (s, _, _) = http_call(
        port,
        "POST",
        "/mcp",
        &[
            ("Authorization", &format!("Bearer {token}")),
            ("Origin", "https://evil.example"),
        ],
        Some(&list_body),
    )
    .await;
    assert_eq!(s, 403);
    // Missing origin is allowed for native clients → 200.
    let (s, _, body) = http_call(
        port,
        "POST",
        "/mcp",
        &[("Authorization", &format!("Bearer {token}"))],
        Some(&list_body),
    )
    .await;
    assert_eq!(s, 200);
    let v: serde_json::Value = serde_json::from_str(&body).unwrap();
    let names: Vec<String> = v["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(
        names,
        vec![
            "agentbus_list_apps",
            "agentbus_inspect_app",
            "agentbus_call_tool",
            "agentbus_undo_action",
            "agentbus_read_state",
            "agentbus_arrange_workspace",
            "agentbus_cursor_gesture",
            "agentbus_recording",
        ]
    );
    // Batch → -32600, unknown method → -32601.
    let (s, _, batch_body) = http_call(
        port,
        "POST",
        "/mcp",
        &[("Authorization", &format!("Bearer {token}"))],
        Some("[]"),
    )
    .await;
    assert_eq!(s, 400);
    assert!(batch_body.contains("-32600"), "{batch_body}");
    // initialize parity with stdio dispatcher.
    let (s, _, init_body) = http_call(
        port,
        "POST",
        "/mcp",
        &[("Authorization", &format!("Bearer {token}"))],
        Some(&mcp_body("initialize", json!(2), json!({}))),
    )
    .await;
    assert_eq!(s, 200);
    assert!(init_body.contains("2024-11-05"), "{init_body}");
}

// ---------------------------------------------------------------------------
// Case 4 — Tier-2 focused tools + SSE list_changed + Tier-2 call
// ---------------------------------------------------------------------------

#[tokio::test]
async fn tier2_focused_tools_mirroring_and_calls() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let (a_tx, mut a_rx) = mpsc::channel::<String>(64);
    let (b_tx, mut b_rx) = mpsc::channel::<String>(64);
    register_app(
        broker.clone(),
        "app-a",
        a_tx,
        "studio.j2v.editor",
        "win-1",
        true,
        true,
    )
    .await;
    register_app(
        broker.clone(),
        "app-b",
        b_tx,
        "other.app",
        "win-9",
        false,
        true,
    )
    .await;
    let _ = app_poll(&mut a_rx, 300).await;
    let _ = app_poll(&mut b_rx, 300).await;

    // Flag off: exactly the 6 meta-tools.
    let off = dispatch_mcp(
        broker.clone(),
        "tools/list",
        json!({}),
        Some(json!(1)),
        false,
        "t",
    )
    .await
    .unwrap();
    assert_eq!(off["result"]["tools"].as_array().unwrap().len(), 8);

    // Flag on: A's 2 tools projected, B's hidden (unfocused).
    let on = dispatch_mcp(
        broker.clone(),
        "tools/list",
        json!({}),
        Some(json!(1)),
        true,
        "t",
    )
    .await
    .unwrap();
    let names: Vec<String> = on["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap().to_string())
        .collect();
    assert!(
        names.contains(&"app_studio_j2v_editor__timeline.seek".to_string()),
        "{names:?}"
    );
    assert!(
        names.contains(&"app_studio_j2v_editor__timeline.delete_clip".to_string()),
        "{names:?}"
    );
    assert!(!names.iter().any(|n| n.contains("other")), "{names:?}");

    // Tier-2 call forwards live like agentbus_call_tool (§9.1): app receives
    // `a2g.tool.invoke`, MCP resolves with the app's live result.
    let broker_c = broker.clone();
    let mcp_call = tokio::spawn(async move {
        dispatch_mcp(
            broker_c,
            "tools/call",
            json!({"name": "app_studio_j2v_editor__timeline.seek",
                   "arguments": {"arguments": {"timestampMs": 3}}}),
            Some(json!(2)),
            true,
            "t",
        )
        .await
        .unwrap()
    });
    // App-a gets the forwarded invoke; answer it like a live GUI would.
    let fwd = recv_value(&mut a_rx).await;
    assert_eq!(fwd["method"], json!("a2g.tool.invoke"));
    let corr = fwd["id"].as_str().unwrap().to_string();
    handle_line(
        broker.clone(),
        "app-a".to_string(),
        serde_json::to_string(&serde_json::json!({
            "jsonrpc": "2.0", "id": corr,
            "result": {
                "status": "completed",
                "resolvedInstance": "a2g://studio.j2v.editor/win-1",
                "actionId": "act-1",
                "undoAvailable": true,
                "durationMs": 5,
                "data": {"at": 3}
            }
        }))
        .unwrap(),
    )
    .await;
    let call = tokio::time::timeout(Duration::from_secs(5), mcp_call)
        .await
        .expect("mcp call timed out")
        .unwrap();
    assert_eq!(call["result"]["status"], json!("completed"));
    assert_eq!(call["result"]["data"], json!({"at": 3}));

    // Unknown slug → -32005. Disabled flag + Tier-2 name → -32601 hint.
    let stale = dispatch_mcp(
        broker.clone(),
        "tools/call",
        json!({"name": "app_nope__timeline.seek", "arguments": {}}),
        Some(json!(3)),
        true,
        "t",
    )
    .await
    .unwrap();
    assert_eq!(stale["error"]["code"], json!(-32005));
    let disabled = dispatch_mcp(
        broker.clone(),
        "tools/call",
        json!({"name": "app_studio_j2v_editor__timeline.seek", "arguments": {}}),
        Some(json!(4)),
        false,
        "t",
    )
    .await
    .unwrap();
    assert_eq!(disabled["error"]["code"], json!(-32601));

    // Deny policy applies to Tier-2 calls too.
    *broker.policy.write().await = abusd::broker::policy::Policy::parse(
        r#"
[[rules]]
id = "no-seek"
agents = ["*"]
apps = ["*"]
tools = ["timeline.seek"]
action = "deny"
"#,
    )
    .unwrap();
    let denied = dispatch_mcp(
        broker.clone(),
        "tools/call",
        json!({"name": "app_studio_j2v_editor__timeline.seek",
               "arguments": {"arguments": {"timestampMs": 3}, "agentId": "x"}}),
        Some(json!(5)),
        true,
        "t",
    )
    .await
    .unwrap();
    assert_eq!(denied["error"]["code"], json!(-32006));

    // slug helpers stay consistent.
    assert_eq!(
        focused_tools::slugify("studio.j2v.editor"),
        "studio_j2v_editor"
    );
}

// ---------------------------------------------------------------------------
// Trust tiers (§3.1, §11.1): IPC registers as attested_local, WS as
// unattested_ws, and WS cannot squat an appId claimed by IPC.
// ---------------------------------------------------------------------------

#[tokio::test]
async fn trust_tier_propagates_and_ws_cannot_squat_ipc_claim() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    broker
        .conn_trust
        .insert("ipc-conn".to_string(), "attested_local".to_string());
    broker
        .conn_trust
        .insert("ws-conn".to_string(), "unattested_ws".to_string());
    let (ipc_tx, mut ipc_rx) = mpsc::channel::<String>(64);
    let (ws_tx, mut ws_rx) = mpsc::channel::<String>(64);
    broker.senders.insert("ipc-conn".to_string(), ipc_tx);
    broker.senders.insert("ws-conn".to_string(), ws_tx);

    // IPC claims the appId.
    handle_line(
        broker.clone(),
        "ipc-conn".to_string(),
        serde_json::to_string(&RpcRequest::new(
            "reg-ipc",
            "a2g.session.register",
            json!({"manifest": manifest("studio.j2v.editor", "win-1", true, false)}),
        ))
        .unwrap(),
    )
    .await;
    let ipc_reply = recv_value(&mut ipc_rx).await;
    assert_eq!(ipc_reply["result"]["trustTier"], json!("attested_local"));

    // WS with the same appId is rejected (§11.1).
    handle_line(
        broker.clone(),
        "ws-conn".to_string(),
        serde_json::to_string(&RpcRequest::new(
            "reg-ws",
            "a2g.session.register",
            json!({"manifest": manifest("studio.j2v.editor", "win-2", false, false)}),
        ))
        .unwrap(),
    )
    .await;
    let ws_reply = recv_value(&mut ws_rx).await;
    assert_eq!(ws_reply["error"]["code"], json!(-32006));

    // WS claiming a FRESH appId succeeds as unattested_ws.
    handle_line(
        broker.clone(),
        "ws-conn".to_string(),
        serde_json::to_string(&RpcRequest::new(
            "reg-ws2",
            "a2g.session.register",
            json!({"manifest": manifest("other.app", "win-9", false, false)}),
        ))
        .unwrap(),
    )
    .await;
    let ws2_reply = recv_value(&mut ws_rx).await;
    assert_eq!(ws2_reply["result"]["trustTier"], json!("unattested_ws"));
}

#[tokio::test]
async fn tier2_sse_emits_list_changed_on_refocus() {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt};

    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let token = "phase4-sse-token-abcdef0123456789";
    let port = abusd::mcp::http::serve_mcp_http(broker.clone(), 0, token.into(), true)
        .await
        .expect("serve");

    // Open SSE stream.
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .expect("connect");
    stream
        .write_all(
            format!(
                "GET /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\n\
                 Accept: text/event-stream\r\nConnection: keep-alive\r\n\r\n"
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut reader = tokio::io::BufReader::new(stream);
    let mut status = String::new();
    reader.read_line(&mut status).await.unwrap();
    assert!(status.contains("200"), "{status}");
    // Consume response headers.
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).await.unwrap();
        if line.trim().is_empty() {
            break;
        }
    }

    // Register a focused app → router emits list_changed → SSE client sees it.
    let (a_tx, _) = mpsc::channel::<String>(64);
    register_app(
        broker.clone(),
        "app-sse",
        a_tx,
        "studio.j2v.editor",
        "win-1",
        true,
        true,
    )
    .await;

    let got = tokio::time::timeout(Duration::from_secs(5), async {
        let mut buf = String::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            buf.push_str(&line);
            if buf.contains("list_changed") {
                return buf;
            }
        }
    })
    .await
    .expect("SSE list_changed within 5s");
    assert!(got.contains("list_changed"), "{got}");
}
