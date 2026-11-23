//! Phase 5 platform integration (M5.6).
//!
//! - On Windows: `list_displays` sanity + adapter error shapes. No real
//!   `SetWindowPos` moves in CI (headless runners have no windows to move);
//!   live moves are operator smoke (`specs/plan/docs/15-window-management.md`).
//! - Off Windows: the stub adapter + RPCs return `-32008` with the exact
//!   human-readable message, never a panic or fake success.

use abusd::window::{window_adapter, WindowError, STUB_MESSAGE};

#[cfg(not(windows))]
use a2g_protocol::RpcRequest;
#[cfg(not(windows))]
use abusd::broker::router::handle_line;
#[cfg(not(windows))]
use abusd::broker::Broker;
#[cfg(not(windows))]
use std::time::Duration;
#[cfg(not(windows))]
use tokio::sync::mpsc;

#[cfg(not(windows))]
async fn recv_value(rx: &mut mpsc::Receiver<String>) -> serde_json::Value {
    let line = tokio::time::timeout(Duration::from_secs(5), rx.recv())
        .await
        .expect("timed out waiting for line")
        .expect("sender dropped");
    serde_json::from_str(&line).expect("valid JSON line")
}

#[cfg(not(windows))]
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
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let v = recv_value(ctrl_rx).await;
            if v.get("id") == Some(&serde_json::json!(id)) {
                return v;
            }
        }
    })
    .await
    .expect("reply")
}

#[cfg(not(windows))]
fn controller_broker() -> (std::sync::Arc<Broker>, mpsc::Receiver<String>) {
    let broker = Broker::new();
    let (tx, rx) = mpsc::channel::<String>(64);
    broker.senders.insert("ctrl".to_string(), tx);
    (broker, rx)
}

#[test]
fn window_error_to_rpc_is_32008() {
    for e in [
        WindowError::UnsupportedPlatform,
        WindowError::NotFound(1234),
        WindowError::DisplayNotFound("display-9".into()),
        WindowError::PlatformError("boom".into()),
    ] {
        assert_eq!(e.to_rpc().code, -32008, "{e}");
    }
    assert!(
        WindowError::UnsupportedPlatform
            .to_rpc()
            .data
            .as_ref()
            .and_then(|d| d.get("detail"))
            .and_then(|v| v.as_str())
            == Some(STUB_MESSAGE)
    );
    assert!(WindowError::UnsupportedPlatform.is_unsupported());
    assert!(!WindowError::NotFound(1).is_unsupported());
}

#[cfg(not(windows))]
#[test]
fn stub_adapter_returns_unsupported_for_every_method() {
    use a2g_protocol::window::LogicalRect;
    let a = window_adapter();
    assert!(matches!(
        a.list_displays(),
        Err(WindowError::UnsupportedPlatform)
    ));
    assert!(matches!(
        a.resolve_window(1),
        Err(WindowError::UnsupportedPlatform)
    ));
    assert!(matches!(
        a.get_window_state(1, "a2g://a/b"),
        Err(WindowError::UnsupportedPlatform)
    ));
    assert!(matches!(
        a.apply_geometry(
            1,
            Some(&LogicalRect {
                x: 0.0,
                y: 0.0,
                width: 1.0,
                height: 1.0
            }),
            None,
            None,
            false
        ),
        Err(WindowError::UnsupportedPlatform)
    ));
    assert!(matches!(
        a.raise_window(1, true),
        Err(WindowError::UnsupportedPlatform)
    ));
}

#[cfg(not(windows))]
#[tokio::test]
async fn stub_window_rpcs_return_32008() {
    let (broker, mut rx) = controller_broker();
    // list_displays needs no registry: goes straight to the stub.
    let v = request(
        broker.clone(),
        "ctrl",
        "w-1",
        "a2g.window.list_displays",
        serde_json::json!({}),
        &mut rx,
    )
    .await;
    let err = v.get("error").expect("expected error");
    assert_eq!(err["code"], serde_json::json!(-32008));
    assert_eq!(err["message"], serde_json::json!("WindowOperationFailed"));
    assert_eq!(err["data"]["detail"], serde_json::json!(STUB_MESSAGE));
}

#[cfg(not(windows))]
#[tokio::test]
async fn stub_snap_unknown_instance_is_32005() {
    // Resolution happens before the adapter: unknown instances are -32005
    // on every platform (proves ordering, not just the stub).
    let (broker, mut rx) = controller_broker();
    let v = request(
        broker.clone(),
        "ctrl",
        "w-2",
        "a2g.window.snap",
        serde_json::json!({"targetInstance": "a2g://no/such", "zone": "left-half"}),
        &mut rx,
    )
    .await;
    assert_eq!(v["error"]["code"], serde_json::json!(-32005));
}

#[cfg(windows)]
#[test]
fn win32_list_displays_sanity() {
    let displays = window_adapter().list_displays().expect("list_displays");
    assert!(!displays.is_empty(), "expected at least one display");
    assert!(
        displays.iter().any(|d| d.is_primary),
        "need a primary display"
    );
    for d in &displays {
        assert!(
            (1.0..=4.0).contains(&d.scale_factor),
            "scale {:?}",
            d.scale_factor
        );
        assert!(d.bounds.width >= d.work_area.width);
        assert!(d.bounds.height >= d.work_area.height);
        assert!(!d.display_id.is_empty());
    }
}

#[cfg(windows)]
#[test]
fn win32_resolve_current_process_never_panics() {
    // A console test harness usually has no visible top-level HWND:
    // both Ok and NotFound are acceptable — the contract is "no panic,
    // correct error shape".
    let pid = std::process::id();
    match window_adapter().resolve_window(pid) {
        Ok(handle) => {
            let st = window_adapter()
                .get_window_state(handle, "a2g://test/harness")
                .expect("state for resolved handle");
            assert!(st.visible);
        }
        Err(WindowError::NotFound(_)) => {}
        Err(e) => panic!("unexpected resolve error: {e}"),
    }
}

#[cfg(windows)]
#[test]
fn win32_apply_on_bogus_handle_errors_cleanly() {
    use a2g_protocol::window::LogicalRect;
    let err = window_adapter()
        .apply_geometry(
            0x1234_5678,
            Some(&LogicalRect {
                x: 0.0,
                y: 0.0,
                width: 100.0,
                height: 100.0,
            }),
            None,
            None,
            false,
        )
        .expect_err("bogus HWND must fail");
    assert!(matches!(err, WindowError::PlatformError(_)), "{err}");
}
