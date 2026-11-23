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
            "Window/tiling control (Phase 5 — stubbed in Phase 1).",
            json!({"type": "object", "properties": {"layout": {"type": "string"}}}),
        ),
    ]
}

fn tool(name: &str, description: &str, input_schema: Value) -> Value {
    json!({"name": name, "description": description, "inputSchema": input_schema})
}

/// Dispatch `tools/call {name, arguments}` against the live broker.
pub async fn call_tool(broker: Arc<Broker>, params: Value) -> Result<Value, Value> {
    let name = params
        .get("name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let args = params.get("arguments").cloned().unwrap_or(json!({}));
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
            // Mirror router guards so MCP callers see identical errors.
            let app = broker
                .registry
                .get(&canonical)
                .ok_or(json!({"code": -32005, "message": "InstanceDisconnected"}))?;
            let tool = app.tools.get(&tool_name).cloned().ok_or(
                json!({"code": -32001, "message": format!("tool {tool_name} not mounted")}),
            )?;
            if let Some(guards) = args
                .get("expectedStateRevisions")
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
            if let Err(d) = crate::broker::validate_arguments(&tool.input_schema, &arguments) {
                return Err(
                    json!({"code": -32602, "message": format!("arguments failed inputSchema: {d}")}),
                );
            }
            // No GUI round-trip in embedded MCP mode: report what WOULD be forwarded
            // after escalation so agents can verify policy before connecting a view.
            let ctx = ExecutionContext {
                agent_id: args
                    .get("agentId")
                    .and_then(|v| v.as_str())
                    .unwrap_or("mcp")
                    .to_string(),
                visual_mode: args.get("visualMode").and_then(|v| v.as_str()).and_then(
                    |s| match s {
                        "telegraph" => Some(VisualMode::Telegraph),
                        "fast" => Some(VisualMode::Fast),
                        "confirm" => Some(VisualMode::Confirm),
                        "step_by_step" => Some(VisualMode::StepByStep),
                        _ => None,
                    },
                ),
                surface_policy: args
                    .get("surfacePolicy")
                    .and_then(|v| v.as_str())
                    .and_then(|s| match s {
                        "ensure_visible" => Some(SurfacePolicy::EnsureVisible),
                        "focus_and_raise" => Some(SurfacePolicy::FocusAndRaise),
                        "background" => Some(SurfacePolicy::Background),
                        _ => None,
                    }),
                reason: args
                    .get("reason")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string()),
            };
            let escalated = crate::broker::policy::escalate(tool.tier, Some(ctx), "mcp");
            Ok(json!({
                "deferred": true,
                "reason": "embedded MCP bridge has no GUI round-trip in Phase 1; use a2g.tool.invoke over IPC for live execution",
                "resolvedInstance": canonical,
                "tool": tool_name,
                "executionContext": escalated,
            }))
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
        "agentbus_arrange_workspace" => Ok(json!({
            "deferred": true,
            "phase": "Phase 5",
            "reason": "window tiling lands in Phase 5; no window was moved",
        })),
        other => Err(json!({"code": -32601, "message": format!("unknown tool {other}")})),
    }
}
