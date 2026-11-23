//! WS auth + origin + register matrix (M3.1).
//! Ephemeral port + isolated AGENTBUS_STATE_DIR; real TCP + tokio-tungstenite.

use std::time::Duration;

use abusd::broker::Broker;
use abusd::transport::ws::{
    bearer_matches, ensure_token, is_origin_allowed, parse_subprotocol_token, serve_ws,
};
use futures::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

fn unique_state_dir(tag: &str) -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix(&format!("agentbus-ws-{tag}-"))
        .tempdir()
        .expect("tempdir")
}

async fn start_server() -> (String, u16, tempfile::TempDir) {
    let dir = unique_state_dir("srv");
    std::env::set_var("AGENTBUS_STATE_DIR", dir.path());
    let (token, _) = ensure_token(None).expect("token");
    // Clear so parallel tests don't leak each other's dir.
    std::env::remove_var("AGENTBUS_STATE_DIR");
    let broker = Broker::new();
    let port = serve_ws(broker, 0, token.clone()).await.expect("serve");
    (token, port, dir)
}

#[test]
fn origin_allowlist_matrix() {
    assert!(is_origin_allowed(None));
    assert!(is_origin_allowed(Some("")));
    assert!(is_origin_allowed(Some("http://localhost:5173")));
    assert!(is_origin_allowed(Some("http://127.0.0.1:5173")));
    assert!(is_origin_allowed(Some("http://[::1]:5173")));
    assert!(is_origin_allowed(Some("tauri://localhost")));
    assert!(is_origin_allowed(Some("app://-")));
    assert!(is_origin_allowed(Some("app://anything-here")));
    assert!(!is_origin_allowed(Some("https://evil.example")));
    assert!(!is_origin_allowed(Some("http://evil.example:8080/x")));
    assert!(!is_origin_allowed(Some("https://localhost.evil.com")));
}

#[test]
fn subprotocol_and_bearer_helpers() {
    assert_eq!(
        parse_subprotocol_token("a2g.v1, token.abc123"),
        Some("abc123".to_string())
    );
    assert_eq!(
        parse_subprotocol_token("token.xyz , a2g.v1"),
        Some("xyz".to_string())
    );
    assert_eq!(parse_subprotocol_token("a2g.v1"), None);
    assert!(bearer_matches("Bearer secret", "secret"));
    assert!(!bearer_matches("Bearer wrong", "secret"));
    assert!(!bearer_matches("Basic secret", "secret"));
}

#[tokio::test]
async fn ws_no_token_rejected_401() {
    let (_token, port, _dir) = start_server().await;
    let url = format!("ws://127.0.0.1:{port}/v1/a2g");
    let req = url.into_client_request().unwrap();
    let res = tokio_tungstenite::connect_async(req).await;
    assert!(res.is_err(), "expected 401 without token, got ok");
    let err = format!("{res:?}");
    assert!(
        err.contains("401") || err.contains("Unauthorized"),
        "expected 401, got {err}"
    );
}

#[tokio::test]
async fn ws_wrong_token_rejected_401() {
    let (_token, port, _dir) = start_server().await;
    for req in [
        {
            let mut r = format!("ws://127.0.0.1:{port}/v1/a2g")
                .into_client_request()
                .unwrap();
            r.headers_mut()
                .insert("Authorization", "Bearer wrong-token".parse().unwrap());
            r
        },
        {
            let mut r = format!("ws://127.0.0.1:{port}/v1/a2g")
                .into_client_request()
                .unwrap();
            r.headers_mut().insert(
                "Sec-WebSocket-Protocol",
                "a2g.v1, token.wrong".parse().unwrap(),
            );
            r
        },
    ] {
        let res = tokio_tungstenite::connect_async(req).await;
        assert!(res.is_err(), "expected 401 for wrong token");
    }
}

#[tokio::test]
async fn ws_disallowed_origin_rejected_403() {
    let (token, port, _dir) = start_server().await;
    let mut req = format!("ws://127.0.0.1:{port}/v1/a2g")
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse().unwrap());
    req.headers_mut()
        .insert("Origin", "https://evil.example".parse().unwrap());
    let res = tokio_tungstenite::connect_async(req).await;
    assert!(res.is_err(), "expected 403 for evil origin");
    let err = format!("{res:?}");
    assert!(
        err.contains("403") || err.contains("Forbidden"),
        "expected 403, got {err}"
    );
}

