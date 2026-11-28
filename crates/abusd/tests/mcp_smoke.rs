//! MCP bridge smoke test (M1.5): 6 tools, stdout purity, deferred stub.

use abusd::broker::Broker;
use abusd::mcp::tools;

#[test]
fn eight_meta_tools_exact_names() {
    let names: Vec<_> = tools::meta_tools()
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
}

#[tokio::test]
async fn mcp_arrange_workspace_is_live() {
    let broker = Broker::new();
    let apps = tools::call_tool(
        broker.clone(),
        serde_json::json!({"name": "agentbus_list_apps", "arguments": {}}),
    )
    .await
    .unwrap();
    assert_eq!(apps["apps"].as_array().unwrap().len(), 0);
    // Empty tile (no slots) is a caller bug → -32602, never a fake success
    // and never the old deferred stub.
    let err = tools::call_tool(
        broker.clone(),
        serde_json::json!({"name": "agentbus_arrange_workspace", "arguments": {"layout": "grid-2x2"}}),
    )
    .await
    .expect_err("slot-less tile must error");
    assert_eq!(err["code"], serde_json::json!(-32602));
    // Snapshot store starts empty.
    let snaps = tools::call_tool(
        broker.clone(),
        serde_json::json!({"name": "agentbus_arrange_workspace", "arguments": {"action": "list_snapshots"}}),
    )
    .await
    .unwrap();
    assert_eq!(snaps["snapshots"], serde_json::json!([]));
    // Unknown snapshot → -32001.
    let err = tools::call_tool(
        broker,
        serde_json::json!({"name": "agentbus_arrange_workspace", "arguments": {"snapshotId": "nope"}}),
    )
    .await
    .expect_err("unknown snapshot must error");
    assert_eq!(err["code"], serde_json::json!(-32001));
}

#[tokio::test]
async fn mcp_read_state_round_trip_via_registry() {
    let broker = Broker::new();
    // Seed like a2g.session.register would.
    broker.states.insert(
        "a2g://demo/win-1/states/doc".to_string(),
        abusd::broker::state_cache::StateEntry {
            revision: 7,
            value: serde_json::json!({"t": 1}),
            dirty: false,
        },
    );
    broker.registry.insert(
        "a2g://demo/win-1".to_string(),
        abusd::broker::registry::ConnectedApp::new(
            a2g_protocol::AppInstanceManifest {
                protocol_version: "0.2.0".into(),
                app_id: "demo".into(),
                app_name: "Demo".into(),
                app_version: None,
                instance_id: "win-1".into(),
                pid: 1,
                window_title: "w".into(),
                focused: true,
                window_geometry: None,
                capabilities: a2g_protocol::Capabilities::default(),
            },
            "conn".into(),
            1,
            "attested_local".into(),
        ),
    );
    let out = tools::call_tool(
        broker,
        serde_json::json!({"name": "agentbus_read_state", "arguments": {"uri": "a2g://demo/win-1/states/doc"}}),
    )
    .await
    .unwrap();
    assert_eq!(out["revision"], serde_json::json!(7));
    // Unknown state → -32001 shaped as MCP error.
    let err = tools::call_tool(
        Broker::new(),
        serde_json::json!({"name": "agentbus_read_state", "arguments": {"uri": "a2g://demo/win-1/states/nope"}}),
    )
    .await
    .expect_err("unknown state must error");
    assert_eq!(err["code"], serde_json::json!(-32001));
}
