use std::sync::Arc;

use a2g_protocol::*;
use serde_json::{json, Value};

use crate::broker::Broker;

/// The 8 Tier-1 meta-tools (§9.1, v0.3.0). Names are exact per spec.
pub fn meta_tools() -> Vec<Value> {
    vec![
        tool(
            "agentbus_list_apps",
            "List all connected GUI applications and their status.",
            json!({"type": "object", "properties": {}}),
        ),
        tool(
            "agentbus_inspect_app",
            "Return full schemas for a view's tools, states, and events.",
            json!({"type": "object", "required": ["instanceUri"], "properties": {"instanceUri": {"type": "string"}, "appId": {"type": "string"}}}),
        ),
        tool(
            "agentbus_call_tool",
            "Invoke any A2G tool.",
            json!({"type": "object", "required": ["target", "arguments"], "properties": {
            "target": {"type": "string"}, "arguments": {"type": "object"},
            "expectedStateRevisions": {"type": "object"}, "visualMode": {"type": "string"},
            "cursorGesture": {"type": "string"},
            "surfacePolicy": {"type": "string"}, "reason": {"type": "string"}, "agentId": {"type": "string"}}}),
        ),
        tool(
            "agentbus_undo_action",
            "Revert the latest undoable actionId on an app instance.",
            json!({"type": "object", "required": ["targetInstance", "actionId"], "properties": {"targetInstance": {"type": "string"}, "actionId": {"type": "string"}}}),
        ),
        tool(
            "agentbus_read_state",
            "Read the live JSON snapshot and revision of a state URI.",
            json!({"type": "object", "required": ["uri"], "properties": {"uri": {"type": "string"}}}),
        ),
        tool(
            "agentbus_arrange_workspace",
            "Window/tiling control: snap one window (zone), tile many (layout+slots), restore a snapshot, or list snapshots.",
            json!({"type": "object", "properties": {
                "action": {"type": "string"},
                "targetInstance": {"type": "string"}, "zone": {"type": "string"},
                "displayId": {"type": "string"}, "gapPx": {"type": "number"},
                "focus": {"type": "boolean"}, "animate": {"type": "boolean"},
                "layout": {"type": "string"}, "slots": {"type": "array"},
                "instances": {"type": "array"}, "ratios": {"type": "array"},
                "minimizeOthers": {"type": "boolean"}, "saveSnapshotAs": {"type": "string"},
                "snapshotId": {"type": "string"}
            }}),
        ),
        tool(
            "agentbus_cursor_gesture",
            "Perform a standalone synthetic cursor gesture (hover, click, circle, underline, drag) on a mounted tool/state URI or explicit screen-space rectangle.",
            json!({"type": "object", "required": ["gesture"], "properties": {
                "target": {"type": "string"},
                "gesture": {"type": "string", "enum": ["none", "hover", "click", "circle", "underline", "drag"]},
                "targetRect": {"type": "object"},
                "fromRect": {"type": "object"},
                "toRect": {"type": "object"},
                "loops": {"type": "integer"},
                "durationMs": {"type": "integer"},
                "paddingPx": {"type": "number"},
                "inkTrail": {"type": "boolean"},
                "reason": {"type": "string"},
                "cursorHint": {"type": "string"},
                "agentId": {"type": "string"}
            }}),
        ),
        tool(
            "agentbus_recording",
            "Control hybrid screen recording & timeline sidecar sessions (start, stop, status, mark_chapter).",
            json!({"type": "object", "required": ["action"], "properties": {
                "action": {"type": "string", "enum": ["start", "stop", "status", "mark_chapter"]},
                "displayId": {"type": "string"},
                "outputPath": {"type": "string"},
                "cursorRenderMode": {"type": "string", "enum": ["post_composite", "live_overlay"]},
                "autoZoom": {"type": "boolean"},
                "trimDeadAir": {"type": "boolean"},
                "pruneUndoneActions": {"type": "boolean"},
                "fps": {"type": "integer"},
                "recordingId": {"type": "string"},
                "title": {"type": "string"},
                "offsetMs": {"type": "integer"}
            }}),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({"name": name, "description": description, "inputSchema": input_schema})
}

/// Full tool list: 6 meta-tools + Tier-2 projections when opted in.
pub fn list_tools(broker: &Broker, expose_focused: bool) -> Vec<Value> {
    let mut out = meta_tools();
    if expose_focused {
        out.extend(crate::mcp::focused_tools::focused_tools(broker));
    }
    out
}

/// Legacy entry (unit tests): no Tier-2, `mcp-stdio` trust.
pub async fn call_tool(broker: Arc<Broker>, params: Value) -> Result<Value, Value> {
    call_tool_full(broker, params, false, "mcp-stdio").await
}

/// Shared `tools/call` implementation for stdio + HTTP (M4.4).
pub async fn call_tool_full(
    broker: Arc<Broker>,
    params: Value,
    expose_focused: bool,
    trust: &str,
) -> Result<Value, Value> {
    // Freeze applies to MCP callers too (M4.3): fail closed, no queuing.
    if broker.is_frozen() {
        return Err(json!({"code": -32007, "message": "EmergencyStop"}));
    }
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
    // Tier-2 projected call.
    if expose_focused {
        if let Some((slug, tool_name)) = crate::mcp::focused_tools::split_projection(&name) {
            let Some((canonical, _app_id)) =
                crate::mcp::focused_tools::resolve_slug(&broker, &slug)
            else {
                return Err(
                    json!({"code": -32005, "message": "InstanceDisconnected", "data": {"slug": slug}}),
                );
            };
            return call_by_target(&broker, &canonical, &tool_name, &args, trust).await;
        }
    }
    match name.as_str() {
        "agentbus_list_apps" => {
            let apps: Vec<Value> = broker
                .registry
                .iter()
                .map(|e| {
                    let a = e.value();
                    json!({
                        "instanceUri": a.canonical,
                        "trustTier": a.trust_tier,
                        "pid": a.verified_pid,
                        "windowTitle": a.manifest.window_title,
                        "focused": a.manifest.focused,
                        "toolCount": a.tools.len(),
                        "stateCount": a.states_meta.len(),
                        "eventCount": a.events_meta.len(),
                    })
                })
                .collect();
            Ok(json!({"apps": apps}))
        }
        "agentbus_inspect_app" => {
            let uri = args
                .get("instanceUri")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let app_id = args.get("appId").and_then(|v| v.as_str()).unwrap_or("");
            let found = broker
                .registry
                .iter()
                .find(|e| {
                    e.key() == uri
                        || e.value().manifest.app_id == app_id
                        || e.value().manifest.app_id == uri
                })
                .map(|e| {
                    let a = e.value().clone();
                    (e.key().clone(), a)
                });
            match found {
                Some((canonical, app)) => Ok(json!({
                    "instanceUri": canonical,
                    "tools": app.tools.values().collect::<Vec<_>>(),
                    "states": app.states_meta.values().collect::<Vec<_>>(),
                    "events": app.events_meta.values().collect::<Vec<_>>(),
                })),
                None => Err(json!({"code": -32005, "message": "InstanceDisconnected"})),
            }
        }
        "agentbus_read_state" => {
            let uri = args.get("uri").and_then(|v| v.as_str()).unwrap_or("");
            let concrete = broker
                .resolve_state_uri(uri)
                .map_err(|e| json!({"code": e.code, "message": e.message}))?;
            match broker.states.get(&concrete) {
                Some(entry) => Ok(
                    json!({"uri": concrete, "revision": entry.revision, "snapshot": entry.value}),
                ),
                None => {
                    Err(json!({"code": -32001, "message": format!("unknown state {concrete}")}))
                }
            }
        }
        "agentbus_call_tool" => {
            // Live forwarding (§9.1): same FIFO + app round-trip as IPC
            // `a2g.tool.invoke`, via the shared router path.
            let target = args
                .get("target")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let arguments = args.get("arguments").cloned().unwrap_or(json!({}));
            let (canonical, tool_name) = broker
                .resolve_target(&target)
                .map_err(|e| json!({"code": e.code, "message": e.message}))?;
            call_by_target(
                &broker,
                &canonical,
                &tool_name,
                &args_with(args, arguments),
                trust,
            )
            .await
        }
        "agentbus_undo_action" => {
            let instance = args
                .get("targetInstance")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            let action = args
                .get("actionId")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string();
            undo_by_mcp(&broker, &instance, &action, trust).await
        }
        "agentbus_arrange_workspace" => arrange_workspace(&broker, &args, trust).await,
        "agentbus_cursor_gesture" => cursor_gesture_mcp(&broker, &args, trust).await,
        "agentbus_recording" => recording_mcp(&broker, &args, trust).await,
        other => {
            // Unknown name: if it looks like a Tier-2 name but the flag is off,
            // say so explicitly (helps operators spot the missing flag).
            if crate::mcp::focused_tools::split_projection(other).is_some() {
                return Err(
                    json!({"code": -32601, "message": "Tier-2 focused tools are disabled (restart abusd with --expose-focused-tools)"}),
                );
            }
            Err(json!({"code": -32601, "message": format!("unknown tool {other}")}))
        }
    }
}

/// Phase 5 live implementation of `agentbus_arrange_workspace` (§10).
/// One tool, four operations (shared `crate::window::execute_*` core with
/// the `a2g.window.*` / `a2g.workspace.*` RPCs so both surfaces agree):
/// - `{"zone", ...}` → `a2g.window.snap` (single-window snap);
/// - `{"snapshotId"}` → `a2g.workspace.restore`;
/// - `{"action": "list_snapshots"}` → snapshot id list;
/// - otherwise → `a2g.workspace.tile` (`layout` + `slots[]`, or legacy
///   `preset` + `instances[]`).
async fn arrange_workspace(
    broker: &Arc<Broker>,
    args: &Value,
    trust: &str,
) -> Result<Value, Value> {
    if broker.is_frozen() {
        return Err(json!({"code": -32007, "message": "EmergencyStop"}));
    }
    // §12: `a2g.workspace.*` are Northbound admin RPCs — denied for unattested transports.
    if is_unattested_trust(trust) {
        return Err(
            json!({"code": -32006, "message": "PermissionDenied: unattested clients cannot invoke a2g.workspace.*"}),
        );
    }
    let agent_id = args
        .get("agentId")
        .and_then(|v| v.as_str())
        .unwrap_or("mcp")
        .to_string();
    let audit = |event: &str, target: String, status: &str, detail: Option<String>| {
        broker.audit_struct(crate::security::audit::AuditEvent {
            timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            event_type: event.into(),
            agent_id: agent_id.clone(),
            trust_level: trust.into(),
            target_uri: target,
            action_id: None,
            visual_mode: None,
            status: Some(status.into()),
            duration_ms: None,
            state_delta: None,
            detail,
        });
    };
    if args.get("action").and_then(|v| v.as_str()) == Some("list_snapshots") {
        return Ok(json!({"snapshots": broker.snapshots.list()}));
    }
    let has_tile_keys = ["layout", "preset", "slots", "instances", "ratios"]
        .iter()
        .any(|k| args.get(k).is_some());
    if args.get("zone").is_some() {
        let mut compat = args.clone();
        a2g_protocol::normalize_compat_keys(&mut compat);
        let params: WindowSnapParams = serde_json::from_value(compat)
            .map_err(|e| json!({"code": -32602, "message": format!("invalid snap params: {e}")}))?;
        let target = params.target_instance.clone();
        return match crate::window::execute_snap(broker, &params) {
            Ok(v) => {
                audit("window.snap", target, "completed", None);
                Ok(v)
            }
            Err(e) => {
                audit(
                    "window.snap",
                    target,
                    "error",
                    Some(format!("{{\"code\":{}}}", e.code)),
                );
                Err(json!({"code": e.code, "message": e.message, "data": e.data}))
            }
        };
    }
    if !has_tile_keys && (args.get("snapshotId").is_some() || args.get("snapshot").is_some()) {
        let mut compat = args.clone();
        a2g_protocol::normalize_compat_keys(&mut compat);
        let params: WorkspaceRestoreParams = serde_json::from_value(compat).map_err(
            |e| json!({"code": -32602, "message": format!("invalid restore params: {e}")}),
        )?;
        let snap = params.snapshot_id.clone();
        return match crate::window::execute_restore(broker, &params) {
            Ok(v) => {
                audit("workspace.restore", snap, "completed", None);
                Ok(v)
            }
            Err(e) => {
                audit(
                    "workspace.restore",
                    snap,
                    "error",
                    Some(format!("{{\"code\":{}}}", e.code)),
                );
                Err(json!({"code": e.code, "message": e.message, "data": e.data}))
            }
        };
    }
    let mut compat = args.clone();
    a2g_protocol::normalize_compat_keys(&mut compat);
    let params: WorkspaceTileParams = serde_json::from_value(compat)
        .map_err(|e| json!({"code": -32602, "message": format!("invalid tile params: {e}")}))?;
    let layout = params.effective_layout().to_string();
    match crate::window::execute_tile(broker, &params) {
        Ok(v) => {
            audit("workspace.tile", layout, "completed", Some(v.to_string()));
            Ok(v)
        }
        Err(e) => {
            audit(
                "workspace.tile",
                layout,
                "error",
                Some(format!("{{\"code\":{}}}", e.code)),
            );
            Err(json!({"code": e.code, "message": e.message, "data": e.data}))
        }
    }
}

fn args_with(args: Value, arguments: Value) -> Value {
    let mut merged = args.as_object().cloned().unwrap_or_default();
    merged.insert("arguments".into(), arguments);
    Value::Object(merged)
}

/// Live forwarding for one resolved tool (§9.1).
/// Uses the same router path as IPC `a2g.tool.invoke` (policy, optimistic
/// guards, FIFO, app round-trip) so MCP callers see identical errors
/// (`-32001/-32005/-32006/-32009/-32602`) and live results.
async fn call_by_target(
    broker: &Arc<Broker>,
    canonical: &str,
    tool_name: &str,
    args: &Value,
    trust: &str,
) -> Result<Value, Value> {
    let spec_trust = match trust {
        "mcp-http" => "unattested_ws",
        _ => "attested_local",
    };
    let controller_conn = if trust.starts_with("mcp-") {
        trust.to_string()
    } else {
        "mcp-stdio".to_string()
    };
    broker
        .conn_trust
        .insert(controller_conn.clone(), spec_trust.to_string());

    let arguments = args.get("arguments").cloned().unwrap_or(json!({}));
    let get_str = |key: &str| {
        args.get(key)
            .or_else(|| arguments.get(key))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
    };
    let agent_id = get_str("agentId").unwrap_or_else(|| "mcp".to_string());
    let visual_mode = args
        .get("visualMode")
        .or_else(|| arguments.get("visualMode"))
        .and_then(|v| v.as_str())
        .and_then(|s| match s {
            "telegraph" => Some(VisualMode::Telegraph),
            "fast" => Some(VisualMode::Fast),
            "confirm" => Some(VisualMode::Confirm),
            "step_by_step" => Some(VisualMode::StepByStep),
            _ => None,
        });
    let surface_policy = args
        .get("surfacePolicy")
        .or_else(|| arguments.get("surfacePolicy"))
        .and_then(|v| v.as_str())
        .and_then(|s| match s {
            "ensure_visible" => Some(SurfacePolicy::EnsureVisible),
            "focus_and_raise" => Some(SurfacePolicy::FocusAndRaise),
            "background" => Some(SurfacePolicy::Background),
            _ => None,
        });
    let cursor_gesture = args
        .get("cursorGesture")
        .or_else(|| arguments.get("cursorGesture"))
        .and_then(|v| v.as_str())
        .and_then(|s| match s {
            "none" => Some(CursorGestureType::None),
            "hover" => Some(CursorGestureType::Hover),
            "click" => Some(CursorGestureType::Click),
            "circle" => Some(CursorGestureType::Circle),
            "underline" => Some(CursorGestureType::Underline),
            "drag" => Some(CursorGestureType::Drag),
            _ => None,
        });
    let reason = get_str("reason");
    let expected_state_revisions = args
        .get("expectedStateRevisions")
        .or_else(|| arguments.get("expectedStateRevisions"))
        .and_then(|v| v.as_object())
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_u64().map(|n| (k.clone(), n)))
                .collect::<std::collections::HashMap<String, u64>>()
        });
    let execution_context = Some(ExecutionContext {
        agent_id,
        visual_mode,
        cursor_gesture,
        surface_policy,
        reason,
    });
    let params = ToolInvokeParams {
        target: format!("{canonical}/tools/{tool_name}"),
        arguments,
        expected_state_revisions,
        execution_context,
    };
    let original_id = RpcId::from(format!("mcp-{}", &uuid::Uuid::new_v4().to_string()[..8]));
    match crate::broker::router::invoke(broker, &controller_conn, original_id, params).await {
        Ok(v) => Ok(v),
        Err(e) => Err(json!({"code": e.code, "message": e.message, "data": e.data})),
    }
}