#[tokio::test]
async fn ws_valid_bearer_plus_origin_registers() {
    let (token, port, _dir) = start_server().await;
    let mut req = format!("ws://127.0.0.1:{port}/v1/a2g")
        .into_client_request()
        .unwrap();
    req.headers_mut()
        .insert("Authorization", format!("Bearer {token}").parse().unwrap());
    req.headers_mut()
        .insert("Origin", "http://localhost:5173".parse().unwrap());
    let (mut ws, _) = tokio_tungstenite::connect_async(req)
        .await
        .expect("valid bearer + origin");
    let reg = serde_json::json!({
        "jsonrpc": "2.0", "id": "reg-ws-1", "method": "a2g.session.register",
        "params": {"manifest": {
            "protocolVersion": "0.2.0", "appId": "studio.j2v.editor",
            "appName": "J2V", "instanceId": "win-ws", "pid": 4242,
            "windowTitle": "WS", "focused": true,
            "capabilities": {"tools": [], "states": [], "events": []}
        }}
    });
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        serde_json::to_string(&reg).unwrap(),
    ))
    .await
    .unwrap();
    let v: serde_json::Value = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let msg = ws.next().await.expect("some").expect("ok");
            let val: serde_json::Value = match msg {
                tokio_tungstenite::tungstenite::Message::Text(t) => {
                    serde_json::from_str(&t).unwrap()
                }
                other => panic!("expected text, got {other:?}"),
            };
            if val.get("id") == Some(&serde_json::json!("reg-ws-1")) {
                return val;
            }
            // Skip heartbeat pings / other notifications.
        }
    })
    .await
    .expect("register reply");
    assert_eq!(v["result"]["registered"], serde_json::json!(true));
    assert_eq!(
        v["result"]["canonicalInstanceUri"],
        serde_json::json!("a2g://studio.j2v.editor/win-ws")
    );

    // apps.list over the same socket proves identical dispatch to IPC.
    let list =
        serde_json::json!({"jsonrpc":"2.0","id":"apps-ws-1","method":"a2g.apps.list","params":{}});
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        serde_json::to_string(&list).unwrap(),
    ))
    .await
    .unwrap();
    let v2: serde_json::Value = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let msg = ws.next().await.expect("some").expect("ok");
            let val: serde_json::Value = match msg {
                tokio_tungstenite::tungstenite::Message::Text(t) => {
                    serde_json::from_str(&t).unwrap()
                }
                other => panic!("expected text, got {other:?}"),
            };
            if val.get("id") == Some(&serde_json::json!("apps-ws-1")) {
                return val;
            }
        }
    })
    .await
    .expect("apps.list reply");
    assert_eq!(
        v2["result"]["apps"][0]["instanceUri"],
        serde_json::json!("a2g://studio.j2v.editor/win-ws")
    );
}

#[tokio::test]
async fn ws_subprotocol_auth_without_origin_succeeds() {
    let (token, port, _dir) = start_server().await;
    // Native-client path: no Origin, auth via subprotocol header.
    let mut req = format!("ws://127.0.0.1:{port}/v1/a2g")
        .into_client_request()
        .unwrap();
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        format!("a2g.v1, token.{token}").parse().unwrap(),
    );
    let (mut ws, resp) = tokio_tungstenite::connect_async(req)
        .await
        .expect("subprotocol auth");
    // Server echoes a2g.v1 when offered.
    let proto = resp
        .headers()
        .get("Sec-WebSocket-Protocol")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    assert!(
        proto.contains("a2g.v1"),
        "expected a2g.v1 subprotocol, got {proto:?}"
    );
    let ping =
        serde_json::json!({"jsonrpc":"2.0","id":"p1","method":"a2g.session.ping","params":{}});
    ws.send(tokio_tungstenite::tungstenite::Message::Text(
        serde_json::to_string(&ping).unwrap(),
    ))
    .await
    .unwrap();
    let v: serde_json::Value = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let msg = ws.next().await.expect("some").expect("ok");
            let val: serde_json::Value = match msg {
                tokio_tungstenite::tungstenite::Message::Text(t) => {
                    serde_json::from_str(&t).unwrap()
                }
                other => panic!("expected text, got {other:?}"),
            };
            if val.get("id") == Some(&serde_json::json!("p1")) {
                return val;
            }
        }
    })
    .await
    .expect("ping reply");
    assert_eq!(v["id"], serde_json::json!("p1"));
}

#[tokio::test]
async fn ws_tauri_and_app_origins_succeed() {
    let (token, port, _dir) = start_server().await;
    for origin in ["tauri://localhost", "app://-"] {
        let mut req = format!("ws://127.0.0.1:{port}/v1/a2g")
            .into_client_request()
            .unwrap();
        req.headers_mut()
            .insert("Authorization", format!("Bearer {token}").parse().unwrap());
        req.headers_mut().insert("Origin", origin.parse().unwrap());
        let (mut ws, _) = tokio_tungstenite::connect_async(req)
            .await
            .unwrap_or_else(|e| panic!("{origin} should succeed: {e:?}"));
        ws.close(None).await.ok();
    }
}
