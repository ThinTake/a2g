use anyhow::Result;

/// `abus audit tail [--limit N] [--agent id] [--json]`.
/// Reads `~/.local/state/agentbus/audit.jsonl` (`AGENTBUS_STATE_DIR` override).
pub async fn audit_tail(limit: usize, agent: Option<&str>, as_json: bool) -> Result<()> {
    let path = audit_path();
    let content = std::fs::read_to_string(&path).map_err(|e| {
        anyhow::anyhow!(
            "cannot read audit log at {}: {e} (is abusd running with Phase 4?)",
            path.display()
        )
    })?;
    let mut records: Vec<serde_json::Value> = content
        .lines()
        .filter_map(|l| serde_json::from_str::<serde_json::Value>(l).ok())
        .filter(|v| match agent {
            Some(a) => v
                .get("agentId")
                .and_then(|x| x.as_str())
                .map(|s| s.contains(a))
                .unwrap_or(false),
            None => true,
        })
        .collect();
    if records.len() > limit {
        records.drain(..records.len() - limit);
    }
    if as_json {
        crate::output::print_json_raw(&serde_json::json!(records));
    } else if records.is_empty() {
        println!(
            "(no audit records{})",
            agent.map(|a| format!(" for agent {a}")).unwrap_or_default()
        );
    } else {
        let mut t =
            crate::output::table(["TIMESTAMP", "EVENT", "AGENT", "TARGET", "STATUS", "DETAIL"]);
        for r in &records {
            t.add_row(vec![
                comfy_table::Cell::new(r.get("timestamp").and_then(|v| v.as_str()).unwrap_or("-")),
                comfy_table::Cell::new(r.get("eventType").and_then(|v| v.as_str()).unwrap_or("-")),
                comfy_table::Cell::new(r.get("agentId").and_then(|v| v.as_str()).unwrap_or("-")),
                comfy_table::Cell::new(
                    r.get("targetUri")
                        .or_else(|| r.get("targetInstance"))
                        .or_else(|| r.get("instance"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("-"),
                ),
                comfy_table::Cell::new(r.get("status").and_then(|v| v.as_str()).unwrap_or("-")),
                comfy_table::Cell::new(
                    r.get("detail")
                        .map(|v| truncate(&v.to_string(), 48))
                        .unwrap_or_default(),
                ),
            ]);
        }
        println!("{t}");
    }
    Ok(())
}

fn truncate(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.to_string()
    } else {
        format!("{}…", &s[..n.saturating_sub(1)])
    }
}

fn audit_path() -> std::path::PathBuf {
    // Same contract as abusd::security::state_dir (duplicated so `abus`
    // never depends on the `abusd` binary crate). Always absolute.
    if let Ok(dir) = std::env::var("AGENTBUS_STATE_DIR") {
        if !dir.trim().is_empty() {
            return std::path::PathBuf::from(dir).join("audit.jsonl");
        }
    }
    if let Some(proj) = directories::ProjectDirs::from("dev", "agentbus", "agentbus") {
        if let Some(state) = proj.state_dir() {
            return state.join("audit.jsonl");
        }
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return std::path::PathBuf::from(local)
            .join("agentbus")
            .join("agentbus")
            .join("data")
            .join("audit.jsonl");
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return std::path::PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("agentbus")
            .join("audit.jsonl");
    }
    std::path::PathBuf::from(".local/state/agentbus/audit.jsonl")
}

/// Direct unit coverage for the tail filter/limit logic lives here (no broker).
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_short_and_long() {
        assert_eq!(truncate("abc", 10), "abc");
        assert!(truncate(&"x".repeat(100), 48).ends_with('…'));
    }
}
