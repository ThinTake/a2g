use std::sync::Arc;
use std::time::Duration;

use a2g_protocol::*;
use tokio::sync::oneshot;
use tracing::{debug, warn};
use uuid::Uuid;

use crate::broker::events::Subscription;
use crate::broker::registry::ConnectedApp;
use crate::broker::state_cache::{self, ApplyOutcome, StateEntry};
use crate::broker::undo;
use crate::broker::{validate_arguments, Broker};

/// Entry point for one NDJSON line from `conn_id`.
/// Sends zero or more reply lines via the connection's sender.
pub async fn handle_line(broker: Arc<Broker>, conn_id: String, line: String) {
    broker
        .last_seen
        .insert(conn_id.clone(), std::time::Instant::now());
    let value: serde_json::Value = match serde_json::from_str(&line) {
        Ok(v) => v,
        Err(e) => {
            warn!("dropping malformed JSON from {conn_id}: {e}");
            return;
        }
    };
    if value.get("method").is_some() && value.get("id").is_some() {
        let req: RpcRequest = match serde_json::from_value(value) {
            Ok(r) => r,
            Err(e) => {
                warn!("bad request envelope: {e}");
                return;
            }
        };
        // Each request gets its own task so one slow invoke never blocks the connection.
        let b = broker.clone();
        let c = conn_id.clone();
        tokio::spawn(async move { handle_request(b, c, req).await });
    } else if value.get("method").is_some() {
        let notif: RpcNotification = match serde_json::from_value(value) {
            Ok(n) => n,
            Err(e) => {
                warn!("bad notification envelope: {e}");
                return;
            }
        };
        handle_notification(broker, conn_id, notif).await;
    } else if value.get("id").is_some() {
        let resp: RpcResponse = match serde_json::from_value(value) {
            Ok(r) => r,
            Err(e) => {
                warn!("bad response envelope: {e}");
                return;
            }
        };
        handle_response(broker, conn_id, resp).await;
    } else {
        warn!("dropping envelope with neither method nor id from {conn_id}");
    }
}

async fn reply(
    broker: &Broker,
    conn_id: &str,
    id: RpcId,
    result: Result<serde_json::Value, RpcError>,
) {
    let resp = match result {
        Ok(v) => RpcResponse::ok(id, v),
        Err(e) => RpcResponse::err(id, e),
    };
    if let Ok(line) = serde_json::to_string(&resp) {
        broker.send_to_conn(conn_id, line).await;
    }
}

async fn handle_request(broker: Arc<Broker>, conn_id: String, req: RpcRequest) {
    let id = req.id.clone();
    let params = req.params.clone().unwrap_or(serde_json::Value::Null);
    match req.method.as_str() {
        "a2g.session.register" => {
            let parsed: Result<SessionRegisterParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            // Trust comes from the transport: IPC carries kernel peer
            // credentials (`attested_local`), loopback WS carries token+Origin
            // (`unattested_ws`). Verified pid trusts the manifest (kernel
            // attestation hardens in Phase 4).
            let trust = broker.trust_of(&conn_id);
            let verified_pid = parsed.manifest.pid;
            let canonical = A2gUri::canonical_instance_of(
                &parsed.manifest.app_id,
                &parsed.manifest.instance_id,
            );
            // §11.1: an unattested WS client must not squat an appId that is
            // already claimed by an attested_local executable.
            if trust == "unattested_ws" {
                let squat = broker.registry.iter().any(|e| {
                    e.value().manifest.app_id == parsed.manifest.app_id
                        && e.value().trust_tier == "attested_local"
                });
                if squat {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(
                            -32006,
                            format!(
                                "PermissionDenied: appId {} already claimed by attested_local",
                                parsed.manifest.app_id
                            ),
                        )),
                    )
                    .await;
                    return;
                }
            }
            let app = ConnectedApp::new(
                parsed.manifest.clone(),
                conn_id.clone(),
                verified_pid,
                trust.clone(),
            );
            // Seed state cache from manifest.
            for s in &parsed.manifest.capabilities.states {
                broker.states.insert(
                    s.uri.clone(),
                    StateEntry {
                        revision: s.revision,
                        value: s.initial_snapshot.clone(),
                        dirty: false,
                    },
                );
            }
            if parsed.manifest.focused {
                broker
                    .focus
                    .insert(parsed.manifest.app_id.clone(), canonical.clone());
                broker.notify_mcp_list_changed();
            }
            broker.registry.insert(canonical.clone(), app);
            broker
                .conn_to_instance
                .insert(conn_id.clone(), canonical.clone());
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "session.register".into(),
                agent_id: "broker".into(),
                trust_level: broker.trust_of(&conn_id),
                target_uri: canonical.clone(),
                action_id: None,
                visual_mode: None,
                status: Some("connected".into()),
                duration_ms: None,
                state_delta: None,
                detail: None,
            });
            let result = SessionRegisterResult {
                registered: true,
                canonical_instance_uri: canonical,
                trust_tier: trust,
                verified_pid,
                broker_version: PROTOCOL_VERSION.into(),
            };
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::to_value(result).unwrap()),
            )
            .await;
        }
        "a2g.tool.invoke" => {
            let parsed: Result<ToolInvokeParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            let out = invoke(&broker, &conn_id, id.clone(), parsed).await;
            match out {
                Ok(v) => reply(&broker, &conn_id, id, Ok(v)).await,
                Err(e) => reply(&broker, &conn_id, id, Err(e)).await,
            }
        }
        "a2g.tool.undo" => {
            let parsed: Result<ToolUndoParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            let out = undo_call(&broker, &conn_id, id.clone(), parsed).await;
            match out {
                Ok(v) => reply(&broker, &conn_id, id, Ok(v)).await,
                Err(e) => reply(&broker, &conn_id, id, Err(e)).await,
            }
        }
        "a2g.state.read" => {
            let parsed: Result<StateReadParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            match broker.resolve_state_uri(&parsed.uri) {
                Err(e) => reply(&broker, &conn_id, id, Err(e)).await,
                Ok(concrete) => match broker.states.get(&concrete) {
                    Some(entry) => {
                        let result = StateReadResult {
                            uri: concrete,
                            revision: entry.revision,
                            snapshot: entry.value.clone(),
                        };
                        reply(
                            &broker,
                            &conn_id,
                            id,
                            Ok(serde_json::to_value(result).unwrap()),
                        )
                        .await;
                    }
                    None => {
                        reply(
                            &broker,
                            &conn_id,
                            id,
                            Err(RpcError::element_not_mounted(format!(
                                "unknown state {concrete}"
                            ))),
                        )
                        .await
                    }
                },
            }
        }
        "a2g.events.subscribe" => {
            let parsed: Result<EventsSubscribeParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            let sub_id = format!("sub-{}", &Uuid::new_v4().to_string()[..8]);
            let debounce_ms = parsed.debounce_ms.unwrap_or(0);
            broker.subs.insert(
                sub_id.clone(),
                Subscription {
                    id: sub_id.clone(),
                    patterns: parsed.patterns.clone(),
                    debounce_ms,
                    owner_conn: conn_id.clone(),
                },
            );
            broker.sub_buffers.insert(sub_id.clone(), vec![]);
            broker.sub_timer_active.insert(sub_id.clone(), false);
            let result = EventsSubscribeResult {
                subscription_id: sub_id,
            };
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::to_value(result).unwrap()),
            )
            .await;
        }
        "a2g.session.ping" => {
            reply(&broker, &conn_id, id, Ok(serde_json::json!({"ok": true}))).await;
        }
        "a2g.apps.list" => {
            let apps: Vec<AppSummary> = broker
                .registry
                .iter()
                .map(|e| {
                    let a = e.value();
                    AppSummary {
                        instance_uri: a.canonical.clone(),
                        app_id: Some(a.manifest.app_id.clone()),
                        trust_tier: a.trust_tier.clone(),
                        pid: a.verified_pid,
                        window_title: a.manifest.window_title.clone(),
                        focused: a.manifest.focused,
                        tool_count: a.tools.len(),
                        state_count: a.states_meta.len(),
                        event_count: a.events_meta.len(),
                        window_bounds: a
                            .manifest
                            .window_geometry
                            .as_ref()
                            .and_then(|g| serde_json::to_value(&g.bounds).ok()),
                    }
                })
                .collect();
            let result = AppsListResult { apps };
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::to_value(result).unwrap()),
            )
            .await;
        }
        "a2g.apps.inspect" => {
            let parsed: Result<AppsInspectParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            match resolve_inspect_instance(&broker, &parsed.instance_uri) {
                Some(canonical) => match broker.registry.get(&canonical) {
                    Some(app) => {
                        let result = AppsInspectResult {
                            instance_uri: canonical,
                            tools: app.tools.values().cloned().collect(),
                            states: app.states_meta.values().cloned().collect(),
                            events: app.events_meta.values().cloned().collect(),
                        };
                        reply(
                            &broker,
                            &conn_id,
                            id,
                            Ok(serde_json::to_value(result).unwrap()),
                        )
                        .await;
                    }
                    None => {
                        reply(
                            &broker,
                            &conn_id,
                            id,
                            Err(RpcError::instance_disconnected(canonical)),
                        )
                        .await
                    }
                },
                None => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::instance_disconnected(parsed.instance_uri)),
                    )
                    .await
                }
            }
        }
        "a2g.window.list_displays" => match crate::window::execute_list_displays() {
            Ok(v) => reply(&broker, &conn_id, id, Ok(v)).await,
            Err(e) => reply(&broker, &conn_id, id, Err(e)).await,
        },
        "a2g.window.snap" => {
            window_snap(&broker, &conn_id, id, params).await;
        }
        "a2g.window.configure" => {
            window_configure(&broker, &conn_id, id, params).await;
        }
        "a2g.broker.emergency_stop" => {
            // Apps must not freeze each other — controllers only.
            if broker.conn_to_instance.contains_key(&conn_id) {
                reply(
                    &broker,
                    &conn_id,
                    id,
                    Err(RpcError::permission_denied(
                        "apps cannot trigger emergency stop",
                    )),
                )
                .await;
                return;
            }
            let n = crate::security::emergency_stop::freeze_broker(&broker, &conn_id).await;
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::json!({"frozen": true, "cancelled": n})),
            )
            .await;
        }
        "a2g.broker.resume" => {
            if broker.conn_to_instance.contains_key(&conn_id) {
                reply(
                    &broker,
                    &conn_id,
                    id,
                    Err(RpcError::permission_denied("apps cannot resume the broker")),
                )
                .await;
                return;
            }
            crate::security::emergency_stop::resume_broker(&broker, &conn_id).await;
            // Flush events buffered while paused.
            crate::broker::router::flush_paused_events(&broker).await;
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::json!({"frozen": false})),
            )
            .await;
        }
        "a2g.broker.reload_policy" => {
            if broker.conn_to_instance.contains_key(&conn_id) {
                reply(
                    &broker,
                    &conn_id,
                    id,
                    Err(RpcError::permission_denied("apps cannot reload policy")),
                )
                .await;
                return;
            }
            let path = crate::security::default_policy_path();
            let msg = broker.reload_policy(&path).await;
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::json!({"message": msg})),
            )
            .await;
        }
        "a2g.workspace.tile" => {
            workspace_tile(&broker, &conn_id, id, params).await;
        }
        "a2g.workspace.restore" => {
            workspace_restore(&broker, &conn_id, id, params).await;
        }
        "a2g.workspace.list_snapshots" => {
            let ids = broker.snapshots.list();
            reply(
                &broker,
                &conn_id,
                id,
                Ok(serde_json::json!({"snapshots": ids})),
            )
            .await;
        }
        "a2g.ui.locate" => {
            let parsed: Result<UiLocateParams, _> = serde_json::from_value(params);
            let parsed = match parsed {
                Ok(p) => p,
                Err(e) => {
                    reply(
                        &broker,
                        &conn_id,
                        id,
                        Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                    )
                    .await;
                    return;
                }
            };
            let out = locate_ui(
                &broker,
                &parsed.target,
                parsed.arguments,
                parsed.scroll_into_view,
            )
            .await;
            match out {
                Ok(v) => reply(&broker, &conn_id, id, Ok(serde_json::to_value(v).unwrap())).await,
                Err(e) => reply(&broker, &conn_id, id, Err(e)).await,
            }
        }
        "a2g.cursor.gesture" => {
            cursor_gesture(&broker, &conn_id, id, params).await;
        }
        "a2g.recording.start" => {
            recording_start(&broker, &conn_id, id, params).await;
        }
        "a2g.recording.mark_chapter" => {
            recording_mark_chapter(&broker, &conn_id, id, params).await;
        }
        "a2g.recording.status" => {
            recording_status(&broker, &conn_id, id).await;
        }
        "a2g.recording.stop" => {
            recording_stop(&broker, &conn_id, id, params).await;
        }
        other => {
            reply(
                &broker,
                &conn_id,
                id,
                Err(RpcError::new(-32601, format!("unknown method {other}"))),
            )
            .await;
        }
    }
}

