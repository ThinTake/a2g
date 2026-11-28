//! Headless scene registry: named fixture states, zero sockets, zero daemon.
//!
//! `studio --list-scenes` enumerates these; goldens snapshot them.

use a2g_protocol::{AppSummary, BusEvent, DisplayInfo, GuiToolSchema, LogicalRect};

use crate::messages::{ConnectionState, StudioMsg};
use crate::state::{AuditRow, StudioState};

/// One named scene.
pub struct Scene {
    pub name: &'static str,
    pub description: &'static str,
    pub build: fn() -> StudioState,
}

/// Every scene Studio can render headlessly.
pub fn registry() -> Vec<Scene> {
    vec![
        Scene {
            name: "offline",
            description: "Daemon down: offline card + socket + retry",
            build: offline,
        },
        Scene {
            name: "hydrated-fixture",
            description: "Two apps hydrated from canned messages",
            build: populated,
        },
        Scene {
            name: "explorer-populated",
            description: "Sidebar with 3 apps, one focused, mixed tiers",
            build: populated,
        },
        Scene {
            name: "explorer-empty",
            description: "Zero-state: no apps connected",
            build: offline,
        },
        Scene {
            name: "inspector-tool",
            description: "Destructive tool selected (confirm chip + undo dot)",
            build: inspector_tool,
        },
        Scene {
            name: "runner-complex",
            description: "Kitchen-sink schema form",
            build: runner_complex,
        },
        Scene {
            name: "runner-result",
            description: "Tool result + state delta + enabled Undo",
            build: runner_result,
        },
        Scene {
            name: "runner-error",
            description: "Policy denial (-32006) copy",
            build: runner_error,
        },
        Scene {
            name: "telemetry-stream",
            description: "Canned 100-event burst",
            build: telemetry,
        },
        Scene {
            name: "state-delta",
            description: "State slice with flashed paths",
            build: state_delta,
        },
        Scene {
            name: "audit-filter",
            description: "Audit rows with agent filter",
            build: audit_scene,
        },
        Scene {
            name: "estop-frozen",
            description: "Frozen banner + disabled controls",
            build: frozen,
        },
        Scene {
            name: "workspace-palette",
            description: "Monitor picker + snap grid + tile presets",
            build: workspace,
        },
        Scene {
            name: "tile-partial",
            description: "Tile result with per-row failures",
            build: tile_partial,
        },
    ]
}

pub fn scene_names() -> Vec<&'static str> {
    registry().iter().map(|s| s.name).collect()
}

fn offline() -> StudioState {
    StudioState::default()
}

fn summary(uri: &str, app_id: &str, pid: u32, title: &str, focused: bool) -> AppSummary {
    AppSummary {
        instance_uri: uri.into(),
        app_id: Some(app_id.into()),
        trust_tier: "attested_local".into(),
        pid,
        window_title: title.into(),
        focused,
        tool_count: 2,
        state_count: 1,
        event_count: 1,
        window_bounds: None,
    }
}

fn destructive_tool() -> GuiToolSchema {
    GuiToolSchema {
        name: "doc.delete".into(),
        description: "Delete the document".into(),
        tier: a2g_protocol::CapabilityTier::Destructive,
        default_visual_mode: a2g_protocol::VisualMode::Confirm,
        default_cursor_hint: None,
        execution_mode: None,
        undoable: true,
        target_element_hint: None,
        input_schema: serde_json::json!({
            "type": "object",
            "required": ["docId"],
            "properties": {"docId": {"type": "string", "title": "Document ID"}}
        }),
        output_schema: None,
    }
}

fn populated() -> StudioState {
    let mut s = StudioState::default();
    s.apply(StudioMsg::ConnectionChanged(ConnectionState::Live {
        socket: "test".into(),
        broker_version: "0.3.0".into(),
    }));
    s.apply(StudioMsg::AppsListed {
        req_id: "scene".into(),
        apps: vec![
            summary("a2g://alpha.app/win-1", "alpha.app", 111, "Alpha", true),
            summary("a2g://beta.app/win-2", "beta.app", 222, "Beta", false),
            summary("a2g://gamma.app/win-3", "gamma.app", 333, "Gamma", false),
        ],
    });
    s.apply(StudioMsg::AppInspected {
        req_id: "scene".into(),
        instance_uri: "a2g://alpha.app/win-1".into(),
        tools: vec![
            destructive_tool(),
            GuiToolSchema {
                name: "doc.read".into(),
                description: "Read".into(),
                tier: a2g_protocol::CapabilityTier::Read,
                default_visual_mode: a2g_protocol::VisualMode::Fast,
                default_cursor_hint: None,
                execution_mode: None,
                undoable: false,
                target_element_hint: None,
                input_schema: serde_json::json!({"type": "object", "properties": {}}),
                output_schema: None,
            },
        ],
        states: vec![a2g_protocol::StateMountSchema {
            name: "doc".into(),
            uri: "a2g://alpha.app/win-1/state/doc".into(),
            description: "doc".into(),
            schema: serde_json::json!({}),
            revision: 7,
            initial_snapshot: serde_json::json!({}),
        }],
        events: vec![a2g_protocol::EventTopicSchema {
            topic: "a2g://alpha.app/win-1/changed".into(),
            description: "changed".into(),
            payload_schema: serde_json::json!({}),
            default_debounce_ms: Some(100),
        }],
    });
    s.selected_app = Some("a2g://alpha.app/win-1".into());
    s
}

fn inspector_tool() -> StudioState {
    let mut s = populated();
    s.selected_tool = Some("doc.delete".into());
    s.main_view = crate::state::MainView::Runner;
    s
}

