//! Central UI store: a deterministic projection of broker state.
//!
//! The worker pushes `StudioMsg`; `apply` mutates. Views read. No I/O here.

use std::collections::{BTreeMap, HashMap, VecDeque};

use a2g_protocol::{
    AppSummary, BusEvent, DisplayInfo, EventTopicSchema, GuiToolSchema, StateMountSchema,
    ToolInvokeResult,
};

use crate::messages::{ConnectionState, RpcFailure, StudioMsg};

/// Bounded event ring; overflow drops oldest and counts (same policy as the
/// broker's audit channel: never block, always count).
pub const EVENT_RING_CAP: usize = 2000;
pub const AUDIT_LIST_CAP: usize = 1000;

/// One connected app with its inspected capabilities.
#[derive(Debug, Clone, Default)]
pub struct AppEntry {
    pub summary: Option<AppSummary>,
    pub instance_uri: String,
    pub app_id: String,
    pub pid: u32,
    pub window_title: String,
    pub focused: bool,
    pub tools: Vec<GuiToolSchema>,
    pub states: Vec<StateMountSchema>,
    pub events: Vec<EventTopicSchema>,
    pub inspected: bool,
}

impl AppEntry {
    pub fn tool_count(&self) -> usize {
        if self.inspected {
            self.tools.len()
        } else {
            self.summary.as_ref().map(|s| s.tool_count).unwrap_or(0)
        }
    }

    pub fn state_count(&self) -> usize {
        if self.inspected {
            self.states.len()
        } else {
            self.summary.as_ref().map(|s| s.state_count).unwrap_or(0)
        }
    }

    pub fn event_count(&self) -> usize {
        if self.inspected {
            self.events.len()
        } else {
            self.summary.as_ref().map(|s| s.event_count).unwrap_or(0)
        }
    }
}

/// One executed tool call and its outcome.
#[derive(Debug, Clone)]
pub struct ToolRunRecord {
    pub req_id: String,
    pub target: String,
    pub tool_name: String,
    pub duration_ms: Option<u64>,
    pub outcome: Result<ToolInvokeResult, RpcFailure>,
}

/// Cached state slice with its revision and last-flashed paths.
#[derive(Debug, Clone, Default)]
pub struct StateEntry {
    pub uri: String,
    pub revision: u64,
    pub snapshot: serde_json::Value,
    pub flashed_paths: Vec<String>,
    pub resynced: bool,
}

