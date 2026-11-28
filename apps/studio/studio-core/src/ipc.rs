//! Background IPC worker: owns its own tokio runtime on a plain thread so
//! the UI thread never blocks on the socket.
//!
//! Connect → `apps.list` → `inspect` each → `events.subscribe` →
//! `list_displays` + `list_snapshots`; then pumps replies and dispatches
//! into `StudioMsg`. Drops reconnect with backoff; malformed lines are
//! skipped and counted, never fatal.

use std::sync::atomic::{AtomicU64, Ordering};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::mpsc;

use crate::framing::{classify_frame, encode_request, Frame};
use crate::messages::{ConnectionState, RpcFailure, StudioCmd, StudioMsg};
use crate::payloads;

/// Bounded queues both ways (same depth policy as the broker audit channel).
pub const CHANNEL_DEPTH: usize = 1024;
/// Per-request timeout.
pub const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(15);

/// Handle held by the UI thread: commands in, messages out.
pub struct WorkerHandle {
    pub cmd_tx: mpsc::Sender<StudioCmd>,
    pub msg_rx: mpsc::Receiver<StudioMsg>,
}

static REQ_SEQ: AtomicU64 = AtomicU64::new(1);

/// Allocate a correlation id (`studio-1`, `studio-2`, …).
pub fn next_req_id() -> String {
    format!("studio-{}", REQ_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// Wake callback: Rune's `Waker` is exactly this type
/// (`Arc<dyn Fn() + Send + Sync>`), so the shell passes it straight through.
pub type WakeFn = std::sync::Arc<dyn Fn() + Send + Sync>;

/// Worker → UI emitter: every message also wakes the UI loop so `poll`
/// drains it. Zero-cost at rest: no messages, no wakes, no frames.
#[derive(Clone)]
pub struct Emitter {
    tx: mpsc::Sender<StudioMsg>,
    wake: WakeFn,
}

impl Emitter {
    pub async fn emit(&self, msg: StudioMsg) {
        let _ = self.tx.send(msg).await;
        (self.wake)();
    }
}

/// Spawn the worker thread. Returns immediately; connection progresses via
/// `StudioMsg::ConnectionChanged`.
pub fn spawn_worker(endpoint: String, wake: WakeFn) -> WorkerHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel::<StudioCmd>(CHANNEL_DEPTH);
    let (msg_tx, msg_rx) = mpsc::channel::<StudioMsg>(CHANNEL_DEPTH);
    std::thread::spawn(move || {
        let emit = Emitter { tx: msg_tx, wake };
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("studio-ipc")
            .worker_threads(2)
            .build();
        let rt = match rt {
            Ok(rt) => rt,
            Err(e) => {
                // No runtime to await on: best-effort synchronous report.
                if let Ok(solo) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    solo.block_on(emit.emit(StudioMsg::ConnectionChanged(
                        ConnectionState::Offline {
                            socket: endpoint.clone(),
                            error: Some(format!("runtime: {e}")),
                        },
                    )));
                }
                return;
            }
        };
        rt.block_on(worker_loop(endpoint, emit, cmd_rx));
    });
    WorkerHandle { cmd_tx, msg_rx }
}

struct Pending {
    started: std::time::Instant,
    kind: PendingKind,
}

