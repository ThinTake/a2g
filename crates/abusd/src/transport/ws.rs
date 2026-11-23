//! Loopback WebSocket transport (§3, §11).
//!
//! `ws://127.0.0.1:<port>/v1/a2g` with per-session 256-bit bearer token and
//! strict `Origin` allowlist. Each accepted socket behaves identically to an
//! IPC connection: one discrete UTF-8 text frame per JSON-RPC object, bridged
//! into the same broker connection loop (tagged `WebSocket` for audit).

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::ws::{Message, WebSocket};
use axum::extract::{State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::get;
use futures::{SinkExt, StreamExt};
use rand::RngCore;
use tokio::sync::mpsc;
use tracing::{info, warn};
use uuid::Uuid;

use crate::broker::router::{handle_line, on_disconnect};
use crate::broker::Broker;

#[derive(Clone)]
struct WsState {
    broker: Arc<Broker>,
    token: String,
}

/// Resolve the token file path.
///
/// Precedence: `$AGENTBUS_STATE_DIR/session.token` (tests/CI) →
/// `$XDG_CONFIG_HOME/agentbus/session.token` → `~/.config/agentbus/session.token`
/// (Windows: `%USERPROFILE%\.config\agentbus\session.token`).
pub fn token_path() -> PathBuf {
    if let Ok(dir) = std::env::var("AGENTBUS_STATE_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("session.token");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("agentbus").join("session.token");
        }
    }
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile)
                .join(".config")
                .join("agentbus")
                .join("session.token");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("agentbus")
            .join("session.token");
    }
    PathBuf::from(".config")
        .join("agentbus")
        .join("session.token")
}

/// Generate a fresh 256-bit token (64 lowercase hex chars).
pub fn generate_token() -> String {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    hex::encode(bytes)
}

/// Write `token` atomically to `path` (tmp + rename), best-effort `0600`.
pub fn write_token_file(path: &PathBuf, token: &str) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    let tmp = path.with_extension("token.tmp");
    std::fs::write(&tmp, format!("{token}\n"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
    }
    // Windows: user-only ACL hardening defers (documented deviation);
    // file is created without world-readable sharing by default.
    std::fs::rename(&tmp, path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

/// Ensure a token exists: `override_token` (dev flag) wins, else reuse the
/// file when present, else generate + persist. Returns `(token, path)`.
pub fn ensure_token(override_token: Option<String>) -> anyhow::Result<(String, PathBuf)> {
    let path = token_path();
    if let Some(t) = override_token {
        let t = t.trim().to_string();
        if t.len() < 16 {
            anyhow::bail!("--ws-token too short (need hex session token)");
        }
        return Ok((t, path));
    }
    if let Ok(existing) = std::fs::read_to_string(&path) {
        let t = existing.trim().to_string();
        if t.len() >= 16 {
            return Ok((t, path));
        }
    }
    let token = generate_token();
    write_token_file(&path, &token)?;
    Ok((token, path))
}

/// Extract a `token.<hex>` entry from a `Sec-WebSocket-Protocol` header value.
/// Accepts `a2g.v1, token.<hex>` in any order, whitespace-tolerant.
pub fn parse_subprotocol_token(header: &str) -> Option<String> {
    for part in header.split(',') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("token.") {
            let rest = rest.trim();
            if !rest.is_empty() {
                return Some(rest.to_string());
            }
        }
    }
    None
}

/// True when `Authorization: Bearer <expected>` (exact match).
pub fn bearer_matches(auth_header: &str, expected: &str) -> bool {
    let v = auth_header.trim();
    match v.strip_prefix("Bearer ") {
        Some(t) => t.trim() == expected,
        None => false,
    }
}

/// Strict Origin allowlist (§11): missing/empty Origin is allowed (native WS
/// clients send none); otherwise the host must be loopback or a known
/// webview scheme. `app://-` (and any `app://` origin) is allowed.
pub fn is_origin_allowed(origin: Option<&str>) -> bool {
    let Some(raw) = origin else { return true };
    let o = raw.trim();
    if o.is_empty() {
        return true;
    }
    if o.starts_with("app://") {
        return true;
    }
    // Extract host from `scheme://host[:port][/...]`.
    let after_scheme = o.split("://").nth(1).unwrap_or(o);
    let host: String = if let Some(stripped) = after_scheme.strip_prefix('[') {
        // IPv6 literal: [::1]:port/...
        stripped.split(']').next().unwrap_or("").to_string()
    } else {
        after_scheme
            .split(['/', ':', '?', '#'])
            .next()
            .unwrap_or("")
            .to_string()
    };
    let host = host.to_lowercase();
    matches!(host.as_str(), "localhost" | "127.0.0.1" | "::1")
}

fn check_auth(headers: &HeaderMap, expected: &str) -> bool {
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        if bearer_matches(auth, expected) {
            return true;
        }
    }
    // HeaderMap joins repeated headers; also check both casings key.
    for key in ["sec-websocket-protocol", "Sec-WebSocket-Protocol"] {
        if let Some(v) = headers.get(key).and_then(|v| v.to_str().ok()) {
            if let Some(tok) = parse_subprotocol_token(v) {
                if tok == expected {
                    return true;
                }
            }
        }
    }
    false
}

