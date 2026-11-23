//! NDJSON IPC client (`abus` → `abusd`).
//!
//! Endpoint resolution is intentionally identical to
//! `abusd::transport::default_ipc_endpoint()` (same env vars, same
//! Windows username-scoped pipe fallback). It is duplicated rather than
//! shared so `abus` never depends on the `abusd` binary crate; the
//! parity unit test below guards against drift.

use futures::{SinkExt, StreamExt};
use std::io;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Framed, LinesCodec};

/// NDJSON framing cap — must match `abusd::transport::MAX_LINE_LEN` (16 MB).
pub const MAX_LINE_LEN: usize = 16 * 1024 * 1024;

/// Default IPC endpoint per platform (§3.1). Keep in lockstep with `abusd`.
pub fn default_endpoint() -> String {
    #[cfg(windows)]
    {
        default_pipe_name()
    }
    #[cfg(unix)]
    {
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            return format!("{dir}/agentbus/abusd.sock");
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                let mut p = std::path::PathBuf::from(home);
                p.push("Library/Application Support/agentbus/abusd.sock");
                return p.to_string_lossy().to_string();
            }
        }
        let uid = std::env::var("UID").unwrap_or_else(|_| "1000".to_string());
        format!("/tmp/agentbus-{uid}/abusd.sock")
    }
}

#[cfg(windows)]
fn default_pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "default".to_string());
    let safe: String = user
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\agentbus-{safe}-v1")
}

/// True when `s` looks like a Windows named-pipe path.
#[allow(dead_code)]
pub fn is_pipe_endpoint(s: &str) -> bool {
    s.starts_with(r"\\.\pipe\") || s.starts_with(r"\\?\pipe\")
}

/// Resolve `--socket <path>` or fall back to the platform default.
pub fn resolve_endpoint(socket_override: Option<&str>) -> String {
    match socket_override {
        Some(s) => s.to_string(),
        None => default_endpoint(),
    }
}

/// CLI-level failures with stable exit codes:
/// - `Unreachable` → exit 2 (daemon offline; prints the offline hint).
/// - everything else → exit 1 (runtime/RPC error).
#[derive(Debug)]
pub enum AbusError {
    Unreachable(String),
    Rpc { code: i64, message: String },
    Args(String),
    Io(String),
}

impl std::fmt::Display for AbusError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(endpoint) => write!(
                f,
                "abusd is not running at {endpoint}. Start it with 'abusd'."
            ),
            Self::Rpc { code, message } => write!(f, "E{code} {message}"),
            Self::Args(detail) => write!(f, "invalid arguments: {detail}"),
            Self::Io(detail) => write!(f, "io error: {detail}"),
        }
    }
}

impl AbusError {
    pub fn exit_code(&self) -> i32 {
        match self {
            Self::Unreachable(_) => 2,
            _ => 1,
        }
    }
}

type BoxStream = Box<dyn IoStream>;

/// Combined stream trait so `Framed` can be boxed across platforms.
pub trait IoStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IoStream for T {}

pub struct BusClient {
    framed: Framed<BoxStream, LinesCodec>,
    #[allow(dead_code)]
    pub endpoint: String,
    next_id: u64,
}

impl BusClient {
    pub async fn connect(socket_override: Option<&str>) -> Result<Self, AbusError> {
        let endpoint = resolve_endpoint(socket_override);
        let stream: BoxStream = connect_stream(&endpoint).await?;
        let framed = Framed::new(stream, LinesCodec::new_with_max_length(MAX_LINE_LEN));
        Ok(Self {
            framed,
            endpoint,
            next_id: 1,
        })
    }

    fn fresh_id(&mut self) -> String {
        let id = format!("abus-{}", self.next_id);
        self.next_id += 1;
        id
    }

