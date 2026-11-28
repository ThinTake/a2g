use std::sync::Arc;

#[allow(unused_imports)]
use a2g_protocol::*;
use serde_json::{json, Value};
use tracing::warn;

use crate::broker::Broker;

pub mod focused_tools;
pub mod http;
pub mod tools;

/// MCP stdio bridge: stdin JSON-RPC lines -> stdout JSON-RPC lines.
/// ALL logs go to stderr (never stdout) so framing never corrupts.
pub async fn run_stdio(broker: Arc<Broker>) -> anyhow::Result<()> {
    run_stdio_with(broker, false).await
}

/// MCP stdio bridge with explicit Tier-2 flag (daemon passes through
/// `--expose-focused-tools`; default stays off for back-compat).
pub async fn run_stdio_with(broker: Arc<Broker>, expose_focused: bool) -> anyhow::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let reply = handle_mcp_line(broker.clone(), &line, expose_focused).await;
        if let Some(reply) = reply {
            stdout.write_all(reply.as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

pub(crate) async fn handle_mcp_line(
    broker: Arc<Broker>,
    line: &str,
    expose_focused: bool,
) -> Option<String> {
    let value: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            warn!("bad MCP line: {e}");
            return Some(
                serde_json::to_string(&json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "Parse error"}}))
                    .unwrap(),
            );
        }
    };
    let id = value.get("id").cloned().unwrap_or(Value::Null);
    let id_opt = if value.get("id").is_none() {
        None
    } else {
        Some(id.clone())
    };
    let method = value
        .get("method")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    let params = value.get("params").cloned().unwrap_or(Value::Null);
    let reply = dispatch_mcp(broker, &method, params, id_opt, expose_focused, "mcp-stdio").await;
    reply.map(|r| serde_json::to_string(&r).unwrap())
}

/// Shared MCP dispatcher used by stdio and Streamable HTTP (M4.4).
/// Returns the full JSON-RPC reply object, or `None` for notifications.
pub async fn dispatch_mcp(
    broker: Arc<Broker>,
    method: &str,
    params: Value,
    id: Option<Value>,
    expose_focused: bool,
    trust: &str,
) -> Option<Value> {
    let result: Result<Value, Value> = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "agentbus", "version": a2g_protocol::PROTOCOL_VERSION}
        })),
        "notifications/initialized" => return None,
        "tools/list" => Ok(json!({"tools": tools::list_tools(&broker, expose_focused)})),
        "tools/call" => tools::call_tool_full(broker.clone(), params, expose_focused, trust).await,
        _ => Err(json!({"code": -32601, "message": format!("unknown MCP method {method}")})),
    };
    let id = match id {
        Some(v) => v,
        None => return None,
    };
    match result {
        Ok(r) => Some(json!({"jsonrpc": "2.0", "id": id, "result": r})),
        Err(e) => Some(json!({"jsonrpc": "2.0", "id": id, "error": e})),
    }
}
