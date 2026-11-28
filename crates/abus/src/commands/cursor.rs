use crate::client::BusClient;
use crate::output::print_json_raw;
use anyhow::Result;

fn parse_rect(spec: &str) -> Result<serde_json::Value> {
    let parts: Vec<&str> = spec.split(',').collect();
    if parts.len() != 4 {
        anyhow::bail!("invalid rect (want x,y,w,h, got {spec:?})");
    }
    let nums: Result<Vec<f64>, _> = parts.iter().map(|p| p.trim().parse::<f64>()).collect();
    let nums = nums.map_err(|_| anyhow::anyhow!("invalid rect (want x,y,w,h, got {spec:?})"))?;
    Ok(serde_json::json!({
        "x": nums[0], "y": nums[1], "width": nums[2], "height": nums[3]
    }))
}

#[allow(clippy::too_many_arguments)]
pub async fn gesture(
    client: &mut BusClient,
    target: Option<String>,
    gesture_type: &str,
    target_rect: Option<String>,
    from_rect: Option<String>,
    to_rect: Option<String>,
    loops: Option<u32>,
    duration_ms: Option<u64>,
    padding_px: Option<f64>,
    ink_trail: bool,
    reason: Option<String>,
    as_json: bool,
) -> Result<()> {
    let mut params = serde_json::json!({
        "gesture": gesture_type,
        "inkTrail": ink_trail,
    });
    if let Some(t) = target {
        params["target"] = serde_json::json!(t);
    }
    if let Some(r) = target_rect {
        params["targetRect"] = parse_rect(&r)?;
    }
    if let Some(r) = from_rect {
        params["fromRect"] = parse_rect(&r)?;
    }
    if let Some(r) = to_rect {
        params["toRect"] = parse_rect(&r)?;
    }
    if let Some(l) = loops {
        params["loops"] = serde_json::json!(l);
    }
    if let Some(d) = duration_ms {
        params["durationMs"] = serde_json::json!(d);
    }
    if let Some(p) = padding_px {
        params["paddingPx"] = serde_json::json!(p);
    }
    if let Some(rs) = reason {
        params["reason"] = serde_json::json!(rs);
    }
    let result = client
        .call("a2g.cursor.gesture", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
    } else {
        let performed = result
            .get("performed")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let dur = result
            .get("durationMs")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        println!("gesture: {gesture_type} performed={performed} durationMs={dur}");
    }
    Ok(())
}
