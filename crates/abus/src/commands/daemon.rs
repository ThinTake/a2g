use crate::client::BusClient;
use anyhow::Result;

pub async fn daemon_status(client: &mut BusClient, endpoint: &str, as_json: bool) -> Result<()> {
    let ping = client
        .call("a2g.session.ping", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let ok = ping.get("ok").and_then(|v| v.as_bool()).unwrap_or(false);
    let list = client
        .call("a2g.apps.list", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    let count = list
        .get("apps")
        .and_then(|v| v.as_array())
        .map(|a| a.len())
        .unwrap_or(0);
    if as_json {
        crate::output::print_json_raw(&serde_json::json!({
            "ok": ok,
            "brokerVersion": a2g_protocol::PROTOCOL_VERSION,
            "socketPath": endpoint,
            "appCount": count,
        }));
    } else {
        println!("brokerVersion: {}", a2g_protocol::PROTOCOL_VERSION);
        println!("socketPath: {endpoint}");
        println!("ok: {}", if ok { "yes" } else { "no" });
        println!("appCount: {count}");
    }
    Ok(())
}

/// `abus daemon reload-policy` → `a2g.broker.reload_policy`.
pub async fn daemon_reload_policy(client: &mut BusClient, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.broker.reload_policy", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        println!(
            "{}",
            result
                .get("message")
                .and_then(|v| v.as_str())
                .unwrap_or("reloaded")
        );
    }
    Ok(())
}