async fn handle_notification(broker: Arc<Broker>, conn_id: String, notif: RpcNotification) {
    let params = notif.params.clone().unwrap_or(serde_json::Value::Null);
    match notif.method.as_str() {
        "a2g.capabilities.patch" => {
            let parsed: Result<CapabilitiesPatchParams, _> = serde_json::from_value(params);
            let Ok(parsed) = parsed else { return };
            // Find instance: prefer explicit instanceUri, else the app bound to this conn.
            let canonical = if !parsed.instance_uri.is_empty() {
                parsed.instance_uri.clone()
            } else if let Some(v) = broker.conn_to_instance.get(&conn_id) {
                v.clone()
            } else {
                return;
            };
            if let Some(mut app) = broker.registry.get_mut(&canonical) {
                let tools_changed =
                    !parsed.tools_added.is_empty() || !parsed.tools_removed.is_empty();
                for t in parsed.tools_added {
                    app.tools.insert(t.name.clone(), t);
                }
                for name in parsed.tools_removed {
                    app.tools.remove(&name);
                }
                for s in parsed.states_added {
                    app.states_meta.insert(s.name.clone(), s.clone());
                    broker.states.entry(s.uri.clone()).or_insert(StateEntry {
                        revision: s.revision,
                        value: s.initial_snapshot.clone(),
                        dirty: false,
                    });
                }
                for name in parsed.states_removed {
                    // Remove any state URI ending in /states/<name> for this instance.
                    let suffix = format!("/states/{name}");
                    let keys: Vec<String> = broker
                        .states
                        .iter()
                        .filter(|e| e.key().starts_with(&canonical) && e.key().ends_with(&suffix))
                        .map(|e| e.key().clone())
                        .collect();
                    for k in keys {
                        broker.states.remove(&k);
                    }
                    app.states_meta.remove(&name);
                }
                for e in parsed.events_added {
                    app.events_meta.insert(e.topic.clone(), e);
                }
                for topic in parsed.events_removed {
                    app.events_meta.remove(&topic);
                }
                if tools_changed {
                    drop(app);
                    broker.notify_mcp_list_changed();
                }
            }
        }
        "a2g.state.delta" => {
            let parsed: Result<StateDeltaParams, _> = serde_json::from_value(params);
            let Ok(parsed) = parsed else { return };
            let Some(mut entry) = broker.states.get_mut(&parsed.uri) else {
                return;
            };
            // Human edits supersede prior agent undo entries on the same instance.
            let is_human = parsed.origin == Some(StateDeltaOrigin::Human);
            let canonical = instance_of_state_uri(&parsed.uri);
            match state_cache::apply_patch(
                &mut entry,
                parsed.base_revision,
                parsed.revision,
                &parsed.patch,
            ) {
                ApplyOutcome::Applied { .. } => {
                    drop(entry);
                    if is_human {
                        if let Some(canonical) = canonical {
                            if let Some(mut stack) = broker.undo_stacks.get_mut(&canonical) {
                                undo::supersede_all(&mut stack);
                            }
                        }
                    }
                }
                ApplyOutcome::NeedResync { .. } => {
                    let uri = parsed.uri.clone();
                    drop(entry);
                    request_snapshot(&broker, &conn_id, uri).await;
                }
            }
        }
        "a2g.events.emit" => {
            let parsed: Result<EventsEmitParams, _> = serde_json::from_value(params);
            let Ok(parsed) = parsed else { return };
            // Focus tracking for window.focus_changed (immediate, §10.5).
            if parsed.topic.ends_with("/events/window.focus_changed") {
                if let Ok(uri) = parsed.topic.parse::<A2gUri>() {
                    let canonical = A2gUri::canonical_instance_of(&uri.app_id, &uri.instance_id);
                    let focused = parsed
                        .payload
                        .get("focused")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true);
                    if focused {
                        broker.focus.insert(uri.app_id.clone(), canonical);
                        broker.notify_mcp_list_changed();
                    }
                }
            }
            // Human-takeover preemption is relayed by the SDK as an error on invoke;
            // nothing extra to do here for Phase 1.
            dispatch_emit(broker.clone(), parsed).await;
        }
        "a2g.tool.progress" => {
            let parsed: Result<ToolProgressParams, _> = serde_json::from_value(params);
            let Ok(parsed) = parsed else { return };
            // App reports correlation id; map back to the controller's original id.
            if let Some(pending) = broker.pending_invokes.get(&parsed.request_id) {
                let fwd = ToolProgressParams {
                    request_id: pending.original_id.to_string(),
                    job_id: parsed.job_id.clone(),
                    progress: parsed.progress,
                    message: parsed.message.clone(),
                };
                if let Ok(line) = serde_json::to_string(&RpcNotification::new(
                    "a2g.tool.progress",
                    serde_json::to_value(fwd).unwrap(),
                )) {
                    broker.send_to_conn(&pending.controller_conn, line).await;
                }
            }
        }
        "a2g.tool.cancel" => {
            // From a controller: requestId is the ORIGINAL id. Map to correlation and forward.
            let parsed: Result<ToolCancelParams, _> = serde_json::from_value(params);
            let Ok(parsed) = parsed else { return };
            let original = parsed.request_id.clone();
            let target: Option<(String, String)> = broker
                .pending_invokes
                .iter()
                .find(|e| e.value().original_id.to_string() == original)
                .map(|e| (e.key().clone(), e.value().instance_uri.clone()));
            if let Some((correlation, instance_uri)) = target {
                if let Some(app) = broker.registry.get(&instance_uri) {
                    let fwd = ToolCancelParams {
                        request_id: correlation.clone(),
                        job_id: parsed.job_id.clone(),
                        reason: parsed.reason.clone(),
                    };
                    if let Ok(line) = serde_json::to_string(&RpcNotification::new(
                        "a2g.tool.cancel",
                        serde_json::to_value(fwd).unwrap(),
                    )) {
                        broker.send_to_conn(&app.conn_id, line).await;
                    }
                }
                broker.audit_struct(crate::security::audit::AuditEvent {
                    timestamp: chrono::Utc::now()
                        .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                    event_type: "tool.cancel".into(),
                    agent_id: "controller".into(),
                    trust_level: broker.trust_of(&conn_id),
                    target_uri: instance_uri,
                    action_id: None,
                    visual_mode: None,
                    status: Some("cancelled".into()),
                    duration_ms: None,
                    state_delta: None,
                    detail: Some(format!("{{\"requestId\":\"{correlation}\"}}")),
                });
            }
        }
        _ => {}
    }
}

