//! NDJSON framing shared with the broker (`transport/mod.rs` rules).
//!
//! Compact UTF-8, one `0x0A`-terminated JSON object per message, 16 MB cap.
//! Malformed lines are skipped with a count, never a panic.

use serde_json::Value;

/// Same cap as `abusd::transport::MAX_LINE_LEN`.
pub const MAX_LINE_LEN: usize = 16 * 1024 * 1024;

/// Encode a JSON-RPC request line.
pub fn encode_request(id: &str, method: &str, params: Value) -> String {
    let v = serde_json::json!({
        "jsonrpc": "2.0",
        "id": id,
        "method": method,
        "params": params,
    });
    let mut s = serde_json::to_string(&v).unwrap_or_else(|_| "{\"jsonrpc\":\"2.0\"}".into());
    s.push('\n');
    s
}

/// One classified inbound line.
#[derive(Debug, Clone, PartialEq)]
pub enum Frame {
    /// Reply to one of our requests (`id` present, no `method`).
    Response {
        id: String,
        body: Value,
    },
    /// Broker push (`method` present, `id` usually absent).
    Notification {
        method: String,
        params: Value,
        id: Option<String>,
    },
    Malformed {
        reason: String,
    },
}

/// Classify a raw line without panicking.
pub fn classify_frame(line: &str) -> Frame {
    if line.len() > MAX_LINE_LEN {
        return Frame::Malformed {
            reason: format!("line exceeds {MAX_LINE_LEN} bytes"),
        };
    }
    let v: Value = match serde_json::from_str(line) {
        Ok(v) => v,
        Err(e) => {
            return Frame::Malformed {
                reason: format!("invalid JSON: {e}"),
            };
        }
    };
    if v.get("method").and_then(|m| m.as_str()).is_some() {
        let method = v["method"].as_str().unwrap_or("").to_string();
        let params = v.get("params").cloned().unwrap_or(Value::Null);
        let id = v.get("id").map(|id| match id {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        });
        Frame::Notification { method, params, id }
    } else if let Some(id) = v.get("id") {
        let id = match id {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        };
        Frame::Response { id, body: v }
    } else {
        Frame::Malformed {
            reason: "neither method nor id present".into(),
        }
    }
}

/// Default IPC endpoint, mirroring `abusd::transport::default_ipc_endpoint`.
pub fn default_ipc_endpoint() -> String {
    #[cfg(windows)]
    {
        let user = std::env::var("USERNAME")
            .or_else(|_| std::env::var("USER"))
            .unwrap_or_else(|_| "default".to_string());
        let safe: String = user
            .chars()
            .map(|c| if c.is_alphanumeric() { c } else { '_' })
            .collect();
        format!(r"\\.\pipe\agentbus-{safe}-v1")
    }
    #[cfg(unix)]
    {
        if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
            return format!("{dir}/agentbus/abusd.sock");
        }
        #[cfg(target_os = "macos")]
        {
            if let Some(home) = std::env::var_os("HOME") {
                let mut p = std::path::PathBuf::from(home);
                p.push("Library/Application Support/agentbus/abusd.sock");
                return p.to_string_lossy().to_string();
            }
        }
        let uid = std::env::var("UID").unwrap_or_else(|_| "1000".to_string());
        format!("/tmp/agentbus-{uid}/abusd.sock")
    }
}

/// True for Windows named-pipe paths.
pub fn is_pipe_endpoint(s: &str) -> bool {
    s.starts_with(r"\\.\pipe\") || s.starts_with(r"\\?\pipe\")
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn request_response_round_trip() {
        let line = encode_request("r-1", "a2g.apps.list", serde_json::json!({}));
        match classify_frame(line.trim_end()) {
            Frame::Response { .. } => {}
            // Requests we send echo back as Response-shaped only when the
            // broker replies; our own encode has both id and method, which
            // classifies as Notification — verify that instead.
            Frame::Notification { method, .. } => assert_eq!(method, "a2g.apps.list"),
            Frame::Malformed { reason } => panic!("unexpected malformed: {reason}"),
        }
    }

    #[test]
    fn reply_without_method_is_response() {
        let f = classify_frame(r#"{"jsonrpc":"2.0","id":"r-1","result":{"apps":[]}}"#);
        assert!(matches!(f, Frame::Response { id, .. } if id == "r-1"));
    }

    #[test]
    fn notification_without_id_still_parses() {
        let f = classify_frame(r#"{"jsonrpc":"2.0","method":"a2g.session.ping"}"#);
        match f {
            Frame::Notification { method, id, .. } => {
                assert_eq!(method, "a2g.session.ping");
                assert!(id.is_none());
            }
            other => panic!("wrong frame: {other:?}"),
        }
    }

    #[test]
    fn malformed_lines_never_panic() {
        assert!(matches!(
            classify_frame("not json"),
            Frame::Malformed { .. }
        ));
        assert!(matches!(
            classify_frame(r#"{"hello":1}"#),
            Frame::Malformed { .. }
        ));
    }

    #[test]
    fn oversized_line_rejected() {
        let big = "x".repeat(MAX_LINE_LEN + 1);
        assert!(matches!(classify_frame(&big), Frame::Malformed { .. }));
    }

    #[test]
    fn endpoint_shapes() {
        let ep = default_ipc_endpoint();
        assert!(!ep.is_empty());
        #[cfg(windows)]
        assert!(is_pipe_endpoint(&ep));
        #[cfg(unix)]
        assert!(!is_pipe_endpoint(&ep));
    }
}
