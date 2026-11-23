//! Studio shell: Rune `AppSpec` wiring, split-view composition, scenes.
//!
//! The worker thread (studio-core IPC) pushes `StudioMsg`; `poll` drains it.
//! Views live in `views/` and render `UiState` through real Rune elements.

use std::collections::HashMap;
use std::sync::OnceLock;

use rune::{col, icon, row, text, AppSpec, Cx, El, ScrollSpec, TextEdit, Tx, Waker};
use rune_kit::{
    Button, ButtonVariant, Kit, PaneState, ScrollBar, ScrollBarStyle, SplitView, Toolbar,
};
use tokio::sync::mpsc;

use studio_core::framing::default_ipc_endpoint;
use studio_core::ipc::{next_req_id, spawn_worker};
use studio_core::messages::{ConnectionState, StudioCmd, StudioMsg};
use studio_core::state::{MainView, PendingKind, StudioState};

use crate::icons;
use crate::views::{explorer, runner, telemetry, workspace};

static SOCKET_OVERRIDE: OnceLock<String> = OnceLock::new();

/// Full UI state: broker projection + pane/window-local UI state.
pub struct UiState {
    pub core: StudioState,
    pub sidebar: PaneState,
    pub inspector: PaneState,
    pub filter_edit: TextEdit,
    pub reason_edit: TextEdit,
    pub audit_edit: TextEdit,
    pub snap_edit: TextEdit,
    pub field_edits: HashMap<String, TextEdit>,
    pub minimize_others: bool,
    pub endpoint: String,
    pub msg_rx: Option<mpsc::Receiver<StudioMsg>>,
    pub cmd_tx: Option<mpsc::Sender<StudioCmd>>,
    last_auto_inspect: HashMap<String, std::time::Instant>,
    /// When each UI pending request was issued (belt-and-braces timeout;
    /// the worker sweep covers its own map, this covers orphaned UI rows).
    pending_since: HashMap<String, std::time::Instant>,
}

impl Default for UiState {
    fn default() -> Self {
        Self {
            core: StudioState::default(),
            sidebar: PaneState::new(276.0).range(136.0, 640.0),
            inspector: PaneState::new(320.0).range(200.0, 640.0),
            filter_edit: TextEdit::new(""),
            reason_edit: TextEdit::new(""),
            audit_edit: TextEdit::new(""),
            snap_edit: TextEdit::new("studio-snap"),
            field_edits: HashMap::new(),
            minimize_others: false,
            endpoint: default_ipc_endpoint(),
            msg_rx: None,
            cmd_tx: None,
            last_auto_inspect: HashMap::new(),
            pending_since: HashMap::new(),
        }
    }
}

impl UiState {
    /// Queue a command to the worker, tracking it as pending first.
    pub fn issue(&mut self, cmd: StudioCmd) {
        // Fire-and-forget by design: the worker answers locally and never
        // routes a reply, so tracking it would leak one pending forever.
        if matches!(cmd, StudioCmd::RefreshAudit { .. }) {
            if let Some(tx) = &self.cmd_tx {
                if tx.try_send(cmd).is_err() {
                    self.core.status_note = "Worker queue full — retry.".into();
                }
            }
            return;
        }
        let kind = match &cmd {
            StudioCmd::InvokeTool { target, .. } => {
                let tool = self.core.selected_tool.clone().unwrap_or_default();
                PendingKind::Invoke {
                    target: target.clone(),
                    tool_name: tool,
                }
            }
            StudioCmd::UndoAction { .. } => PendingKind::Undo,
            other => PendingKind::Generic(other.method().to_string()),
        };
        self.core.pending.insert(cmd.req_id().to_string(), kind);
        self.pending_since
            .insert(cmd.req_id().to_string(), std::time::Instant::now());
        if let Some(tx) = &self.cmd_tx {
            if tx.try_send(cmd).is_err() {
                self.core.status_note = "Worker queue full — retry.".into();
            }
        } else {
            self.core.status_note = "Not connected — start the daemon first.".into();
        }
    }

    pub fn select_tool(&mut self, tool_name: String) {
        self.core.selected_tool = Some(tool_name);
        self.core.main_view = MainView::Runner;
        self.core.form_values.clear();
        self.core.form_errors.clear();
        self.core.last_error = None;
        self.field_edits.clear();
        // Prefill schema defaults.
        if let Some(schema) = self.selected_tool_schema() {
            for f in studio_core::schema_form::build_form(&schema) {
                for leaf in leaf_defaults(&f) {
                    self.core.form_values.insert(leaf.0, leaf.1);
                }
            }
        }
    }

