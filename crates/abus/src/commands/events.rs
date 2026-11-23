use crate::client::BusClient;
use anyhow::Result;

pub const DEFAULT_TAIL_PATTERNS: &str = "a2g://*/*/events/**";

pub async fn events_tail(
    client: &mut BusClient,
    patterns: Vec<String>,
    debounce_ms: u64,
    as_json: bool,
) -> Result<()> {
    let patterns = if patterns.is_empty() {
        vec![DEFAULT_TAIL_PATTERNS.to_string()]
    } else {
        patterns
    };
    let sub_id = client
        .subscribe(patterns.clone(), debounce_ms)
        .await
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    eprintln!("subscribed {sub_id} patterns={patterns:?} (Ctrl+C to stop)");
    loop {
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {
                eprintln!("unsubscribed {sub_id}");
                return Ok(());
            }
            next = client.next_dispatch() => {
                match next {
                    None => {
                        eprintln!("connection closed");
                        return Ok(());
                    }
                    Some(dispatch) => {
                        let events = dispatch.get("events").and_then(|v| v.as_array()).cloned().unwrap_or_default();
                        for ev in events {
                            let topic = ev.get("topic").and_then(|v| v.as_str()).unwrap_or("-");
                            if as_json {
                                crate::output::print_json_raw(&ev);
                            } else {
                                let ts = ev.get("timestamp").and_then(|v| v.as_i64()).unwrap_or(0);
                                let payload = ev.get("payload").unwrap_or(&serde_json::Value::Null);
                                println!("{}", crate::output::format_event_line(topic, ts, payload));
                            }
                        }
                    }
                }
            }
        }
    }
}
