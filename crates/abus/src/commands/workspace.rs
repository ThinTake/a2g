use crate::client::BusClient;
use crate::output::print_json_raw;
use anyhow::Result;

/// Bounds flag shape: `x,y,WxH` in DIPs.
fn parse_bounds(spec: &str) -> Result<serde_json::Value> {
    let parts: Vec<&str> = spec.split(',').collect();
    if parts.len() != 4 {
        anyhow::bail!("invalid --bounds (want x,y,WxH, got {spec:?})");
    }
    let nums: Result<Vec<f64>, _> = parts.iter().map(|p| p.trim().parse::<f64>()).collect();
    let nums =
        nums.map_err(|_| anyhow::anyhow!("invalid --bounds (want x,y,WxH, got {spec:?})"))?;
    Ok(serde_json::json!({
        "x": nums[0], "y": nums[1], "width": nums[2], "height": nums[3],
    }))
}

/// Ratios flag shape: `a,b[,c]` floats.
fn parse_ratios(spec: &str) -> Result<Vec<f64>> {
    let nums: Result<Vec<f64>, _> = spec.split(',').map(|p| p.trim().parse::<f64>()).collect();
    let nums =
        nums.map_err(|_| anyhow::anyhow!("invalid --ratios (want a,b[,c], got {spec:?})"))?;
    if nums.is_empty() || nums.iter().any(|v| !v.is_finite() || *v < 0.0) {
        anyhow::bail!("invalid --ratios (want positive numbers, got {spec:?})");
    }
    Ok(nums)
}

pub async fn window_list_displays(client: &mut BusClient, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.window.list_displays", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
        return Ok(());
    }
    let displays = result
        .get("displays")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut t = crate::output::table(["DISPLAY", "NAME", "PRIMARY", "SCALE", "WORKAREA"]);
    for d in &displays {
        let id = d.get("displayId").and_then(|v| v.as_str()).unwrap_or("-");
        let name = d.get("name").and_then(|v| v.as_str()).unwrap_or("-");
        let primary = d
            .get("isPrimary")
            .and_then(|v| v.as_bool())
            .map(|b| if b { "yes" } else { "no" })
            .unwrap_or("-");
        let scale = d
            .get("scaleFactor")
            .map(|v| format!("{v:.2}x"))
            .unwrap_or_else(|| "-".into());
        let work = d
            .get("workArea")
            .map(|w| {
                let n = |k: &str| w.get(k).and_then(|v| v.as_f64()).unwrap_or(0.0);
                format!("{},{},{:.0}x{:.0}", n("x"), n("y"), n("width"), n("height"))
            })
            .unwrap_or_else(|| "-".into());
        t.add_row(vec![
            comfy_table::Cell::new(id),
            comfy_table::Cell::new(name),
            comfy_table::Cell::new(primary),
            comfy_table::Cell::new(scale),
            comfy_table::Cell::new(work),
        ]);
    }
    if displays.is_empty() {
        println!("no displays reported (non-Windows brokers return -32008)");
    } else {
        println!("{t}");
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn window_snap(
    client: &mut BusClient,
    instance: &str,
    zone: &str,
    display: Option<String>,
    gap_px: f64,
    focus: bool,
    animate: bool,
    as_json: bool,
) -> Result<()> {
    let mut params = serde_json::json!({
        "targetInstance": instance,
        "zone": zone,
        "gapPx": gap_px,
        "focus": focus,
        "animate": animate,
    });
    if let Some(d) = display {
        params["displayId"] = serde_json::json!(d);
    }
    let result = client
        .call("a2g.window.snap", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    render_moved(&result, as_json, "window snap");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn window_configure(
    client: &mut BusClient,
    instance: &str,
    bounds: Option<String>,
    state: Option<&str>,
    focused: Option<bool>,
    always_on_top: Option<bool>,
    display: Option<String>,
    animate: bool,
    as_json: bool,
) -> Result<()> {
    let mut params = serde_json::json!({
        "targetInstance": instance,
        "animate": animate,
    });
    if let Some(b) = bounds {
        params["bounds"] = parse_bounds(&b)?;
    }
    if let Some(s) = state {
        params["state"] = serde_json::json!(s);
    }
    if let Some(f) = focused {
        params["focused"] = serde_json::json!(f);
    }
    if let Some(t) = always_on_top {
        params["alwaysOnTop"] = serde_json::json!(t);
    }
    if let Some(d) = display {
        params["displayId"] = serde_json::json!(d);
    }
    let result = client
        .call("a2g.window.configure", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    render_moved(&result, as_json, "window configure");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn workspace_tile(
    client: &mut BusClient,
    preset: &str,
    instances: Vec<String>,
    display: Option<String>,
    ratios: Option<String>,
    gap_px: f64,
    minimize_others: bool,
    save_snapshot_as: Option<String>,
    as_json: bool,
) -> Result<()> {
    let slots: Vec<serde_json::Value> = instances
        .into_iter()
        .enumerate()
        .map(|(i, uri)| {
            serde_json::json!({
                "role": format!("slot-{i}"),
                "targetInstance": uri,
                "focus": false,
            })
        })
        .collect();
    let mut params = serde_json::json!({
        "layout": preset,
        "slots": slots,
        "gapPx": gap_px,
        "minimizeOthers": minimize_others,
    });
    if let Some(d) = display {
        params["displayId"] = serde_json::json!(d);
    }
    if let Some(r) = ratios {
        params["ratios"] = serde_json::json!(parse_ratios(&r)?);
    }
    if let Some(s) = save_snapshot_as {
        params["saveSnapshotAs"] = serde_json::json!(s);
    }
    let result = client
        .call("a2g.workspace.tile", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
        return Ok(());
    }
    if let Some(fb) = render_deferred_fallback(&result) {
        println!("{fb}");
        return Ok(());
    }
    let tiled = result
        .get("tiled")
        .map(|v| v.to_string())
        .unwrap_or_default();
    let snap = result
        .get("snapshotId")
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    println!("tiled: {tiled}  snapshotId: {snap}");
    for s in result
        .get("slots")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        let uri = s
            .get("targetInstance")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        println!(
            "  {uri} -> {}",
            s.get("bounds").map(|b| b.to_string()).unwrap_or_default()
        );
    }
    for f in result
        .get("failed")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        println!("  FAILED {f}");
    }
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
            serde_json::json!({"snapshotId": snapshot}),
        )
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
        return Ok(());
    }
    if let Some(fb) = render_deferred_fallback(&result) {
        println!("{fb}");
        return Ok(());
    }
    let restored = result
        .get("restored")
        .map(|v| v.to_string())
        .unwrap_or_default();
    let snap = result
        .get("snapshotId")
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    println!("restored: {restored}  snapshotId: {snap}");
    for f in result
        .get("failed")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default()
    {
        println!("  FAILED {f}");
    }
    Ok(())
}

pub async fn workspace_snapshots(client: &mut BusClient, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.workspace.list_snapshots", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
        return Ok(());
    }
    let ids = result
        .get("snapshots")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if ids.is_empty() {
        println!("(no snapshots stored)");
    } else {
        for id in ids {
            println!("{}", id.as_str().unwrap_or("-"));
        }
    }
    Ok(())
}

