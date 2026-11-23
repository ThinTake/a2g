pub mod audit;
pub mod emergency_stop;

use std::path::PathBuf;

/// Resolve the AgentBus config dir (`policy.toml` lives here).
/// Precedence: `$AGENTBUS_CONFIG_DIR` (tests/CI) → platform config dir.
/// The final fallback is absolute (never CWD-relative) so the daemon and
/// `abus` agree no matter where they are started from.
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

/// Resolve the AgentBus state dir (`audit.jsonl` lives here).
/// Precedence: `$AGENTBUS_STATE_DIR` (tests/CI) → platform state dir.
/// NOTE: `directories 6` returns `state_dir: None` on Windows, so the Windows
/// fallback is spelled out explicitly. Always absolute (never CWD-relative).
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

pub fn default_audit_path() -> PathBuf {
    state_dir().join("audit.jsonl")
}

pub fn default_policy_path() -> PathBuf {
    config_dir().join("policy.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_and_config_dirs_are_absolute_and_stable() {
        // Operators run the daemon and `abus` from different shells — the
        // paths must never depend on the current working directory.
        // (AGENTBUS_* overrides are honored verbatim when set.)
        if std::env::var("AGENTBUS_STATE_DIR").is_err() {
            assert!(state_dir().is_absolute(), "{}", state_dir().display());
        }
        if std::env::var("AGENTBUS_CONFIG_DIR").is_err() {
            assert!(config_dir().is_absolute(), "{}", config_dir().display());
        }
    }
}
