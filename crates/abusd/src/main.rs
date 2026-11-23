use clap::Parser;
use tracing_subscriber::EnvFilter;

use abusd::broker::Broker;

#[derive(Parser, Debug)]
#[command(
    name = "abusd",
    version,
    about = "AgentBus broker daemon (A2G reference runtime)"
)]
struct Args {
    /// Run the MCP stdio bridge (stdin/stdout reserved for MCP JSON-RPC; logs go to stderr).
    #[arg(long)]
    mcp_stdio: bool,
    /// Custom IPC socket path (Unix) — on Windows treated as the pipe name.
    #[arg(long)]
    socket_path: Option<String>,
    /// Loopback WebSocket port (parsed for spec compat; listener lands in Phase 4).
    #[arg(long, default_value_t = 4120)]
    ws_port: u16,
    /// Also expose `abusd mcp` subcommand form (same embedded bridge in Phase 1).
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand, Debug)]
enum Command {
    /// Start the MCP stdio bridge (same as --mcp-stdio in Phase 1).
    Mcp,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // NEVER log to stdout: MCP stdio mode reserves it for JSON-RPC framing.
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_writer(std::io::stderr)
        .init();

    let args = Args::parse();
    let mcp_mode = args.mcp_stdio || matches!(args.command, Some(Command::Mcp));
    let broker = Broker::new();

    if mcp_mode {
        abusd::mcp::run_stdio(broker).await?;
        return Ok(());
    }

    if args.ws_port != 4120 {
        tracing::warn!(
            "--ws-port {} parsed but loopback WS listener defers to Phase 4",
            args.ws_port
        );
    }

    let endpoint = args
        .socket_path
        .unwrap_or_else(abusd::transport::default_ipc_endpoint);
    abusd::server::spawn_liveness_sweep(broker.clone());

    #[cfg(windows)]
    {
        if abusd::transport::is_pipe_endpoint(&endpoint) || !endpoint.contains('/') {
            abusd::transport::ipc_win::serve_pipe(broker, endpoint).await?;
            return Ok(());
        }
    }
    #[cfg(unix)]
    {
        abusd::transport::ipc_unix::serve_unix(broker, endpoint).await?;
        return Ok(());
    }
    #[allow(unreachable_code)]
    {
        // Fallback (e.g. Windows Unix-socket path): try unix listener.
        #[cfg(windows)]
        {
            return Err(anyhow::anyhow!(
                "pipe endpoint required on Windows (got {endpoint})"
            ));
        }
    }
}
