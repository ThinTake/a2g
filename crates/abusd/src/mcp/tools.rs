use std::sync::Arc;

use a2g_protocol::*;
use serde_json::{json, Value};

use crate::broker::Broker;

/// The 6 Tier-1 meta-tools (§9.1). Names are exact per spec.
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
            // In-process direct call (used when MCP bridge shares the broker).
            // Full IPC-routed path (with FIFO + app forwarding) is exercised by
            // `a2g.tool.invoke` over the socket; here we surface validation +
            // concurrency guards against the live registry without a GUI round-trip.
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
                .unwrap_or("");
            let action = args.get("actionId").and_then(|v| v.as_str()).unwrap_or("");
            let stack = broker
                .undo_stacks
                .get(instance)
                .map(|s| s.clone())
                .unwrap_or_default();
            match crate::broker::undo::check_undo(&stack, action) {
                Ok(()) => Ok(
                    json!({"deferred": true, "reason": "embedded MCP bridge; use a2g.tool.undo over IPC for live execution"}),
                ),
                Err(d) => Err(
                    json!({"code": -32004, "message": "UndoUnavailable", "data": {"detail": d}}),
                ),
            }
        }
        "agentbus_arrange_workspace" => arrange_workspace(&broker, &args, trust).await,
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
        let params: WindowSnapParams = serde_json::from_value(args.clone())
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
        let params: WorkspaceRestoreParams = serde_json::from_value(args.clone()).map_err(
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
    let params: WorkspaceTileParams = serde_json::from_value(args.clone())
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

/// Shared validation + policy + escalation path for one resolved tool.
/// Used by both `agentbus_call_tool` and Tier-2 projected calls so MCP
/// callers see identical errors to IPC (`-32001/-32005/-32006/-32009/-32602`).
async fn call_by_target(
    broker: &Broker,
    canonical: &str,
    tool_name: &str,
    args: &Value,
    trust: &str,
) -> Result<Value, Value> {
    // Mirror router guards so MCP callers see identical errors.
    let app = broker
        .registry
        .get(canonical)
        .ok_or(json!({"code": -32005, "message": "InstanceDisconnected"}))?;
    let tool = app
        .tools
        .get(tool_name)
        .cloned()
        .ok_or(json!({"code": -32001, "message": format!("tool {tool_name} not mounted")}))?;
    let app_id = app.manifest.app_id.clone();
    let agent_id = args
        .get("agentId")
        .or_else(|| args.get("arguments").and_then(|a| a.get("agentId")))
        .and_then(|v| v.as_str())
        .unwrap_or("mcp")
        .to_string();
    drop(app);
    // Declarative policy (M4.2): same matcher as IPC.
    let decision = broker
        .policy
        .read()
        .await
        .evaluate(&agent_id, &app_id, tool_name, tool.tier);
    if let crate::broker::policy::PolicyAction::Deny { rule, reason } = &decision.action {
        broker.audit_struct(crate::security::audit::AuditEvent {
            timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            event_type: "policy.deny".into(),
            agent_id: agent_id.clone(),
            trust_level: trust.into(),
            target_uri: format!("{canonical}/tools/{tool_name}"),
            action_id: None,
            visual_mode: None,
            status: Some("denied".into()),
            duration_ms: Some(0),
            state_delta: None,
            detail: Some(format!("{{\"rule\":\"{rule}\",\"reason\":\"{reason}\"}}")),
        });
        return Err(
            json!({"code": -32006, "message": "PermissionDenied", "data": {"rule": rule, "reason": reason}}),
        );
    }
    let require_confirm = matches!(
        decision.action,
        crate::broker::policy::PolicyAction::RequireConfirm
    );
    if let Some(guards) = args
        .get("expectedStateRevisions")
        .or_else(|| {
            args.get("arguments")
                .and_then(|a| a.get("expectedStateRevisions"))
        })
        .and_then(|v| v.as_object())
    {
        for (k, v) in guards {
            let uri = format!("{canonical}/states/{k}");
            if let Some(entry) = broker.states.get(&uri) {
                let expected = v.as_u64().unwrap_or(0);
                if entry.revision != expected {
                    return Err(json!({"code": -32009, "message": "StateRevisionConflict",
                        "data": {"expected": expected, "actual": entry.revision}}));
                }
            }
        }
    }
    let arguments = args.get("arguments").cloned().unwrap_or(json!({}));
    if let Err(d) = crate::broker::validate_arguments(&tool.input_schema, &arguments) {
        return Err(
            json!({"code": -32602, "message": format!("arguments failed inputSchema: {d}")}),
        );
    }
    // No GUI round-trip in embedded MCP mode: report what WOULD be forwarded
    // after escalation so agents can verify policy before connecting a view.
    let ctx = ExecutionContext {
        agent_id: agent_id.clone(),
        visual_mode: args
            .get("visualMode")
            .or_else(|| args.get("arguments").and_then(|a| a.get("visualMode")))
            .and_then(|v| v.as_str())
            .and_then(|s| match s {
                "telegraph" => Some(VisualMode::Telegraph),
                "fast" => Some(VisualMode::Fast),
                "confirm" => Some(VisualMode::Confirm),
                "step_by_step" => Some(VisualMode::StepByStep),
                _ => None,
            }),
        surface_policy: args
            .get("surfacePolicy")
            .or_else(|| args.get("arguments").and_then(|a| a.get("surfacePolicy")))
            .and_then(|v| v.as_str())
            .and_then(|s| match s {
                "ensure_visible" => Some(SurfacePolicy::EnsureVisible),
                "focus_and_raise" => Some(SurfacePolicy::FocusAndRaise),
                "background" => Some(SurfacePolicy::Background),
                _ => None,
            }),
        reason: args
            .get("reason")
            .or_else(|| args.get("arguments").and_then(|a| a.get("reason")))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string()),
    };
    let mut escalated = crate::broker::policy::escalate(tool.tier, Some(ctx), "mcp");
    if require_confirm {
        escalated.visual_mode = Some(VisualMode::Confirm);
    }
    broker.audit_struct(crate::security::audit::AuditEvent {
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        event_type: "tool.invoke".into(),
        agent_id: agent_id.clone(),
        trust_level: trust.into(),
        target_uri: format!("{canonical}/tools/{tool_name}"),
        action_id: None,
        visual_mode: escalated
            .visual_mode
            .as_ref()
            .map(|v| format!("{v:?}").to_lowercase()),
        status: Some("deferred".into()),
        duration_ms: None,
        state_delta: None,
        detail: None,
    });
    Ok(json!({
        "deferred": true,
        "reason": "embedded MCP bridge has no GUI round-trip in Phase 1; use a2g.tool.invoke over IPC for live execution",
        "resolvedInstance": canonical,
        "tool": tool_name,
        "executionContext": escalated,
    }))
}
