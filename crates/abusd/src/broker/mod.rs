use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use a2g_protocol::*;
use dashmap::DashMap;
use tokio::sync::{mpsc, oneshot};
use tracing::warn;

use crate::broker::events::Subscription;
use crate::broker::registry::ConnectedApp;
use crate::broker::state_cache::StateEntry;
use crate::broker::undo::UndoEntry;

pub mod events;
pub mod policy;
pub mod registry;
pub mod router;
pub mod state_cache;
pub mod undo;

/// Shared broker state. Clone via `Arc<Broker>`.
pub struct Broker {
    pub registry: DashMap<String, ConnectedApp>,
    /// app_id -> canonical instance uri (focused tracking)
    pub focus: DashMap<String, String>,
    /// conn_id -> canonical instance uri (only for app connections)
    pub conn_to_instance: DashMap<String, String>,
    /// conn_id -> outbound sender (NDJSON lines)
    pub senders: DashMap<String, mpsc::Sender<String>>,
    /// last-seen per connection (liveness)
    pub last_seen: DashMap<String, std::time::Instant>,
    /// conn_id -> transport trust tag ("attested_local" | "unattested_ws" | "mcp-stdio" | "mcp-http")
    pub conn_trust: DashMap<String, String>,
    /// full state URI -> entry
    pub states: DashMap<String, StateEntry>,
    /// correlation id -> pending invoke (controller waiting on app)
    pub pending_invokes: DashMap<String, PendingInvoke>,
    /// snapshot request id -> uri (broker waiting on app)
    pub pending_snapshots: DashMap<String, PendingSnapshot>,
    /// locate request id -> oneshot responder for `a2g.ui.locate` (500ms timeout, v0.3.0)
    pub pending_locates: DashMap<String, oneshot::Sender<Result<UiLocateResult, RpcError>>>,
    /// canonical instance -> LIFO undo stack
    pub undo_stacks: DashMap<String, Vec<UndoEntry>>,
    /// snapshot id -> pre-tile window geometries (Phase 5)
    pub snapshots: crate::window::SnapshotStore,
    /// sub_id -> subscription
    pub subs: DashMap<String, Subscription>,
    /// sub_id -> buffered events (debounce window)
    pub sub_buffers: DashMap<String, Vec<BusEvent>>,
    pub sub_timer_active: DashMap<String, bool>,
    /// canonical instance -> FIFO mutex for mutate/destructive
    pub instance_locks: DashMap<String, Arc<tokio::sync::Mutex<()>>>,
    pub audit_path: Option<PathBuf>,
    /// Async audit pipeline (M4.1). `None` in unit tests that only need sync fallback.
    /// `std` RwLock so the sync `audit()` path can read without await; set once at startup.
    pub audit_logger: std::sync::RwLock<Option<crate::security::audit::AuditLogger>>,
    /// Emergency-stop freeze flag (M4.3). New invokes fail closed with -32007.
    pub frozen: std::sync::atomic::AtomicBool,
    /// While true, event dispatches are buffered, not delivered (M4.3).
    pub events_paused: std::sync::atomic::AtomicBool,
    /// Synthetic cursor 2-phase handshake flag (§11.2, v0.3.0).
    pub cursor_mode: std::sync::atomic::AtomicBool,
    /// Last tracked synthetic cursor position in global DIPs (§11.2).
    pub last_cursor_pos: tokio::sync::Mutex<(f64, f64)>,
    /// Active hybrid screen recording & timeline sidecar manager (§11.4, v0.3.0).
    pub recording: crate::recording::RecordingManager,
    /// Declarative policy rules (M4.2). Read-heavy, reloaded atomically.
    pub policy: Arc<tokio::sync::RwLock<crate::broker::policy::Policy>>,
    /// MCP SSE fan-out for `notifications/tools/list_changed` (M4.4).
    pub mcp_notify: tokio::sync::broadcast::Sender<String>,
    pub ping_interval: Duration,
    pub ping_timeout: Duration,
}

pub struct PendingInvoke {
    pub controller_conn: String,
    /// App-side connection that owns the forwarded request (for cancel/freeze).
    pub app_conn: String,
    pub original_id: RpcId,
    pub instance_uri: String,
    pub responder: Option<oneshot::Sender<Result<serde_json::Value, RpcError>>>,
    /// True for `a2g.tool.invoke` of a mutating tier (drives LIFO supersede);
    /// false for `a2g.tool.undo` forwards (must not touch the stack on response).
    pub is_mutating: bool,
    /// Admission time (for `durationMs` in audit `tool.result`).
    pub started_at: std::time::Instant,
}