async fn handle_response(broker: Arc<Broker>, conn_id: String, resp: RpcResponse) {
    let key = resp.id.to_string();
    // 1. Pending tool invoke / undo (app answering the broker).
    // When a `responder` oneshot is present, the awaiting `invoke()`/`undo_call()`
    // task owns the reply to the controller — we only wake it (single reply).
    // Direct forwarding is only for responder-less entries (should not occur for
    // invoke/undo in Phase 1, kept defensively).
    if let Some((_, pending)) = broker.pending_invokes.remove(&key) {
        if let Some(err) = resp.error.clone() {
            if let Some(tx) = pending.responder {
                let _ = tx.send(Err(err));
            } else {
                let out = RpcResponse {
                    jsonrpc: "2.0".into(),
                    id: pending.original_id,
                    result: None,
                    error: resp.error.clone(),
                };
                if let Ok(line) = serde_json::to_string(&out) {
                    broker.send_to_conn(&pending.controller_conn, line).await;
                }
            }
            return;
        }
        if let Some(result) = resp.result.clone() {
            // Feed stateDelta into the cache when present.
            if let Ok(invoke_result) = serde_json::from_value::<ToolInvokeResult>(result.clone()) {
                if let Some(delta) = invoke_result.state_delta {
                    // Best-effort: derive the affected state URI from the instance.
                    // Phase 1 convention: tools return deltas against the instance's
                    // primary state; without an explicit URI we skip cache write
                    // rather than guess. (SDK-driven `a2g.state.delta` is the
                    // authoritative cache path.)
                    let _ = delta;
                }
                // Record LIFO undo (§5.4): ANY completed mutating call supersedes
                // prior entries; undoable ones then become the new top.
                if invoke_result.status == ToolInvokeStatus::Completed && pending.is_mutating {
                    let mut stack = broker
                        .undo_stacks
                        .entry(pending.instance_uri.clone())
                        .or_default();
                    undo::supersede_all(&mut stack);
                    if let Some(action_id) = invoke_result.action_id.clone() {
                        if invoke_result.undo_available.unwrap_or(false) {
                            stack.push(undo::UndoEntry {
                                action_id,
                                tool: String::new(),
                                superseded: false,
                            });
                        }
                    }
                }
            }
            // Wake the awaiting invoke()/undo_call() task, which owns the single
            // reply to the controller. Do NOT also forward here (would double-reply).
            if let Some(tx) = pending.responder {
                let _ = tx.send(Ok(result.clone()));
            } else {
                let out = RpcResponse {
                    jsonrpc: "2.0".into(),
                    id: pending.original_id,
                    result: Some(result),
                    error: None,
                };
                if let Ok(line) = serde_json::to_string(&out) {
                    broker.send_to_conn(&pending.controller_conn, line).await;
                }
            }
        }
        return;
    }
    // 2. Pending snapshot resync.
    if let Some((_, pending)) = broker.pending_snapshots.remove(&key) {
        if let Some(result) = resp.result {
            if let Ok(snap) = serde_json::from_value::<StateSnapshotResult>(result) {
                broker.states.insert(
                    snap.uri.clone(),
                    StateEntry {
                        revision: snap.revision,
                        value: snap.snapshot,
                        dirty: false,
                    },
                );
            }
        }
        let _ = pending;
        return;
    }
    // 3. Pending UI locate (`a2g.ui.locate`, 500ms timeout, v0.3.0).
    if let Some((_, tx)) = broker.pending_locates.remove(&key) {
        if let Some(err) = resp.error {
            let _ = tx.send(Err(err));
        } else if let Some(result) = resp.result {
            match serde_json::from_value::<UiLocateResult>(result) {
                Ok(parsed) => {
                    let _ = tx.send(Ok(parsed));
                }
                Err(e) => {
                    let _ = tx.send(Err(RpcError::new(
                        -32603,
                        format!("invalid locate response: {e}"),
                    )));
                }
            }
        } else {
            let _ = tx.send(Err(RpcError::new(-32603, "empty locate response")));
        }
        return;
    }
    // 4. Pong to our heartbeat ping.
    debug!("response from {conn_id} id={key} (no pending match, likely pong)");
}

fn instance_of_state_uri(uri: &str) -> Option<String> {
    let parsed: A2gUri = uri.parse().ok()?;
    Some(A2gUri::canonical_instance_of(
        &parsed.app_id,
        &parsed.instance_id,
    ))
}

