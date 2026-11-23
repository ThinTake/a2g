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
    /// full state URI -> entry
    pub states: DashMap<String, StateEntry>,
    /// correlation id -> pending invoke (controller waiting on app)
    pub pending_invokes: DashMap<String, PendingInvoke>,
    /// snapshot request id -> uri (broker waiting on app)
    pub pending_snapshots: DashMap<String, PendingSnapshot>,
    /// canonical instance -> LIFO undo stack
    pub undo_stacks: DashMap<String, Vec<UndoEntry>>,
    /// sub_id -> subscription
    pub subs: DashMap<String, Subscription>,
    /// sub_id -> buffered events (debounce window)
    pub sub_buffers: DashMap<String, Vec<BusEvent>>,
    pub sub_timer_active: DashMap<String, bool>,
    /// canonical instance -> FIFO mutex for mutate/destructive
    pub instance_locks: DashMap<String, Arc<tokio::sync::Mutex<()>>>,
    pub audit_path: Option<PathBuf>,
    pub ping_interval: Duration,
    pub ping_timeout: Duration,
}

pub struct PendingInvoke {
    pub controller_conn: String,
    pub original_id: RpcId,
    pub instance_uri: String,
    pub responder: Option<oneshot::Sender<Result<serde_json::Value, RpcError>>>,
    /// True for `a2g.tool.invoke` of a mutating tier (drives LIFO supersede);
    /// false for `a2g.tool.undo` forwards (must not touch the stack on response).
    pub is_mutating: bool,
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
        Arc::new(Self {
            registry: DashMap::new(),
            focus: DashMap::new(),
            conn_to_instance: DashMap::new(),
            senders: DashMap::new(),
            last_seen: DashMap::new(),
            states: DashMap::new(),
            pending_invokes: DashMap::new(),
            pending_snapshots: DashMap::new(),
            undo_stacks: DashMap::new(),
            subs: DashMap::new(),
            sub_buffers: DashMap::new(),
            sub_timer_active: DashMap::new(),
            instance_locks: DashMap::new(),
            audit_path,
            ping_interval,
            ping_timeout,
        })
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
        Self {
            registry: DashMap::new(),
            focus: DashMap::new(),
            conn_to_instance: DashMap::new(),
            senders: DashMap::new(),
            last_seen: DashMap::new(),
            states: DashMap::new(),
            pending_invokes: DashMap::new(),
            pending_snapshots: DashMap::new(),
            undo_stacks: DashMap::new(),
            subs: DashMap::new(),
            sub_buffers: DashMap::new(),
            sub_timer_active: DashMap::new(),
            instance_locks: DashMap::new(),
            audit_path: None,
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
