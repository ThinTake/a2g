use crate::client::BusClient;
use anyhow::Result;

/// `abus stop [--reason TEXT]` → `a2g.broker.emergency_stop`.
pub async fn stop(client: &mut BusClient, reason: Option<&str>, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.broker.emergency_stop", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        let n = result
            .get("cancelled")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        println!("frozen: yes (cancelled {n} in-flight call(s))");
        if let Some(r) = reason {
            println!("reason: {r}");
        }
        println!("resume with: abus resume");
    }
    Ok(())
}

/// `abus resume` → `a2g.broker.resume`.
pub async fn resume(client: &mut BusClient, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.broker.resume", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        println!("frozen: no — broker resumed, buffered events flushed");
    }
    Ok(())
}
