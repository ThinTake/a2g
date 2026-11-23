//! Deterministic headless tree: a JSON projection of `StudioState` with
//! stable keys/roles/text, used by `studio --tree` and golden tests.
//!
//! This is Studio's own element tree for testing (key/path/role/text/rect
//! spirit follows Rune's `--tree` output); the live Rune shell renders the
//! same state through real elements.

use serde_json::{json, Value};

use crate::state::StudioState;

/// Render the whole Studio state as a deterministic JSON tree.
pub fn render_tree(state: &StudioState) -> Value {
    let apps: Vec<Value> = state
        .apps
        .values()
        .map(|a| {
            json!({
                "key": a.instance_uri,
                "role": "treeitem",
                "text": format!("{} · pid {} · {}", a.app_id, a.pid, a.window_title),
                "selected": Some(a.instance_uri.as_str()) == state.selected_app.as_deref(),
                "focused": a.focused,
                "badges": {"tools": a.tool_count(), "states": a.state_count(), "events": a.event_count()},
            })
        })
        .collect();
    let events: Vec<Value> = state
        .filtered_events()
        .iter()
        .take(50)
        .map(|e| {
            json!({
                "key": format!("{}@{}", e.topic, e.timestamp),
                "role": "row",
                "text": format!("{} {}", e.topic, e.timestamp),
            })
        })
        .collect();
    json!({
        "app": "studio",
        "connection": match &state.connection {
            crate::messages::ConnectionState::Offline { socket, error } =>
                json!({"state": "offline", "socket": socket, "error": error}),
            crate::messages::ConnectionState::Connecting { socket } =>
                json!({"state": "connecting", "socket": socket}),
            crate::messages::ConnectionState::Live { socket, broker_version } =>
                json!({"state": "live", "socket": socket, "brokerVersion": broker_version}),
        },
        "frozen": state.frozen,
        "mainView": format!("{:?}", state.main_view).to_lowercase(),
        "apps": apps,
        "selectedTool": state.selected_tool,
        "events": {"count": state.events.len(), "dropped": state.events_dropped,
                   "paused": state.events_paused, "rows": events},
        "states": state.states.keys().cloned().collect::<Vec<_>>(),
        "auditRows": state.audit_rows.len(),
        "displays": state.displays.iter().map(|d| &d.display_id).collect::<Vec<_>>(),
        "snapshots": state.snapshots,
        "runs": state.runs.len(),
        "pending": state.pending.keys().cloned().collect::<Vec<_>>(),
        "lastError": state.last_error.as_ref().map(|e| json!({"code": e.code, "message": e.message})),
    })
}

/// Layout assertions over the tree: every row has a key and text, selection
/// is unique, and the app list is sorted (BTreeMap order).
pub fn assert_tree_sane(tree: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let apps = tree
        .get("apps")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut last_key = String::new();
    let mut selected = 0;
    for a in &apps {
        let key = a.get("key").and_then(|v| v.as_str()).unwrap_or("");
        if key.is_empty() {
            problems.push("app row without key".into());
        }
        if key < last_key.as_str() {
            problems.push(format!("apps out of order at {key}"));
        }
        last_key = key.to_string();
        if a.get("selected").and_then(|v| v.as_bool()).unwrap_or(false) {
            selected += 1;
        }
        if a.get("text")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .is_empty()
        {
            problems.push(format!("app row {key} without text"));
        }
    }
    if selected > 1 {
        problems.push("more than one app selected".into());
    }
    problems
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::messages::StudioMsg;

    #[test]
    fn tree_reflects_offline_then_live() {
        let mut s = StudioState::default();
        let t = render_tree(&s);
        assert_eq!(t["connection"]["state"], "offline");
        s.apply(StudioMsg::ConnectionChanged(
            crate::messages::ConnectionState::Live {
                socket: "s".into(),
                broker_version: "0.2.0".into(),
            },
        ));
        let t = render_tree(&s);
        assert_eq!(t["connection"]["state"], "live");
        assert!(assert_tree_sane(&t).is_empty());
    }
}
