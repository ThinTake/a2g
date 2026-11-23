//! Windows Named Pipe accept loop (§3.1, §3.3).
//! Path: `\\.\pipe\agentbus-<SID>-v1` (Phase 1 scopes by username, see transport::default_pipe_name).

use std::sync::Arc;

use tokio::net::windows::named_pipe::ServerOptions;
use tracing::{info, warn};

use crate::broker::Broker;
use crate::server::handle_stream;

pub async fn serve_pipe(broker: Arc<Broker>, pipe: String) -> anyhow::Result<()> {
    info!("abusd listening on pipe {pipe}");
    // First instance must be created with first_pipe_instance(true).
    let mut first = true;
    loop {
        let mut opts = ServerOptions::new();
        opts.first_pipe_instance(first);
        first = false;
        let server = opts.create(&pipe)?;
        server.connect().await?;
        let broker = broker.clone();
        let pipe_next = pipe.clone();
        // Recreate the next instance immediately (overlapped accept pattern).
        tokio::spawn(async move {
            if let Err(e) = handle_stream(broker, server, "attested_local".to_string()).await {
                warn!("pipe connection ended: {e}");
            }
            let _ = pipe_next;
        });
    }
}