pub struct PendingSnapshot {
    pub uri: String,
}

impl Broker {
    pub fn new() -> Arc<Self> {
        Self::with_options(
            None,
            Duration::from_millis(10_000),
            Duration::from_millis(5_000),
        )
    }

    pub fn with_options(
        audit_path: Option<PathBuf>,
        ping_interval: Duration,
        ping_timeout: Duration,
    ) -> Arc<Self> {
        let (mcp_notify, _) = tokio::sync::broadcast::channel::<String>(64);
        Arc::new(Self {
            registry: DashMap::new(),
            focus: DashMap::new(),
            conn_to_instance: DashMap::new(),
            senders: DashMap::new(),
            last_seen: DashMap::new(),
            conn_trust: DashMap::new(),
            states: DashMap::new(),
            pending_invokes: DashMap::new(),
            pending_snapshots: DashMap::new(),
            pending_locates: DashMap::new(),
            undo_stacks: DashMap::new(),
            snapshots: crate::window::SnapshotStore::new(),
            subs: DashMap::new(),
            sub_buffers: DashMap::new(),
            sub_timer_active: DashMap::new(),
            instance_locks: DashMap::new(),
            audit_path,
            audit_logger: std::sync::RwLock::new(None),
            frozen: std::sync::atomic::AtomicBool::new(false),
            events_paused: std::sync::atomic::AtomicBool::new(false),
            cursor_mode: std::sync::atomic::AtomicBool::new(false),
            last_cursor_pos: tokio::sync::Mutex::new((0.0, 0.0)),
            recording: crate::recording::RecordingManager::new(),
            policy: Arc::new(tokio::sync::RwLock::new(
                crate::broker::policy::Policy::default_open(),
            )),
            mcp_notify,
            ping_interval,
            ping_timeout,
        })
    }

    /// Attach an async audit logger (daemon startup path).
    pub fn set_audit_logger(&self, logger: crate::security::audit::AuditLogger) {
        if let Ok(mut g) = self.audit_logger.write() {
            *g = Some(logger);
        }
        if self.audit_path.is_none() {
            // Keep audit_path in sync for legacy readers (best-effort).
        }
    }

    /// Emergency-stop flag (M4.3).
    pub fn is_frozen(&self) -> bool {
        self.frozen.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Synthetic cursor 2-phase execution flag (§11.2).
    pub fn is_cursor_mode(&self) -> bool {
        self.cursor_mode.load(std::sync::atomic::Ordering::SeqCst)
    }

    pub fn set_cursor_mode(&self, enabled: bool) {
        self.cursor_mode
            .store(enabled, std::sync::atomic::Ordering::SeqCst);
    }

    /// Transport trust tag for a connection (defaults to `"attested_local"`).
    pub fn trust_of(&self, conn_id: &str) -> String {
        self.conn_trust
            .get(conn_id)
            .map(|v| v.clone())
            .unwrap_or_else(|| "attested_local".to_string())
    }

    /// Reload `policy.toml` from `path`: absent → default-open, corrupt → keep
    /// last-good (with warning). Returns a human-readable summary.
    pub async fn reload_policy(&self, path: &std::path::Path) -> String {
        match crate::broker::policy::Policy::load(path) {
            Ok(Some(p)) => {
                *self.policy.write().await = p;
                format!("policy reloaded from {}", path.display())
            }
            Ok(None) => {
                *self.policy.write().await = crate::broker::policy::Policy::default_open();
                format!("no {} — default-open policy", path.display())
            }
            Err(e) => {
                warn!("policy reload failed, keeping last-good rules: {e}");
                format!("policy reload failed (keeping last-good): {e}")
            }
        }
    }

    /// Broadcast an MCP `notifications/tools/list_changed` to SSE subscribers.
    pub fn notify_mcp_list_changed(&self) {
        let line = serde_json::to_string(&serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/tools/list_changed",
            "params": {},
        }))
        .unwrap_or_default();
        let _ = self.mcp_notify.send(line);
    }

    pub fn instance_lock(&self, canonical: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.instance_locks
            .entry(canonical.to_string())
            .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(())))
            .clone()
    }

    /// Resolve `a2g://app/@focused/...` to a concrete canonical instance.
    /// Returns the canonical instance URI string.
    pub fn resolve_instance(&self, app_id: &str, instance_id: &str) -> Option<String> {
        if instance_id == "@focused" {
            self.focus.get(app_id).map(|v| v.clone())
        } else {
            Some(A2gUri::canonical_instance_of(app_id, instance_id))
        }
    }

    /// Parse a target URI and resolve `@focused`. Returns (canonical, identifier).
    pub fn resolve_target(&self, target: &str) -> Result<(String, String), RpcError> {
        let uri: A2gUri = target
            .parse()
            .map_err(|e| RpcError::element_not_mounted(format!("bad target uri: {e}")))?;
        let canonical = self
            .resolve_instance(&uri.app_id, &uri.instance_id)
            .ok_or_else(|| {
                RpcError::element_not_mounted(format!("no focused instance for {}", uri.app_id))
            })?;
        if !self.registry.contains_key(&canonical) {
            return Err(RpcError::instance_disconnected(canonical));
        }
        Ok((canonical, uri.identifier))
    }

    /// Parse a state URI and resolve `@focused`. Returns concrete full URI.
    pub fn resolve_state_uri(&self, uri_s: &str) -> Result<String, RpcError> {
        let uri: A2gUri = uri_s
            .parse()
            .map_err(|e| RpcError::element_not_mounted(format!("bad state uri: {e}")))?;
        let canonical = self
            .resolve_instance(&uri.app_id, &uri.instance_id)
            .ok_or_else(|| {
                RpcError::element_not_mounted(format!("no focused instance for {}", uri.app_id))
            })?;
        Ok(format!("{canonical}/states/{}", uri.identifier))
    }

    pub async fn send_to_conn(&self, conn_id: &str, line: String) {
        if let Some(s) = self.senders.get(conn_id) {
            let _ = s.send(line).await;
        }
    }

    /// Structured audit emit (M4.1). Routes into the async logger when present,
    /// else falls back to the legacy sync file append (tests).
    pub fn audit_struct(&self, event: crate::security::audit::AuditEvent) {
        let value = serde_json::to_value(event).unwrap_or(serde_json::Value::Null);
        let logger = self.audit_logger.read().ok().and_then(|g| g.clone());
        if let Some(logger) = logger {
            logger.log(value);
        } else {
            self.audit(value);
        }
    }

    pub fn audit(&self, event: serde_json::Value) {
        let Some(path) = self.audit_path.clone() else {
            return;
        };
        let mut obj = event;
        let ts = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0);
        if obj.get("timestamp").is_none() {
            obj["timestamp"] = serde_json::json!(ts);
        }
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
        {
            let _ = writeln!(f, "{}", serde_json::to_string(&obj).unwrap_or_default());
        }
    }
}

