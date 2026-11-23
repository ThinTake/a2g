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
            "brokerVersion": "0.2.0",
            "socketPath": endpoint,
            "appCount": count,
        }));
    } else {
        println!("brokerVersion: 0.2.0");
        println!("socketPath: {endpoint}");
        println!("ok: {}", if ok { "yes" } else { "no" });
        println!("appCount: {count}");
    }
    Ok(())
}