/// Live undo forwarding for MCP (§5.4 + §9.1): same LIFO check and app
/// round-trip as IPC `a2g.tool.undo`.
async fn undo_by_mcp(
    broker: &Arc<Broker>,
    instance: &str,
    action_id: &str,
    trust: &str,
) -> Result<Value, Value> {
    let spec_trust = match trust {
        "mcp-http" => "unattested_ws",
        _ => "attested_local",
    };
    let controller_conn = if trust.starts_with("mcp-") {
        trust.to_string()
    } else {
        "mcp-stdio".to_string()
    };
    broker
        .conn_trust
        .insert(controller_conn.clone(), spec_trust.to_string());
    let params = ToolUndoParams {
        target_instance: instance.to_string(),
        action_id: action_id.to_string(),
    };
    let original_id = RpcId::from(format!("mcp-{}", &uuid::Uuid::new_v4().to_string()[..8]));
    match crate::broker::router::undo_call(broker, &controller_conn, original_id, params).await {
        Ok(v) => Ok(v),
        Err(e) => Err(json!({"code": e.code, "message": e.message, "data": e.data})),
    }
}

async fn cursor_gesture_mcp(
    broker: &Arc<Broker>,
    args: &Value,
    trust: &str,
) -> Result<Value, Value> {
    if broker.is_frozen() {
        return Err(json!({"code": -32007, "message": "EmergencyStop"}));
    }
    // §11.3 gestures are presentation-only, allowed from any controller transport (incl. HTTP).
    let params: CursorGestureParams = serde_json::from_value(args.clone()).map_err(
        |e| json!({"code": -32602, "message": format!("invalid cursor gesture params: {e}")}),
    )?;
    let agent_id = params.agent_id.clone().unwrap_or_else(|| "mcp".to_string());
    let target_label = params.target.clone().unwrap_or_else(|| "rect".to_string());
    match crate::cursor::execute_gesture(broker, params, true).await {
        Ok(res) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "cursor.gesture".into(),
                agent_id,
                trust_level: trust.into(),
                target_uri: target_label,
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: Some(res.duration_ms),
                state_delta: None,
                detail: None,
            });
            Ok(serde_json::to_value(res).unwrap_or_default())
        }
        Err(e) => Err(json!({"code": e.code, "message": e.message, "data": e.data})),
    }
}