/// Resolve an `a2g.apps.inspect` `instanceUri` argument to a canonical
/// `a2g://app/instance` key. Accepts:
/// - `a2g://app/instance` (exact registry key),
/// - `a2g://app/@focused` (focused-instance alias),
/// - bare `appId` (focused instance for that app).
fn resolve_inspect_instance(broker: &Broker, input: &str) -> Option<String> {
    let s = input.trim();
    if let Some(rest) = s.strip_prefix("a2g://") {
        let mut parts = rest.split('/');
        let app_id = parts.next().unwrap_or("");
        if app_id.is_empty() {
            return None;
        }
        let instance_id = parts.next().unwrap_or("");
        if instance_id.is_empty() {
            // `a2g://app` — focused instance for that app.
            return broker.focus.get(app_id).map(|v| v.clone());
        }
        // `a2g://app/instance` (+ optional trailing path, ignored).
        return broker.resolve_instance(app_id, instance_id);
    }
    if !s.is_empty() {
        // Bare appId fallback (matches MCP `agentbus_inspect_app` behavior).
        if let Some(v) = broker.focus.get(s) {
            return Some(v.clone());
        }
        return broker
            .registry
            .iter()
            .find(|e| e.value().manifest.app_id == s)
            .map(|e| e.key().clone());
    }
    None
}

async fn request_snapshot(broker: &Broker, app_conn: &str, uri: String) {
    let id = format!("sync-{}", &Uuid::new_v4().to_string()[..8]);
    broker.pending_snapshots.insert(
        id.clone(),
        crate::broker::PendingSnapshot { uri: uri.clone() },
    );
    let req = RpcRequest::new(
        id,
        "a2g.state.snapshot",
        serde_json::to_value(StateSnapshotParams {
            uri,
            reason: Some("revision_mismatch".into()),
        })
        .unwrap(),
    );
    if let Ok(line) = serde_json::to_string(&req) {
        broker.send_to_conn(app_conn, line).await;
    }
}

/// Phase 5 window handlers (§10). Order per arm: frozen (`-32007`) →
/// app-conn guard (`-32006`) → params (`-32602`) → resolve → adapter
/// (`-32008`) → audit. Apps may snap/configure only their OWN window;
/// `workspace.*` is controller-only.
fn frozen_window_reply(broker: &Broker, conn_id: &str, event: &str, target: &str) {
    broker.audit_struct(crate::security::audit::AuditEvent {
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        event_type: event.into(),
        agent_id: "controller".into(),
        trust_level: broker.trust_of(conn_id),
        target_uri: target.into(),
        action_id: None,
        visual_mode: None,
        status: Some("frozen".into()),
        duration_ms: Some(0),
        state_delta: None,
        detail: Some("{\"code\":-32007}".into()),
    });
}

/// `true` when `conn_id` belongs to an app (not a controller).
fn is_app_conn(broker: &Broker, conn_id: &str) -> bool {
    broker.conn_to_instance.contains_key(conn_id)
}

async fn window_snap(broker: &Arc<Broker>, conn_id: &str, id: RpcId, params: serde_json::Value) {
    if broker.is_frozen() {
        frozen_window_reply(broker, conn_id, "window.snap", "");
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    let mut compat = params;
    a2g_protocol::normalize_compat_keys(&mut compat);
    let parsed: Result<WindowSnapParams, _> = serde_json::from_value(compat);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    // App-conn guard: an app may only snap its own window.
    if is_app_conn(broker, conn_id) {
        let own = broker
            .conn_to_instance
            .get(conn_id)
            .map(|v| v.clone())
            .unwrap_or_default();
        match crate::window::resolve_instance_uri(broker, &parsed.target_instance) {
            Ok(canonical) if canonical == own => {}
            _ => {
                reply(
                    broker,
                    conn_id,
                    id,
                    Err(RpcError::permission_denied(
                        "apps cannot move other instances",
                    )),
                )
                .await;
                return;
            }
        }
    }
    let target = parsed.target_instance.clone();
    let zone = parsed.zone.clone();
    match crate::window::execute_snap(broker, &parsed) {
        Ok(v) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "window.snap".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: target,
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some(format!("{{\"zone\":\"{zone}\"}}")),
            });
            reply(broker, conn_id, id, Ok(v)).await;
        }
        Err(e) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "window.snap".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: target,
                action_id: None,
                visual_mode: None,
                status: Some("error".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some(format!(
                    "{{\"code\":{},\"message\":\"{}\"}}",
                    e.code, e.message
                )),
            });
            reply(broker, conn_id, id, Err(e)).await;
        }
    }
}

async fn window_configure(
    broker: &Arc<Broker>,
    conn_id: &str,
    id: RpcId,
    params: serde_json::Value,
) {
    if broker.is_frozen() {
        frozen_window_reply(broker, conn_id, "window.configure", "");
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    let mut compat = params;
    a2g_protocol::normalize_compat_keys(&mut compat);
    let parsed: Result<WindowConfigureParams, _> = serde_json::from_value(compat);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    if is_app_conn(broker, conn_id) {
        let own = broker
            .conn_to_instance
            .get(conn_id)
            .map(|v| v.clone())
            .unwrap_or_default();
        match crate::window::resolve_instance_uri(broker, &parsed.target_instance) {
            Ok(canonical) if canonical == own => {}
            _ => {
                reply(
                    broker,
                    conn_id,
                    id,
                    Err(RpcError::permission_denied(
                        "apps cannot move other instances",
                    )),
                )
                .await;
                return;
            }
        }
    }
    let target = parsed.target_instance.clone();
    match crate::window::execute_configure(broker, &parsed) {
        Ok(v) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "window.configure".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: target,
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: None,
                state_delta: None,
                detail: None,
            });
            reply(broker, conn_id, id, Ok(v)).await;
        }
        Err(e) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "window.configure".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: target,
                action_id: None,
                visual_mode: None,
                status: Some("error".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some(format!(
                    "{{\"code\":{},\"message\":\"{}\"}}",
                    e.code, e.message
                )),
            });
            reply(broker, conn_id, id, Err(e)).await;
        }
    }
}

async fn workspace_tile(broker: &Arc<Broker>, conn_id: &str, id: RpcId, params: serde_json::Value) {
    if broker.is_frozen() {
        frozen_window_reply(broker, conn_id, "workspace.tile", "");
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    // `workspace.*` is controller-only & restricted from unattested_ws (spec §12).
    if is_app_conn(broker, conn_id) || broker.trust_of(conn_id) == "unattested_ws" {
        reply(
            broker,
            conn_id,
            id,
            Err(RpcError::permission_denied(
                "unattested_ws or app clients cannot tile workspaces",
            )),
        )
        .await;
        return;
    }
    let mut compat = params;
    a2g_protocol::normalize_compat_keys(&mut compat);
    let parsed: Result<WorkspaceTileParams, _> = serde_json::from_value(compat);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    let layout = parsed.effective_layout().to_string();
    match crate::window::execute_tile(broker, &parsed) {
        Ok(v) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "workspace.tile".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: layout.clone(),
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some(v.to_string()),
            });
            reply(broker, conn_id, id, Ok(v)).await;
        }
        Err(e) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "workspace.tile".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: layout,
                action_id: None,
                visual_mode: None,
                status: Some("error".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some(format!(
                    "{{\"code\":{},\"message\":\"{}\"}}",
                    e.code, e.message
                )),
            });
            reply(broker, conn_id, id, Err(e)).await;
        }
    }
}

async fn workspace_restore(
    broker: &Arc<Broker>,
    conn_id: &str,
    id: RpcId,
    params: serde_json::Value,
) {
    if broker.is_frozen() {
        frozen_window_reply(broker, conn_id, "workspace.restore", "");
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    if is_app_conn(broker, conn_id) || broker.trust_of(conn_id) == "unattested_ws" {
        reply(
            broker,
            conn_id,
            id,
            Err(RpcError::permission_denied(
                "unattested_ws or app clients cannot restore workspaces",
            )),
        )
        .await;
        return;
    }
    let mut compat = params;
    a2g_protocol::normalize_compat_keys(&mut compat);
    let parsed: Result<WorkspaceRestoreParams, _> = serde_json::from_value(compat);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    let snap = parsed.snapshot_id.clone();
    match crate::window::execute_restore(broker, &parsed) {
        Ok(v) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "workspace.restore".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: snap,
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: None,
                state_delta: None,
                detail: None,
            });
            reply(broker, conn_id, id, Ok(v)).await;
        }
        Err(e) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "workspace.restore".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: snap,
                action_id: None,
                visual_mode: None,
                status: Some("error".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some(format!(
                    "{{\"code\":{},\"message\":\"{}\"}}",
                    e.code, e.message
                )),
            });
            reply(broker, conn_id, id, Err(e)).await;
        }
    }
}