    pub fn selected_tool_schema(&self) -> Option<serde_json::Value> {
        let app = self.core.selected_app.as_ref()?;
        let entry = self.core.apps.get(app)?;
        let name = self.core.selected_tool.as_ref()?;
        entry
            .tools
            .iter()
            .find(|t| &t.name == name)
            .map(|t| t.input_schema.clone())
    }
}

fn leaf_defaults(f: &studio_core::schema_form::FormField) -> Vec<(String, serde_json::Value)> {
    match &f.kind {
        studio_core::schema_form::FieldKind::Object { children } => {
            children.iter().flat_map(leaf_defaults).collect()
        }
        _ => f
            .default
            .clone()
            .map(|d| vec![(f.path.clone(), d)])
            .unwrap_or_default(),
    }
}

fn init() -> UiState {
    UiState::default()
}

/// Background-thread bridge: socket worker + wakeups. Never touches UI state.
fn setup(s: &mut UiState, waker: Waker) {
    let endpoint = SOCKET_OVERRIDE
        .get()
        .cloned()
        .or_else(socket_from_extra_args)
        .unwrap_or_else(default_ipc_endpoint);
    s.endpoint = endpoint.clone();
    s.core.connection = ConnectionState::Connecting {
        socket: endpoint.clone(),
    };
    let handle = spawn_worker(endpoint, waker);
    s.msg_rx = Some(handle.msg_rx);
    s.cmd_tx = Some(handle.cmd_tx);
}

/// Allocate a correlation id for a UI-issued command.
pub fn issue_id() -> String {
    next_req_id()
}

fn socket_from_extra_args() -> Option<String> {
    let args = rune::extra_args();
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == "--socket" {
            if let Some(v) = iter.next() {
                return Some(v.clone());
            }
        } else if let Some(v) = a.strip_prefix("--socket=") {
            return Some(v.to_string());
        }
    }
    None
}

/// Drain worker messages; true when anything visible changed.
fn poll(s: &mut UiState, _clock: f64, _tx: &mut Tx) -> bool {
    let mut changed = false;
    if let Some(rx) = s.msg_rx.as_mut() {
        while let Ok(msg) = rx.try_recv() {
            changed |= s.core.apply(msg);
        }
    }
    // Forget timestamps of resolved requests.
    s.pending_since
        .retain(|id, _| s.core.pending.contains_key(id));
    // Belt-and-braces: fail requests the broker never answered (e.g. sent
    // while the daemon was down, or orphaned by a dropped connection).
    // The worker sweep covers its own map; this covers orphaned UI rows.
    let stale: Vec<String> = s
        .pending_since
        .iter()
        .filter(|(_, t)| t.elapsed() > std::time::Duration::from_secs(30))
        .map(|(id, _)| id.clone())
        .collect();
    for id in stale {
        s.pending_since.remove(&id);
        changed |= s.core.apply(StudioMsg::RequestFailed {
            req_id: id,
            failure: studio_core::messages::RpcFailure::new(
                -32000,
                "No reply from broker within 30s — daemon may be down; retry.",
            ),
        });
    }
    // Auto re-inspect: the broker sends capability patches to the app, not
    // to controllers, so a changed tool/state/event count is our signal.
    // Throttled per instance; the manual Refresh button stays instant.
    if let Some(uri) = s.core.selected_app.clone() {
        let stale = s.core.apps.get(&uri).is_some_and(|e| {
            !e.inspected
                || e.summary.as_ref().is_some_and(|sm| {
                    sm.tool_count != e.tools.len()
                        || sm.state_count != e.states.len()
                        || sm.event_count != e.events.len()
                })
        });
        if stale {
            let now = std::time::Instant::now();
            let due = s
                .last_auto_inspect
                .get(&uri)
                .is_none_or(|t| now.duration_since(*t) > std::time::Duration::from_secs(10));
            if due {
                s.last_auto_inspect.insert(uri.clone(), now);
                let id = issue_id();
                s.issue(StudioCmd::InspectApp {
                    req_id: id,
                    instance_uri: uri,
                });
                changed = true;
            }
        }
    }
    changed
}