fn render_moved(result: &serde_json::Value, as_json: bool, what: &str) {
    if as_json {
        print_json_raw(result);
        return;
    }
    if let Some(fb) = render_deferred_fallback(result) {
        println!("{fb}");
        return;
    }
    let moved = result
        .get("moved")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);
    let target = result
        .get("targetInstance")
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    let display = result
        .get("displayId")
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    println!("{what}: moved={moved} target={target} display={display}");
    if let Some(b) = result.get("bounds") {
        println!("bounds: {b}");
    }
    if let Some(s) = result.get("state") {
        println!("state: {s}");
    }
}

/// Old-daemon fallback: if the broker still answers the Phase 1/2 deferred
/// shape, print it instead of crashing on missing fields.
fn render_deferred_fallback(result: &serde_json::Value) -> Option<String> {
    if result
        .get("deferred")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let phase = result.get("phase").and_then(|v| v.as_str()).unwrap_or("-");
        let reason = result.get("reason").and_then(|v| v.as_str()).unwrap_or("-");
        Some(format!(
            "deferred (old daemon): phase={phase}\nreason: {reason}"
        ))
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn bounds_and_ratios_parse() {
        let b = super::parse_bounds("12,36,1260,1368").unwrap();
        assert_eq!(b["width"], 1260.0);
        assert!(super::parse_bounds("1,2,3").is_err());
        let r = super::parse_ratios("0.65,0.35").unwrap();
        assert_eq!(r.len(), 2);
        assert!(super::parse_ratios("a,b").is_err());
    }
}