/// Route `a2g.tool.invoke` (§5.3 + §8.3 + §11.2).
pub(crate) async fn invoke(
    broker: &Arc<Broker>,
    controller_conn: &str,
    original_id: RpcId,
    params: ToolInvokeParams,
) -> Result<serde_json::Value, RpcError> {
    let trust = broker.trust_of(controller_conn);
    let agent_id_probe = params
        .execution_context
        .as_ref()
        .map(|c| c.agent_id.clone())
        .unwrap_or_else(|| "unknown".to_string());
    // Emergency-stop freeze (M4.3): fail closed before policy/FIFO/forwarding.
    if broker.is_frozen() {
        broker.audit_struct(crate::security::audit::AuditEvent {
            timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
            event_type: "tool.result".into(),
            agent_id: agent_id_probe,
            trust_level: trust,
            target_uri: params.target.clone(),
            action_id: None,
            visual_mode: None,
            status: Some("frozen".into()),
            duration_ms: Some(0),
            state_delta: None,
            detail: Some("{\"code\":-32007}".into()),
        });
        return Err(RpcError::emergency_stop());
    }
    let (canonical, tool_name) = broker.resolve_target(&params.target)?;
    let app_id = canonical
        .strip_prefix("a2g://")
        .and_then(|s| s.split('/').next())
        .unwrap_or("")
        .to_string();
    let app = broker
        .registry
        .get(&canonical)
        .ok_or_else(|| RpcError::instance_disconnected(canonical.clone()))?;
    let tool = app.tools.get(&tool_name).cloned().ok_or_else(|| {
        RpcError::element_not_mounted(format!("tool {tool_name} not mounted on {canonical}"))
    })?;
    // Declarative policy (M4.2): evaluated before guards/FIFO/forwarding.
    let agent_id = params
        .execution_context
        .as_ref()
        .map(|c| c.agent_id.clone())
        .unwrap_or_else(|| "unknown".to_string());
    let decision = broker
        .policy
        .read()
        .await
        .evaluate(&agent_id, &app_id, &tool_name, tool.tier);
    match &decision.action {
        crate::broker::policy::PolicyAction::Deny { rule, reason } => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "policy.deny".into(),
                agent_id: agent_id.clone(),
                trust_level: trust,
                target_uri: format!("{canonical}/tools/{tool_name}"),
                action_id: None,
                visual_mode: None,
                status: Some("denied".into()),
                duration_ms: Some(0),
                state_delta: None,
                detail: Some(format!("{{\"rule\":\"{rule}\",\"reason\":\"{reason}\"}}")),
            });
            return Err(RpcError::new(-32006, "PermissionDenied")
                .with_data(serde_json::json!({"rule": rule, "reason": reason})));
        }
        crate::broker::policy::PolicyAction::RequireConfirm => {
            // Escalation below forces confirm; mark the audit trail.
        }
        crate::broker::policy::PolicyAction::Allow => {}
    }
    let require_confirm = matches!(
        decision.action,
        crate::broker::policy::PolicyAction::RequireConfirm
    );
    // Optimistic concurrency guard (§5.3): reject before touching the GUI.
    if let Some(guards) = &params.expected_state_revisions {
        for (name, expected) in guards {
            let uri = format!("{canonical}/states/{name}");
            if let Some(entry) = broker.states.get(&uri) {
                if entry.revision != *expected {
                    broker.audit_struct(crate::security::audit::AuditEvent {
                        timestamp: chrono::Utc::now()
                            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                        event_type: "state.revision_conflict".into(),
                        agent_id: agent_id.clone(),
                        trust_level: trust.clone(),
                        target_uri: uri.clone(),
                        action_id: None,
                        visual_mode: None,
                        status: Some("error".into()),
                        duration_ms: Some(0),
                        state_delta: None,
                        detail: Some(format!(
                            "{{\"expected\":{expected},\"actual\":{}}}",
                            entry.revision
                        )),
                    });
                    return Err(RpcError::state_revision_conflict(*expected, entry.revision));
                }
            }
        }
    }
    // Schema validation.
    if let Err(detail) = validate_arguments(&tool.input_schema, &params.arguments) {
        return Err(RpcError::new(
            -32602,
            format!("arguments failed inputSchema: {detail}"),
        ));
    }
    // Tier escalation (§11.2). Policy `require_confirm` forces confirm like destructive.
    let mut escalated =
        crate::broker::policy::escalate(tool.tier, params.execution_context.clone(), &agent_id);
    if require_confirm {
        escalated.visual_mode = Some(VisualMode::Confirm);
    }
    let is_mutating = tool.tier != CapabilityTier::Read;

    // Surface policy (§10): raise the target window per the escalated policy
    // before forwarding. Best-effort — a stuck window never fails the call
    // (headless apps have no HWND and are silently skipped).
    crate::window::apply_surface_policy(broker, &canonical, escalated.surface_policy);

    // Per-instance FIFO for mutate/destructive (§8.3). Reads run concurrently.
    let _guard = if is_mutating {
        Some(broker.instance_lock(&canonical).lock_owned().await)
    } else {
        None
    };

    let full_target = format!("{canonical}/tools/{tool_name}");
    let app_conn = app.conn_id.clone();
    drop(app);

    // 2-Phase Tool Execution Handshake (Locate -> Animate -> Execute, §11.2).
    // Spec gate: `cursorMode` enabled + `surfacePolicy != "background"` + `cursorGesture != "none"`.
    // A per-call `ExecutionContext.cursorGesture` explicitly set by the controller counts as
    // opting into choreography for that call (§5.3), so it enables animation even when the
    // global `--cursor-mode` flag is off (e.g. `abus call --cursor click`).
    let cursor_mode_on = broker.is_cursor_mode();
    let explicit_gesture = escalated.cursor_gesture;
    let effective_gesture = explicit_gesture.unwrap_or_else(|| {
        if cursor_mode_on && tool.tier != CapabilityTier::Read {
            CursorGestureType::Click
        } else {
            CursorGestureType::None
        }
    });
    let mut located_rect: Option<LogicalRect> = None;
    let mut located_hint: Option<CursorHint> = tool.default_cursor_hint;
    let rec_action_start_ms = broker.recording.elapsed_ms().await;

    let cursor_active = cursor_mode_on || explicit_gesture.is_some();
    if cursor_active
        && escalated.surface_policy != Some(SurfacePolicy::Background)
        && effective_gesture != CursorGestureType::None
    {
        match locate_ui(broker, &full_target, Some(params.arguments.clone()), true).await {
            Ok(UiLocateResult {
                target_rect: Some(rect),
                cursor_hint,
                ..
            }) => {
                located_rect = Some(rect.clone());
                if cursor_hint.is_some() {
                    located_hint = cursor_hint;
                }
                let start_pos = *broker.last_cursor_pos.lock().await;
                let g_params = CursorGestureParams {
                    target: None,
                    gesture: effective_gesture,
                    target_rect: Some(rect),
                    from_rect: None,
                    to_rect: None,
                    loops: None,
                    duration_ms: None,
                    padding_px: None,
                    ink_trail: false,
                    reason: escalated.reason.clone(),
                    cursor_hint: located_hint,
                    agent_id: Some(agent_id.clone()),
                };
                if let Ok(planned) = crate::cursor::engine::plan_gesture(start_pos, &g_params, 60) {
                    if planned.duration_ms > 0 {
                        tokio::time::sleep(Duration::from_millis(planned.duration_ms)).await;
                    }
                    *broker.last_cursor_pos.lock().await = planned.end_pos;
                    // §11.4 live_overlay mirrors the 2-phase animation in real time.
                    broker.recording.update_live_cursor(planned.end_pos).await;
                }
            }
            Ok(UiLocateResult {
                target_rect: None, ..
            }) => {
                debug!(target = %full_target, "a2g.ui.locate returned null; skipping cursor animation");
            }
            Err(e) => {
                warn!(target = %full_target, error = %e.message, "a2g.ui.locate failed/timed out; proceeding directly to execute");
            }
        }
    }

    let started_at = std::time::Instant::now();
    let correlation = format!("corr-{}", &Uuid::new_v4().to_string()[..8]);
    let (tx, rx) = oneshot::channel();
    broker.pending_invokes.insert(
        correlation.clone(),
        crate::broker::PendingInvoke {
            controller_conn: controller_conn.to_string(),
            app_conn: app_conn.clone(),
            original_id: original_id.clone(),
            instance_uri: canonical.clone(),
            responder: Some(tx),
            is_mutating,
            started_at,
        },
    );
    let fwd_params = ToolInvokeParams {
        target: full_target.clone(),
        arguments: params.arguments.clone(),
        expected_state_revisions: params.expected_state_revisions.clone(),
        execution_context: Some(escalated.clone()),
    };
    let fwd = RpcRequest::new(
        correlation.clone(),
        "a2g.tool.invoke",
        serde_json::to_value(fwd_params).unwrap(),
    );
    let line = serde_json::to_string(&fwd).unwrap();
    // Fast-fail when the app has no live sender (tests, crashed GUI):
    // don't park for 30s on a response that can never arrive.
    if !broker.senders.contains_key(&app_conn) {
        broker.pending_invokes.remove(&correlation);
        return Err(RpcError::instance_disconnected(canonical.clone()));
    }
    broker.send_to_conn(&app_conn, line).await;
    broker.audit_struct(crate::security::audit::AuditEvent {
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        event_type: "tool.invoke".into(),
        agent_id: agent_id.clone(),
        trust_level: trust.clone(),
        target_uri: format!("{canonical}/tools/{tool_name}"),
        action_id: None,
        visual_mode: escalated
            .visual_mode
            .as_ref()
            .map(|v| format!("{v:?}").to_lowercase()),
        status: Some("started".into()),
        duration_ms: None,
        state_delta: None,
        detail: None,
    });

    // Wait for the app response via the responder oneshot (handle_response wakes
    // us; the awaiting task owns the single reply to the controller). 30s cap
    // so a hung GUI cannot wedge the controller forever.
    let outcome = match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(inner)) => inner,
        Ok(Err(_)) => Err(RpcError::instance_disconnected(canonical.clone())),
        Err(_) => {
            broker.pending_invokes.remove(&correlation);
            Err(RpcError::new(
                -32005,
                format!("tool call timed out on {canonical}"),
            ))
        }
    };
    let duration_ms = started_at.elapsed().as_millis() as u64;
    let rec_action_end_ms = broker.recording.elapsed_ms().await;
    match &outcome {
        Ok(v) => {
            let action_id = v
                .get("actionId")
                .and_then(|x| x.as_str())
                .map(|s| s.to_string());
            if let (Some(start_ms), Some(end_ms)) = (rec_action_start_ms, rec_action_end_ms) {
                broker
                    .recording
                    .push_event(TimelineEvent::ToolAction {
                        action_id: action_id.clone().unwrap_or_else(|| correlation.clone()),
                        target_uri: full_target.clone(),
                        start_offset_ms: start_ms,
                        end_offset_ms: end_ms.max(start_ms + duration_ms),
                        target_rect: located_rect,
                        cursor_hint: located_hint,
                        cursor_gesture: effective_gesture,
                        reason: escalated.reason.clone(),
                        outcome: ToolActionOutcome::Completed,
                    })
                    .await;
            }
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "tool.result".into(),
                agent_id: agent_id.clone(),
                trust_level: trust.clone(),
                target_uri: format!("{canonical}/tools/{tool_name}"),
                action_id,
                visual_mode: escalated
                    .visual_mode
                    .as_ref()
                    .map(|v| format!("{v:?}").to_lowercase()),
                status: Some("completed".into()),
                duration_ms: Some(duration_ms),
                state_delta: v
                    .get("stateDelta")
                    .or_else(|| v.get("state_delta"))
                    .cloned(),
                detail: None,
            });
        }
        Err(e) => {
            if let (Some(start_ms), Some(end_ms)) = (rec_action_start_ms, rec_action_end_ms) {
                broker
                    .recording
                    .push_event(TimelineEvent::ToolAction {
                        action_id: correlation.clone(),
                        target_uri: full_target.clone(),
                        start_offset_ms: start_ms,
                        end_offset_ms: end_ms.max(start_ms + duration_ms),
                        target_rect: located_rect,
                        cursor_hint: located_hint,
                        cursor_gesture: effective_gesture,
                        reason: escalated.reason.clone(),
                        outcome: ToolActionOutcome::Failed,
                    })
                    .await;
            }
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "tool.result".into(),
                agent_id: agent_id.clone(),
                trust_level: trust.clone(),
                target_uri: format!("{canonical}/tools/{tool_name}"),
                action_id: None,
                visual_mode: None,
                status: Some("error".into()),
                duration_ms: Some(duration_ms),
                state_delta: None,
                detail: Some(format!(
                    "{{\"code\":{},\"message\":\"{}\"}}",
                    e.code, e.message
                )),
            });
        }
    }
    outcome
}

