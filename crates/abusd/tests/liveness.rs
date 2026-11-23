//! Liveness sweep (M3.6 fix): idle-but-answering connections survive,
//! silent ones are purged. Regression test for "apps ls empty + -32005 while
//! events still flow" on quiet tabs: the old notification ping was dropped by
//! SDK routers, so a connection went stale ~15s after its last message.

use std::time::{Duration, Instant};

use abusd::broker::router::handle_line;
use abusd::broker::Broker;
use abusd::server::sweep_once;
use serde_json::json;

fn register_line() -> String {
    serde_json::to_string(&serde_json::json!({
        "jsonrpc": "2.0", "id": "reg-01", "method": "a2g.session.register",
        "params": {"manifest": {
            "protocolVersion": "0.2.0", "appId": "studio.j2v.editor",
            "appName": "J2V", "instanceId": "win-1", "pid": 7,
            "windowTitle": "t", "focused": true,
            "capabilities": {"tools": [], "states": [], "events": []}
        }}
    }))
    .unwrap()
}

const CANONICAL: &str = "a2g://studio.j2v.editor/win-1";

#[tokio::test]
async fn answered_pings_keep_alive_stale_conns_purged() {
    // Long heartbeat interval (no background noise), short timeout.
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_millis(100));
    let (tx, rx) = tokio::sync::mpsc::channel::<String>(64);
    drop(rx); // replies go nowhere; registry/last_seen still update.
    broker.senders.insert("app".to_string(), tx);

    handle_line(broker.clone(), "app".into(), register_line()).await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(broker.registry.contains_key(CANONICAL));

    // Fresh connection survives the sweep.
    sweep_once(&broker).await;
    assert!(broker.registry.contains_key(CANONICAL));

    // An answered heartbeat ping (inbound request) refreshes last_seen.
    handle_line(
        broker.clone(),
        "app".into(),
        json!({"jsonrpc": "2.0", "id": "hb-1", "method": "a2g.session.ping"}).to_string(),
    )
    .await;
    sweep_once(&broker).await;
    assert!(broker.registry.contains_key(CANONICAL));

    // Silence beyond ping_timeout*3 purges the registration and the sender.
    broker
        .last_seen
        .insert("app".to_string(), Instant::now() - Duration::from_secs(10));
    sweep_once(&broker).await;
    assert!(!broker.registry.contains_key(CANONICAL));
    assert!(!broker.senders.contains_key("app"));
}