impl Default for Broker {
    fn default() -> Self {
        let (mcp_notify, _) = tokio::sync::broadcast::channel::<String>(64);
        Self {
            registry: DashMap::new(),
            focus: DashMap::new(),
            conn_to_instance: DashMap::new(),
            senders: DashMap::new(),
            last_seen: DashMap::new(),
            conn_trust: DashMap::new(),
            states: DashMap::new(),
            pending_invokes: DashMap::new(),
            pending_snapshots: DashMap::new(),
            pending_locates: DashMap::new(),
            undo_stacks: DashMap::new(),
            snapshots: crate::window::SnapshotStore::new(),
            subs: DashMap::new(),
            sub_buffers: DashMap::new(),
            sub_timer_active: DashMap::new(),
            instance_locks: DashMap::new(),
            audit_path: None,
            audit_logger: std::sync::RwLock::new(None),
            frozen: std::sync::atomic::AtomicBool::new(false),
            events_paused: std::sync::atomic::AtomicBool::new(false),
            cursor_mode: std::sync::atomic::AtomicBool::new(false),
            last_cursor_pos: tokio::sync::Mutex::new((0.0, 0.0)),
            recording: crate::recording::RecordingManager::new(),
            policy: Arc::new(tokio::sync::RwLock::new(
                crate::broker::policy::Policy::default_open(),
            )),
            mcp_notify,
            ping_interval: Duration::from_millis(10_000),
            ping_timeout: Duration::from_millis(5_000),
        }
    }
}

/// Validate `arguments` against a tool's JSON Schema `inputSchema`.
/// Returns `Ok(())` when valid (or when the schema cannot be compiled —
/// logged and skipped so exotic Draft 2020-12 keywords never break routing).
pub fn validate_arguments(
    input_schema: &serde_json::Value,
    args: &serde_json::Value,
) -> Result<(), String> {
    let validator = match jsonschema::validator_for(input_schema) {
        Ok(v) => v,
        Err(e) => {
            warn!("inputSchema compile failed, skipping validation: {e}");
            return Ok(());
        }
    };
    let errors: Vec<String> = validator.iter_errors(args).map(|e| e.to_string()).collect();
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("; "))
    }
}

/// Seed helper used by registry + tests.
pub fn state_uri_for(canonical: &str, name: &str) -> String {
    format!("{canonical}/states/{name}")
}