/// Route `a2g.tool.undo` with strict LIFO (§5.4).
pub(crate) async fn undo_call(
    broker: &Arc<Broker>,
    controller_conn: &str,
    original_id: RpcId,
    params: ToolUndoParams,
) -> Result<serde_json::Value, RpcError> {
    // Resolve targetInstance (may itself use @focused).
    let canonical = if params.target_instance.contains("/tools/")
        || params.target_instance.contains("/states/")
    {
        broker.resolve_target(&params.target_instance)?.0
    } else if let Ok(uri) = params.target_instance.parse::<A2gUri>() {
        broker
            .resolve_instance(&uri.app_id, &uri.instance_id)
            .ok_or_else(|| {
                RpcError::element_not_mounted(format!(
                    "unknown instance {}",
                    params.target_instance
                ))
            })?
    } else {
        params.target_instance.clone()
    };
    {
        let stack = broker
            .undo_stacks
            .get(&canonical)
            .map(|s| s.clone())
            .unwrap_or_default();
        undo::check_undo(&stack, &params.action_id).map_err(RpcError::undo_unavailable)?;
    }
    let app = broker
        .registry
        .get(&canonical)
        .ok_or_else(|| RpcError::instance_disconnected(canonical.clone()))?;
    let _guard = broker.instance_lock(&canonical).lock_owned().await;
    let correlation = format!("corr-{}", &Uuid::new_v4().to_string()[..8]);
    let (tx, rx) = oneshot::channel();
    let app_conn = app.conn_id.clone();
    broker.pending_invokes.insert(
        correlation.clone(),
        crate::broker::PendingInvoke {
            controller_conn: controller_conn.to_string(),
            app_conn: app_conn.clone(),
            original_id: original_id.clone(),
            instance_uri: canonical.clone(),
            responder: Some(tx),
            is_mutating: false,
            started_at: std::time::Instant::now(),
        },
    );
    let fwd = RpcRequest::new(
        correlation.clone(),
        "a2g.tool.undo",
        serde_json::to_value(&params).unwrap(),
    );
    drop(app);
    let line = serde_json::to_string(&fwd).unwrap();
    if !broker.senders.contains_key(&app_conn) {
        broker.pending_invokes.remove(&correlation);
        return Err(RpcError::instance_disconnected(canonical.clone()));
    }
    broker.send_to_conn(&app_conn, line).await;
    let trust = broker.trust_of(controller_conn);
    let outcome = match tokio::time::timeout(Duration::from_secs(30), rx).await {
        Ok(Ok(inner)) => {
            let result = inner?;
            // Pop on success (reverted:true).
            if result
                .get("reverted")
                .and_then(|v| v.as_bool())
                .unwrap_or(false)
            {
                if let Some(mut stack) = broker.undo_stacks.get_mut(&canonical) {
                    stack.pop();
                }
                broker.recording.mark_action_undone(&params.action_id).await;
            }
            Ok(result)
        }
        Ok(Err(_)) => Err(RpcError::instance_disconnected(canonical.clone())),
        Err(_) => {
            broker.pending_invokes.remove(&correlation);
            Err(RpcError::new(
                -32005,
                format!("undo timed out on {canonical}"),
            ))
        }
    };
    let (status, detail) = match &outcome {
        Ok(v) => (
            "completed",
            v.get("reverted").map(|r| r.to_string()).unwrap_or_default(),
        ),
        Err(e) => ("error", format!("{{\"code\":{}}}", e.code)),
    };
    broker.audit_struct(crate::security::audit::AuditEvent {
        timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
        event_type: "tool.undo".into(),
        agent_id: "controller".into(),
        trust_level: trust,
        target_uri: canonical.clone(),
        action_id: Some(params.action_id.clone()),
        visual_mode: None,
        status: Some(status.into()),
        duration_ms: None,
        state_delta: None,
        detail: if detail.is_empty() {
            None
        } else {
            Some(detail)
        },
    });
    outcome
}

