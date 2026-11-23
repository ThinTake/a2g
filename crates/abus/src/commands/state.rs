use crate::client::BusClient;
use anyhow::Result;

pub async fn state_read(client: &mut BusClient, uri: &str, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.state.read", serde_json::json!({"uri": uri}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        let revision = result
            .get("revision")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        let resolved = result.get("uri").and_then(|v| v.as_str()).unwrap_or(uri);
        println!("revision: {revision}");
        println!("uri: {resolved}");
        let snapshot = result.get("snapshot").unwrap_or(&serde_json::Value::Null);
        println!(
            "snapshot: {}",
            serde_json::to_string_pretty(snapshot).unwrap_or_default()
        );
    }
    Ok(())
}
