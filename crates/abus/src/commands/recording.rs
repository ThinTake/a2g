use crate::client::BusClient;
use crate::output::print_json_raw;
use anyhow::Result;

#[allow(clippy::too_many_arguments)]
pub async fn start(
    client: &mut BusClient,
    output: &str,
    display: Option<String>,
    cursor_render_mode: Option<&str>,
    auto_zoom: bool,
    trim_dead_air: bool,
    prune_undone_actions: bool,
    fps: Option<u32>,
    as_json: bool,
) -> Result<()> {
    let mut params = serde_json::json!({
        "outputPath": output,
        "autoZoom": auto_zoom,
        "trimDeadAir": trim_dead_air,
        "pruneUndoneActions": prune_undone_actions,
    });
    if let Some(d) = display {
        params["displayId"] = serde_json::json!(d);
    }
    if let Some(m) = cursor_render_mode {
        params["cursorRenderMode"] = serde_json::json!(m);
    }
    if let Some(f) = fps {
        params["fps"] = serde_json::json!(f);
    }
    let result = client
        .call("a2g.recording.start", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
    } else {
        let id = result
            .get("recordingId")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        println!("recording started: {id} -> {output}");
    }
    Ok(())
}

pub async fn chapter(
    client: &mut BusClient,
    title: &str,
    offset_ms: Option<u64>,
    as_json: bool,
) -> Result<()> {
    let mut params = serde_json::json!({ "title": title });
    if let Some(ms) = offset_ms {
        params["offsetMs"] = serde_json::json!(ms);
    }
    let result = client
        .call("a2g.recording.mark_chapter", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
    } else {
        let off = result.get("offsetMs").and_then(|v| v.as_u64()).unwrap_or(0);
        println!("chapter marked at {off}ms: {title}");
    }
    Ok(())
}

pub async fn stop(
    client: &mut BusClient,
    recording_id: Option<String>,
    as_json: bool,
) -> Result<()> {
    let mut params = serde_json::json!({});
    if let Some(id) = recording_id {
        params["recordingId"] = serde_json::json!(id);
    }
    let result = client
        .call("a2g.recording.stop", params)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
    } else {
        let out = result
            .get("outputPath")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let tl = result
            .get("timelinePath")
            .and_then(|v| v.as_str())
            .unwrap_or("-");
        let dur = result
            .get("durationMs")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let trimmed = result
            .get("trimmedDeadAirMs")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let pruned = result
            .get("prunedActionCount")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        println!("recording saved: {out} (timeline: {tl}, duration={dur}ms, trimmed={trimmed}ms, pruned={pruned})");
    }
    Ok(())
}

pub async fn status(client: &mut BusClient, as_json: bool) -> Result<()> {
    let result = client
        .call("a2g.recording.status", serde_json::json!({}))
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    if as_json {
        print_json_raw(&result);
    } else {
        let active = result
            .get("active")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if active {
            let id = result
                .get("recordingId")
                .and_then(|v| v.as_str())
                .unwrap_or("-");
            let elapsed = result
                .get("elapsedMs")
                .and_then(|v| v.as_u64())
                .unwrap_or(0);
            println!("recording active: {id} (elapsed={elapsed}ms)");
        } else {
            println!("recording: inactive");
        }
    }
    Ok(())
}
