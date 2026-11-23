use crate::client::BusClient;
use anyhow::Result;

pub async fn window_snap(
    client: &mut BusClient,
    instance: &str,
    zone: &str,
    as_json: bool,
) -> Result<()> {
    let result = client
        .call(
            "a2g.window.snap",
            serde_json::json!({"instance": instance, "zone": zone}),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    render_deferred(&result, as_json, "window snap");
    Ok(())
}

pub async fn workspace_tile(
    client: &mut BusClient,
    preset: &str,
    instances: Vec<String>,
    as_json: bool,
) -> Result<()> {
    let result = client
        .call(
            "a2g.workspace.tile",
            serde_json::json!({"preset": preset, "instances": instances}),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    render_deferred(&result, as_json, "workspace tile");
    Ok(())
}

pub async fn workspace_restore(
    client: &mut BusClient,
    snapshot: &str,
    as_json: bool,
) -> Result<()> {
    let result = client
        .call(
            "a2g.workspace.restore",
            serde_json::json!({"snapshot": snapshot}),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    render_deferred(&result, as_json, "workspace restore");
    Ok(())
}

fn render_deferred(result: &serde_json::Value, as_json: bool, what: &str) {
    if as_json {
        crate::output::print_json_raw(result);
    } else {
        let deferred = result
            .get("deferred")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let phase = result.get("phase").and_then(|v| v.as_str()).unwrap_or("-");
        let reason = result.get("reason").and_then(|v| v.as_str()).unwrap_or("-");
        println!("{what}: deferred={deferred} phase={phase}");
        println!("reason: {reason}");
    }
}
