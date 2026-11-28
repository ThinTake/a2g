//! Native-to-Webview bridge and capability multiplexer (§5.2, §8.2, §13).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, Runtime, WebviewWindow};
use tokio::sync::{oneshot, Mutex};

use a2g_protocol::manifest::GuiToolSchema;
use a2g_protocol::{UiLocateParams, UiLocateResult};
use a2g_sdk::client::UiLocateDelegate;
use a2g_sdk::error::A2gSdkError;
use a2g_sdk::tools::{A2gToolHandler, ToolExecutionContext, ToolOutput};
use a2g_sdk::A2gClient;

type PendingMap =
    Arc<Mutex<HashMap<String, oneshot::Sender<Result<ToolInvocationReply, A2gSdkError>>>>>;
type PendingLocateMap =
    Arc<Mutex<HashMap<String, oneshot::Sender<Result<UiLocateResult, A2gSdkError>>>>>;

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ToolInvocationReply {
    pub data: serde_json::Value,
    pub undo_available: bool,
}

static LOCATE_SEQ: AtomicU64 = AtomicU64::new(1);

pub struct WebviewBridge<R: Runtime> {
    app: AppHandle<R>,
    window_label: String,
    client: A2gClient,
    pending_invokes: PendingMap,
    pending_locates: PendingLocateMap,
}

impl<R: Runtime> Clone for WebviewBridge<R> {
    fn clone(&self) -> Self {
        Self {
            app: self.app.clone(),
            window_label: self.window_label.clone(),
            client: self.client.clone(),
            pending_invokes: self.pending_invokes.clone(),
            pending_locates: self.pending_locates.clone(),
        }
    }
}

