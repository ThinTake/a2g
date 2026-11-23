//! Unix domain socket accept loop (§3.1, §3.3).

use std::sync::Arc;

use tokio::net::UnixListener;
use tracing::{info, warn};

use crate::broker::Broker;
use crate::server::handle_stream;

/// Bind (cleaning stale files) and serve forever.
pub async fn serve_unix(broker: Arc<Broker>, path: String) -> anyhow::Result<()> {
    let sock = std::path::Path::new(&path);
    if let Some(parent) = sock.parent() {
        std::fs::create_dir_all(parent)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(parent, std::fs::Permissions::from_mode(0o700));
        }
    }
    if sock.exists() {
        let _ = std::fs::remove_file(sock);
    }
    let listener = UnixListener::bind(sock)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(sock, std::fs::Permissions::from_mode(0o600));
    }
    info!("abusd listening on unix {}", path);
    loop {
        let (stream, _) = listener.accept().await?;
        let broker = broker.clone();
        tokio::spawn(async move {
            if let Err(e) = handle_stream(broker, stream, "attested_local".to_string()).await {
                warn!("connection ended: {e}");
            }
        });
    }
}
