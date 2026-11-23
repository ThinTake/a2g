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
    /// Loopback WebSocket port (127.0.0.1:<port>/v1/a2g; 0 = ephemeral). Env AGENTBUS_WS_PORT wins when set.
    #[arg(long, default_value_t = 4120)]
    ws_port: u16,
    /// Dev override for the session bearer token (hex). When set, it is used
    /// as-is and a warning is logged; otherwise the token file is reused/created.
    #[arg(long)]
    ws_token: Option<String>,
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

    // Env override for CI/tests: AGENTBUS_WS_PORT wins over the CLI default.
    let mut ws_port = args.ws_port;
    if let Ok(env_port) = std::env::var("AGENTBUS_WS_PORT") {
        if let Ok(p) = env_port.trim().parse::<u16>() {
            ws_port = p;
        }
    }
    let ws_token_override = args.ws_token.clone();
    if ws_token_override.is_some() {
        tracing::warn!("--ws-token override in use (dev only; never ship a fixed token)");
    }
    let (ws_token, token_path) = abusd::transport::ws::ensure_token(ws_token_override)?;
    eprintln!(
        "agentbus session token: {} (port {ws_port})",
        token_path.display()
    );

    let ws_broker = broker.clone();
    let ws_token_clone = ws_token.clone();
    let bound_port = abusd::transport::ws::serve_ws(ws_broker, ws_port, ws_token_clone).await?;
    eprintln!("agentbus WS: ws://127.0.0.1:{bound_port}/v1/a2g");
    let _ = bound_port;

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
