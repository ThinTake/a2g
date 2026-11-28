//! Minimal NDJSON IPC client (`agentbus-tray` → `abusd`).
//!
//! Same wire shape as `abus` (`crates/abus/src/client.rs`): one compact
//! JSON-RPC object per `\n`-terminated line, skip id-less heartbeats
//! (`a2g.session.ping`), correlate by `id`. The tray never sends
//! `a2g.session.register`; it is a controller, not an app.

use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use a2g_protocol::AppsListResult;
use futures::{SinkExt, StreamExt};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_util::codec::{Framed, LinesCodec};

use crate::paths::default_ipc_endpoint;

/// NDJSON framing cap — must match `abusd::transport::MAX_LINE_LEN` (16 MB).
pub const MAX_LINE_LEN: usize = 16 * 1024 * 1024;

/// Per-request timeout (Studio uses 15 s; `abus` uses 35 s for long tools —
/// tray status calls are all fast reads).
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

static REQ_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_id() -> String {
    format!("tray-{}", REQ_SEQ.fetch_add(1, Ordering::Relaxed))
}

/// Tray-side IPC failures. `Unreachable` means the daemon is offline.
#[derive(Debug)]
pub enum IpcError {
    Unreachable(String),
    Rpc { code: i64, message: String },
    Io(String),
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable(endpoint) => write!(
                f,
                "abusd is not running at {endpoint}. Start it with 'abusd'."
            ),
            Self::Rpc { code, message } => write!(f, "E{code} {message}"),
            Self::Io(detail) => write!(f, "io error: {detail}"),
        }
    }
}

impl IpcError {
    /// True for `-32007 EmergencyStop` — the tray tracks frozen state locally.
    pub fn is_emergency_stop(&self) -> bool {
        matches!(self, Self::Rpc { code: -32007, .. })
    }
}

type BoxStream = Box<dyn IoStream>;

trait IoStream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> IoStream for T {}

pub struct BusClient {
    framed: Framed<BoxStream, LinesCodec>,
    #[allow(dead_code)]
    pub endpoint: String,
}

impl BusClient {
    pub async fn connect(socket_override: Option<&str>) -> Result<Self, IpcError> {
        let endpoint = socket_override
            .map(str::to_string)
            .unwrap_or_else(default_ipc_endpoint);
        let stream: BoxStream = connect_stream(&endpoint).await?;
        let framed = Framed::new(stream, LinesCodec::new_with_max_length(MAX_LINE_LEN));
        Ok(Self { framed, endpoint })
    }

    /// Send one JSON-RPC request and wait for the matching response.
    pub async fn call(
        &mut self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<serde_json::Value, IpcError> {
        let id = next_id();
        let req = serde_json::json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params,
        });
        let line = serde_json::to_string(&req)
            .map_err(|e| IpcError::Io(format!("encode request: {e}")))?;
        self.framed
            .send(line)
            .await
            .map_err(|e| IpcError::Io(format!("send: {e}")))?;
        self.recv_response(&id).await
    }

    async fn recv_response(&mut self, want: &str) -> Result<serde_json::Value, IpcError> {
        let deadline = tokio::time::sleep(REQUEST_TIMEOUT);
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                _ = &mut deadline => {
                    return Err(IpcError::Io(format!("timed out waiting for reply to {want}")));
                }
                next = self.framed.next() => {
                    let line = match next {
                        Some(Ok(l)) => l,
                        Some(Err(e)) => return Err(IpcError::Io(format!("framing: {e}"))),
                        None => return Err(IpcError::Io("connection closed".to_string())),
                    };
                    // Malformed lines are skipped, never fatal (Studio rule).
                    let v: serde_json::Value = match serde_json::from_str(&line) {
                        Ok(v) => v,
                        Err(_) => continue,
                    };
                    if v.get("id").is_none() {
                        continue; // heartbeat ping or dispatch notification
                    }
                    let got = v.get("id").and_then(|i| i.as_str()).unwrap_or("");
                    if got != want {
                        continue;
                    }
                    if let Some(err) = v.get("error") {
                        let code = err.get("code").and_then(|c| c.as_i64()).unwrap_or(-1);
                        let message = err
                            .get("message")
                            .and_then(|m| m.as_str())
                            .unwrap_or("rpc error")
                            .to_string();
                        return Err(IpcError::Rpc { code, message });
                    }
                    return Ok(v.get("result").cloned().unwrap_or(serde_json::Value::Null));
                }
            }
        }
    }

    /// `a2g.apps.list` → connected instance summaries.
    pub async fn apps_list(&mut self) -> Result<Vec<a2g_protocol::AppSummary>, IpcError> {
        let result = self.call("a2g.apps.list", serde_json::json!({})).await?;
        let parsed: AppsListResult = serde_json::from_value(result)
            .map_err(|e| IpcError::Io(format!("decode apps.list: {e}")))?;
        Ok(parsed.apps)
    }

    /// `a2g.broker.emergency_stop` → number of cancelled in-flight calls.
    pub async fn emergency_stop(&mut self) -> Result<u64, IpcError> {
        let result = self
            .call("a2g.broker.emergency_stop", serde_json::json!({}))
            .await?;
        Ok(result
            .get("cancelled")
            .and_then(|v| v.as_u64())
            .unwrap_or(0))
    }

    /// `a2g.broker.resume` → broker unfrozen, buffered events flushed.
    pub async fn resume(&mut self) -> Result<(), IpcError> {
        self.call("a2g.broker.resume", serde_json::json!({}))
            .await?;
        Ok(())
    }
}

async fn connect_stream(endpoint: &str) -> Result<BoxStream, IpcError> {
    #[cfg(unix)]
    {
        if !crate::paths::is_pipe_endpoint(endpoint) {
            let stream = tokio::net::UnixStream::connect(endpoint)
                .await
                .map_err(|e| {
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::ConnectionRefused
                            | io::ErrorKind::ConnectionReset
                    ) {
                        IpcError::Unreachable(endpoint.to_string())
                    } else {
                        IpcError::Io(format!("connect {endpoint}: {e}"))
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
                    IpcError::Unreachable(endpoint.to_string())
                } else {
                    IpcError::Io(format!("connect {endpoint}: {e}"))
                }
            })?;
        return Ok(Box::new(stream));
    }
    #[allow(unreachable_code)]
    {
        #[cfg(not(windows))]
        if crate::paths::is_pipe_endpoint(endpoint) {
            return Err(IpcError::Io(format!(
                "pipe endpoint not supported on this platform: {endpoint}"
            )));
        }
        Err(IpcError::Io(format!("cannot connect to {endpoint}")))
    }
}

/// One-shot status probe used by `--dump-menu` and the poller: connect,
/// `apps.list`, disconnect. `Ok(None)` means the broker is offline.
pub async fn probe_status(
    socket_override: Option<&str>,
) -> Result<Option<Vec<a2g_protocol::AppSummary>>, IpcError> {
    match BusClient::connect(socket_override).await {
        Ok(mut client) => Ok(Some(client.apps_list().await?)),
        Err(IpcError::Unreachable(_)) => Ok(None),
        Err(e) => Err(e),
    }
}
