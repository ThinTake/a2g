//! Structured audit trail (`~/.local/state/agentbus/audit.jsonl`).
//!
//! Every tool invocation, undo, cancellation, policy denial and emergency-stop
//! transition is appended as one compact JSON object per line. The routing path
//! never blocks on disk: [`AuditLogger::log`] uses `try_send` into a bounded
//! channel owned by a background writer task. When the channel is full the
//! record is dropped and a counter is bumped (visible via `dropped()` and a
//! `tracing::warn!`), so a slow disk can never stall RPC routing.
//!
//! Rotation: when the next line would push the file past `max_bytes`
//! (default 20 MB), the writer renames `audit.jsonl` → `audit.jsonl.1`
//! (single backup, overwritten) and continues. No compression in Phase 4.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use tracing::warn;

/// Default rotation threshold: 20 MB.
pub const DEFAULT_MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Bounded channel depth: bursts beyond this drop (counted), never block.
pub const CHANNEL_DEPTH: usize = 1024;

/// One audit record. Serialized as a single JSON line.
/// Field names are the operator-facing schema (see `specs/plan/docs/11-audit.md`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEvent {
    /// RFC 3339 millis UTC (e.g. `2026-11-23T12:00:00.123Z`).
    pub timestamp: String,
    #[serde(rename = "eventType")]
    pub event_type: String,
    #[serde(rename = "agentId", default)]
    pub agent_id: String,
    #[serde(rename = "trustLevel", default)]
    pub trust_level: String,
    #[serde(rename = "targetUri", default)]
    pub target_uri: String,
    #[serde(rename = "actionId", skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(rename = "visualMode", skip_serializing_if = "Option::is_none")]
    pub visual_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(rename = "durationMs", skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(rename = "stateDelta", skip_serializing_if = "Option::is_none")]
    pub state_delta: Option<serde_json::Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl AuditEvent {
    pub fn now(
        event_type: impl Into<String>,
        agent_id: impl Into<String>,
        trust_level: impl Into<String>,
        target_uri: impl Into<String>,
    ) -> Self {
        Self {
            timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            event_type: event_type.into(),
            agent_id: agent_id.into(),
            trust_level: trust_level.into(),
            target_uri: target_uri.into(),
            action_id: None,
            visual_mode: None,
            status: None,
            duration_ms: None,
            state_delta: None,
            detail: None,
        }
    }
}

/// Cloneable handle to the background audit writer.
#[derive(Debug, Clone)]
pub struct AuditLogger {
    tx: mpsc::Sender<serde_json::Value>,
    dropped: Arc<AtomicU64>,
}

impl AuditLogger {
    /// Spawn the background writer for `path` with rotation at `max_bytes`.
    /// Creates parent dirs eagerly. Returns the logger handle.
    pub fn spawn(path: PathBuf, max_bytes: u64) -> Self {
        let (tx, rx) = mpsc::channel::<serde_json::Value>(CHANNEL_DEPTH);
        let dropped = Arc::new(AtomicU64::new(0));
        let dropped_task = dropped.clone();
        tokio::spawn(async move {
            writer_task(path, max_bytes, rx, dropped_task).await;
        });
        Self { tx, dropped }
    }

    /// Spawn with defaults (`audit.jsonl`, 20 MB). No-op logger when the state
    /// dir cannot be created is handled by the caller checking `path`.
    pub fn spawn_default() -> Self {
        Self::spawn(crate::security::default_audit_path(), DEFAULT_MAX_BYTES)
    }

    /// Append one record. Never blocks and never fails the caller: on a full
    /// channel the record is dropped and counted.
    pub fn log(&self, mut event: serde_json::Value) {
        if event.get("timestamp").is_none() {
            event["timestamp"] = serde_json::json!(
                chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
            );
        }
        if self.tx.try_send(event).is_err() {
            let n = self.dropped.fetch_add(1, Ordering::Relaxed) + 1;
            if n == 1 || n.is_multiple_of(100) {
                warn!("audit channel full, dropped {n} record(s)");
            }
        }
    }

    /// Number of records dropped due to a full channel.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// Test hook: is the channel currently full?
    #[cfg(test)]
    pub fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
}

