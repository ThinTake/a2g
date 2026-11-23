//! Audit file tail. Same path convention as the broker
//! (`security::default_audit_path`, `$AGENTBUS_STATE_DIR` override); corrupt
//! lines are skipped exactly like the broker's `tail`.

use std::path::PathBuf;

use crate::state::AuditRow;

/// Resolve the audit file path with the same precedence as `abusd`.
pub fn default_audit_path() -> PathBuf {
    if let Ok(dir) = std::env::var("AGENTBUS_STATE_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir).join("audit.jsonl");
        }
    }
    if let Some(proj) = directories::ProjectDirs::from("dev", "agentbus", "agentbus") {
        if let Some(state) = proj.state_dir() {
            return state.to_path_buf().join("audit.jsonl");
        }
    }
    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(local)
            .join("agentbus")
            .join("agentbus")
            .join("data")
            .join("audit.jsonl");
    }
    if let Ok(home) = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE")) {
        return PathBuf::from(home)
            .join(".local")
            .join("state")
            .join("agentbus")
            .join("audit.jsonl");
    }
    PathBuf::from(".local")
        .join("state")
        .join("agentbus")
        .join("audit.jsonl")
}

/// Read the last `limit` rows (rotation-aware: the broker renames
/// `audit.jsonl` → `audit.jsonl.1` on rotation, so the backup is read first
/// and the live file second; order is preserved oldest → newest).
pub fn tail_audit(
    path: &std::path::Path,
    limit: usize,
    agent: Option<&str>,
    target: Option<&str>,
) -> Vec<AuditRow> {
    let backup = path.with_extension("jsonl.1");
    let mut text = String::new();
    if backup.exists() {
        if let Ok(b) = std::fs::read_to_string(&backup) {
            text.push_str(&b);
            if !b.ends_with('\n') {
                text.push('\n');
            }
        }
    }
    if let Ok(main) = std::fs::read_to_string(path) {
        text.push_str(&main);
    }
    let mut rows: Vec<AuditRow> = text
        .lines()
        .filter_map(|l| serde_json::from_str::<AuditRow>(l).ok())
        .filter(|r| {
            agent.is_none_or(|a| r.agent_id.contains(a))
                && target.is_none_or(|t| r.target_uri.contains(t))
        })
        .collect();
    if rows.len() > limit {
        rows.drain(..rows.len() - limit);
    }
    rows
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn tail_skips_corrupt_and_filters() {
        let dir = std::env::temp_dir().join("studio-audit-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        std::fs::write(
            &path,
            "{\"eventType\":\"tool.invoke\",\"agentId\":\"alice\"}\nnot json\n{\"eventType\":\"resume\",\"agentId\":\"bob\"}\n",
        )
        .unwrap();
        let all = tail_audit(&path, 10, None, None);
        assert_eq!(all.len(), 2);
        let alice = tail_audit(&path, 10, Some("alice"), None);
        assert_eq!(alice.len(), 1);
        assert_eq!(alice[0].event_type, "tool.invoke");
        let limited = tail_audit(&path, 1, None, None);
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].agent_id, "bob");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn rotation_backup_is_included() {
        let dir = std::env::temp_dir().join("studio-audit-rot-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("audit.jsonl");
        std::fs::write(
            path.with_extension("jsonl.1"),
            "{\"eventType\":\"old\",\"agentId\":\"a\"}\n",
        )
        .unwrap();
        std::fs::write(&path, "{\"eventType\":\"new\",\"agentId\":\"b\"}\n").unwrap();
        let rows = tail_audit(&path, 10, None, None);
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].event_type, "old");
        assert_eq!(rows[1].event_type, "new");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
