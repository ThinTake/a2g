//! Tauri IPC commands exposed to the Webview frontend.

use a2g_protocol::manifest::{GuiToolSchema, StateMountSchema};
use a2g_protocol::methods::{EventsEmitParams, StateDeltaParams, UiLocateResult};
use a2g_protocol::RpcError;
use a2g_sdk::error::A2gSdkError;
use tauri::{command, AppHandle, Manager, Runtime};

use crate::bridge::{ToolInvocationReply, WebviewBridge};

#[command]
pub async fn register_webview_tools<R: Runtime>(
    app: AppHandle<R>,
    tools: Vec<GuiToolSchema>,
) -> Result<(), String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    bridge.register_webview_tools(tools).await;
    Ok(())
}

#[command]
pub async fn register_webview_states<R: Runtime>(
    app: AppHandle<R>,
    states: Vec<StateMountSchema>,
) -> Result<(), String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    let client = bridge.client();
    for s in states {
        let _ = client
            .state_sync
            .register_state(
                &s.uri,
                &s.name,
                s.initial_snapshot,
                Some(s.description),
                Some(s.schema),
            )
            .await;
    }
    client.publish_snapshot().await.map_err(|e| e.to_string())?;
    Ok(())
}

#[command]
pub async fn emit_webview_delta<R: Runtime>(
    app: AppHandle<R>,
    delta: StateDeltaParams,
) -> Result<(), String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    bridge
        .client()
        .notify(
            "a2g.state.delta",
            serde_json::to_value(&delta).map_err(|e| e.to_string())?,
        )
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn emit_webview_event<R: Runtime>(
    app: AppHandle<R>,
    event: EventsEmitParams,
) -> Result<(), String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    bridge
        .client()
        .notify(
            "a2g.events.emit",
            serde_json::to_value(&event).map_err(|e| e.to_string())?,
        )
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn complete_tool_invoke<R: Runtime>(
    app: AppHandle<R>,
    request_id: String,
    data: Option<serde_json::Value>,
    undo_available: Option<bool>,
    error: Option<RpcError>,
) -> Result<(), String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    let reply = match error {
        Some(e) => Err(A2gSdkError::from_rpc_error(&e)),
        None => Ok(ToolInvocationReply {
            data: data.unwrap_or(serde_json::Value::Null),
            undo_available: undo_available.unwrap_or(false),
        }),
    };

    bridge
        .complete_tool_invoke(&request_id, reply)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn complete_ui_locate<R: Runtime>(
    app: AppHandle<R>,
    request_id: String,
    result: Option<UiLocateResult>,
    error: Option<RpcError>,
) -> Result<(), String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    let reply = match error {
        Some(e) => Err(A2gSdkError::from_rpc_error(&e)),
        None => Ok(result.unwrap_or(UiLocateResult {
            target_rect: None,
            cursor_hint: None,
            reason: Some("no_visual_target".to_string()),
        })),
    };

    bridge
        .complete_ui_locate(&request_id, reply)
        .await
        .map_err(|e| e.to_string())
}

#[command]
pub async fn get_session_info<R: Runtime>(app: AppHandle<R>) -> Result<serde_json::Value, String> {
    let bridge = app
        .try_state::<WebviewBridge<R>>()
        .ok_or_else(|| "AgentBus WebviewBridge not initialized".to_string())?;

    let client = bridge.client();
    Ok(serde_json::json!({
        "appId": client.app_id,
        "instanceId": client.instance_id,
        "canonicalInstanceUri": client.canonical_instance_uri(),
    }))
}
