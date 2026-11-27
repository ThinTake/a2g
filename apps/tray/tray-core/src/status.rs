//! Tray menu state: pure derivation from poll results, no GUI.
//!
//! `render_menu_text` is the headless contract (`tray --dump-menu`) and the
//! unit-test seam: the `tray` binary mirrors these rows into `muda` items.

use crate::ipc::IpcError;

/// Snapshot of what the tray menu shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrayMenuState {
    /// False when the broker is unreachable.
    pub online: bool,
    /// Locally tracked frozen flag (set on successful stop, cleared on
    /// successful resume or on a `-32007` reply to any call).
    pub frozen: bool,
    /// Instance summaries from the last successful `apps.list`.
    pub apps: Vec<a2g_protocol::AppSummary>,
    /// `autostart` preference (check item state).
    pub autostart_enabled: bool,
    /// Last poll error, if any (shown as a disabled row, never the token).
    pub last_error: Option<String>,
}

impl TrayMenuState {
    pub fn offline(err: &IpcError) -> Self {
        Self {
            online: false,
            frozen: false,
            apps: Vec::new(),
            autostart_enabled: false,
            last_error: Some(err.to_string()),
        }
    }

    pub fn app_count(&self) -> usize {
        self.apps.len()
    }

    pub fn focused_title(&self) -> Option<&str> {
        self.apps
            .iter()
            .find(|a| a.focused)
            .map(|a| a.window_title.as_str())
    }

    /// Header row: connection + count + frozen banner.
    pub fn header(&self) -> String {
        if !self.online {
            return "AgentBus: broker offline".to_string();
        }
        let n = self.app_count();
        let apps = if n == 1 {
            "1 app".to_string()
        } else {
            format!("{n} apps")
        };
        if self.frozen {
            format!("AgentBus: FROZEN — {apps}")
        } else {
            format!("AgentBus: {apps} connected")
        }
    }

    /// Deterministic multi-line rendering for `--dump-menu` and tests.
    pub fn render_menu_text(&self) -> String {
        let mut rows = vec![self.header()];
        if self.online {
            for a in &self.apps {
                let focus = if a.focused { " @focused" } else { "" };
                let title = if a.window_title.is_empty() {
                    a.instance_uri.clone()
                } else {
                    a.window_title.clone()
                };
                rows.push(format!(
                    "  - {} (pid {}{focus}) [{} tools]",
                    title, a.pid, a.tool_count
                ));
            }
        } else if let Some(e) = &self.last_error {
            rows.push(format!("  ({e})"));
        }
        rows.push(format!(
            "  [{}] Emergency Stop",
            if self.frozen { "Resume" } else { "Stop" }
        ));
        rows.push(format!(
            "  [{}] Launch at login",
            if self.autostart_enabled { "x" } else { " " }
        ));
        rows.push("  Copy MCP Config >".to_string());
        rows.push("  Open Studio".to_string());
        rows.push("  Quit".to_string());
        rows.join("\n")
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn app(uri: &str, title: &str, focused: bool) -> a2g_protocol::AppSummary {
        serde_json::from_value(serde_json::json!({
            "instanceUri": uri,
            "appId": "demo",
            "trustTier": "trusted",
            "pid": 1234,
            "windowTitle": title,
            "focused": focused,
            "toolCount": 2,
            "stateCount": 1,
            "eventCount": 1
        }))
        .expect("fixture")
    }

    #[test]
    fn offline_menu_shows_hint_and_no_apps() {
        let st = TrayMenuState::offline(&IpcError::Unreachable("sock".into()));
        let text = st.render_menu_text();
        assert!(text.contains("broker offline"), "{text}");
        assert!(text.contains("abusd is not running"), "{text}");
        assert!(text.contains("Quit"), "{text}");
    }

    #[test]
    fn frozen_banner_and_resume_label() {
        let st = TrayMenuState {
            online: true,
            frozen: true,
            apps: vec![app("a2g://demo/main", "Demo", true)],
            ..Default::default()
        };
        let text = st.render_menu_text();
        assert!(text.contains("FROZEN"), "{text}");
        assert!(text.contains("[Resume] Emergency Stop"), "{text}");
        assert!(text.contains("@focused"), "{text}");
    }

    #[test]
    fn live_menu_counts_and_stop_label() {
        let st = TrayMenuState {
            online: true,
            frozen: false,
            apps: vec![app("a2g://a/1", "A", false), app("a2g://b/1", "B", false)],
            autostart_enabled: true,
            ..Default::default()
        };
        let text = st.render_menu_text();
        assert!(text.contains("2 apps connected"), "{text}");
        assert!(text.contains("[Stop] Emergency Stop"), "{text}");
        assert!(text.contains("[x] Launch at login"), "{text}");
    }

    #[test]
    fn rpc_32007_maps_to_frozen_tracking() {
        let e = IpcError::Rpc {
            code: -32007,
            message: "frozen".into(),
        };
        assert!(e.is_emergency_stop());
        let other = IpcError::Rpc {
            code: -32006,
            message: "denied".into(),
        };
        assert!(!other.is_emergency_stop());
    }
}
