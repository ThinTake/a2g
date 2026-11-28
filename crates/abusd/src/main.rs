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
    /// Loopback MCP Streamable HTTP port (127.0.0.1:<port>/mcp; 0 = ephemeral).
    /// Env AGENTBUS_MCP_PORT wins when set.
    #[arg(long, default_value_t = 4121)]
    mcp_http_port: u16,
    /// Mirror the `@focused` app's tools as native top-level MCP tools
    /// (`app_<slug>__<tool>`) with `notifications/tools/list_changed` (M4.4).
    #[arg(long)]
    expose_focused_tools: bool,
    /// Skip the global Emergency Stop hotkey thread (headless CI).
    /// Also honored via AGENTBUS_NO_HOTKEY=1.
    #[arg(long)]
    no_hotkey: bool,
    /// Enable 2-phase synthetic cursor choreography (Locate -> Animate -> Execute) on `a2g.tool.invoke`.
    /// Also honored via AGENTBUS_CURSOR_MODE=1.
    #[arg(long)]
    cursor_mode: bool,
    /// Also expose `abusd mcp` subcommand form (same embedded bridge in Phase 1).
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(clap::Subcommand, Debug)]
enum Command {
    /// Start the MCP stdio bridge (same as --mcp-stdio in Phase 1).
    Mcp,
}

fn resolve_mcp_port(cli: u16) -> u16 {
    if let Ok(env_port) = std::env::var("AGENTBUS_MCP_PORT") {
        if let Ok(p) = env_port.trim().parse::<u16>() {
            return p;
        }
    }
    cli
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
    if args.cursor_mode
        || std::env::var("AGENTBUS_CURSOR_MODE")
            .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
            .unwrap_or(false)
    {
        broker.set_cursor_mode(true);
    }

    // --- Phase 4 wiring: audit logger + policy (all modes incl. MCP stdio).
    let audit_path = abusd::security::default_audit_path();
    let logger = abusd::security::audit::AuditLogger::spawn(
        audit_path.clone(),
        abusd::security::audit::DEFAULT_MAX_BYTES,
    );
    broker.set_audit_logger(logger);
    let policy_path = abusd::security::default_policy_path();
    let policy_msg = broker.reload_policy(&policy_path).await;
    tracing::info!("policy: {policy_msg}");

    if args.no_hotkey {
        std::env::set_var("AGENTBUS_NO_HOTKEY", "1");
    }

    if mcp_mode {
        abusd::mcp::run_stdio_with(broker, args.expose_focused_tools).await?;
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

    // MCP Streamable HTTP on 127.0.0.1:<port>/mcp (same token + Origin rules).
    let mcp_port = resolve_mcp_port(args.mcp_http_port);
    let bound_mcp = abusd::mcp::http::serve_mcp_http(
        broker.clone(),
        mcp_port,
        ws_token.clone(),
        args.expose_focused_tools,
    )
    .await?;
    eprintln!("agentbus MCP HTTP: http://127.0.0.1:{bound_mcp}/mcp");

    // Emergency-stop hotkey (best-effort; RPC `abus stop` always works).
    if args.no_hotkey
        || std::env::var("AGENTBUS_NO_HOTKEY")
            .map(|v| v == "1")
            .unwrap_or(false)
    {
        tracing::info!("emergency-stop hotkey disabled (--no-hotkey)");
    } else {
        abusd::security::emergency_stop::spawn_hotkey_listener(broker.clone());
    }

    // SIGHUP → policy reload (Unix only; Windows uses `abus daemon reload-policy`).
    #[cfg(unix)]
    {
        let b = broker.clone();
        tokio::spawn(async move {
            use tokio::signal::unix::{signal, SignalKind};
            let mut hup = match signal(SignalKind::hangup()) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!("SIGHUP handler unavailable: {e}");
                    return;
                }
            };
            loop {
                hup.recv().await;
                let path = abusd::security::default_policy_path();
                let msg = b.reload_policy(&path).await;
                tracing::info!("SIGHUP: {msg}");
            }
        });
    }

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
        // Unreachable: Windows returns from the pipe branch above, unix from
        // the socket branch. Kept as a typed tail so all targets compile.
        return Err(anyhow::anyhow!("no IPC transport for endpoint {endpoint}"));
    }
}
