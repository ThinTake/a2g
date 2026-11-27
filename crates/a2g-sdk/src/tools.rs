//! Typed Tool abstractions and execution context (§5.3, §5.5, §8.3).

use std::sync::Arc;
use tokio_util::sync::CancellationToken;

use a2g_protocol::manifest::{GuiToolSchema, VisualMode};
use a2g_protocol::methods::ToolProgressParams;

use crate::error::A2gSdkError;
use crate::undo::UndoAction;

/// Trait implemented by tool structs (can be derived via `#[derive(A2gTool)]`).
pub trait A2gToolMeta {
    fn tool_name() -> &'static str;
    fn tool_schema() -> GuiToolSchema;
}

/// Execution context passed to every tool invocation.
#[derive(Clone)]
pub struct ToolExecutionContext {
    pub request_id: String,
    pub cancellation_token: CancellationToken,
    pub visual_mode: VisualMode,
    pub reason: Option<String>,
    pub(crate) progress_tx: Option<tokio::sync::mpsc::UnboundedSender<ToolProgressParams>>,
}

impl ToolExecutionContext {
    /// Stream progress update to the broker during execution (§5.5).
    pub fn report_progress(&self, progress: f64, message: Option<String>, job_id: Option<String>) {
        if let Some(ref tx) = self.progress_tx {
            let p = ToolProgressParams {
                request_id: self.request_id.clone(),
                job_id,
                progress,
                message,
            };
            let _ = tx.send(p);
        }
    }

    /// Check if tool execution has been cancelled (e.g., Emergency Stop or a2g.tool.cancel).
    pub fn is_cancelled(&self) -> bool {
        self.cancellation_token.is_cancelled()
    }
}

/// Result returned by a tool handler.
pub struct ToolOutput {
    pub data: serde_json::Value,
    pub undo: Option<UndoAction>,
    pub job_id: Option<String>,
    pub completion_topic: Option<String>,
}

impl ToolOutput {
    pub fn json(data: impl serde::Serialize) -> Result<Self, A2gSdkError> {
        Ok(Self {
            data: serde_json::to_value(data)?,
            undo: None,
            job_id: None,
            completion_topic: None,
        })
    }

    pub fn with_undo(mut self, undo: UndoAction) -> Self {
        self.undo = Some(undo);
        self
    }

    pub fn async_job(job_id: impl Into<String>, completion_topic: Option<String>) -> Self {
        Self {
            data: serde_json::Value::Null,
            undo: None,
            job_id: Some(job_id.into()),
            completion_topic,
        }
    }
}

/// Asynchronous Tool handler trait.
#[async_trait::async_trait]
pub trait A2gToolHandler: Send + Sync + 'static {
    fn schema(&self) -> GuiToolSchema;
    async fn execute(
        &self,
        args: serde_json::Value,
        ctx: ToolExecutionContext,
    ) -> Result<ToolOutput, A2gSdkError>;
}

/// Wraps an async closure or function as an `A2gToolHandler`.
pub struct FnTool<F> {
    schema: GuiToolSchema,
    func: F,
}

impl<F> FnTool<F> {
    pub fn new(schema: GuiToolSchema, func: F) -> Self {
        Self { schema, func }
    }
}

#[async_trait::async_trait]
impl<F, Fut> A2gToolHandler for FnTool<F>
where
    F: Fn(serde_json::Value, ToolExecutionContext) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = Result<ToolOutput, A2gSdkError>> + Send + 'static,
{
    fn schema(&self) -> GuiToolSchema {
        self.schema.clone()
    }

    async fn execute(
        &self,
        args: serde_json::Value,
        ctx: ToolExecutionContext,
    ) -> Result<ToolOutput, A2gSdkError> {
        (self.func)(args, ctx).await
    }
}

/// Type-erased registered tool.
pub type RegisteredTool = Arc<dyn A2gToolHandler>;
