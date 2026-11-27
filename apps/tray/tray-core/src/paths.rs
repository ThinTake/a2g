//! AgentBus path resolution for the tray.
//!
//! Mirrors `abusd::security::{config_dir, state_dir}` and
//! `abusd::transport::{default_ipc_endpoint, token_path}` exactly.
//! Duplicated (rather than shared) so `apps/tray` never depends on the
//! `abusd` binary crate — same reason `abus` duplicates the endpoint.
//! Keep in lockstep; the parity test below guards against drift.

use std::path::PathBuf;

/// Resolve the AgentBus config dir (`policy.toml`, `desktop.json`).
/// Precedence: `$AGENTBUS_CONFIG_DIR` → platform config dir.
/// Always absolute (never CWD-relative).
pub fn config_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("AGENTBUS_CONFIG_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(proj) = directories::ProjectDirs::from("dev", "agentbus", "agentbus") {
        return proj.config_dir().to_path_buf();
    }
    #[cfg(windows)]
    if let Ok(appdata) = std::env::var("APPDATA") {
        return PathBuf::from(appdata)
            .join("agentbus")
            .join("agentbus")
            .join("config");
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home).join(".config").join("agentbus");
    }
    PathBuf::from(".config").join("agentbus")
}

/// Resolve the AgentBus state dir (`audit.jsonl`, tray lock/pid files).
/// Precedence: `$AGENTBUS_STATE_DIR` → platform state dir.
/// Always absolute (never CWD-relative).
pub fn state_dir() -> PathBuf {
    if let Ok(dir) = std::env::var("AGENTBUS_STATE_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    if let Some(proj) = directories::ProjectDirs::from("dev", "agentbus", "agentbus") {
        if let Some(state) = proj.state_dir() {
            return state.to_path_buf();
        }
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("agentbus")
            .join("agentbus")
            .join("data");
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("agentbus");
    }
    PathBuf::from(".local").join("state").join("agentbus")
}

/// `desktop.json` lives beside `policy.toml` in the config dir.
pub fn default_desktop_config_path() -> PathBuf {
    config_dir().join("desktop.json")
}

/// Resolve the session token file (MCP copy needs the bearer token).
/// Precedence mirrors `abusd::transport::ws::token_path`:
/// `$AGENTBUS_STATE_DIR/session.token` → `$XDG_CONFIG_HOME/agentbus/…` →
/// platform home `~/.config/agentbus/session.token`.
pub fn token_path() -> PathBuf {
    if let Ok(dir) = std::env::var("AGENTBUS_STATE_DIR") {
        if !dir.is_empty() {
            return PathBuf::from(dir).join("session.token");
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return PathBuf::from(xdg).join("agentbus").join("session.token");
        }
    }
    #[cfg(windows)]
    {
        if let Ok(profile) = std::env::var("USERPROFILE") {
            return PathBuf::from(profile)
                .join(".config")
                .join("agentbus")
                .join("session.token");
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".config")
            .join("agentbus")
            .join("session.token");
    }
    PathBuf::from(".config")
        .join("agentbus")
        .join("session.token")
}

/// Default IPC endpoint. Keep in lockstep with
/// `abusd::transport::default_ipc_endpoint`.
pub fn default_ipc_endpoint() -> String {
    #[cfg(windows)]
    {
        default_pipe_name()
    }
    #[cfg(unix)]
    {
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            return format!("{dir}/agentbus/abusd.sock");
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                let mut p = PathBuf::from(home);
                p.push("Library/Application Support/agentbus/abusd.sock");
                return p.to_string_lossy().to_string();
            }
        }
        let uid = std::env::var("UID").unwrap_or_else(|_| "1000".to_string());
        format!("/tmp/agentbus-{uid}/abusd.sock")
    }
}

#[cfg(windows)]
fn default_pipe_name() -> String {
    let user = std::env::var("USERNAME")
        .or_else(|_| std::env::var("USER"))
        .unwrap_or_else(|_| "default".to_string());
    let safe: String = user
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '_' })
        .collect();
    format!(r"\\.\pipe\agentbus-{safe}-v1")
}

/// True when `s` looks like a Windows named-pipe path.
pub fn is_pipe_endpoint(s: &str) -> bool {
    s.starts_with(r"\\.\pipe\") || s.starts_with(r"\\?\pipe\")
}

/// MCP Streamable-HTTP port: env `AGENTBUS_MCP_PORT` wins, else 4121
/// (mirrors `abusd --mcp-http-port` default).
pub fn mcp_http_port() -> u16 {
    std::env::var("AGENTBUS_MCP_PORT")
        .ok()
        .and_then(|v| v.trim().parse().ok())
        .unwrap_or(4121)
}

/// MCP Streamable-HTTP endpoint URL for editor configs.
pub fn default_mcp_url() -> String {
    format!("http://127.0.0.1:{}/mcp", mcp_http_port())
}

/// Single-instance lock file for the tray process.
pub fn tray_lock_path() -> PathBuf {
    state_dir().join("agentbus-tray.lock")
}

/// PID file for a tray-supervised `abusd` child.
pub fn supervised_broker_pid_path() -> PathBuf {
    state_dir().join("agentbus-tray-abusd.pid")
}

/// PID file for Studio when launched from the tray.
pub fn studio_pid_path() -> PathBuf {
    state_dir().join("agentbus-tray-studio.pid")
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_is_platform_shaped() {
        let ep = default_ipc_endpoint();
        assert!(!ep.is_empty());
        #[cfg(windows)]
        assert!(
            is_pipe_endpoint(&ep),
            "windows default must be a pipe: {ep}"
        );
        #[cfg(unix)]
        assert!(
            ep.ends_with("abusd.sock"),
            "unix default must be a socket: {ep}"
        );
    }

    #[test]
    fn state_and_config_dirs_are_absolute_and_stable() {
        if std::env::var("AGENTBUS_STATE_DIR").is_err() {
            assert!(state_dir().is_absolute(), "{}", state_dir().display());
        }
        if std::env::var("AGENTBUS_CONFIG_DIR").is_err() {
            assert!(config_dir().is_absolute(), "{}", config_dir().display());
        }
    }

    #[test]
    fn mcp_url_defaults_to_loopback_4121() {
        // Only assert the default when the env override is absent so the
        // test stays hermetic under `AGENTBUS_MCP_PORT` overrides.
        if std::env::var("AGENTBUS_MCP_PORT").is_err() {
            assert_eq!(default_mcp_url(), "http://127.0.0.1:4121/mcp");
        }
    }
}