fn runner_complex() -> StudioState {
    let mut s = inspector_tool();
    s.form_values
        .insert("/docId".into(), serde_json::json!("abc-123"));
    s
}

fn runner_result() -> StudioState {
    use crate::messages::RpcFailure;
    let _ = RpcFailure::new(0, "");
    let mut s = inspector_tool();
    s.apply(StudioMsg::ToolResult {
        req_id: "r-1".into(),
        result: Ok(a2g_protocol::ToolInvokeResult {
            status: a2g_protocol::ToolInvokeStatus::Completed,
            resolved_instance: Some("a2g://alpha.app/win-1".into()),
            action_id: Some("act-1".into()),
            job_id: None,
            completion_topic: None,
            undo_available: Some(true),
            duration_ms: Some(42),
            data: Some(serde_json::json!({"ok": true})),
            state_delta: Some(vec![a2g_protocol::Rfc6902PatchOperation {
                op: "replace".into(),
                path: "/title".into(),
                value: Some(serde_json::json!("New")),
                from: None,
            }]),
        }),
    });
    s.undo_available
        .insert("a2g://alpha.app/win-1".into(), "act-1".into());
    s
}

fn runner_error() -> StudioState {
    use crate::messages::RpcFailure;
    let mut s = inspector_tool();
    s.apply(StudioMsg::RequestFailed {
        req_id: "r-2".into(),
        failure: RpcFailure::new(-32006, "PermissionDenied"),
    });
    s
}

fn telemetry() -> StudioState {
    let mut s = populated();
    s.main_view = crate::state::MainView::Telemetry;
    let events: Vec<BusEvent> = (0..100)
        .map(|i| BusEvent {
            topic: "a2g://alpha.app/win-1/state/doc".to_string(),
            timestamp: i,
            payload: serde_json::json!({"i": i}),
        })
        .collect();
    s.apply(StudioMsg::EventBatch {
        subscription_id: "sub-1".into(),
        events,
    });
    s
}

fn state_delta() -> StudioState {
    let mut s = populated();
    s.main_view = crate::state::MainView::Telemetry;
    s.apply(StudioMsg::StateSnapshot {
        req_id: "r".into(),
        uri: "a2g://alpha.app/win-1/state/doc".into(),
        revision: 7,
        snapshot: serde_json::json!({"title": "Old", "n": 1}),
    });
    s.apply(StudioMsg::StateDelta {
        uri: "a2g://alpha.app/win-1/state/doc".into(),
        base_revision: 7,
        revision: 8,
        patch: vec![a2g_protocol::Rfc6902PatchOperation {
            op: "replace".into(),
            path: "/title".into(),
            value: Some(serde_json::json!("New")),
            from: None,
        }],
    });
    s
}

fn audit_scene() -> StudioState {
    let mut s = populated();
    s.main_view = crate::state::MainView::Audit;
    s.audit_rows.push_back(AuditRow {
        timestamp: "2026-11-23T12:00:00.000Z".into(),
        event_type: "tool.invoke".into(),
        agent_id: "alice".into(),
        trust_level: "ipc".into(),
        target_uri: "a2g://alpha.app/win-1".into(),
        ..Default::default()
    });
    s.audit_rows.push_back(AuditRow {
        timestamp: "2026-11-23T12:01:00.000Z".into(),
        event_type: "resume".into(),
        agent_id: "bob".into(),
        trust_level: "ipc".into(),
        target_uri: String::new(),
        ..Default::default()
    });
    s.audit_agent_filter = "alice".into();
    s
}

fn frozen() -> StudioState {
    let mut s = populated();
    s.apply(StudioMsg::Frozen {
        req_id: "scene".into(),
        frozen: true,
    });
    s
}

fn workspace() -> StudioState {
    let mut s = populated();
    s.main_view = crate::state::MainView::Workspace;
    s.apply(StudioMsg::DisplaysListed {
        req_id: "scene".into(),
        displays: vec![DisplayInfo {
            display_id: "display-primary".into(),
            name: "\\\\.\\DISPLAY1".into(),
            is_primary: true,
            scale_factor: 1.0,
            bounds: LogicalRect {
                x: 0.0,
                y: 0.0,
                width: 1600.0,
                height: 1000.0,
            },
            work_area: LogicalRect {
                x: 0.0,
                y: 0.0,
                width: 1600.0,
                height: 952.0,
            },
        }],
    });
    s.apply(StudioMsg::SnapshotsListed {
        req_id: "scene".into(),
        snapshots: vec!["pre-agent-session".into()],
    });
    s
}

fn tile_partial() -> StudioState {
    let mut s = workspace();
    s.apply(StudioMsg::TileResult {
        req_id: "t".into(),
        result: Ok(serde_json::json!({
            "tiled": 1,
            "snapshotId": "s-1",
            "slots": [{"targetInstance": "a2g://alpha.app/win-1"}],
            "failed": [{"targetInstance": "a2g://ghost/win-9", "code": -32005, "message": "gone"}],
        })),
    });
    s
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::headless::{assert_tree_sane, render_tree};

    #[test]
    fn every_scene_renders_sane_tree() {
        for scene in registry() {
            let state = (scene.build)();
            let tree = render_tree(&state);
            let problems = assert_tree_sane(&tree);
            assert!(problems.is_empty(), "{}: {problems:?}", scene.name);
        }
    }

    #[test]
    fn registry_has_no_duplicates_or_empties() {
        let names = scene_names();
        assert!(names.len() >= 10);
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), names.len());
    }
}