impl<R: Runtime> WebviewBridge<R> {
    pub fn new(app: AppHandle<R>, window_label: impl Into<String>, client: A2gClient) -> Self {
        Self {
            app,
            window_label: window_label.into(),
            client,
            pending_invokes: Arc::new(Mutex::new(HashMap::new())),
            pending_locates: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub fn client(&self) -> &A2gClient {
        &self.client
    }

    pub fn window(&self) -> Option<WebviewWindow<R>> {
        self.app.get_webview_window(&self.window_label)
    }

    /// Mounts webview tools into the shared instance session.
    pub async fn register_webview_tools(&self, tools: Vec<GuiToolSchema>) {
        for schema in tools {
            let proxy = WebviewProxyTool {
                schema,
                app: self.app.clone(),
                window_label: self.window_label.clone(),
                pending: self.pending_invokes.clone(),
            };
            self.client.register_tool(proxy).await;
        }
    }

    /// Completes an in-flight tool invocation initiated from a broker request.
    pub async fn complete_tool_invoke(
        &self,
        request_id: &str,
        reply: Result<ToolInvocationReply, A2gSdkError>,
    ) -> Result<(), A2gSdkError> {
        let mut map = self.pending_invokes.lock().await;
        if let Some(tx) = map.remove(request_id) {
            let _ = tx.send(reply);
            Ok(())
        } else {
            Err(A2gSdkError::Internal(format!(
                "No pending invoke found for request {request_id}"
            )))
        }
    }

    /// Completes an in-flight `a2g.ui.locate` request answered by the webview.
    pub async fn complete_ui_locate(
        &self,
        request_id: &str,
        reply: Result<UiLocateResult, A2gSdkError>,
    ) -> Result<(), A2gSdkError> {
        let mut map = self.pending_locates.lock().await;
        if let Some(tx) = map.remove(request_id) {
            let _ = tx.send(reply);
            Ok(())
        } else {
            Ok(())
        }
    }
}

#[async_trait::async_trait]
impl<R: Runtime> UiLocateDelegate for WebviewBridge<R> {
    async fn locate_ui(&self, params: UiLocateParams) -> Result<UiLocateResult, A2gSdkError> {
        let Some(window) = self.window() else {
            return Ok(UiLocateResult {
                target_rect: None,
                cursor_hint: None,
                reason: Some("no_visual_target".to_string()),
            });
        };

        let request_id = format!("loc-{}", LOCATE_SEQ.fetch_add(1, Ordering::Relaxed));
        let (tx, rx) = oneshot::channel();
        self.pending_locates
            .lock()
            .await
            .insert(request_id.clone(), tx);

        let payload = serde_json::json!({
            "requestId": request_id,
            "target": params.target,
            "arguments": params.arguments,
            "scrollIntoView": params.scroll_into_view,
        });

        if window.emit("agentbus://locate-ui", payload).is_err() {
            self.pending_locates.lock().await.remove(&request_id);
            return Ok(UiLocateResult {
                target_rect: None,
                cursor_hint: None,
                reason: Some("no_visual_target".to_string()),
            });
        }

        // Stay inside the broker's 500ms budget (§11.1).
        match tokio::time::timeout(std::time::Duration::from_millis(450), rx).await {
            Ok(Ok(Ok(res))) => Ok(res),
            Ok(Ok(Err(e))) => Err(e),
            _ => {
                self.pending_locates.lock().await.remove(&request_id);
                Ok(UiLocateResult {
                    target_rect: None,
                    cursor_hint: None,
                    reason: Some("no_visual_target".to_string()),
                })
            }
        }
    }
}

/// Tool handler proxy that forwards invocation down into the Webview DOM.
struct WebviewProxyTool<R: Runtime> {
    schema: GuiToolSchema,
    app: AppHandle<R>,
    window_label: String,
    pending: PendingMap,
}

#[async_trait::async_trait]
impl<R: Runtime> A2gToolHandler for WebviewProxyTool<R> {
    fn schema(&self) -> GuiToolSchema {
        self.schema.clone()
    }

    async fn execute(
        &self,
        args: serde_json::Value,
        ctx: ToolExecutionContext,
    ) -> Result<ToolOutput, A2gSdkError> {
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.pending.lock().await;
            pending.insert(ctx.request_id.clone(), tx);
        }

        let window = self
            .app
            .get_webview_window(&self.window_label)
            .ok_or_else(|| {
                A2gSdkError::Internal(format!("Webview window '{}' not found", self.window_label))
            })?;

        let payload = serde_json::json!({
            "requestId": ctx.request_id,
            "target": self.schema.name,
            "arguments": args,
            "visualMode": ctx.visual_mode,
            "reason": ctx.reason,
        });

        if let Err(e) = window.emit("agentbus://invoke-tool", payload) {
            self.pending.lock().await.remove(&ctx.request_id);
            return Err(A2gSdkError::Internal(format!(
                "Failed to forward invoke to webview: {e}"
            )));
        }

        // Listen for cancellation
        let cancel_token = ctx.cancellation_token.clone();
        let cancel_app = self.app.clone();
        let cancel_label = self.window_label.clone();
        let req_id_cancel = ctx.request_id.clone();
        tauri::async_runtime::spawn(async move {
            cancel_token.cancelled().await;
            if let Some(win) = cancel_app.get_webview_window(&cancel_label) {
                let _ = win.emit(
                    "agentbus://cancel-tool",
                    serde_json::json!({ "requestId": req_id_cancel }),
                );
            }
        });

        match rx.await {
            Ok(Ok(reply)) => {
                let mut out = ToolOutput::json(reply.data)?;
                if reply.undo_available {
                    let app_undo = self.app.clone();
                    let label_undo = self.window_label.clone();
                    let tool_name = self.schema.name.clone();
                    let undo_action = Box::new(move || {
                        let app = app_undo.clone();
                        let label = label_undo.clone();
                        let name = tool_name.clone();
                        Box::pin(async move {
                            if let Some(win) = app.get_webview_window(&label) {
                                let _ = win.emit(
                                    "agentbus://undo-tool",
                                    serde_json::json!({ "toolName": name }),
                                );
                            }
                            Ok(())
                        })
                            as futures::future::BoxFuture<'static, Result<(), A2gSdkError>>
                    });
                    out = out.with_undo(undo_action);
                }
                Ok(out)
            }
            Ok(Err(e)) => Err(e),
            Err(_) => Err(A2gSdkError::Internal(
                "Webview dropped tool invocation reply channel".into(),
            )),
        }
    }
}
