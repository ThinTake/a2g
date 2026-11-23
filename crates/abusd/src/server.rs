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

    // Heartbeat task: `a2g.session.ping` every ping_interval.
    let hb_broker = broker.clone();
    let hb_conn = conn_id.clone();
    let ping_interval = broker.ping_interval;
    let heartbeat = tokio::spawn(async move {
        let mut interval = tokio::time::interval(ping_interval);
        loop {
            interval.tick().await;
            let ping = serde_json::json!({"jsonrpc": "2.0", "method": "a2g.session.ping"});
            if let Ok(line) = serde_json::to_string(&ping) {
                hb_broker.send_to_conn(&hb_conn, line).await;
            }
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

/// Background liveness sweep: drop connections silent beyond ping_timeout*3.
/// (Ping notifications are fire-and-forget; silence implies a dead peer.)
pub fn spawn_liveness_sweep(broker: Arc<Broker>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(5));
        loop {
            interval.tick().await;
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
    });
}