async fn dispatch_emit(broker: Arc<Broker>, emit: EventsEmitParams) {
    let topic_uri: Result<A2gUri, _> = emit.topic.parse();
    let Ok(topic_uri) = topic_uri else { return };
    let event = BusEvent {
        topic: emit.topic.clone(),
        timestamp: emit.timestamp,
        payload: emit.payload.clone(),
    };
    let matches: Vec<(String, String, u64)> = broker
        .subs
        .iter()
        .filter(|e| {
            let sub = e.value();
            sub.patterns.iter().any(|p| topic_uri.matches_pattern(p))
        })
        .map(|e| {
            (
                e.key().clone(),
                e.value().owner_conn.clone(),
                e.value().debounce_ms,
            )
        })
        .collect();
    // While frozen (M4.3), buffer everything; resume flushes.
    let paused = broker
        .events_paused
        .load(std::sync::atomic::Ordering::SeqCst);
    if paused {
        for (sub_id, _owner, _deb) in matches {
            broker
                .sub_buffers
                .entry(sub_id)
                .or_default()
                .push(event.clone());
        }
        return;
    }
    for (sub_id, owner_conn, debounce_ms) in matches {
        if debounce_ms == 0 {
            let dispatch = EventsDispatchParams {
                subscription_id: sub_id,
                events: vec![event.clone()],
            };
            if let Ok(line) = serde_json::to_string(&RpcNotification::new(
                "a2g.events.dispatch",
                serde_json::to_value(dispatch).unwrap(),
            )) {
                broker.send_to_conn(&owner_conn, line).await;
            }
        } else {
            broker
                .sub_buffers
                .entry(sub_id.clone())
                .or_default()
                .push(event.clone());
            let already = broker
                .sub_timer_active
                .get(&sub_id)
                .map(|v| *v)
                .unwrap_or(false);
            if !already {
                broker.sub_timer_active.insert(sub_id.clone(), true);
                let b = broker.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(debounce_ms)).await;
                    // Frozen while waiting: keep buffered for resume flush.
                    if b.events_paused.load(std::sync::atomic::Ordering::SeqCst) {
                        b.sub_timer_active.insert(sub_id.clone(), false);
                        return;
                    }
                    // Atomic take: a single get_mut so events arriving between
                    // read and clear are not lost.
                    let events = b
                        .sub_buffers
                        .get_mut(&sub_id)
                        .map(|mut buf| std::mem::take(&mut *buf))
                        .unwrap_or_default();
                    b.sub_timer_active.insert(sub_id.clone(), false);
                    if events.is_empty() {
                        return;
                    }
                    let dispatch = EventsDispatchParams {
                        subscription_id: sub_id.clone(),
                        events,
                    };
                    if let Ok(line) = serde_json::to_string(&RpcNotification::new(
                        "a2g.events.dispatch",
                        serde_json::to_value(dispatch).unwrap(),
                    )) {
                        b.send_to_conn(&owner_conn, line).await;
                    }
                });
            }
        }
    }
}

/// Flush events buffered while the broker was frozen (M4.3 resume path).
/// Each subscription with buffered events gets one coalesced dispatch.
pub async fn flush_paused_events(broker: &Arc<Broker>) {
    let subs: Vec<(String, String)> = broker
        .subs
        .iter()
        .map(|e| (e.key().clone(), e.value().owner_conn.clone()))
        .collect();
    for (sub_id, owner_conn) in subs {
        let events = broker
            .sub_buffers
            .get_mut(&sub_id)
            .map(|mut buf| std::mem::take(&mut *buf))
            .unwrap_or_default();
        if events.is_empty() {
            continue;
        }
        broker.sub_timer_active.insert(sub_id.clone(), false);
        let dispatch = EventsDispatchParams {
            subscription_id: sub_id,
            events,
        };
        if let Ok(line) = serde_json::to_string(&RpcNotification::new(
            "a2g.events.dispatch",
            serde_json::to_value(dispatch).unwrap(),
        )) {
            broker.send_to_conn(&owner_conn, line).await;
        }
    }
}

/// Cleanup after a connection drops: purge app registration, fail pending
/// calls with `-32005`, broadcast `session.disconnected`.
pub async fn on_disconnect(broker: Arc<Broker>, conn_id: &str) {
    broker.senders.remove(conn_id);
    broker.last_seen.remove(conn_id);
    broker.conn_trust.remove(conn_id);
    // Subscriptions owned by this connection are dropped.
    let owned: Vec<String> = broker
        .subs
        .iter()
        .filter(|e| e.value().owner_conn == conn_id)
        .map(|e| e.key().clone())
        .collect();
    for s in owned {
        broker.subs.remove(&s);
        broker.sub_buffers.remove(&s);
        broker.sub_timer_active.remove(&s);
    }
    // If this was an app connection, purge it — but ONLY when this socket
    // still owns the registration. A newer socket may have re-registered the
    // same canonical instance (WS reconnect); purging on the stale socket's
    // disconnect would orphan the live owner: `apps ls` empty + `-32005` on
    // invoke while `events.emit` keeps flowing.
    let instance = broker.conn_to_instance.remove(conn_id).map(|(_, v)| v);
    if let Some(canonical) = instance {
        let owned = broker
            .registry
            .get(&canonical)
            .map(|a| a.conn_id == conn_id)
            .unwrap_or(false);
        if !owned {
            return;
        }
        broker.registry.remove(&canonical);
        broker.undo_stacks.remove(&canonical);
        // Drop stale focus pointers at the disconnected instance.
        let dropped_focus: Vec<String> = broker
            .focus
            .iter()
            .filter(|e| e.value() == &canonical)
            .map(|e| e.key().clone())
            .collect();
        for app_id in dropped_focus {
            broker.focus.remove(&app_id);
        }
        broker.notify_mcp_list_changed();
        // Fail pending invokes targeting it.
        let pending: Vec<(String, crate::broker::PendingInvoke)> = broker
            .pending_invokes
            .iter()
            .filter(|e| e.value().instance_uri == canonical)
            .map(|e| {
                (
                    e.key().clone(),
                    crate::broker::PendingInvoke {
                        controller_conn: e.value().controller_conn.clone(),
                        app_conn: e.value().app_conn.clone(),
                        original_id: e.value().original_id.clone(),
                        instance_uri: e.value().instance_uri.clone(),
                        responder: None,
                        is_mutating: false,
                        started_at: e.value().started_at,
                    },
                )
            })
            .collect();
        for (corr, p) in pending {
            broker.pending_invokes.remove(&corr);
            let err = RpcError::instance_disconnected(canonical.clone());
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "tool.result".into(),
                agent_id: "broker".into(),
                trust_level: "broker".into(),
                target_uri: canonical.clone(),
                action_id: None,
                visual_mode: None,
                status: Some("cancelled".into()),
                duration_ms: None,
                state_delta: None,
                detail: Some("{\"code\":-32005}".into()),
            });
            let out = RpcResponse {
                jsonrpc: "2.0".into(),
                id: p.original_id,
                result: None,
                error: Some(err),
            };
            if let Ok(line) = serde_json::to_string(&out) {
                broker.send_to_conn(&p.controller_conn, line).await;
            }
        }
        // Broadcast session.disconnected to matching subscribers.
        if let Ok(uri) = format!("{canonical}/events/session.disconnected").parse::<A2gUri>() {
            let _ = uri;
            let emit = EventsEmitParams {
                topic: format!("{canonical}/events/session.disconnected"),
                timestamp: chrono::Utc::now().timestamp_millis(),
                payload: serde_json::json!({"instance": canonical}),
            };
            dispatch_emit(broker.clone(), emit).await;
        }
    }
}

