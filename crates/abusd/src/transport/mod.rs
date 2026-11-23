#[allow(unused_imports)]
use std::path::PathBuf;

#[cfg(unix)]
pub mod ipc_unix;
#[cfg(windows)]
pub mod ipc_win;
pub mod ws;

/// NDJSON framing cap: 16 MB per frame (§M1.2). Oversized frames disconnect.
pub const MAX_LINE_LEN: usize = 16 * 1024 * 1024;

/// Default IPC endpoint per platform (§3.1).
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
        let uid = user_id();
        format!("/tmp/agentbus-{uid}/abusd.sock")
    }
}

#[cfg(unix)]
fn user_id() -> String {
    // No libc dep in Phase 1; use UID env or fallback.
    std::env::var("UID").unwrap_or_else(|_| "1000".to_string())
}

#[cfg(windows)]
pub fn default_pipe_name() -> String {
    // Spec: `\\.\pipe\agentbus-<SID>-v1`. SID lookup via win32 token APIs
    // hardens in Phase 4; Phase 1 scopes by username (same isolation intent,
    // documented in specs/plan/docs/02-ipc-transport.md).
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