/// `true` for transports without kernel peer attestation (§12).
/// Router uses `"unattested_ws"`; MCP over Streamable HTTP maps to `"mcp-http"`.
fn is_unattested_trust(trust: &str) -> bool {
    trust == "unattested_ws" || trust == "mcp-http"
}

async fn recording_mcp(broker: &Arc<Broker>, args: &Value, trust: &str) -> Result<Value, Value> {
    if broker.is_frozen() {
        return Err(json!({"code": -32007, "message": "EmergencyStop"}));
    }
    // §12: `a2g.recording.*` are Northbound admin RPCs — denied for unattested transports.
    if is_unattested_trust(trust) {
        return Err(
            json!({"code": -32006, "message": "PermissionDenied: unattested clients cannot invoke a2g.recording.*"}),
        );
    }
    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("");
    match action {
        "start" => {
            let params: RecordingStartParams = serde_json::from_value(args.clone()).map_err(|e| {
                json!({"code": -32602, "message": format!("invalid recording start params: {e}")})
            })?;
            match broker.recording.start(params).await {
                Ok(res) => {
                    broker.audit_struct(crate::security::audit::AuditEvent {
                        timestamp: chrono::Utc::now()
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        event_type: "recording.start".into(),
                        agent_id: "mcp".into(),
                        trust_level: trust.into(),
                        target_uri: res.output_path.clone(),
                        action_id: Some(res.recording_id.clone()),
                        visual_mode: None,
                        status: Some("started".into()),
                        duration_ms: None,
                        state_delta: None,
                        detail: None,
                    });
                    Ok(serde_json::to_value(res).unwrap_or_default())
                }
                Err(e) => Err(json!({"code": e.code, "message": e.message, "data": e.data})),
            }
        }
        "mark_chapter" => {
            let params: RecordingMarkChapterParams = serde_json::from_value(args.clone()).map_err(
                |e| json!({"code": -32602, "message": format!("invalid chapter params: {e}")}),
            )?;
            match broker.recording.mark_chapter(params).await {
                Ok(res) => {
                    broker.audit_struct(crate::security::audit::AuditEvent {
                        timestamp: chrono::Utc::now()
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        event_type: "recording.mark_chapter".into(),
                        agent_id: "mcp".into(),
                        trust_level: trust.into(),
                        target_uri: res.recording_id.clone(),
                        action_id: None,
                        visual_mode: None,
                        status: Some("chapter".into()),
                        duration_ms: Some(res.offset_ms),
                        state_delta: None,
                        detail: Some(format!("{{\"title\":{:?}}}", res.title)),
                    });
                    Ok(serde_json::to_value(res).unwrap_or_default())
                }
                Err(e) => Err(json!({"code": e.code, "message": e.message, "data": e.data})),
            }
        }
        "status" => {
            let res = broker.recording.status().await;
            Ok(serde_json::to_value(res).unwrap_or_default())
        }
        "stop" => {
            let params: RecordingStopParams =
                serde_json::from_value(args.clone()).unwrap_or_default();
            match broker.recording.stop(params).await {
                Ok(res) => {
                    broker.audit_struct(crate::security::audit::AuditEvent {
                        timestamp: chrono::Utc::now()
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        event_type: "recording.stop".into(),
                        agent_id: "mcp".into(),
                        trust_level: trust.into(),
                        target_uri: res.output_path.clone(),
                        action_id: None,
                        visual_mode: None,
                        status: Some("completed".into()),
                        duration_ms: Some(res.duration_ms),
                        state_delta: None,
                        detail: None,
                    });
                    Ok(serde_json::to_value(res).unwrap_or_default())
                }
                Err(e) => Err(json!({"code": e.code, "message": e.message, "data": e.data})),
            }
        }
        other => Err(
            json!({"code": -32602, "message": format!("unknown recording action {other:?} (expected start|stop|status|mark_chapter)")}),
        ),
    }
}