async fn ws_handler(
    State(state): State<WsState>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    if !is_origin_allowed(origin.as_deref()) {
        warn!("ws rejected: forbidden origin {:?}", origin);
        return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
    }
    if !check_auth(&headers, &state.token) {
        return (
            StatusCode::UNAUTHORIZED,
            [(axum::http::header::WWW_AUTHENTICATE, "Bearer")],
            "missing or invalid token",
        )
            .into_response();
    }
    // Negotiate the a2g subprotocol when the client offered it.
    ws.protocols(["a2g.v1"]).on_upgrade(move |socket| {
        let st = state.clone();
        async move { handle_socket(socket, st.broker).await }
    })
}

async fn handle_socket(socket: WebSocket, broker: Arc<Broker>) {
    let conn_id = format!("conn-{}", &Uuid::new_v4().to_string()[..8]);
    let (tx, mut rx) = mpsc::channel::<String>(64);
    broker.senders.insert(conn_id.clone(), tx);
    broker
        .conn_trust
        .insert(conn_id.clone(), "unattested_ws".to_string());
    broker
        .last_seen
        .insert(conn_id.clone(), std::time::Instant::now());

    let (mut sink, mut input) = socket.split();

    // Writer: broker -> WS text frames.
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if sink.send(Message::Text(line)).await.is_err() {
                break;
            }
        }
    });

    // Heartbeat: same ping REQUEST cadence as IPC (see server::heartbeat_line —
    // the client's `{ok:true}` answer is what keeps idle sockets off the sweep).
    let hb_broker = broker.clone();
    let hb_conn = conn_id.clone();
    let ping_interval = broker.ping_interval;
    let heartbeat = tokio::spawn(async move {
        let mut interval = tokio::time::interval(ping_interval);
        let mut n = 0u64;
        loop {
            interval.tick().await;
            n += 1;
            hb_broker
                .send_to_conn(&hb_conn, crate::server::heartbeat_line(n))
                .await;
        }
    });

    while let Some(msg) = input.next().await {
        match msg {
            Ok(Message::Text(text)) => {
                handle_line(broker.clone(), conn_id.clone(), text).await;
            }
            Ok(Message::Close(_)) => break,
            Ok(Message::Binary(_)) => {
                warn!("ws binary frame on {conn_id}: closing (text only)");
                break;
            }
            Ok(Message::Ping(data)) => {
                // Best-effort pong; broker-level ping is the JSON-RPC one.
                let _ = data;
            }
            Ok(Message::Pong(_)) => {}
            Err(e) => {
                warn!("ws error on {conn_id}: {e}");
                break;
            }
        }
    }

    heartbeat.abort();
    writer.abort();
    on_disconnect(broker, &conn_id).await;
}

/// Serve the loopback WS endpoint on `127.0.0.1:port` (`0` = ephemeral).
/// Returns the bound port. Runs in the background (spawned task).
pub async fn serve_ws(broker: Arc<Broker>, port: u16, token: String) -> anyhow::Result<u16> {
    let state = WsState { broker, token };
    let app = axum::Router::new()
        .route("/v1/a2g", get(ws_handler))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let bound: SocketAddr = listener.local_addr()?;
    info!(
        "abusd WS listening on ws://127.0.0.1:{}/v1/a2g",
        bound.port()
    );
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            warn!("ws server ended: {e}");
        }
    });
    Ok(bound.port())
}
