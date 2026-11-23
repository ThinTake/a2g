//! Global Emergency Stop (Phase 4 M4.3).
//!
//! The OS hotkey (`Ctrl+Alt+Shift+Escape` on Windows/Linux,
//! `Cmd+Opt+Backspace` on macOS) and the `a2g.broker.emergency_stop` RPC both
//! funnel into [`freeze_broker`]: new invokes fail closed with `-32007`, all
//! in-flight invokes are cancelled at the app and resolved with `-32007` at
//! the controller, and event dispatch is paused until [`resume_broker`].
//!
//! The hotkey listener runs on a dedicated OS thread (never the Tokio runtime)
//! and forwards presses over an mpsc channel. Registration failure degrades to
//! a warning — the RPC path (`abus stop`) always works, including headless CI
//! (`--no-hotkey` / `AGENTBUS_NO_HOTKEY=1` skips the thread entirely).

use std::sync::Arc;

use a2g_protocol::RpcError;
use tracing::{info, warn};

use crate::broker::Broker;

/// Freeze the broker: block new invokes, cancel in-flight ones, pause events.
/// Returns the number of in-flight invokes cancelled.
/// Idempotent: freezing twice cancels nothing the second time.
pub async fn freeze_broker(broker: &Arc<Broker>, source: &str) -> usize {
    broker
        .frozen
        .store(true, std::sync::atomic::Ordering::SeqCst);
    broker
        .events_paused
        .store(true, std::sync::atomic::Ordering::SeqCst);
    // Snapshot keys first so we never hold a shard across `.await`.
    let keys: Vec<String> = broker
        .pending_invokes
        .iter()
        .map(|e| e.key().clone())
        .collect();
    let mut cancelled = 0usize;
    for corr in keys {
        let Some((_, pending)) = broker.pending_invokes.remove(&corr) else {
            continue;
        };
        cancelled += 1;
        // Tell the app to abort (best-effort; app may already be gone).
        if let Some(app) = broker.registry.get(&pending.instance_uri) {
            let fwd = serde_json::json!({
                "jsonrpc": "2.0",
                "method": "a2g.tool.cancel",
                "params": {"requestId": corr, "reason": "emergency_stop"},
            });
            if let Ok(line) = serde_json::to_string(&fwd) {
                broker.send_to_conn(&app.conn_id, line).await;
            }
        }
        // Resolve the waiting controller with -32007.
        let err = RpcError::emergency_stop();
        if let Some(tx) = pending.responder {
            let _ = tx.send(Err(err));
        } else {
            let out = a2g_protocol::RpcResponse {
                jsonrpc: "2.0".into(),
                id: pending.original_id,
                result: None,
                error: Some(err),
            };
            if let Ok(line) = serde_json::to_string(&out) {
                broker.send_to_conn(&pending.controller_conn, line).await;
            }
        }
    }
    info!("emergency stop ({source}): cancelled {cancelled} in-flight call(s)");
    broker.audit_struct(crate::security::audit::AuditEvent {
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        event_type: "emergency_stop".into(),
        agent_id: source.into(),
        trust_level: "controller".into(),
        target_uri: String::new(),
        action_id: None,
        visual_mode: None,
        status: Some("frozen".into()),
        duration_ms: None,
        state_delta: None,
        detail: Some(format!(
            "{{\"inflight_cancelled\":{cancelled},\"source\":\"{source}\"}}"
        )),
    });
    cancelled
}

/// Resume normal operation after a freeze. Buffered events flow again.
/// Cancelled calls are NOT retried — callers must re-issue.
pub async fn resume_broker(broker: &Arc<Broker>, source: &str) {
    broker
        .frozen
        .store(false, std::sync::atomic::Ordering::SeqCst);
    broker
        .events_paused
        .store(false, std::sync::atomic::Ordering::SeqCst);
    info!("agentbus resumed ({source})");
    broker.audit_struct(crate::security::audit::AuditEvent {
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        event_type: "resume".into(),
        agent_id: source.into(),
        trust_level: "controller".into(),
        target_uri: String::new(),
        action_id: None,
        visual_mode: None,
        status: Some("resumed".into()),
        duration_ms: None,
        state_delta: None,
        detail: None,
    });
}

