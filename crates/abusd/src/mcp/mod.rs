use std::sync::Arc;

#[allow(unused_imports)]
use a2g_protocol::*;
use serde_json::{json, Value};
use tracing::warn;

use crate::broker::Broker;

pub mod tools;

/// MCP stdio bridge: stdin JSON-RPC lines -> stdout JSON-RPC lines.
/// ALL logs go to stderr (never stdout) so framing never corrupts.
pub async fn run_stdio(broker: Arc<Broker>) -> anyhow::Result<()> {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut lines = BufReader::new(stdin).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if line.trim().is_empty() {
            continue;
        }
        let reply = handle_mcp_line(broker.clone(), &line).await;
        if let Some(reply) = reply {
            stdout.write_all(reply.as_bytes()).await?;
            stdout.write_all(b"\n").await?;
            stdout.flush().await?;
        }
    }
    Ok(())
}

async fn handle_mcp_line(broker: Arc<Broker>, line: &str) -> Option<String> {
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
    let method = value
        .get("method")
        .and_then(|m| m.as_str())
        .unwrap_or("")
        .to_string();
    // Notifications (no id) get no reply.
    let is_notif = value.get("id").is_none();
    let params = value.get("params").cloned().unwrap_or(Value::Null);

    let result: Result<Value, Value> = match method.as_str() {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": "agentbus", "version": "0.2.0"}
        })),
        "notifications/initialized" => return None,
        "tools/list" => Ok(json!({"tools": tools::meta_tools()})),
        "tools/call" => tools::call_tool(broker, params).await,
        _ => Err(json!({"code": -32601, "message": format!("unknown MCP method {method}")})),
    };
    if is_notif {
        return None;
    }
    match result {
        Ok(r) => {
            Some(serde_json::to_string(&json!({"jsonrpc": "2.0", "id": id, "result": r})).unwrap())
        }
        Err(e) => {
            Some(serde_json::to_string(&json!({"jsonrpc": "2.0", "id": id, "error": e})).unwrap())
        }
    }
}
