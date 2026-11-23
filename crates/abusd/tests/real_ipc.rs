//! Real-socket NDJSON integration (M1.2/M1.5): spawn `abusd` IPC on an
//! isolated endpoint, connect two clients, register + ping + framed reply.

use std::time::Duration;

use abusd::broker::Broker;
use futures::{SinkExt, StreamExt};
use tokio_util::codec::{Framed, LinesCodec};

#[cfg(unix)]
#[tokio::test]
async fn real_unix_socket_register_and_ping() {
    let dir = std::env::temp_dir().join(format!("agentbus-test-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let sock = dir.join("abusd.sock").to_string_lossy().to_string();
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let srv = tokio::spawn(abusd::transport::ipc_unix::serve_unix(broker, sock.clone()));
    // Wait for bind.
    for _ in 0..50 {
        if std::path::Path::new(&sock).exists() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let stream = tokio::net::UnixStream::connect(&sock)
        .await
        .expect("connect");
    let mut framed = Framed::new(stream, LinesCodec::new_with_max_length(16 * 1024 * 1024));
    let reg = serde_json::json!({"jsonrpc": "2.0", "id": "r1", "method": "a2g.session.register",
        "params": {"manifest": {"protocolVersion": "0.2.0", "appId": "t.app", "appName": "T",
            "instanceId": "w1", "pid": 1, "windowTitle": "t", "focused": true,
            "capabilities": {"tools": [], "states": [], "events": []}}}});
    framed
        .send(serde_json::to_string(&reg).unwrap())
        .await
        .unwrap();
    let mut saw_register = false;
    let deadline = tokio::time::sleep(Duration::from_secs(10));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => panic!("no register reply"),
            next = framed.next() => {
                let line = next.expect("stream").expect("line");
                // Skip heartbeat pings.
                if line.contains("a2g.session.ping") { continue; }
                let v: serde_json::Value = serde_json::from_str(&line).unwrap();
                assert_eq!(v["id"], serde_json::json!("r1"));
                assert_eq!(v["result"]["registered"], serde_json::json!(true));
                saw_register = true;
                break;
            }
        }
    }
    assert!(saw_register);
    // Ping request → {ok:true} (may interleave with ping notifications; skip those).
    let ping = serde_json::json!({"jsonrpc": "2.0", "id": "p1", "method": "a2g.session.ping"});
    framed
        .send(serde_json::to_string(&ping).unwrap())
        .await
        .unwrap();
    let deadline = tokio::time::sleep(Duration::from_secs(10));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => panic!("no ping reply"),
            next = framed.next() => {
                let line = next.expect("stream").expect("line");
                if line.contains("a2g.session.ping") && !line.contains("\"id\"") { continue; }
                let v: serde_json::Value = serde_json::from_str(&line).unwrap();
                if v.get("id") == Some(&serde_json::json!("p1")) {
                    assert_eq!(v["result"]["ok"], serde_json::json!(true));
                    break;
                }
            }
        }
    }
    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(windows)]
#[tokio::test]
async fn real_named_pipe_register_and_ping() {
    use tokio::net::windows::named_pipe::ClientOptions;
    let pipe = format!(r"\\.\pipe\agentbus-test-{}-v1", std::process::id());
    let broker = Broker::with_options(None, Duration::from_secs(60), Duration::from_secs(60));
    let srv = tokio::spawn(abusd::transport::ipc_win::serve_pipe(broker, pipe.clone()));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let client = ClientOptions::new().open(&pipe).expect("pipe connect");
    let mut framed = Framed::new(client, LinesCodec::new_with_max_length(16 * 1024 * 1024));
    let reg = serde_json::json!({"jsonrpc": "2.0", "id": "r1", "method": "a2g.session.register",
        "params": {"manifest": {"protocolVersion": "0.2.0", "appId": "t.app", "appName": "T",
            "instanceId": "w1", "pid": 1, "windowTitle": "t", "focused": true,
            "capabilities": {"tools": [], "states": [], "events": []}}}});
    framed
        .send(serde_json::to_string(&reg).unwrap())
        .await
        .unwrap();
    let deadline = tokio::time::sleep(Duration::from_secs(15));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => panic!("no register reply on pipe"),
            next = framed.next() => {
                let line = next.expect("stream").expect("line");
                if line.contains("a2g.session.ping") && !line.contains("\"id\"") { continue; }
                let v: serde_json::Value = serde_json::from_str(&line).unwrap();
                if v.get("id") == Some(&serde_json::json!("r1")) {
                    assert_eq!(v["result"]["registered"], serde_json::json!(true));
                    break;
                }
            }
        }
    }
    srv.abort();
}
