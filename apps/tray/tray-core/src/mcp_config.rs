//! 1-click MCP config generation.
//!
//! Reads the session bearer token (same precedence as
//! `abusd::transport::ws::token_path`) and emits copy-paste JSON for
//! Claude Desktop and Cursor pointing at the local Streamable-HTTP
//! endpoint. The token is never logged — errors name the checked paths,
//! never the secret.

use std::path::PathBuf;

use crate::paths::{default_mcp_url, token_path};

/// Where the MCP snippets point. Matches `abusd --mcp-http-port`.
pub fn mcp_url() -> String {
    default_mcp_url()
}

/// Failures reading the session token. The message lists checked paths.
#[derive(Debug)]
pub enum McpError {
    MissingToken { checked: Vec<PathBuf> },
    Unreadable { path: PathBuf, detail: String },
}

impl std::fmt::Display for McpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::MissingToken { checked } => {
                write!(
                    f,
                    "no session token found; broker may be offline. Checked: "
                )?;
                let list: Vec<String> = checked.iter().map(|p| p.display().to_string()).collect();
                write!(f, "{}", list.join(", "))
            }
            Self::Unreadable { path, detail } => {
                write!(f, "cannot read {}: {detail}", path.display())
            }
        }
    }
}

/// Read and trim the session token. Empty/short files count as missing.
pub fn read_token() -> Result<String, McpError> {
    read_token_from(&token_path())
}

fn read_token_from(path: &PathBuf) -> Result<String, McpError> {
    match std::fs::read_to_string(path) {
        Ok(text) => {
            let token = text.trim().to_string();
            if token.len() >= 16 {
                Ok(token)
            } else {
                Err(McpError::MissingToken {
                    checked: vec![path.clone()],
                })
            }
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(McpError::MissingToken {
            checked: vec![path.clone()],
        }),
        Err(e) => Err(McpError::Unreadable {
            path: path.clone(),
            detail: e.to_string(),
        }),
    }
}

/// Claude Desktop `claude_desktop_config.json` snippet (`mcpServers` map).
pub fn claude_desktop_json(token: &str) -> serde_json::Value {
    serde_json::json!({
        "mcpServers": {
            "agentbus": {
                "url": mcp_url(),
                "headers": {
                    "Authorization": format!("Bearer {token}")
                }
            }
        }
    })
}

/// Cursor MCP snippet (same Streamable-HTTP shape under `mcpServers`).
pub fn cursor_json(token: &str) -> serde_json::Value {
    serde_json::json!({
        "mcpServers": {
            "agentbus": {
                "url": mcp_url(),
                "headers": {
                    "Authorization": format!("Bearer {token}")
                }
            }
        }
    })
}

pub fn pretty(value: &serde_json::Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn temp_token(content: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "agentbus-tray-token-{}-{}",
            std::process::id(),
            content.len()
        ));
        // Make unique per test via content hash suffix.
        p.set_extension(format!("{}.token", content.len() + p.as_os_str().len()));
        std::fs::write(&p, content).expect("write fixture");
        p
    }

    #[test]
    fn snippets_point_at_loopback_mcp_with_bearer() {
        if std::env::var("AGENTBUS_MCP_PORT").is_ok() {
            return; // port override changes the URL; covered elsewhere
        }
        let token = "abcdef0123456789";
        let claude = claude_desktop_json(token);
        assert_eq!(
            claude["mcpServers"]["agentbus"]["url"],
            serde_json::json!("http://127.0.0.1:4121/mcp")
        );
        assert_eq!(
            claude["mcpServers"]["agentbus"]["headers"]["Authorization"],
            serde_json::json!("Bearer abcdef0123456789")
        );
        let cursor = cursor_json(token);
        assert_eq!(
            cursor["mcpServers"]["agentbus"]["headers"]["Authorization"],
            serde_json::json!("Bearer abcdef0123456789")
        );
    }

    #[test]
    fn short_token_counts_as_missing() {
        let p = temp_token("short");
        let err = read_token_from(&p).expect_err("short token must fail");
        assert!(err.to_string().contains("no session token"), "{err}");
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn missing_file_lists_checked_path() {
        let mut p = std::env::temp_dir();
        p.push(format!("agentbus-tray-absent-{}-token", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let err = read_token_from(&p).expect_err("absent token must fail");
        assert!(err.to_string().contains(&p.display().to_string()));
    }
}