#[derive(Debug, Clone)]
enum PendingKind {
    Cmd(StudioCmd),
    Bootstrap(BootstrapStep),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BootstrapStep {
    List,
    Inspect,
    Subscribe,
    Displays,
    Snapshots,
    /// Silent periodic re-list (emits `AppsListed` only, no status churn).
    Refresh,
}

async fn worker_loop(endpoint: String, emit: Emitter, mut cmd_rx: mpsc::Receiver<StudioCmd>) {
    let mut backoff = std::time::Duration::from_millis(500);
    loop {
        let _ = emit
            .emit(StudioMsg::ConnectionChanged(ConnectionState::Connecting {
                socket: endpoint.clone(),
            }))
            .await;
        match run_session(&endpoint, &emit, &mut cmd_rx).await {
            Ok(()) => {
                // Clean shutdown (broker closed); reconnect after backoff.
            }
            Err(e) => {
                let _ = emit
                    .emit(StudioMsg::ConnectionChanged(ConnectionState::Offline {
                        socket: endpoint.clone(),
                        error: Some(e),
                    }))
                    .await;
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(std::time::Duration::from_secs(10));
        // Fail queued UI commands instead of silently dropping them: their
        // UI `pending` rows would otherwise leak until the UI safety sweep.
        while let Ok(cmd) = cmd_rx.try_recv() {
            // Fire-and-forget internals need no reply.
            if matches!(cmd, StudioCmd::RefreshAudit { .. }) {
                continue;
            }
            let req_id = cmd.req_id().to_string();
            route_failure(
                &emit,
                cmd,
                req_id,
                RpcFailure::new(-32000, "Not connected — daemon is down; retry when live."),
            )
            .await;
        }
    }
}

async fn run_session(
    endpoint: &str,
    emit: &Emitter,
    cmd_rx: &mut mpsc::Receiver<StudioCmd>,
) -> Result<(), String> {
    let (reader, mut writer) = connect(endpoint).await.map_err(|e| e.to_string())?;
    let mut lines = reader;
    let mut pending: std::collections::HashMap<String, Pending> = std::collections::HashMap::new();

    // Bootstrap: full hydration, ids tracked like normal commands.
    let boot_id = next_req_id();
    pending.insert(
        boot_id.clone(),
        Pending {
            started: std::time::Instant::now(),
            kind: PendingKind::Bootstrap(BootstrapStep::List),
        },
    );
    let (m, p) = payloads::list_apps();
    send_line(&mut writer, &encode_request(&boot_id, m, p))
        .await
        .map_err(|e| e.to_string())?;

    let mut inspected: Vec<String> = Vec::new();
    let mut inspect_cursor = 0usize;
    let mut sweep = tokio::time::interval(std::time::Duration::from_secs(5));
    // Set while a silent refresh is in flight; cleared on its reply.
    let mut refresh_out = false;

    loop {
        tokio::select! {
            cmd = cmd_rx.recv() => {
                let Some(cmd) = cmd else { return Ok(()); };
                // Internal commands never touch the socket.
                if matches!(cmd, StudioCmd::RefreshAudit { .. }) {
                    let rows = crate::audit::tail_audit(
                        &crate::audit::default_audit_path(),
                        300,
                        None,
                        None,
                    );
                    emit.emit(StudioMsg::AuditRows(rows)).await;
                    continue;
                }
                let id = next_req_id();
                let (method, params) = cmd_params(&cmd);
                pending.insert(id.clone(), Pending { started: std::time::Instant::now(), kind: PendingKind::Cmd(cmd) });
                if let Err(e) = send_line(&mut writer, &encode_request(&id, method, params)).await {
                    return Err(e.to_string());
                }
            }
            _ = sweep.tick() => {
                // Time out stale requests so the UI never waits forever.
                let stale: Vec<(String, PendingKind)> = pending
                    .iter()
                    .filter(|(_, q)| q.started.elapsed() >= REQUEST_TIMEOUT)
                    .map(|(id, q)| (id.clone(), q.kind.clone()))
                    .collect();
                for (id, kind) in stale {
                    pending.remove(&id);
                    match kind {
                        PendingKind::Cmd(cmd) => {
                            let req_id = cmd.req_id().to_string();
                            route_failure(
                                emit,
                                cmd,
                                req_id,
                                RpcFailure::new(-32000, "Request timed out (no broker reply in 15s)"),
                            )
                            .await;
                        }
                        // A dead silent refresh just stops blocking the next one.
                        PendingKind::Bootstrap(BootstrapStep::Refresh) => {
                            refresh_out = false;
                        }
                        PendingKind::Bootstrap(_) => {}
                    }
                }
                // Silent registry refresh: picks up new registrations (the
                // broker emits no register event) and clears dead rows even
                // if a disconnect broadcast was missed. Reads are idempotent.
                if !refresh_out {
                    refresh_out = true;
                    let (m, p) = payloads::list_apps();
                    queue_bootstrap(emit, &mut writer, &mut pending, BootstrapStep::Refresh, m, p).await;
                }
            }
            line = lines.next_line() => {
                let line = line.map_err(|e| e.to_string())?;
                let Some(line) = line else { return Ok(()); }; // EOF → reconnect.
                match classify_frame(&line) {
                    Frame::Malformed { .. } => continue, // skip + stay alive.
                    Frame::Notification { method, params, id } => {
                        handle_notification(emit, &method, params, id).await;
                    }
                    Frame::Response { id, body } => {
                        if let Some(p) = pending.remove(&id) {
                            handle_response(emit, endpoint, &id, p.kind, &body, &mut inspected, &mut inspect_cursor, &mut pending, &mut refresh_out, &mut writer).await;
                        }
                    }
                }
            }
        }
    }
}

fn cmd_params(cmd: &StudioCmd) -> (&'static str, serde_json::Value) {
    match cmd {
        StudioCmd::ListApps { .. } => payloads::list_apps(),
        StudioCmd::InspectApp { instance_uri, .. } => payloads::inspect_app(instance_uri),
        StudioCmd::InvokeTool {
            target,
            arguments,
            execution_context,
            ..
        } => {
            let ctx: a2g_protocol::ExecutionContext = serde_json::from_value(
                execution_context.clone(),
            )
            .unwrap_or(a2g_protocol::ExecutionContext {
                agent_id: "studio".into(),
                visual_mode: None,
                cursor_gesture: None,
                surface_policy: None,
                reason: None,
            });
            payloads::invoke_tool(target, arguments.clone(), ctx)
        }
        StudioCmd::UndoAction {
            target_instance,
            action_id,
            ..
        } => payloads::undo_action(target_instance, action_id),
        StudioCmd::SubscribeEvents { patterns, .. } => {
            payloads::subscribe_events(patterns.clone(), None)
        }
        StudioCmd::ReadState { uri, .. } => payloads::read_state(uri),
        StudioCmd::SnapshotState { uri, .. } => payloads::snapshot_state(uri),
        StudioCmd::ListDisplays { .. } => payloads::list_displays(),
        StudioCmd::SnapWindow { params, .. } => ("a2g.window.snap", params.clone()),
        StudioCmd::ConfigureWindow { params, .. } => ("a2g.window.configure", params.clone()),
        StudioCmd::TileWorkspace { params, .. } => ("a2g.workspace.tile", params.clone()),
        StudioCmd::RestoreWorkspace { params, .. } => ("a2g.workspace.restore", params.clone()),
        StudioCmd::ListSnapshots { .. } => payloads::list_snapshots(),
        // Intercepted before send; unreachable here.
        StudioCmd::RefreshAudit { .. } => ("studio.audit.refresh", serde_json::Value::Null),
        StudioCmd::EmergencyStop { .. } => payloads::emergency_stop(),
        StudioCmd::Resume { .. } => payloads::resume(),
    }
}

async fn handle_notification(
    emit: &Emitter,
    method: &str,
    params: serde_json::Value,
    id: Option<String>,
) {
    match method {
        "a2g.events.dispatch" => {
            if let Ok(d) = serde_json::from_value::<a2g_protocol::EventsDispatchParams>(params) {
                let _ = emit
                    .emit(StudioMsg::EventBatch {
                        subscription_id: d.subscription_id,
                        events: d.events,
                    })
                    .await;
            }
        }
        "a2g.state.delta" => {
            if let Ok(d) = serde_json::from_value::<a2g_protocol::StateDeltaParams>(params) {
                let _ = emit
                    .emit(StudioMsg::StateDelta {
                        uri: d.uri,
                        base_revision: d.base_revision,
                        revision: d.revision,
                        patch: d.patch,
                    })
                    .await;
            }
        }
        "a2g.capabilities.patch" => {
            if let Ok(p) = serde_json::from_value::<a2g_protocol::CapabilitiesPatchParams>(params) {
                // Re-inspect the instance to pick up the new shape.
                let _ = emit
                    .emit(StudioMsg::AppInspected {
                        req_id: String::new(),
                        instance_uri: p.instance_uri.clone(),
                        tools: p.tools_added,
                        states: p.states_added,
                        events: p.events_added,
                    })
                    .await;
            }
        }
        _ => {
            // Tolerate heartbeats and future pushes; correlate if an id came.
            if let Some(_id) = id {
                // Unknown correlated push — ignore.
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn handle_response<W>(
    emit: &Emitter,
    endpoint: &str,
    id: &str,
    kind: PendingKind,
    body: &serde_json::Value,
    inspected: &mut Vec<String>,
    cursor: &mut usize,
    pending: &mut std::collections::HashMap<String, Pending>,
    refresh_out: &mut bool,
    writer: &mut W,
) where
    W: tokio::io::AsyncWriteExt + Unpin,
{
    if let Some(err) = body.get("error") {
        let failure = RpcFailure {
            code: err.get("code").and_then(|v| v.as_i64()).unwrap_or(-32000),
            message: err
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("error")
                .to_string(),
            detail: err.get("data").map(|v| v.to_string()),
        };
        match kind {
            PendingKind::Cmd(cmd) => {
                let req_id = cmd.req_id().to_string();
                route_failure(emit, cmd, req_id, failure).await;
            }
            PendingKind::Bootstrap(step) => {
                if matches!(step, BootstrapStep::Refresh) {
                    // A failed silent refresh is not a connection failure.
                    *refresh_out = false;
                    return;
                }
                let _ = emit
                    .emit(StudioMsg::ConnectionChanged(
                        crate::messages::ConnectionState::Offline {
                            socket: endpoint.to_string(),
                            error: Some(format!("bootstrap: {}", failure.message)),
                        },
                    ))
                    .await;
            }
        }
        return;
    }
    let result = body
        .get("result")
        .cloned()
        .unwrap_or(serde_json::Value::Null);
    match kind {
        PendingKind::Cmd(cmd) => {
            route_result(emit, cmd, result).await;
        }
        PendingKind::Bootstrap(step) => match step {
            BootstrapStep::List => {
                if let Ok(list) = serde_json::from_value::<a2g_protocol::AppsListResult>(result) {
                    let _ = emit
                        .emit(StudioMsg::ConnectionChanged(ConnectionState::Live {
                            socket: endpoint.to_string(),
                            broker_version: a2g_protocol::PROTOCOL_VERSION.to_string(),
                        }))
                        .await;
                    let _ = emit
                        .emit(StudioMsg::AppsListed {
                            req_id: id.to_string(),
                            apps: list.apps.clone(),
                        })
                        .await;
                    *inspected = list.apps.iter().map(|a| a.instance_uri.clone()).collect();
                    *cursor = 0;
                    send_next_inspect(emit, writer, pending, inspected, cursor).await;
                }
            }
            BootstrapStep::Inspect => {
                if let Ok(r) = serde_json::from_value::<a2g_protocol::AppsInspectResult>(result) {
                    let _ = emit
                        .emit(StudioMsg::AppInspected {
                            req_id: id.to_string(),
                            instance_uri: r.instance_uri.clone(),
                            tools: r.tools,
                            states: r.states,
                            events: r.events,
                        })
                        .await;
                }
                send_next_inspect(emit, writer, pending, inspected, cursor).await;
            }
            BootstrapStep::Subscribe => {
                // Batches arrive as notifications; nothing to apply.
            }
            BootstrapStep::Displays => {
                if let Some(arr) = result.get("displays").and_then(|v| v.as_array()) {
                    if let Ok(displays) = serde_json::from_value::<Vec<a2g_protocol::DisplayInfo>>(
                        serde_json::Value::Array(arr.clone()),
                    ) {
                        let _ = emit
                            .emit(StudioMsg::DisplaysListed {
                                req_id: id.to_string(),
                                displays,
                            })
                            .await;
                    }
                }
            }
            BootstrapStep::Snapshots => {
                let ids: Vec<String> = result
                    .get("snapshots")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(|s| s.to_string()))
                            .collect()
                    })
                    .unwrap_or_default();
                let _ = emit
                    .emit(StudioMsg::SnapshotsListed {
                        req_id: id.to_string(),
                        snapshots: ids,
                    })
                    .await;
            }
            BootstrapStep::Refresh => {
                *refresh_out = false;
                if let Ok(list) = serde_json::from_value::<a2g_protocol::AppsListResult>(result) {
                    let _ = emit
                        .emit(StudioMsg::AppsListed {
                            req_id: id.to_string(),
                            apps: list.apps,
                        })
                        .await;
                }
            }
        },
    }
}

async fn queue_bootstrap<W>(
    _emit: &Emitter,
    writer: &mut W,
    pending: &mut std::collections::HashMap<String, Pending>,
    step: BootstrapStep,
    method: &str,
    params: serde_json::Value,
) where
    W: tokio::io::AsyncWriteExt + Unpin,
{
    let id = next_req_id();
    pending.insert(
        id.clone(),
        Pending {
            started: std::time::Instant::now(),
            kind: PendingKind::Bootstrap(step),
        },
    );
    let _ = send_line(writer, &encode_request(&id, method, params)).await;
}

async fn send_next_inspect<W>(
    emit: &Emitter,
    writer: &mut W,
    pending: &mut std::collections::HashMap<String, Pending>,
    inspected: &[String],
    cursor: &mut usize,
) where
    W: tokio::io::AsyncWriteExt + Unpin,
{
    if *cursor < inspected.len() {
        let uri = inspected[*cursor].clone();
        *cursor += 1;
        let (m, p) = payloads::inspect_app(&uri);
        queue_bootstrap(emit, writer, pending, BootstrapStep::Inspect, m, p).await;
    } else {
        // After inspects: subscribe + auxiliary lists (responses correlated
        // through the same pending map). The catch-all pattern needs the full
        // `a2g://` shape — bare `"*"` never parses (`A2gPattern` requires the
        // scheme) and would match nothing.
        let (m, p) = payloads::subscribe_events(vec!["a2g://*/*/*/*".into()], None);
        queue_bootstrap(emit, writer, pending, BootstrapStep::Subscribe, m, p).await;
        let (m, p) = payloads::list_displays();
        queue_bootstrap(emit, writer, pending, BootstrapStep::Displays, m, p).await;
        let (m, p) = payloads::list_snapshots();
        queue_bootstrap(emit, writer, pending, BootstrapStep::Snapshots, m, p).await;
        // Seed the audit pane from the local file (no broker round trip).
        let rows = crate::audit::tail_audit(&crate::audit::default_audit_path(), 300, None, None);
        emit.emit(StudioMsg::AuditRows(rows)).await;
    }
}

async fn route_result(emit: &Emitter, cmd: StudioCmd, result: serde_json::Value) {
    let req_id = cmd.req_id().to_string();
    match cmd {
        StudioCmd::ListApps { .. } => {
            if let Ok(l) = serde_json::from_value::<a2g_protocol::AppsListResult>(result) {
                let _ = emit
                    .emit(StudioMsg::AppsListed {
                        req_id,
                        apps: l.apps,
                    })
                    .await;
            }
        }
        StudioCmd::InspectApp { instance_uri, .. } => {
            if let Ok(r) = serde_json::from_value::<a2g_protocol::AppsInspectResult>(result) {
                let _ = emit
                    .emit(StudioMsg::AppInspected {
                        req_id,
                        instance_uri,
                        tools: r.tools,
                        states: r.states,
                        events: r.events,
                    })
                    .await;
            }
        }
        StudioCmd::InvokeTool { .. } => {
            let r = serde_json::from_value::<a2g_protocol::ToolInvokeResult>(result)
                .map_err(|e| RpcFailure::new(-32002, format!("bad invoke result: {e}")));
            let _ = emit.emit(StudioMsg::ToolResult { req_id, result: r }).await;
        }
        StudioCmd::UndoAction { .. } => {
            let r = serde_json::from_value::<a2g_protocol::ToolUndoResult>(result)
                .map_err(|e| RpcFailure::new(-32002, format!("bad undo result: {e}")));
            let _ = emit.emit(StudioMsg::UndoResult { req_id, result: r }).await;
        }
        StudioCmd::SubscribeEvents { .. } => {
            // Subscription id is bookkeeping; batches arrive as notifications.
        }
        StudioCmd::ReadState { .. } | StudioCmd::SnapshotState { .. } => {
            if let Ok(r) = serde_json::from_value::<a2g_protocol::StateReadResult>(result.clone()) {
                let _ = emit
                    .emit(StudioMsg::StateSnapshot {
                        req_id,
                        uri: r.uri,
                        revision: r.revision,
                        snapshot: r.snapshot,
                    })
                    .await;
            } else if let Ok(r) =
                serde_json::from_value::<a2g_protocol::StateSnapshotResult>(result)
            {
                let _ = emit
                    .emit(StudioMsg::StateSnapshot {
                        req_id,
                        uri: r.uri,
                        revision: r.revision,
                        snapshot: r.snapshot,
                    })
                    .await;
            } else {
                let _ = emit
                    .emit(StudioMsg::StateError {
                        req_id,
                        failure: RpcFailure::new(-32002, "bad state result shape"),
                    })
                    .await;
            }
        }
        StudioCmd::ListDisplays { .. } => {
            if let Ok(v) = serde_json::from_value::<Vec<a2g_protocol::DisplayInfo>>(result) {
                let _ = emit
                    .emit(StudioMsg::DisplaysListed {
                        req_id,
                        displays: v,
                    })
                    .await;
            }
        }
        StudioCmd::SnapWindow { .. } | StudioCmd::ConfigureWindow { .. } => {
            let _ = emit
                .emit(StudioMsg::WindowResult {
                    req_id,
                    result: Ok(result),
                })
                .await;
        }
        StudioCmd::TileWorkspace { .. } => {
            let _ = emit
                .emit(StudioMsg::TileResult {
                    req_id,
                    result: Ok(result),
                })
                .await;
        }
        StudioCmd::RestoreWorkspace { .. } => {
            let _ = emit
                .emit(StudioMsg::TileResult {
                    req_id,
                    result: Ok(result),
                })
                .await;
        }
        StudioCmd::ListSnapshots { .. } => {
            let ids: Vec<String> = result
                .get("snapshots")
                .and_then(|v| v.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default();
            let _ = emit
                .emit(StudioMsg::SnapshotsListed {
                    req_id,
                    snapshots: ids,
                })
                .await;
        }
        StudioCmd::EmergencyStop { .. } => {
            let _ = emit
                .emit(StudioMsg::Frozen {
                    req_id,
                    frozen: true,
                })
                .await;
        }
        StudioCmd::Resume { .. } => {
            let _ = emit
                .emit(StudioMsg::Frozen {
                    req_id,
                    frozen: false,
                })
                .await;
        }
        // Intercepted before send; no broker reply will ever arrive.
        StudioCmd::RefreshAudit { .. } => {}
    }
}

async fn route_failure(emit: &Emitter, cmd: StudioCmd, req_id: String, failure: RpcFailure) {
    match cmd {
        StudioCmd::InvokeTool { .. } => {
            let _ = emit
                .emit(StudioMsg::ToolResult {
                    req_id,
                    result: Err(failure),
                })
                .await;
        }
        StudioCmd::UndoAction { .. } => {
            let _ = emit
                .emit(StudioMsg::UndoResult {
                    req_id,
                    result: Err(failure),
                })
                .await;
        }
        StudioCmd::TileWorkspace { .. } | StudioCmd::RestoreWorkspace { .. } => {
            let _ = emit
                .emit(StudioMsg::TileResult {
                    req_id,
                    result: Err(failure),
                })
                .await;
        }
        StudioCmd::SnapWindow { .. } | StudioCmd::ConfigureWindow { .. } => {
            let _ = emit
                .emit(StudioMsg::WindowResult {
                    req_id,
                    result: Err(failure),
                })
                .await;
        }
        _ => {
            let _ = emit
                .emit(StudioMsg::RequestFailed { req_id, failure })
                .await;
        }
    }
}

/// Newline-delimited write.
async fn send_line<W>(writer: &mut W, line: &str) -> std::io::Result<()>
where
    W: tokio::io::AsyncWriteExt + Unpin,
{
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await
}

/// One duplex IPC stream (named pipe on Windows, Unix socket elsewhere).
enum IpcStream {
    #[cfg(windows)]
    Pipe(tokio::net::windows::named_pipe::NamedPipeClient),
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
}

impl tokio::io::AsyncRead for IpcStream {
    fn poll_read(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &mut tokio::io::ReadBuf<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            #[cfg(windows)]
            Self::Pipe(p) => std::pin::Pin::new(p).poll_read(cx, buf),
            #[cfg(unix)]
            Self::Unix(s) => std::pin::Pin::new(s).poll_read(cx, buf),
        }
    }
}

impl tokio::io::AsyncWrite for IpcStream {
    fn poll_write(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
        buf: &[u8],
    ) -> std::task::Poll<std::io::Result<usize>> {
        match &mut *self {
            #[cfg(windows)]
            Self::Pipe(p) => std::pin::Pin::new(p).poll_write(cx, buf),
            #[cfg(unix)]
            Self::Unix(s) => std::pin::Pin::new(s).poll_write(cx, buf),
        }
    }

    fn poll_flush(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            #[cfg(windows)]
            Self::Pipe(p) => std::pin::Pin::new(p).poll_flush(cx),
            #[cfg(unix)]
            Self::Unix(s) => std::pin::Pin::new(s).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<std::io::Result<()>> {
        match &mut *self {
            #[cfg(windows)]
            Self::Pipe(p) => std::pin::Pin::new(p).poll_shutdown(cx),
            #[cfg(unix)]
            Self::Unix(s) => std::pin::Pin::new(s).poll_shutdown(cx),
        }
    }
}

type EndpointIo = (
    tokio::io::Lines<tokio::io::BufReader<tokio::io::ReadHalf<IpcStream>>>,
    tokio::io::WriteHalf<IpcStream>,
);

async fn connect(endpoint: &str) -> std::io::Result<EndpointIo> {
    #[cfg(windows)]
    let stream =
        { IpcStream::Pipe(tokio::net::windows::named_pipe::ClientOptions::new().open(endpoint)?) };
    #[cfg(unix)]
    let stream = { IpcStream::Unix(tokio::net::UnixStream::connect(endpoint).await?) };
    let (reader, writer) = tokio::io::split(stream);
    Ok((BufReader::new(reader).lines(), writer))
}