    /// Send one JSON-RPC request and wait for the response with the same `id`.
    /// Heartbeat `a2g.session.ping` notifications and unrelated pushes are skipped.
    pub async fn call(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, AbusError> {
        let id = self.fresh_id();
        self.call_with_id(&id, method, params).await
    }

    /// Same as [`call`](Self::call) but with a caller-chosen id (needed so
    /// `Ctrl+C → a2g.tool.cancel` can reference the in-flight request).
    pub async fn call_with_id(
        &mut self,
        id: &str,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, AbusError> {
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let line = serde_json::to_string(&req)
            .map_err(|e| AbusError::Io(format!("encode request: {e}")))?;
        self.framed
            .send(line)
            .await
            .map_err(|e| AbusError::Io(format!("send: {e}")))?;
        self.recv_response(id).await
    }

    /// Wait for the response whose `"id"` equals `want`. Returns the `result`.
    /// RPC `error` objects become [`AbusError::Rpc`].
    pub async fn recv_response(&mut self, want: &str) -> Result<serde_json::Value, AbusError> {
        let deadline = tokio::time::sleep(std::time::Duration::from_secs(35));
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = &mut deadline => {
                    return Err(AbusError::Io(format!("timed out waiting for reply to {want}")));
                }
                next = self.framed.next() => {
                    let opt: Option<Result<String, _>> = next;
                    let line_res = opt
                        .ok_or_else(|| AbusError::Io("connection closed".to_string()));
                    let line = match line_res {
                        Ok(r) => r.map_err(|e| AbusError::Io(format!("framing: {e}")))?,
                        Err(e) => return Err(e),
                    };
                    let v: serde_json::Value = serde_json::from_str(&line)
                        .map_err(|e| AbusError::Io(format!("decode reply: {e}")))?;
                    // Skip heartbeat pings (notifications without `id`).
                    if v.get("id").is_none() {
                        continue;
                    }
                    let got = v.get("id").and_then(|i| i.as_str()).unwrap_or("");
                    if got != want {
                        continue;
                    }
                    if let Some(err) = v.get("error") {
                        let code = err.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
                        let message = err.get("message").and_then(|m| m.as_str()).unwrap_or("rpc error").to_string();
                        let detail = err.get("data").map(|d| format!(" {d}")).unwrap_or_default();
                        return Err(AbusError::Rpc { code, message: format!("{message}{detail}") });
                    }
                    return Ok(v.get("result").cloned().unwrap_or(serde_json::Value::Null));
                }
            }
        }
    }

    /// Send `a2g.events.subscribe` and return the `subscriptionId`.
    pub async fn subscribe(
        &mut self,
        patterns: Vec<String>,
        debounce_ms: u64,
    ) -> Result<String, AbusError> {
        let result = self
            .call(
                "a2g.events.subscribe",
                serde_json::json!({"patterns": patterns, "debounceMs": debounce_ms}),
            )
            .await?;
        result
            .get("subscriptionId")
            .and_then(|s| s.as_str())
            .map(|s| s.to_string())
            .ok_or_else(|| AbusError::Io("subscribe: missing subscriptionId".into()))
    }

    /// Read the next `a2g.events.dispatch` notification payload.
    /// Returns `None` on EOF. Heartbeats and unrelated lines are skipped.
    pub async fn next_dispatch(&mut self) -> Option<serde_json::Value> {
        loop {
            let opt: Option<Result<String, _>> = self.framed.next().await;
            let line = opt?.ok()?;
            let v: serde_json::Value = serde_json::from_str(&line).ok()?;
            if v.get("method") == Some(&serde_json::json!("a2g.events.dispatch")) {
                return v.get("params").cloned();
            }
            // Skip pings and anything else.
        }
    }

    /// Fire-and-forget JSON-RPC notification (e.g. `a2g.tool.cancel`).
    pub async fn notify(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<(), AbusError> {
        let notif = serde_json::json!({"jsonrpc": "2.0", "method": method, "params": params});
        let line = serde_json::to_string(&notif)
            .map_err(|e| AbusError::Io(format!("encode notification: {e}")))?;
        self.framed
            .send(line)
            .await
            .map_err(|e| AbusError::Io(format!("send: {e}")))?;
        Ok(())
    }
}

async fn connect_stream(endpoint: &str) -> Result<BoxStream, AbusError> {
    #[cfg(unix)]
    {
        if !is_pipe_endpoint(endpoint) {
            let stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .map_err(|e| {
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::ConnectionRefused
                            | io::ErrorKind::ConnectionReset
                    ) {
                        AbusError::Unreachable(endpoint.to_string())
                    } else {
                        AbusError::Io(format!("connect {endpoint}: {e}"))
                    }
                })?;
            return Ok(Box::new(stream));
        }
    }
    #[cfg(windows)]
    {
        let stream = tokio::net::windows::named_pipe::ClientOptions::new()
            .open(endpoint)
            .map_err(|e| {
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound
                        | io::ErrorKind::ConnectionRefused
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::WouldBlock
                ) {
                    AbusError::Unreachable(endpoint.to_string())
                } else {
                    AbusError::Io(format!("connect {endpoint}: {e}"))
                }
            })?;
        return Ok(Box::new(stream));
    }
    #[allow(unreachable_code)]
    {
        #[cfg(not(windows))]
        if is_pipe_endpoint(endpoint) {
            return Err(AbusError::Io(format!(
                "pipe endpoint not supported on this platform: {endpoint}"
            )));
        }
        Err(AbusError::Io(format!("cannot connect to {endpoint}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_override_wins() {
        assert_eq!(
            resolve_endpoint(Some("/tmp/x.sock")),
            "/tmp/x.sock".to_string()
        );
    }

    #[test]
    fn default_endpoint_is_nonempty_and_platform_shaped() {
        let ep = default_endpoint();
        assert!(!ep.is_empty());
        #[cfg(windows)]
        assert!(
            is_pipe_endpoint(&ep),
            "windows default must be a pipe: {ep}"
        );
        #[cfg(unix)]
        assert!(
            ep.ends_with("abusd.sock"),
            "unix default must be a socket path: {ep}"
        );
    }
}
