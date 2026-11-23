use crate::client::BusClient;
use anyhow::Result;

pub async fn apps_ls(client: &mut BusClient, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.apps.list", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        let apps = result
            .get("apps")
            .and_then(|v| v.as_array())
            .cloned()
            .unwrap_or_default();
        println!("{}", crate::output::apps_table(&apps));
    }
    Ok(())
}

pub async fn inspect(
    client: &mut BusClient,
    instance_uri: &str,
    show_schema: bool,
    as_json: bool,
) -> Result<()> {
    let result = client
        .call(
            "a2g.apps.inspect",
            serde_json::json!({"instanceUri": instance_uri}),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        crate::output::print_json_raw(&result);
    } else {
        print!("{}", crate::output::inspect_human(&result, show_schema));
    }
    Ok(())
}