async fn writer_task(
    path: PathBuf,
    max_bytes: u64,
    mut rx: mpsc::Receiver<serde_json::Value>,
    _dropped: Arc<AtomicU64>,
) {
    use tokio::io::AsyncWriteExt;
    if let Some(parent) = path.parent() {
        let _ = tokio::fs::create_dir_all(parent).await;
    }
    // Open lazily on first record so an idle daemon creates no file.
    let mut file: Option<tokio::fs::File> = None;
    let mut len: u64 = tokio::fs::metadata(&path)
        .await
        .map(|m| m.len())
        .unwrap_or(0);
    while let Some(event) = rx.recv().await {
        let line = format!(
            "{}\n",
            serde_json::to_string(&event)
                .unwrap_or_else(|_| "{\"eventType\":\"encode_error\"}".into())
        );
        if len + line.len() as u64 > max_bytes {
            // Rotate: close, rename to .1 (overwrite), reopen fresh.
            drop(file.take());
            let backup = path.with_extension("jsonl.1");
            let _ = tokio::fs::remove_file(&backup).await;
            if tokio::fs::rename(&path, &backup).await.is_ok() {
                len = 0;
            } else {
                // Rename failed (e.g. file never existed): start fresh length.
                len = 0;
            }
        }
        if file.is_none() {
            match tokio::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(&path)
                .await
            {
                Ok(f) => file = Some(f),
                Err(e) => {
                    warn!("audit open failed ({}): {e}", path.display());
                    continue;
                }
            }
        }
        if let Some(f) = file.as_mut() {
            if f.write_all(line.as_bytes()).await.is_err() {
                warn!("audit write failed; reopening next record");
                drop(file.take());
                continue;
            }
            len += line.len() as u64;
        }
    }
}

/// Read the last `limit` lines of `path`, optionally filtered by `agent` substring.
/// Returns newest-last (file order) parsed values; corrupt lines are skipped.
pub fn tail(path: &std::path::Path, limit: usize, agent: Option<&str>) -> Vec<serde_json::Value> {
    let Ok(content) = std::fs::read_to_string(path) else {
        return vec![];
    };
    let mut out: Vec<serde_json::Value> = content
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| match agent {
            Some(a) => {
                v.get("agentId")
                    .and_then(|x| x.as_str())
                    .map(|s| s.contains(a))
                    .unwrap_or(false)
                    || v.get("agent")
                        .and_then(|x| x.as_str())
                        .map(|s| s.contains(a))
                        .unwrap_or(false)
            }
            None => true,
        })
        .collect();
    if out.len() > limit {
        out.drain(..out.len() - limit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn rotation_creates_backup_and_keeps_writing() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let logger = AuditLogger::spawn(path.clone(), 200);
        for i in 0..20 {
            logger.log(serde_json::json!({"eventType": "tool.invoke", "agentId": "t", "i": i}));
        }
        // Wait for the writer to flush + rotate.
        for _ in 0..100 {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            let backup_exists = path.with_extension("jsonl.1").exists();
            let main_ok = std::fs::read_to_string(&path)
                .map(|c| c.lines().count() > 0)
                .unwrap_or(false);
            if backup_exists && main_ok {
                break;
            }
        }
        assert!(
            path.with_extension("jsonl.1").exists(),
            "rotation backup must exist"
        );
        assert!(
            std::fs::read_to_string(&path).unwrap().lines().count() > 0,
            "main log keeps receiving records after rotation"
        );
    }

    #[test]
    fn tail_limit_and_agent_filter() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("audit.jsonl");
        let mut f = String::new();
        for i in 0..10 {
            f.push_str(
                &serde_json::to_string(&serde_json::json!({
                    "eventType": "tool.invoke",
                    "agentId": if i % 2 == 0 { "alice" } else { "bob" },
                    "i": i,
                }))
                .unwrap(),
            );
            f.push('\n');
        }
        f.push_str("not json\n");
        std::fs::write(&path, f).unwrap();
        let last3 = tail(&path, 3, None);
        assert_eq!(last3.len(), 3);
        assert_eq!(last3[2]["i"], serde_json::json!(9));
        let alice = tail(&path, 100, Some("alice"));
        assert_eq!(alice.len(), 5);
        assert!(alice
            .iter()
            .all(|v| v["agentId"] == serde_json::json!("alice")));
    }

    #[test]
    fn audit_event_uses_rfc3339_millis() {
        let e = AuditEvent::now("tool.invoke", "abus", "ipc", "a2g://a/b/tools/t");
        assert!(e.timestamp.contains('T'));
        assert!(chrono::DateTime::parse_from_rfc3339(&e.timestamp).is_ok());
    }
}
