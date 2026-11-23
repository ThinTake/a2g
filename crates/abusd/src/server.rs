//! Connection handling: NDJSON framing + heartbeat/liveness + dispatch.

use std::sync::Arc;

use futures::{SinkExt, StreamExt};
use tokio::sync::mpsc;
use tokio_util::codec::{Framed, LinesCodec};
use tracing::{debug, warn};
use uuid::Uuid;

use crate::broker::router::{handle_line, on_disconnect};
use crate::broker::Broker;
use crate::transport::MAX_LINE_LEN;

/// Heartbeat payload: an `a2g.session.ping` JSON-RPC REQUEST (with id), not a
/// notification. Idle clients answer with `{ok:true}`, and every inbound line
/// refreshes `last_seen` — so answering is what keeps a quiet connection off
/// the liveness sweeper. A notification ping would be dropped by SDK routers
/// and the connection would look dead ~15s after its last spontaneous message.
pub fn heartbeat_line(n: u64) -> String {
    serde_json::to_string(&serde_json::json!({
        "jsonrpc": "2.0",
        "id": format!("hb-{n}"),
        "method": "a2g.session.ping",
    }))
    .unwrap_or_else(|_| {
        "{\"jsonrpc\":\"2.0\",\"id\":\"hb-0\",\"method\":\"a2g.session.ping\"}".to_string()
    })
}

/// Handle one byte stream (Unix socket or Named Pipe server).
/// Both implement AsyncRead+AsyncWrite, so this is transport-generic.
pub async fn handle_stream<S>(broker: Arc<Broker>, stream: S, _trust: String) -> anyhow::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let conn_id = format!("conn-{}", &Uuid::new_v4().to_string()[..8]);
    let codec = LinesCodec::new_with_max_length(MAX_LINE_LEN);
    let framed = Framed::new(stream, codec);
    let (tx, mut rx) = mpsc::channel::<String>(64);
    broker.senders.insert(conn_id.clone(), tx);
    // Audit trust level is the TRANSPORT ("ipc" here; the attestation tier
    // in `_trust` is a separate concept kept for future hardening).
    broker
        .conn_trust
        .insert(conn_id.clone(), "attested_local".to_string());
    broker
        .last_seen
        .insert(conn_id.clone(), std::time::Instant::now());

    // Writer task: socket <- channel.
    let (mut sink, mut input) = framed.split();
    let writer_conn = conn_id.clone();
    let writer = tokio::spawn(async move {
        while let Some(line) = rx.recv().await {
            if sink.send(line).await.is_err() {
                break;
            }
        }
        let _ = writer_conn;
    });

    // Heartbeat task: `a2g.session.ping` REQUEST every ping_interval.
    // The id is what keeps idle connections alive: SDKs answer requests with
    // `{ok:true}`, and the answer is inbound traffic that refreshes last_seen.
    let hb_broker = broker.clone();
    let hb_conn = conn_id.clone();
    let ping_interval = broker.ping_interval;
    let heartbeat = tokio::spawn(async move {
        let mut interval = tokio::time::interval(ping_interval);
        let mut n = 0u64;
        loop {
            interval.tick().await;
            n += 1;
            hb_broker.send_to_conn(&hb_conn, heartbeat_line(n)).await;
        }
    });

    // Reader loop.
    loop {
        match input.next().await {
            Some(Ok(line)) => {
                handle_line(broker.clone(), conn_id.clone(), line).await;
            }
            Some(Err(e)) => {
                // LinesCodec max-length exceeded (or I/O). Disconnect, never truncate.
                warn!("framing error on {conn_id}: {e}");
                break;
            }
            None => break, // EOF
        }
    }

    heartbeat.abort();
    writer.abort();
    on_disconnect(broker, &conn_id).await;
    debug!("closed {conn_id}");
    Ok(())
}

/// One liveness pass: drop connections silent beyond ping_timeout*3.
/// Factored for tests; the background task just calls this every 5s.
pub async fn sweep_once(broker: &Arc<Broker>) {
    let cutoff = std::time::Duration::from_millis(
        (broker.ping_timeout.as_millis() as u64).saturating_mul(3),
    );
    let dead: Vec<String> = broker
        .last_seen
        .iter()
        .filter(|e| e.value().elapsed() > cutoff)
        .map(|e| e.key().clone())
        .collect();
    for conn in dead {
        warn!("liveness timeout for {conn}");
        on_disconnect(broker.clone(), &conn).await;
    }
}

/// Background liveness sweep: drop connections silent beyond ping_timeout*3.
/// Silence implies a dead peer: live SDKs answer every heartbeat ping request.
pub fn spawn_liveness_sweep(broker: Arc<Broker>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            interval.tick().await;
            sweep_once(&broker).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn heartbeat_is_a_ping_request_with_id() {
        let v: serde_json::Value = serde_json::from_str(&heartbeat_line(7)).unwrap();
        assert_eq!(v["jsonrpc"], serde_json::json!("2.0"));
        assert_eq!(v["method"], serde_json::json!("a2g.session.ping"));
        assert_eq!(v["id"], serde_json::json!("hb-7"));
    }
}
