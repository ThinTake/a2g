//! Streamable HTTP MCP transport (M4.4, spec §9).
//!
//! `POST /mcp` — JSON-RPC request/response (stateless per request).
//! `GET /mcp` — SSE stream of server→client notifications
//! (`notifications/tools/list_changed`, freeze transitions).
//! Loopback-only (`127.0.0.1`), same bearer token + Origin allowlist as WS.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive};
use axum::response::{IntoResponse, Json, Sse};
use serde_json::{json, Value};
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt as TokioStreamExt;
use tracing::warn;

use crate::broker::Broker;
use crate::transport::ws::is_origin_allowed;

#[derive(Clone)]
struct McpState {
    broker: Arc<Broker>,
    token: String,
    expose_focused: bool,
}

fn auth_ok(headers: &HeaderMap, expected: &str) -> bool {
    if let Some(auth) = headers.get("authorization").and_then(|v| v.to_str().ok()) {
        let v = auth.trim();
        if let Some(tok) = v.strip_prefix("Bearer ") {
            if tok.trim() == expected {
                return true;
            }
        }
    }
    false
}

fn origin_forbidden(headers: &HeaderMap) -> bool {
    let origin = headers
        .get("origin")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    !is_origin_allowed(origin.as_deref())
}

async fn post_mcp(
    State(st): State<McpState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> impl IntoResponse {
    if origin_forbidden(&headers) {
        warn!("mcp http rejected: forbidden origin");
        return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
    }
    if !auth_ok(&headers, &st.token) {
        return (
            StatusCode::UNAUTHORIZED,
            [(axum::http::header::WWW_AUTHENTICATE, "Bearer")],
            "missing or invalid token",
        )
            .into_response();
    }
    let value: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}})),
            )
                .into_response();
        }
    };
    // Batches are rejected with a clear message in Phase 4.
    if value.is_array() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32600, "message": "batch requests not supported in Phase 4; send one JSON-RPC object per POST"}})),
        )
            .into_response();
    }
    let id = value.get("id").cloned();
    let method = value
        .get("method")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    let reply = crate::mcp::dispatch_mcp(
        st.broker,
        &method,
        params,
        id,
        st.expose_focused,
        "mcp-http",
    )
    .await;
    match reply {
        Some(r) => (StatusCode::OK, Json(r)).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    }
}

async fn get_mcp(State(st): State<McpState>, headers: HeaderMap) -> impl IntoResponse {
    if origin_forbidden(&headers) {
        return (StatusCode::FORBIDDEN, "forbidden origin").into_response();
    }
    if !auth_ok(&headers, &st.token) {
        return (
            StatusCode::UNAUTHORIZED,
            [(axum::http::header::WWW_AUTHENTICATE, "Bearer")],
            "missing or invalid token",
        )
            .into_response();
    }
    let rx = st.broker.mcp_notify.subscribe();
    let stream = BroadcastStream::new(rx).filter_map(|msg| match msg {
        Ok(line) => Some(Ok::<Event, Infallible>(Event::default().data(line))),
        Err(_) => None,
    });
    (
        [("cache-control", "no-cache")],
        Sse::new(stream).keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keep-alive"),
        ),
    )
        .into_response()
}

/// Serve the MCP Streamable HTTP endpoint on `127.0.0.1:port` (`0` = ephemeral).
/// Returns the bound port. Runs in the background (spawned task).
pub async fn serve_mcp_http(
    broker: Arc<Broker>,
    port: u16,
    token: String,
    expose_focused: bool,
) -> anyhow::Result<u16> {
    let state = McpState {
        broker,
        token,
        expose_focused,
    };
    let app = axum::Router::new()
        .route("/mcp", axum::routing::post(post_mcp).get(get_mcp))
        .with_state(state);
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let bound: SocketAddr = listener.local_addr()?;
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app).await {
            warn!("mcp http server ended: {e}");
        }
    });
    Ok(bound.port())
}