/// Forward `a2g.ui.locate` to the resolved host app with strict 500ms timeout (§11.1).
pub async fn locate_ui(
    broker: &Arc<Broker>,
    target: &str,
    arguments: Option<serde_json::Value>,
    scroll_into_view: bool,
) -> Result<UiLocateResult, RpcError> {
    let parsed_uri: A2gUri = target
        .parse()
        .map_err(|e| RpcError::element_not_mounted(format!("bad target uri: {e}")))?;
    let canonical = broker
        .resolve_instance(&parsed_uri.app_id, &parsed_uri.instance_id)
        .ok_or_else(|| {
            RpcError::element_not_mounted(format!("no focused instance for {}", parsed_uri.app_id))
        })?;
    let app = broker
        .registry
        .get(&canonical)
        .ok_or_else(|| RpcError::instance_disconnected(canonical.clone()))?;
    let app_conn = app.conn_id.clone();
    drop(app);

    if !broker.senders.contains_key(&app_conn) {
        return Err(RpcError::instance_disconnected(canonical));
    }

    let concrete_target = format!(
        "{canonical}/{}/{}",
        parsed_uri.namespace, parsed_uri.identifier
    );
    let loc_id = format!("loc-{}", &Uuid::new_v4().to_string()[..8]);
    let (tx, rx) = oneshot::channel();
    broker.pending_locates.insert(loc_id.clone(), tx);

    let req = RpcRequest::new(
        loc_id.clone(),
        "a2g.ui.locate",
        serde_json::to_value(UiLocateParams {
            target: concrete_target,
            arguments,
            scroll_into_view,
        })
        .unwrap(),
    );
    if let Ok(line) = serde_json::to_string(&req) {
        broker.send_to_conn(&app_conn, line).await;
    }

    match tokio::time::timeout(Duration::from_millis(500), rx).await {
        Ok(Ok(res)) => res,
        Ok(Err(_)) => Err(RpcError::instance_disconnected(canonical)),
        Err(_) => {
            broker.pending_locates.remove(&loc_id);
            // §11.1: timeout means "no resolvable visual target", not a dead app.
            // Return `-32001 ElementNotMounted` so callers don't confuse it with `-32005`.
            Err(RpcError::element_not_mounted(format!(
                "a2g.ui.locate timed out (500ms) on {canonical}"
            )))
        }
    }
}

async fn cursor_gesture(broker: &Arc<Broker>, conn_id: &str, id: RpcId, params: serde_json::Value) {
    if broker.is_frozen() {
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    if is_app_conn(broker, conn_id) {
        reply(
            broker,
            conn_id,
            id,
            Err(RpcError::permission_denied(
                "apps cannot drive controller cursor gestures",
            )),
        )
        .await;
        return;
    }
    let parsed: Result<CursorGestureParams, _> = serde_json::from_value(params);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    let agent_id = parsed
        .agent_id
        .clone()
        .unwrap_or_else(|| "controller".to_string());
    let target_label = parsed.target.clone().unwrap_or_else(|| "rect".to_string());
    match crate::cursor::execute_gesture(broker, parsed, true).await {
        Ok(res) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "cursor.gesture".into(),
                agent_id,
                trust_level: broker.trust_of(conn_id),
                target_uri: target_label,
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: Some(res.duration_ms),
                state_delta: None,
                detail: Some(format!("{{\"performed\":{}}}", res.performed)),
            });
            reply(broker, conn_id, id, Ok(serde_json::to_value(res).unwrap())).await;
        }
        Err(e) => {
            reply(broker, conn_id, id, Err(e)).await;
        }
    }
}

fn deny_recording_caller(broker: &Broker, conn_id: &str) -> Option<RpcError> {
    if is_app_conn(broker, conn_id) || broker.trust_of(conn_id) == "unattested_ws" {
        Some(RpcError::permission_denied(
            "unattested_ws or app clients cannot invoke a2g.recording.*",
        ))
    } else {
        None
    }
}

async fn recording_start(
    broker: &Arc<Broker>,
    conn_id: &str,
    id: RpcId,
    params: serde_json::Value,
) {
    if broker.is_frozen() {
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    if let Some(err) = deny_recording_caller(broker, conn_id) {
        reply(broker, conn_id, id, Err(err)).await;
        return;
    }
    let parsed: Result<RecordingStartParams, _> = serde_json::from_value(params);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    let output_path = parsed.output_path.clone();
    match broker.recording.start(parsed).await {
        Ok(res) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "recording.start".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: output_path,
                action_id: Some(res.recording_id.clone()),
                visual_mode: None,
                status: Some("started".into()),
                duration_ms: None,
                state_delta: None,
                detail: None,
            });
            reply(broker, conn_id, id, Ok(serde_json::to_value(res).unwrap())).await;
        }
        Err(e) => reply(broker, conn_id, id, Err(e)).await,
    }
}

async fn recording_mark_chapter(
    broker: &Arc<Broker>,
    conn_id: &str,
    id: RpcId,
    params: serde_json::Value,
) {
    if broker.is_frozen() {
        reply(broker, conn_id, id, Err(RpcError::emergency_stop())).await;
        return;
    }
    if let Some(err) = deny_recording_caller(broker, conn_id) {
        reply(broker, conn_id, id, Err(err)).await;
        return;
    }
    let parsed: Result<RecordingMarkChapterParams, _> = serde_json::from_value(params);
    let parsed = match parsed {
        Ok(p) => p,
        Err(e) => {
            reply(
                broker,
                conn_id,
                id,
                Err(RpcError::new(-32602, format!("invalid params: {e}"))),
            )
            .await;
            return;
        }
    };
    match broker.recording.mark_chapter(parsed).await {
        Ok(res) => {
            // §12 audit: chapter markers are part of the recording session trail.
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "recording.mark_chapter".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: res.recording_id.clone(),
                action_id: None,
                visual_mode: None,
                status: Some("chapter".into()),
                duration_ms: Some(res.offset_ms),
                state_delta: None,
                detail: Some(format!("{{\"title\":{:?}}}", res.title)),
            });
            reply(broker, conn_id, id, Ok(serde_json::to_value(res).unwrap())).await
        }
        Err(e) => reply(broker, conn_id, id, Err(e)).await,
    }
}

async fn recording_status(broker: &Arc<Broker>, conn_id: &str, id: RpcId) {
    if let Some(err) = deny_recording_caller(broker, conn_id) {
        reply(broker, conn_id, id, Err(err)).await;
        return;
    }
    let res = broker.recording.status().await;
    reply(broker, conn_id, id, Ok(serde_json::to_value(res).unwrap())).await;
}

async fn recording_stop(broker: &Arc<Broker>, conn_id: &str, id: RpcId, params: serde_json::Value) {
    if let Some(err) = deny_recording_caller(broker, conn_id) {
        reply(broker, conn_id, id, Err(err)).await;
        return;
    }
    let parsed: RecordingStopParams = if params.is_null() {
        RecordingStopParams::default()
    } else {
        match serde_json::from_value(params) {
            Ok(p) => p,
            Err(e) => {
                reply(
                    broker,
                    conn_id,
                    id,
                    Err(RpcError::new(-32602, format!("invalid params: {e}"))),
                )
                .await;
                return;
            }
        }
    };
    match broker.recording.stop(parsed).await {
        Ok(res) => {
            broker.audit_struct(crate::security::audit::AuditEvent {
                timestamp: chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true),
                event_type: "recording.stop".into(),
                agent_id: "controller".into(),
                trust_level: broker.trust_of(conn_id),
                target_uri: res.output_path.clone(),
                action_id: None,
                visual_mode: None,
                status: Some("completed".into()),
                duration_ms: Some(res.duration_ms),
                state_delta: None,
                detail: Some(format!(
                    "{{\"trimmedDeadAirMs\":{},\"prunedActionCount\":{}}}",
                    res.trimmed_dead_air_ms, res.pruned_action_count
                )),
            });
            reply(broker, conn_id, id, Ok(serde_json::to_value(res).unwrap())).await;
        }
        Err(e) => reply(broker, conn_id, id, Err(e)).await,
    }
}