fn status_bar(s: &UiState, kit: &Kit) -> El {
    let (conn, socket, version) = match &s.core.connection {
        ConnectionState::Offline { socket, error } => (
            format!(
                "offline{}",
                error
                    .as_ref()
                    .map(|e| format!(" ({e})"))
                    .unwrap_or_default()
            ),
            socket.clone(),
            "—".to_string(),
        ),
        ConnectionState::Connecting { socket } => ("connecting".into(), socket.clone(), "—".into()),
        ConnectionState::Live {
            socket,
            broker_version,
        } => ("live".into(), socket.clone(), broker_version.clone()),
    };
    let pending = s.core.pending.len();
    let frozen = if s.core.frozen { " · FROZEN" } else { "" };
    let live = matches!(s.core.connection, ConnectionState::Live { .. });
    col()
        .key("status")
        .w_full()
        .gap(0.0)
        .child(row().key("status-div").h(1.0).w_full().fill(kit.c.border_muted))
        .child(
            row()
                .key("status-row")
                .gap(6.0)
                .center_y()
                .child(
                    icon(if live { &icons::CHECK } else { &icons::X }, 12.0)
                        .key("status-icon")
                        .color(if live { kit.c.text_base } else { kit.c.text_faint }),
                )
                .child(
                    text(format!(
                        "{conn} · {socket} · broker {version} · pending {pending} · dropped {} · apps {}{frozen} · {}",
                        s.core.events_dropped,
                        s.core.apps.len(),
                        s.core.status_note,
                    ))
                    .key("status-text")
                    .font(kit.ty.small)
                    .color(kit.c.text_muted),
                ),
        )
        .px(12.0)
        .py(6.0)
}

fn toolbar(s: &UiState, kit: &Kit) -> Toolbar {
    let conn = match &s.core.connection {
        ConnectionState::Live { .. } => "● live",
        ConnectionState::Connecting { .. } => "● connecting",
        ConnectionState::Offline { .. } => "○ offline",
    };
    let mut bar = Toolbar::new().title("AgentBus Studio").leading(
        text(conn)
            .key("conn")
            .font(kit.ty.small)
            .color(kit.c.text_muted),
    );
    bar = if s.core.frozen {
        bar.trailing(
            Button::new("Resume")
                .icon(&icons::PLAY)
                .variant(ButtonVariant::Contrast)
                .on_press(|s: &mut UiState| {
                    let id = issue_id();
                    s.issue(StudioCmd::Resume { req_id: id });
                })
                .build(kit)
                .key("action-resume"),
        )
    } else {
        bar.trailing(
            Button::new("Emergency Stop")
                .icon(&icons::ZAP)
                .variant(ButtonVariant::Danger)
                .on_press(|s: &mut UiState| {
                    let id = issue_id();
                    s.issue(StudioCmd::EmergencyStop { req_id: id });
                })
                .build(kit)
                .key("action-estop"),
        )
    };
    let _ = s;
    bar
}

fn banner(s: &UiState, kit: &Kit) -> Option<El> {
    if !s.core.frozen {
        return None;
    }
    Some(
        row()
            .key("frozen-banner")
            .w_full()
            .gap(8.0)
            .center_y()
            .px(16.0)
            .py(8.0)
            .fill(kit.c.danger.bg)
            .child(
                icon(&icons::ZAP, 16.0)
                    .key("frozen-icon")
                    .color(kit.c.danger.fg),
            )
            .child(
                text("BROKER FROZEN — invokes, tiles and snaps fail closed (-32007)")
                    .key("frozen-text")
                    .font(kit.ty.ui_medium)
                    .color(kit.c.danger.fg),
            )
            .child(
                Button::new("Resume")
                    .variant(ButtonVariant::Contrast)
                    .on_press(|s: &mut UiState| {
                        let id = issue_id();
                        s.issue(StudioCmd::Resume { req_id: id });
                    })
                    .build(kit)
                    .key("action-resume-banner"),
            ),
    )
}

fn main_pane(s: &UiState, kit: &Kit) -> El {
    let inner = match s.core.main_view {
        MainView::Explorer => explorer::inspector_main(s, kit),
        MainView::Runner => runner::runner_main(s, kit),
        MainView::Telemetry => telemetry::telemetry_main(s, kit),
        MainView::Audit => telemetry::audit_main(s, kit),
        MainView::Workspace => workspace::workspace_main(s, kit),
    };
    padded_scroll(inner, "mainpad", kit)
}

fn inspector_pane(s: &UiState, kit: &Kit) -> El {
    padded_scroll(explorer::inspector_pane(s, kit), "insppad", kit)
}