/// One audit row (mirrors `abusd` `AuditEvent` JSON field names).
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct AuditRow {
    #[serde(default)]
    pub timestamp: String,
    #[serde(rename = "eventType", default)]
    pub event_type: String,
    #[serde(rename = "agentId", default)]
    pub agent_id: String,
    #[serde(rename = "trustLevel", default)]
    pub trust_level: String,
    #[serde(rename = "targetUri", default)]
    pub target_uri: String,
    #[serde(rename = "actionId", default, skip_serializing_if = "Option::is_none")]
    pub action_id: Option<String>,
    #[serde(
        rename = "visualMode",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub visual_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(
        rename = "durationMs",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub duration_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MainView {
    #[default]
    Explorer,
    Runner,
    Telemetry,
    Audit,
    Workspace,
}

/// Whole Studio state.
#[derive(Debug, Clone)]
pub struct StudioState {
    pub connection: ConnectionState,
    pub broker_version: Option<String>,
    pub frozen: bool,
    pub apps: BTreeMap<String, AppEntry>,
    pub selected_app: Option<String>,
    pub selected_tool: Option<String>,
    pub main_view: MainView,
    pub events: VecDeque<BusEvent>,
    pub events_dropped: u64,
    pub events_paused: bool,
    pub event_filter: String,
    pub states: BTreeMap<String, StateEntry>,
    pub audit_rows: VecDeque<AuditRow>,
    pub audit_agent_filter: String,
    pub audit_target_filter: String,
    pub audit_newest_first: bool,
    pub displays: Vec<DisplayInfo>,
    pub snapshots: Vec<String>,
    pub runs: Vec<ToolRunRecord>,
    pub pending: HashMap<String, PendingKind>,
    pub undo_available: HashMap<String, String>,
    pub last_error: Option<RpcFailure>,
    pub form_values: HashMap<String, serde_json::Value>,
    pub form_errors: HashMap<String, Vec<String>>,
    pub reason: String,
    pub visual_mode: String,
    pub surface_policy: String,
    pub status_note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PendingKind {
    Invoke { target: String, tool_name: String },
    Undo,
    Generic(String),
}

impl Default for StudioState {
    fn default() -> Self {
        Self {
            connection: ConnectionState::Offline {
                socket: crate::framing::default_ipc_endpoint(),
                error: None,
            },
            broker_version: None,
            frozen: false,
            apps: BTreeMap::new(),
            selected_app: None,
            selected_tool: None,
            main_view: MainView::Explorer,
            events: VecDeque::new(),
            events_dropped: 0,
            events_paused: false,
            event_filter: String::new(),
            states: BTreeMap::new(),
            audit_rows: VecDeque::new(),
            audit_agent_filter: String::new(),
            audit_target_filter: String::new(),
            audit_newest_first: true,
            displays: Vec::new(),
            snapshots: Vec::new(),
            runs: Vec::new(),
            pending: HashMap::new(),
            undo_available: HashMap::new(),
            last_error: None,
            form_values: HashMap::new(),
            form_errors: HashMap::new(),
            reason: String::new(),
            visual_mode: "fast".into(),
            surface_policy: "ensure_visible".into(),
            status_note: String::new(),
        }
    }
}

impl StudioState {
    /// Apply one worker message. Returns true when the visible state changed
    /// (drives Rune `poll`).
    pub fn apply(&mut self, msg: StudioMsg) -> bool {
        match msg {
            StudioMsg::ConnectionChanged(c) => {
                if matches!(c, ConnectionState::Offline { .. }) && !self.pending.is_empty() {
                    // The worker dropped its correlation map with the
                    // session: in-flight UI requests can never resolve.
                    // Fail them now instead of leaking `pending` forever.
                    let n = self.pending.len();
                    self.pending.clear();
                    self.last_error = Some(RpcFailure::new(
                        -32000,
                        "Connection lost — retry when live.",
                    ));
                    self.status_note =
                        format!("Connection lost — {n} request(s) dropped; retry when live.");
                }
                if matches!(c, ConnectionState::Live { .. }) {
                    self.status_note.clear();
                }
                self.connection = c;
                true
            }
            StudioMsg::AppsListed { req_id, apps } => {
                self.pending.remove(&req_id);
                let mut map = BTreeMap::new();
                for s in apps {
                    let uri = s.instance_uri.clone();
                    let mut entry = self.apps.remove(&uri).unwrap_or_else(|| AppEntry {
                        instance_uri: uri.clone(),
                        ..Default::default()
                    });
                    entry.summary = Some(s.clone());
                    entry.app_id = s.app_id.clone().unwrap_or_default();
                    entry.pid = s.pid;
                    entry.window_title = s.window_title.clone();
                    entry.focused = s.focused;
                    map.insert(uri, entry);
                }
                self.apps = map;
                if self
                    .selected_app
                    .as_ref()
                    .is_some_and(|s| !self.apps.contains_key(s))
                {
                    self.selected_app = None;
                    self.selected_tool = None;
                }
                true
            }
            StudioMsg::AppInspected {
                req_id,
                instance_uri,
                tools,
                states,
                events,
            } => {
                self.pending.remove(&req_id);
                let entry = self
                    .apps
                    .entry(instance_uri.clone())
                    .or_insert_with(|| AppEntry {
                        instance_uri: instance_uri.clone(),
                        ..Default::default()
                    });
                entry.tools = tools;
                entry.states = states;
                entry.events = events;
                entry.inspected = true;
                true
            }
            StudioMsg::ToolResult { req_id, result } => {
                let pending = self.pending.remove(&req_id);
                let (target, tool_name) = match pending {
                    Some(PendingKind::Invoke { target, tool_name }) => (target, tool_name),
                    _ => (String::new(), String::new()),
                };
                let duration_ms = result.as_ref().ok().and_then(|r| r.duration_ms);
                if let Ok(r) = &result {
                    if let (Some(action), true) =
                        (r.action_id.clone(), r.undo_available.unwrap_or(false))
                    {
                        self.undo_available.insert(target.clone(), action);
                    }
                    if r.status == a2g_protocol::ToolInvokeStatus::Accepted {
                        self.status_note =
                            "Async job accepted — progress arrives over events.".into();
                    }
                }
                if let Err(f) = &result {
                    if f.code == -32007 {
                        self.frozen = true;
                    }
                    self.last_error = Some(f.clone());
                }
                self.runs.push(ToolRunRecord {
                    req_id,
                    target,
                    tool_name,
                    duration_ms,
                    outcome: result,
                });
                true
            }
            StudioMsg::UndoResult { req_id, result } => {
                self.pending.remove(&req_id);
                match result {
                    Ok(r) => {
                        self.status_note = format!("Undone {}", r.action_id);
                        self.undo_available.retain(|_, v| *v != r.action_id);
                    }
                    Err(f) => self.last_error = Some(f),
                }
                true
            }
            StudioMsg::EventBatch { events, .. } => {
                self.buffer_events(events.clone());
                self.apply_lifecycle_events(&events);
                true
            }
            StudioMsg::StateSnapshot {
                req_id,
                uri,
                revision,
                snapshot,
            } => {
                self.pending.remove(&req_id);
                self.states.insert(
                    uri.clone(),
                    StateEntry {
                        uri,
                        revision,
                        snapshot,
                        flashed_paths: Vec::new(),
                        resynced: false,
                    },
                );
                true
            }
            StudioMsg::StateDelta {
                uri,
                revision,
                patch,
                ..
            } => {
                if let Some(entry) = self.states.get_mut(&uri) {
                    let mut touched = Vec::new();
                    for op in &patch {
                        let path = op.path.clone();
                        touched.push(path.clone());
                        apply_json_pointer(&mut entry.snapshot, op);
                    }
                    entry.revision = revision;
                    entry.flashed_paths = touched;
                    entry.resynced = false;
                } else {
                    // Unknown slice: mark for resync by the worker (snapshot).
                    self.status_note =
                        format!("Delta for unknown state {uri}; requesting snapshot.");
                }
                true
            }
            StudioMsg::StateError { req_id, failure } => {
                self.pending.remove(&req_id);
                self.last_error = Some(failure);
                true
            }
            StudioMsg::DisplaysListed { req_id, displays } => {
                self.pending.remove(&req_id);
                self.displays = displays;
                true
            }
            StudioMsg::SnapshotsListed {
                req_id,
                snapshots: ids,
            } => {
                self.pending.remove(&req_id);
                self.snapshots = ids;
                true
            }
            StudioMsg::TileResult { req_id, result } => {
                self.pending.remove(&req_id);
                match result {
                    Ok(v) => {
                        if let Some(id) = v.get("snapshotId").and_then(|v| v.as_str()) {
                            if !self.snapshots.contains(&id.to_string()) {
                                self.snapshots.push(id.to_string());
                            }
                        }
                        self.status_note = format!(
                            "Tiled {}",
                            v.get("tiled").map(|v| v.to_string()).unwrap_or_default()
                        );
                    }
                    Err(f) => {
                        if f.code == -32007 {
                            self.frozen = true;
                        }
                        self.last_error = Some(f);
                    }
                }
                true
            }
            StudioMsg::WindowResult { req_id, result } => {
                self.pending.remove(&req_id);
                match result {
                    Ok(v) => {
                        self.status_note = format!(
                            "Window moved: {}",
                            v.get("bounds").map(|b| b.to_string()).unwrap_or_default()
                        );
                    }
                    Err(f) => {
                        if f.code == -32007 {
                            self.frozen = true;
                        }
                        self.last_error = Some(f);
                    }
                }
                true
            }
            StudioMsg::Frozen { req_id, frozen } => {
                self.pending.remove(&req_id);
                self.frozen = frozen;
                true
            }
            StudioMsg::RequestFailed { req_id, failure } => {
                self.pending.remove(&req_id);
                if failure.code == -32007 {
                    self.frozen = true;
                }
                self.last_error = Some(failure);
                true
            }
            StudioMsg::AuditRows(rows) => {
                self.audit_rows.clear();
                for r in rows.into_iter().take(AUDIT_LIST_CAP) {
                    self.audit_rows.push_back(r);
                }
                true
            }
        }
    }

    fn buffer_events(&mut self, events: Vec<BusEvent>) {
        for e in events {
            if self.events.len() >= EVENT_RING_CAP {
                self.events.pop_front();
                self.events_dropped += 1;
            }
            self.events.push_back(e);
        }
        while self.audit_rows.len() > AUDIT_LIST_CAP {
            self.audit_rows.pop_front();
        }
    }

    /// Focused instance URI, if any.
    pub fn focused_instance(&self) -> Option<&str> {
        self.apps
            .iter()
            .find(|(_, e)| e.focused)
            .map(|(uri, _)| uri.as_str())
    }

    /// Event-driven registry updates (no polling round trip).
    ///
    /// - `*/events/session.disconnected` → drop the app immediately (the
    ///   broker already purged it; payload carries `{instance}`).
    /// - `*/events/window.focus_changed` → move the `@focused` marker for
    ///   that app id (payload `{focused: bool}`, default true).
    ///
    /// Unknown instances are ignored; arrivals (registers) come via the
    /// periodic `apps.list` refresh since the broker emits no register event.
    fn apply_lifecycle_events(&mut self, events: &[BusEvent]) {
        for e in events {
            if let Some(rest) = e.topic.strip_suffix("/events/session.disconnected") {
                let gone: Vec<String> = self
                    .apps
                    .keys()
                    .filter(|uri| *uri == rest)
                    .cloned()
                    .collect();
                for uri in gone {
                    self.apps.remove(&uri);
                    if self.selected_app.as_deref() == Some(uri.as_str()) {
                        self.selected_app = None;
                        self.selected_tool = None;
                    }
                    self.undo_available.remove(&uri);
                }
                if !self.apps.contains_key(rest) {
                    // Fall back to the payload instance when the topic prefix
                    // doesn't match a known canonical URI.
                    if let Some(inst) = e.payload.get("instance").and_then(|v| v.as_str()) {
                        self.apps.remove(inst);
                        if self.selected_app.as_deref() == Some(inst) {
                            self.selected_app = None;
                            self.selected_tool = None;
                        }
                        self.undo_available.remove(inst);
                    }
                }
            } else if let Some(rest) = e.topic.strip_suffix("/events/window.focus_changed") {
                let focused = e
                    .payload
                    .get("focused")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                if focused {
                    // Canonical prefix is `a2g://{app}/{instance}`.
                    if let Some(addr) = rest.strip_prefix("a2g://") {
                        let app_id = addr.split('/').next().unwrap_or("");
                        for entry in self.apps.values_mut() {
                            if entry.app_id == app_id {
                                entry.focused = entry.instance_uri == rest;
                            }
                        }
                    }
                }
            }
        }
    }

    /// Events after the glob filter (empty filter = all).
    pub fn filtered_events(&self) -> Vec<&BusEvent> {
        self.events
            .iter()
            .filter(|e| {
                if self.event_filter.trim().is_empty() {
                    return true;
                }
                self.event_filter
                    .split(',')
                    .map(str::trim)
                    .filter(|p| !p.is_empty())
                    .any(|p| glob_match(p, &e.topic))
            })
            .collect()
    }

    /// Audit rows after agent/target filters.
    pub fn filtered_audit(&self) -> Vec<&AuditRow> {
        let mut rows: Vec<&AuditRow> = self
            .audit_rows
            .iter()
            .filter(|r| {
                (self.audit_agent_filter.is_empty()
                    || r.agent_id.contains(&self.audit_agent_filter))
                    && (self.audit_target_filter.is_empty()
                        || r.target_uri.contains(&self.audit_target_filter))
            })
            .collect();
        if self.audit_newest_first {
            rows.reverse();
        }
        rows
    }
}

/// Minimal glob matcher (`*` = any run, `?` = one char). Same spirit as the
/// broker subscribe patterns for the filter bar.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let (px, tx) = (pattern.as_bytes(), text.as_bytes());
    let (mut star, mut mark) = (None::<usize>, 0usize);
    let (mut i, mut j) = (0usize, 0usize);
    while j < tx.len() {
        if i < px.len() && (px[i] == b'?' || px[i] == tx[j]) {
            i += 1;
            j += 1;
        } else if i < px.len() && px[i] == b'*' {
            star = Some(i);
            mark = j;
            i += 1;
        } else if let Some(s) = star {
            i = s + 1;
            mark += 1;
            j = mark;
        } else {
            return false;
        }
    }
    while i < px.len() && px[i] == b'*' {
        i += 1;
    }
    i == px.len()
}

/// Apply one RFC 6902 operation to a JSON snapshot (add/replace/remove only;
/// test/move/copy degrade to replace/add honestly).
fn apply_json_pointer(snapshot: &mut serde_json::Value, op: &a2g_protocol::Rfc6902PatchOperation) {
    use serde_json::Value;
    let tokens: Vec<String> = op
        .path
        .split('/')
        .skip(1)
        .map(|t| t.replace("~1", "/").replace("~0", "~"))
        .collect();
    let mut cur = snapshot;
    for t in &tokens[..tokens.len().saturating_sub(1)] {
        let idx = t.parse::<usize>().ok();
        match cur {
            Value::Object(m) => {
                cur = m.entry(t.clone()).or_insert(Value::Null);
            }
            Value::Array(a) => {
                if let Some(k) = idx {
                    while a.len() <= k {
                        a.push(Value::Null);
                    }
                    cur = &mut a[k];
                } else {
                    return;
                }
            }
            _ => return,
        }
    }
    let last = tokens.last();
    let kind = op.op.as_str();
    match (kind, last) {
        ("remove", Some(k)) => match cur {
            Value::Object(m) => {
                m.remove(k);
            }
            Value::Array(a) => {
                if let Ok(n) = k.parse::<usize>() {
                    if n < a.len() {
                        a.remove(n);
                    }
                }
            }
            _ => {}
        },
        (_, Some(k)) => match cur {
            Value::Object(m) => {
                m.insert(k.clone(), op.value.clone().unwrap_or(Value::Null));
            }
            Value::Array(a) => {
                if let Ok(n) = k.parse::<usize>() {
                    if n < a.len() {
                        a[n] = op.value.clone().unwrap_or(Value::Null);
                    } else if kind == "add" {
                        while a.len() < n {
                            a.push(Value::Null);
                        }
                        a.push(op.value.clone().unwrap_or(Value::Null));
                    }
                } else if k == "-" {
                    a.push(op.value.clone().unwrap_or(Value::Null));
                }
            }
            slot => {
                *slot = op.value.clone().unwrap_or(Value::Null);
            }
        },
        (_, None) => {
            *cur = op.value.clone().unwrap_or(Value::Null);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn glob_basics() {
        assert!(glob_match("*", "a2g://a/b/state/x"));
        assert!(glob_match("a2g://*/*/state/*", "a2g://a/b/state/x"));
        assert!(!glob_match("a2g://a/*/tool/*", "a2g://a/b/state/x"));
        assert!(glob_match("a2g.session.?", "a2g.session.p"));
        assert!(!glob_match("abc", "ab"));
    }

    #[test]
    fn apps_list_replaces_and_prunes() {
        let mut s = StudioState::default();
        s.apply(StudioMsg::AppsListed {
            req_id: "r".into(),
            apps: vec![summ("a2g://a/1"), summ("a2g://b/2")],
        });
        assert_eq!(s.apps.len(), 2);
        s.selected_app = Some("a2g://b/2".into());
        s.apply(StudioMsg::AppsListed {
            req_id: "r".into(),
            apps: vec![summ("a2g://a/1")],
        });
        assert_eq!(s.apps.len(), 1);
        assert!(s.selected_app.is_none());
    }

    #[test]
    fn event_ring_drops_and_counts() {
        let mut s = StudioState::default();
        let batch: Vec<BusEvent> = (0..EVENT_RING_CAP + 10)
            .map(|i| BusEvent {
                topic: format!("t.{i}"),
                timestamp: i as i64,
                payload: serde_json::json!({}),
            })
            .collect();
        s.apply(StudioMsg::EventBatch {
            subscription_id: "s".into(),
            events: batch,
        });
        assert_eq!(s.events.len(), EVENT_RING_CAP);
        assert_eq!(s.events_dropped, 10);
    }

    #[test]
    fn delta_applies_and_flashes() {
        use a2g_protocol::Rfc6902PatchOperation;
        let mut s = StudioState::default();
        s.apply(StudioMsg::StateSnapshot {
            req_id: "r".into(),
            uri: "u".into(),
            revision: 1,
            snapshot: serde_json::json!({"a": 1}),
        });
        s.apply(StudioMsg::StateDelta {
            uri: "u".into(),
            base_revision: 1,
            revision: 2,
            patch: vec![Rfc6902PatchOperation {
                op: "replace".into(),
                path: "/a".into(),
                value: Some(serde_json::json!(2)),
                from: None,
            }],
        });
        let e = &s.states["u"];
        assert_eq!(e.snapshot["a"], 2);
        assert_eq!(e.flashed_paths, vec!["/a".to_string()]);
        assert_eq!(e.revision, 2);
    }

    #[test]
    fn offline_drops_orphaned_pending() {
        let mut s = StudioState::default();
        s.pending
            .insert("a".into(), PendingKind::Generic("x".into()));
        s.apply(StudioMsg::ConnectionChanged(ConnectionState::Offline {
            socket: "s".into(),
            error: None,
        }));
        assert!(s.pending.is_empty());
        assert!(s.last_error.is_some());
        // A clean offline with nothing in flight stays quiet.
        s.last_error = None;
        s.apply(StudioMsg::ConnectionChanged(ConnectionState::Offline {
            socket: "s".into(),
            error: None,
        }));
        assert!(s.last_error.is_none());
    }

    #[test]
    fn frozen_failure_latches_banner() {
        let mut s = StudioState::default();
        s.apply(StudioMsg::RequestFailed {
            req_id: "r".into(),
            failure: RpcFailure::new(-32007, "EmergencyStop"),
        });
        assert!(s.frozen);
        assert!(s.last_error.unwrap().explain().contains("frozen"));
    }

    #[test]
    fn every_success_arm_clears_its_pending() {
        // Regression: success replies used to leave the UI pending map
        // populated, so Refresh never resolved and the sweep later fired a
        // phantom `-32000 Request timed out`.
        let mut s = StudioState::default();
        for id in ["a", "b", "c", "d", "e", "f", "g", "h"] {
            s.pending
                .insert(id.into(), PendingKind::Generic("test".into()));
        }
        assert_eq!(s.pending.len(), 8);
        s.apply(StudioMsg::AppsListed {
            req_id: "a".into(),
            apps: vec![],
        });
        s.apply(StudioMsg::AppInspected {
            req_id: "b".into(),
            instance_uri: "x".into(),
            tools: vec![],
            states: vec![],
            events: vec![],
        });
        s.apply(StudioMsg::DisplaysListed {
            req_id: "c".into(),
            displays: vec![],
        });
        s.apply(StudioMsg::SnapshotsListed {
            req_id: "d".into(),
            snapshots: vec![],
        });
        s.apply(StudioMsg::Frozen {
            req_id: "e".into(),
            frozen: true,
        });
        s.apply(StudioMsg::StateSnapshot {
            req_id: "f".into(),
            uri: "u".into(),
            revision: 1,
            snapshot: serde_json::json!({}),
        });
        s.apply(StudioMsg::TileResult {
            req_id: "g".into(),
            result: Ok(serde_json::json!({})),
        });
        s.apply(StudioMsg::WindowResult {
            req_id: "h".into(),
            result: Ok(serde_json::json!({})),
        });
        assert!(s.pending.is_empty(), "{:?}", s.pending.keys());
    }

    #[test]
    fn disconnect_event_drops_app_without_poll() {
        let mut s = StudioState::default();
        s.apply(StudioMsg::AppsListed {
            req_id: "r".into(),
            apps: vec![summ("a2g://a/1"), summ("a2g://b/2")],
        });
        s.selected_app = Some("a2g://b/2".into());
        s.apply(StudioMsg::EventBatch {
            subscription_id: "s".into(),
            events: vec![BusEvent {
                topic: "a2g://b/2/events/session.disconnected".into(),
                timestamp: 1,
                payload: serde_json::json!({"instance": "a2g://b/2"}),
            }],
        });
        assert_eq!(s.apps.len(), 1);
        assert!(!s.apps.contains_key("a2g://b/2"));
        assert!(s.selected_app.is_none());
        // The batch itself is still buffered for the tail.
        assert_eq!(s.events.len(), 1);
    }

    #[test]
    fn focus_event_moves_marker_within_app() {
        let mut focused = summ("a2g://a/1");
        focused.app_id = Some("a".into());
        let mut other = summ("a2g://a/2");
        other.app_id = Some("a".into());
        let mut s = StudioState::default();
        s.apply(StudioMsg::AppsListed {
            req_id: "r".into(),
            apps: vec![focused, other],
        });
        // Mark win-2 focused via event (win-1 was focused in the list).
        s.apps.get_mut("a2g://a/1").unwrap().focused = true;
        s.apply(StudioMsg::EventBatch {
            subscription_id: "s".into(),
            events: vec![BusEvent {
                topic: "a2g://a/2/events/window.focus_changed".into(),
                timestamp: 2,
                payload: serde_json::json!({"focused": true}),
            }],
        });
        assert!(!s.apps["a2g://a/1"].focused);
        assert!(s.apps["a2g://a/2"].focused);
        assert_eq!(s.focused_instance(), Some("a2g://a/2"));
    }

    fn summ(uri: &str) -> AppSummary {
        AppSummary {
            instance_uri: uri.into(),
            app_id: Some("a.b".into()),
            trust_tier: "attested_local".into(),
            pid: 1,
            window_title: "t".into(),
            focused: false,
            tool_count: 0,
            state_count: 0,
            event_count: 0,
            window_bounds: None,
        }
    }
}
