use crate::client::{AbusError, BusClient};
use anyhow::Result;

/// Load `--args`: inline JSON, `@file.json`, or `-` (stdin).
pub async fn load_args(spec: &str) -> Result<serde_json::Value, AbusError> {
    if spec == "-" {
        let mut buf = String::new();
        use tokio::io::AsyncReadExt;
        tokio::io::stdin()
            .read_to_string(&mut buf)
            .await
            .map_err(|e| AbusError::Args(format!("stdin: {e}")))?;
        return serde_json::from_str(&buf)
            .map_err(|e| AbusError::Args(format!("stdin is not valid JSON: {e}")));
    }
    if let Some(path) = spec.strip_prefix('@') {
        let text = std::fs::read_to_string(path)
            .map_err(|e| AbusError::Args(format!("read {path}: {e}")))?;
        return serde_json::from_str(&text)
            .map_err(|e| AbusError::Args(format!("{path} is not valid JSON: {e}")));
    }
    serde_json::from_str(spec)
        .map_err(|e| AbusError::Args(format!("--args is not valid JSON: {e}")))
}

#[allow(clippy::too_many_arguments)]
pub async fn call(
    client: &mut BusClient,
    endpoint: &str,
    target: &str,
    args_spec: &str,
    visual: Option<&str>,
    cursor: Option<&str>,
    surface: Option<&str>,
    reason: Option<&str>,
    agent_id: &str,
    expected_revisions: Option<&str>,
    as_json: bool,
) -> Result<()> {
    let arguments = load_args(args_spec)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if !arguments.is_object() && !arguments.is_null() {
        // Tool args should be an object; pass through but warn on stderr.
        eprintln!(
            "warning: --args should be a JSON object (got {})",
            arguments
        );
    }
    let expected = match expected_revisions {
        Some(s) => Some(
            serde_json::from_str::<std::collections::HashMap<String, u64>>(s).map_err(|e| {
                anyhow::anyhow!("invalid --expected-revisions (want {{\"state\": revision}}): {e}")
            })?,
        ),
        None => None,
    };
    let mut ctx = serde_json::json!({"agentId": agent_id});
    if let Some(v) = visual {
        ctx["visualMode"] = serde_json::json!(v);
    }
    if let Some(c) = cursor {
        ctx["cursorGesture"] = serde_json::json!(c);
    }
    if let Some(s) = surface {
        ctx["surfacePolicy"] = serde_json::json!(s);
    }
    if let Some(r) = reason {
        ctx["reason"] = serde_json::json!(r);
    }
    let mut params = serde_json::json!({"target": target, "arguments": arguments});
    if let Some(g) = expected {
        params["expectedStateRevisions"] = serde_json::to_value(g).unwrap();
    }
    if ctx.as_object().map(|o| o.len() > 1).unwrap_or(false)
        || visual.is_some()
        || cursor.is_some()
        || surface.is_some()
        || reason.is_some()
    {
        params["executionContext"] = ctx;
    }

    // Race the call against Ctrl+C so a hung `confirm` prompt can cancel.
    let request_id = format!("abus-call-{}", std::process::id());
    let endpoint_owned = endpoint.to_string();
    let target_owned = target.to_string();

    let call_fut = client.call_with_id(&request_id, "a2g.tool.invoke", params);
    tokio::pin!(call_fut);
    let result = tokio::select! {
        out = &mut call_fut => out,
        _ = tokio::signal::ctrl_c() => {
            // Best-effort cancel on a fresh connection (ours is mid-call).
            if let Ok(mut c) = BusClient::connect(Some(&endpoint_owned)).await {
                let _ = c.notify("a2g.tool.cancel", serde_json::json!({
                    "requestId": request_id,
                    "reason": format!("abus call {target_owned} cancelled by Ctrl+C"),
                })).await;
            }
            eprintln!("cancelled (sent a2g.tool.cancel for {request_id})");
            std::process::exit(1);
        }
    };
    let result = result.map_err(|e| anyhow::anyhow!("{e}"))?;

    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        let status = result.get("status").and_then(|v| v.as_str()).unwrap_or("-");
        let action = result
            .get("actionId")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let undo = result
            .get("undoAvailable")
            .and_then(|v| v.as_bool())
            .map(|b| if b { "yes" } else { "no" })
            .unwrap_or("-");
        let dur = result
            .get("durationMs")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        println!("status: {status}");
        println!("actionId: {action}");
        println!("undoAvailable: {undo}");
        println!("durationMs: {dur}");
        if let Some(data) = result.get("data") {
            println!(
                "data: {}",
                serde_json::to_string_pretty(data).unwrap_or_default()
            );
        }
        if result
            .get("undoAvailable")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            if let Some(aid) = result.get("actionId").and_then(|v| v.as_str()) {
                // Derive the instance URI from the target (a2g://app/inst/tools/name).
                let inst = instance_of_target(target);
                eprintln!("Run 'abus undo {inst} {aid}' to revert.");
            }
        }
    }
    Ok(())
}

pub async fn undo(
    client: &mut BusClient,
    instance: &str,
    action_id: &str,
    as_json: bool,
) -> Result<()> {
    let result = client
        .call(
            "a2g.tool.undo",
            serde_json::json!({"targetInstance": instance, "actionId": action_id}),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        let reverted = result
            .get("reverted")
            .and_then(|v| v.as_bool())
            .map(|b| if b { "yes" } else { "no" })
            .unwrap_or("-");
        println!("reverted: {reverted}");
        println!("actionId: {action_id}");
        if let Some(delta) = result.get("stateDelta") {
            println!(
                "stateDelta: {}",
                serde_json::to_string_pretty(delta).unwrap_or_default()
            );
        }
    }
    Ok(())
}

fn instance_of_target(target: &str) -> String {
    if let Some(rest) = target.strip_prefix("a2g://") {
        let mut parts = rest.split('/');
        let app = parts.next().unwrap_or("");
        let inst = parts.next().unwrap_or("");
        if !app.is_empty() && !inst.is_empty() {
            return format!("a2g://{app}/{inst}");
        }
    }
    target.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn args_inline_file_stdin_shapes() {
        let v = load_args(r#"{"a":1}"#).await.unwrap();
        assert_eq!(v["a"], 1);
        assert!(load_args("{bad").await.is_err());
        let dir = std::env::temp_dir();
        let p = dir.join(format!("abus-args-{}.json", std::process::id()));
        std::fs::write(&p, r#"{"x": 2}"#).unwrap();
        let spec = format!("@{}", p.display());
        let v2 = load_args(&spec).await.unwrap();
        assert_eq!(v2["x"], 2);
        let _ = std::fs::remove_file(&p);
    }
}