/// Spawn the OS hotkey listener on a dedicated thread.
/// Pressing the hotkey freezes; pressing it again resumes (toggle).
/// Returns the thread handle, or `None` when disabled/unsupported.
pub fn spawn_hotkey_listener(broker: Arc<Broker>) -> Option<std::thread::JoinHandle<()>> {
    if std::env::var("AGENTBUS_NO_HOTKEY")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false)
    {
        info!("hotkey disabled via AGENTBUS_NO_HOTKEY");
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    // Own the manager on this thread: it must outlive all registrations and
    // its event loop needs a live OS message pump on some platforms.
    let handle = std::thread::spawn(move || {
        use global_hotkey::{
            hotkey::{Code, HotKey, Modifiers},
            GlobalHotKeyEvent, GlobalHotKeyManager,
        };
        // `global-hotkey` owns the OS message pump on its own internal thread
        // (Win32 hidden window + GetMessageW loop); this thread only needs to
        // keep the manager alive and drain the crossbeam receiver. Blocking on
        // `receiver().iter()` here is the crate's documented pattern and does
        // NOT starve the pump.
        let manager = match GlobalHotKeyManager::new() {
            Ok(m) => m,
            Err(e) => {
                warn!("hotkey unavailable (manager): {e}; use `abus stop` instead");
                return;
            }
        };
        #[cfg(target_os = "macos")]
        let hk = HotKey::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::Backspace);
        #[cfg(not(target_os = "macos"))]
        let hk = HotKey::new(
            Some(Modifiers::CONTROL | Modifiers::SHIFT | Modifiers::ALT),
            Code::Escape,
        );
        if let Err(e) = manager.register(hk) {
            warn!("hotkey unavailable (register): {e}; use `abus stop` instead");
            return;
        }
        info!("emergency-stop hotkey armed");
        let _keep = manager; // keep registrations alive for the thread lifetime
        for _press in GlobalHotKeyEvent::receiver().iter() {
            let _ = tx.send(());
        }
    });
    // Bridge presses into the async broker (toggle freeze/resume).
    let b = broker.clone();
    tokio::spawn(async move {
        while rx.recv().is_ok() {
            if b.frozen.load(std::sync::atomic::Ordering::SeqCst) {
                resume_broker(&b, "hotkey").await;
            } else {
                freeze_broker(&b, "hotkey").await;
            }
        }
    });
    Some(handle)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::oneshot;

    fn test_broker() -> Arc<Broker> {
        Broker::with_options(
            None,
            std::time::Duration::from_secs(60),
            std::time::Duration::from_secs(60),
        )
    }

    #[tokio::test]
    async fn freeze_resolves_inflight_with_32007_and_blocks_new() {
        let broker = test_broker();
        let (tx, rx) = oneshot::channel();
        broker.pending_invokes.insert(
            "corr-1".into(),
            crate::broker::PendingInvoke {
                controller_conn: "ctrl".into(),
                original_id: "call-1".into(),
                instance_uri: "a2g://demo/win-1".into(),
                responder: Some(tx),
                is_mutating: true,
                app_conn: "app".into(),
                started_at: std::time::Instant::now(),
            },
        );
        let n = freeze_broker(&broker, "test").await;
        assert_eq!(n, 1);
        assert!(broker.pending_invokes.is_empty());
        let err = rx
            .await
            .expect("responder resolved")
            .expect_err("must be -32007");
        assert_eq!(err.code, -32007);
        assert!(broker.is_frozen());
        // Second freeze is a no-op.
        let n2 = freeze_broker(&broker, "test").await;
        assert_eq!(n2, 0);
        resume_broker(&broker, "test").await;
        assert!(!broker.is_frozen());
    }
}
