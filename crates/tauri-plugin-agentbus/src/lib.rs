//! Official Tauri v2 plugin for AgentBus & A2G Protocol (§10, §13).
//!
//! Exposes native window management, bidirectional webview capability multiplexing,
//! and direct access to Tauri's `WebviewWindow` handles.

pub mod bridge;
pub mod commands;
pub mod window_adapter;

pub use bridge::WebviewBridge;
pub use window_adapter::TauriWindowAdapter;

use a2g_sdk::A2gClient;
use std::sync::Arc;
use tauri::plugin::{Builder as PluginBuilder, TauriPlugin};
use tauri::{Manager, Runtime, WindowEvent};

pub struct Builder {
    pub app_id: String,
    pub instance_id: String,
    pub app_name: Option<String>,
    pub endpoint: Option<String>,
    pub window_label: String,
}

impl Builder {
    pub fn new(app_id: impl Into<String>, instance_id: impl Into<String>) -> Self {
        Self {
            app_id: app_id.into(),
            instance_id: instance_id.into(),
            app_name: None,
            endpoint: None,
            window_label: "main".to_string(),
        }
    }

    pub fn app_name(mut self, name: impl Into<String>) -> Self {
        self.app_name = Some(name.into());
        self
    }

    pub fn endpoint(mut self, endpoint: impl Into<String>) -> Self {
        self.endpoint = Some(endpoint.into());
        self
    }

    pub fn window_label(mut self, label: impl Into<String>) -> Self {
        self.window_label = label.into();
        self
    }

    pub fn build<R: Runtime>(self) -> TauriPlugin<R> {
        let app_id = self.app_id;
        let instance_id = self.instance_id;
        let app_name = self.app_name;
        let endpoint = self.endpoint;
        let window_label = self.window_label;
        let target_window_label = window_label.clone();

        PluginBuilder::<R>::new("agentbus")
            .invoke_handler(tauri::generate_handler![
                commands::register_webview_tools,
                commands::register_webview_states,
                commands::emit_webview_delta,
                commands::emit_webview_event,
                commands::complete_tool_invoke,
                commands::complete_ui_locate,
                commands::get_session_info,
            ])
            .setup(move |app, _api| {
                let mut client_builder = A2gClient::builder(&app_id, &instance_id);
                if let Some(ref name) = app_name {
                    client_builder = client_builder.app_name(name);
                }
                if let Some(ref ep) = endpoint {
                    client_builder = client_builder.endpoint(ep);
                }
                let client = client_builder.build();

                // Attach window delegate & bidirectional bridge
                let adapter = Arc::new(TauriWindowAdapter::new(app.clone(), window_label.clone()));
                let bridge = WebviewBridge::new(app.clone(), window_label.clone(), client.clone());
                let bridge_arc = Arc::new(bridge.clone());
                let client_delegate = client.clone();
                tauri::async_runtime::block_on(async move {
                    client_delegate.set_window_delegate(adapter).await;
                    client_delegate.set_locate_delegate(bridge_arc).await;
                });

                app.manage(bridge);
                app.manage(client.clone());

                // Connect to abusd in background
                let client_conn = client.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(e) = client_conn.connect().await {
                        tracing::warn!("AgentBus IPC connection ended: {e}");
                    }
                });

                Ok(())
            })
            .on_window_ready(move |window| {
                if window.label() == target_window_label {
                    let app = window.app_handle().clone();
                    if let Some(client_state) = app.try_state::<A2gClient>() {
                        let client_events = client_state.inner().clone();
                        window.on_window_event(move |event| match event {
                            WindowEvent::Focused(focused) => {
                                let c = client_events.clone();
                                let f = *focused;
                                tauri::async_runtime::spawn(async move {
                                    let now = std::time::SystemTime::now()
                                        .duration_since(std::time::UNIX_EPOCH)
                                        .map(|d| d.as_millis() as i64)
                                        .unwrap_or(0);
                                    let _ = c
                                        .notify(
                                            "a2g.events.emit",
                                            serde_json::json!({
                                                "topic": format!("{}/events/window.focus_changed", c.canonical_instance_uri()),
                                                "timestamp": now,
                                                "payload": { "focused": f, "timestamp": now }
                                            }),
                                        )
                                        .await;
                                });
                            }
                            WindowEvent::Destroyed => {
                                let c = client_events.clone();
                                tauri::async_runtime::spawn(async move {
                                    c.close().await;
                                });
                            }
                            _ => {}
                        });
                    }
                }
            })
            .build()
    }
}

/// Creates a default AgentBus Tauri plugin instance.
pub fn init<R: Runtime>() -> TauriPlugin<R> {
    Builder::new("tauri.app", "main").build()
}