/// Padded, wrapping pane: an outer vertical viewport with a bar whose
/// content lays out at the viewport width and wraps (button rows use
/// `flex_wrap`, text wraps as usual). Wide preformatted blocks opt into
/// their own horizontal viewport via [`xscroll`] instead of forcing the
/// whole pane into an unwrapped strip.
fn padded_scroll(inner: El, key: &str, kit: &Kit) -> El {
    col()
        .key(key.to_string())
        .w_full()
        .h_full()
        .min_h(0.0)
        .px(16.0)
        .py(12.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .scroll_edge_fade(16.0)
        .child(inner)
        .scroll_bar(kit)
}

/// Horizontal viewport for one wide block (JSON dumps, long payloads):
/// unwrapped natural width with its own overlay bar, shown only while the
/// pointer is over it or it scrolls. Use sparingly — control rows should
/// `flex_wrap` instead.
pub fn xscroll(block: El, key: &str, kit: &Kit) -> El {
    let v = col()
        .key(format!("{key}-x"))
        .w_full()
        .scroll_x()
        .scroll_edge_fade(16.0)
        .child(block);
    ScrollBar::scroll_bar_styled(v, ScrollBarStyle::scroll_view(kit).horizontal())
}

/// Humanize a kebab/snake identifier for display: `left-half` → `Left Half`,
/// `center-80` → `Center 80%`. RPC payloads keep the raw form.
pub fn pretty_label(raw: &str) -> String {
    let mut words: Vec<String> = raw
        .split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            match c.next() {
                Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
                None => String::new(),
            }
        })
        .collect();
    if let Some(last) = words.last() {
        if last.chars().all(|c| c.is_ascii_digit()) {
            let n = words.len() - 1;
            words[n] = format!("{last}%");
        }
    }
    words.join(" ")
}

fn view(s: &UiState, cx: &mut Cx<UiState>) -> El {
    let kit = Kit::neutral(cx.system_dark());
    let sidebar = explorer::app_sidebar(s, &kit);
    let inspector = inspector_pane(s, &kit);
    let split = SplitView::new(main_pane(s, &kit))
        .sidebar(&s.sidebar, |s: &mut UiState| &mut s.sidebar, sidebar)
        .inspector(&s.inspector, |s: &mut UiState| &mut s.inspector, inspector)
        .toolbar(toolbar(s, &kit))
        .titlebar_inset(cx.titlebar_inset())
        .reduced_motion(cx.is_reduced_motion())
        .build(&kit);
    let mut root = col().key("studio").w_full().h_full().fill(kit.c.bg_deep);
    if let Some(b) = banner(s, &kit) {
        root = root.child(b);
    }
    root.child(split.grow(1.0).min_h(0.0))
        .child(status_bar(s, &kit))
}

/// Named headless scenes (mirror `studio-core` registry for the GUI shell).
pub type SceneFn = fn(&mut UiState);
pub const SCENES: &[(&str, SceneFn)] = &[
    ("offline", sc_offline),
    ("hydrated-fixture", sc_populated),
    ("explorer-populated", sc_populated),
    ("explorer-empty", sc_offline),
    ("inspector-tool", sc_inspector_tool),
    ("runner-complex", sc_runner_complex),
    ("runner-result", sc_runner_result),
    ("runner-error", sc_runner_error),
    ("telemetry-stream", sc_telemetry),
    ("state-delta", sc_state_delta),
    ("audit-filter", sc_audit),
    ("estop-frozen", sc_frozen),
    ("workspace-palette", sc_workspace),
    ("tile-partial", sc_tile_partial),
];

fn apply_core_scene(s: &mut UiState, name: &str) {
    if let Some(scene) = studio_core::scenes::registry()
        .into_iter()
        .find(|sc| sc.name == name)
    {
        s.core = (scene.build)();
    }
}

