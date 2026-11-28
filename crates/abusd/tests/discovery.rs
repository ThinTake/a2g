//! Discovery RPCs (Phase 2 gap closure): `a2g.apps.list`, `a2g.apps.inspect`
//! (exact, `@focused`, bare appId, unknown → `-32005`), and the Phase-5
//! deferred window/workspace stubs. In-memory dispatch via `handle_line`,
//! same pattern as `e2e_ipc.rs`.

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

async fn request(
    broker: std::sync::Arc<Broker>,
    conn: &str,
    id: &str,
    method: &str,
    params: serde_json::Value,
    ctrl_rx: &mut mpsc::Receiver<String>,
) -> serde_json::Value {
    let line = serde_json::to_string(&RpcRequest::new(id, method, params)).unwrap();
    handle_line(broker, conn.to_string(), line).await;
    // handle_request spawns its own task; read until our id arrives.
    loop {
        let v = recv_value(ctrl_rx).await;
        if v.get("id") == Some(&json!(id)) {
            return v;
        }
    }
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
                input_schema: json!({"type": "object"}),
                output_schema: None,
            }],
            states: vec![StateMountSchema {
                name: "timeline.selection".into(),
                uri: "a2g://studio.j2v.editor/win-1/states/timeline.selection".into(),
                description: "sel".into(),
                schema: json!({"type": "object"}),
                revision: 14,
                initial_snapshot: json!({"playheadMs": 2400}),
            }],
            events: vec![],
        },
    }
}

#[tokio::test]
async fn discovery_list_inspect_and_window_live() {
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let (app_tx, mut app_rx) = mpsc::channel::<String>(64);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<String>(64);
    broker.senders.insert("app".to_string(), app_tx);
    broker.senders.insert("ctrl".to_string(), ctrl_tx);

    // Register.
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

    // apps.list projects the registry.
    let list = request(
        broker.clone(),
        "ctrl",
        "apps-1",
        "a2g.apps.list",
        json!({}),
        &mut ctrl_rx,
    )
    .await;
    let apps = list["result"]["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(
        apps[0]["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );
    assert_eq!(apps[0]["toolCount"], json!(1));
    assert_eq!(apps[0]["stateCount"], json!(1));
    assert_eq!(apps[0]["pid"], json!(34912));

    // apps.inspect: exact canonical URI.
    let insp = request(
        broker.clone(),
        "ctrl",
        "insp-1",
        "a2g.apps.inspect",
        json!({"instanceUri": "a2g://studio.j2v.editor/win-1"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(
        insp["result"]["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );
    assert_eq!(insp["result"]["tools"][0]["name"], json!("timeline.seek"));

    // apps.inspect: @focused alias resolves broker-side.
    let insp_f = request(
        broker.clone(),
        "ctrl",
        "insp-2",
        "a2g.apps.inspect",
        json!({"instanceUri": "a2g://studio.j2v.editor/@focused"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(
        insp_f["result"]["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );

    // apps.inspect: bare appId falls back to the focused instance.
    let insp_b = request(
        broker.clone(),
        "ctrl",
        "insp-3",
        "a2g.apps.inspect",
        json!({"instanceUri": "studio.j2v.editor"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(
        insp_b["result"]["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );

    // apps.inspect: unknown instance → -32005.
    let insp_x = request(
        broker.clone(),
        "ctrl",
        "insp-4",
        "a2g.apps.inspect",
        json!({"instanceUri": "a2g://nope.app/win-9"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(insp_x["error"]["code"], json!(-32005));

    // Window/workspace are live (Phase 5), never a fake success.
    // The registered app uses a fake pid (no real HWND): snap fails honestly
    // with -32008 on every platform (NotFound on Windows, stub elsewhere).
    let snap = request(
        broker.clone(),
        "ctrl",
        "w-1",
        "a2g.window.snap",
        json!({"instance": "a2g://studio.j2v.editor/win-1", "zone": "left-half"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(snap["error"]["code"], json!(-32008));

    // Single-slot main-and-stack needs ≥2 windows: -32602 on Windows (live
    // engine runs before any OS call), -32008 on the non-Windows stub
    // (display enumeration fails first).
    let tile = request(
        broker.clone(),
        "ctrl",
        "w-2",
        "a2g.workspace.tile",
        json!({"preset": "main-and-stack", "instances": ["a2g://studio.j2v.editor/win-1"]}),
        &mut ctrl_rx,
    )
    .await;
    #[cfg(windows)]
    assert_eq!(tile["error"]["code"], json!(-32602));
    #[cfg(not(windows))]
    assert_eq!(tile["error"]["code"], json!(-32008));

    // Unknown snapshot → -32001 everywhere.
    let restore = request(
        broker.clone(),
        "ctrl",
        "w-3",
        "a2g.workspace.restore",
        json!({"snapshot": "pre-agent-session"}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(restore["error"]["code"], json!(-32001));

    // Snapshot store starts empty; display list is live on Windows.
    let snaps = request(
        broker.clone(),
        "ctrl",
        "w-4",
        "a2g.workspace.list_snapshots",
        json!({}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(snaps["result"]["snapshots"], json!([]));

    let displays = request(
        broker.clone(),
        "ctrl",
        "w-5",
        "a2g.window.list_displays",
        json!({}),
        &mut ctrl_rx,
    )
    .await;
    #[cfg(windows)]
    assert!(!displays["result"]["displays"]
        .as_array()
        .unwrap()
        .is_empty());
    #[cfg(not(windows))]
    assert_eq!(displays["error"]["code"], json!(-32008));

    // Unknown method still → -32601.
    let unk = request(
        broker.clone(),
        "ctrl",
        "unk-1",
        "a2g.nope.method",
        json!({}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(unk["error"]["code"], json!(-32601));
}

#[tokio::test]
async fn stale_socket_disconnect_keeps_reregistered_owner() {
    // Repro: two WS sockets for the same instance (reconnect ghost); the
    // stale socket's disconnect must not purge the live owner's registration.
    // Otherwise `apps ls` is empty + invoke fails -32005 while events.emit
    // from the live socket keeps flowing.
    use abusd::broker::router::on_disconnect;

    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let (app_tx, mut app_rx) = mpsc::channel::<String>(64);
    let (app2_tx, mut app2_rx) = mpsc::channel::<String>(64);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<String>(64);
    broker.senders.insert("app".to_string(), app_tx);
    broker.senders.insert("app2".to_string(), app2_tx);
    broker.senders.insert("ctrl".to_string(), ctrl_tx);

    let reg_line = serde_json::to_string(&RpcRequest::new(
        "reg-01",
        "a2g.session.register",
        json!({"manifest": manifest()}),
    ))
    .unwrap();
    handle_line(broker.clone(), "app".into(), reg_line.clone()).await;
    // Drain app's register reply.
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let v = recv_value(&mut app_rx).await;
            if v.get("id") == Some(&json!("reg-01")) {
                break;
            }
        }
    })
    .await
    .expect("first register reply");

    // Same instance re-registers on a second socket (reconnect).
    handle_line(broker.clone(), "app2".into(), reg_line).await;
    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let v = recv_value(&mut app2_rx).await;
            if v.get("id") == Some(&json!("reg-01")) {
                return v;
            }
        }
    })
    .await
    .expect("second register reply");

    // Stale first socket drops: owner (app2) must survive.
    on_disconnect(broker.clone(), "app").await;
    let list = request(
        broker.clone(),
        "ctrl",
        "apps-stale",
        "a2g.apps.list",
        json!({}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(list["result"]["apps"].as_array().unwrap().len(), 1);
    assert_eq!(
        list["result"]["apps"][0]["instanceUri"],
        json!("a2g://studio.j2v.editor/win-1")
    );

    // Owner drops: now it purges.
    on_disconnect(broker.clone(), "app2").await;
    let list2 = request(
        broker.clone(),
        "ctrl",
        "apps-gone",
        "a2g.apps.list",
        json!({}),
        &mut ctrl_rx,
    )
    .await;
    assert_eq!(list2["result"]["apps"].as_array().unwrap().len(), 0);
}