fn sc_offline(s: &mut UiState) {
    apply_core_scene(s, "offline");
}
fn sc_populated(s: &mut UiState) {
    apply_core_scene(s, "explorer-populated");
}
fn sc_inspector_tool(s: &mut UiState) {
    apply_core_scene(s, "inspector-tool");
}
fn sc_runner_complex(s: &mut UiState) {
    apply_core_scene(s, "runner-complex");
}
fn sc_runner_result(s: &mut UiState) {
    apply_core_scene(s, "runner-result");
}
fn sc_runner_error(s: &mut UiState) {
    apply_core_scene(s, "runner-error");
}
fn sc_telemetry(s: &mut UiState) {
    apply_core_scene(s, "telemetry-stream");
}
fn sc_state_delta(s: &mut UiState) {
    apply_core_scene(s, "state-delta");
}
fn sc_audit(s: &mut UiState) {
    apply_core_scene(s, "audit-filter");
}
fn sc_frozen(s: &mut UiState) {
    apply_core_scene(s, "estop-frozen");
}
fn sc_workspace(s: &mut UiState) {
    apply_core_scene(s, "workspace-palette");
}
fn sc_tile_partial(s: &mut UiState) {
    apply_core_scene(s, "tile-partial");
}

/// Launch the GUI. Never call with a display-less session (use --snap/--tree).
pub fn run_gui(socket: Option<String>) -> i32 {
    if let Some(sock) = socket {
        let _ = SOCKET_OVERRIDE.set(sock);
    }
    rune::run(AppSpec::<UiState> {
        scenes: SCENES,
        setup: Some(setup),
        poll: Some(poll),
        ..AppSpec::new("AgentBus Studio", (1280.0, 800.0), init, view)
    });
    0
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    fn harness(name: &str) -> Runtime<UiState> {
        let (_, f) = SCENES.iter().find(|(n, _)| *n == name).unwrap();
        let mut s = init();
        f(&mut s);
        let mut rt = Runtime::new(s, view, (1280.0, 800.0), Env::new(true, 2.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        rt
    }

    #[test]
    fn shell_scenes_match_core_registry() {
        let core = studio_core::scenes::scene_names();
        let shell: Vec<&str> = SCENES.iter().map(|(n, _)| *n).collect();
        assert_eq!(shell, core);
    }

    #[test]
    fn refresh_audit_is_fire_and_forget() {
        let mut s = UiState::default();
        s.issue(StudioCmd::RefreshAudit { req_id: "x".into() });
        assert!(s.core.pending.is_empty());
        assert!(s.pending_since.is_empty());
    }

    #[test]
    fn pretty_label_humanizes_identifiers() {
        assert_eq!(super::pretty_label("left-half"), "Left Half");
        assert_eq!(super::pretty_label("top-left"), "Top Left");
        assert_eq!(super::pretty_label("center-80"), "Center 80%");
        assert_eq!(super::pretty_label("split-horizontal"), "Split Horizontal");
        assert_eq!(super::pretty_label("ensure_visible"), "Ensure Visible");
        assert_eq!(super::pretty_label("step_by_step"), "Step By Step");
    }

    #[test]
    fn every_scene_frames_and_keeps_its_root() {
        for (name, _) in SCENES {
            let rt = harness(name);
            assert!(rt.find("studio").is_some(), "{name}: root missing");
            assert!(rt.find("status").is_some(), "{name}: status bar missing");
            assert!(rt.find("mainpad").is_some(), "{name}: main pad missing");
        }
    }

    #[test]
    fn offline_registers_zero_state() {
        let rt = harness("offline");
        assert!(rt.find("apps-empty").is_some());
        assert!(rt.find("action-refresh").is_some());
    }

    #[test]
    fn populated_lists_apps_and_selects() {
        let rt = harness("explorer-populated");
        assert!(rt.find("a2g://alpha.app/win-1").is_some());
        assert!(rt.find("a2g://beta.app/win-2").is_some());
        assert!(rt.find("conn").is_some());
    }

    #[test]
    fn frozen_mounts_banner_and_resume() {
        let rt = harness("estop-frozen");
        assert!(rt.find("frozen-banner").is_some());
        assert!(rt.find("action-resume-banner").is_some());
        assert!(rt.find("action-resume").is_some());
    }

    #[test]
    fn runner_complex_mounts_execute() {
        let rt = harness("runner-complex");
        assert!(rt.find("action-execute").is_some());
    }

    #[test]
    fn runner_result_mounts_undo() {
        let rt = harness("runner-result");
        assert!(rt.find("action-undo").is_some());
        // Wide payload renders in its own horizontal viewport.
        assert!(rt.find("run-data-x").is_some());
    }

    #[test]
    fn telemetry_and_workspace_mount_their_grids() {
        let rt = harness("telemetry-stream");
        assert!(rt.find("telemetry").is_some());
        let rt = harness("workspace-palette");
        assert!(rt.find("snap-grid").is_some());
        assert!(rt.find("tile-presets").is_some());
    }
}
