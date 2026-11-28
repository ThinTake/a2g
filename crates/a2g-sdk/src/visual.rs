//! Trait-based Visual Synchronizer interface (§8, §11.2).
//!
//! Allows native UI toolkits (egui, Iced, Slint, Rune, Tauri) to hook highlight animations,
//! reason banners, confirmation prompts, and preemption into their own render loops.

use std::sync::Arc;
use tokio_util::sync::CancellationToken;

use a2g_protocol::manifest::{CapabilityTier, SurfacePolicy, VisualMode};

use crate::error::A2gSdkError;

/// Decision from an interactive confirmation overlay (§8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmDecision {
    Approved,
    Rejected,
}

/// Decision from a step-by-step approval overlay (§8.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StepDecision {
    Next,
    Cancelled,
}

/// Context passed to visual renderer methods.
#[derive(Clone)]
pub struct VisualContext {
    pub request_id: String,
    pub target_uri: String,
    pub tool_name: String,
    pub reason: Option<String>,
    pub visual_mode: VisualMode,
    pub tier: CapabilityTier,
    pub surface_policy: Option<SurfacePolicy>,
    /// Token triggered if the user provides input during telegraphing.
    pub preemption_token: CancellationToken,
}

/// Native visual synchronizer trait.
#[async_trait::async_trait]
pub trait A2gVisualRenderer: Send + Sync + 'static {
    /// Renders highlight ring and reason pill for ~250ms telegraph window (§8.2).
    async fn telegraph(&self, ctx: &VisualContext) -> Result<(), A2gSdkError>;

    /// Displays Approve / Reject modal for confirm visual mode or destructive tier (§8.1, §11.2).
    async fn confirm(&self, ctx: &VisualContext) -> Result<ConfirmDecision, A2gSdkError>;

    /// Displays Next Step / Cancel modal for step_by_step visual mode (§8.1).
    async fn step_by_step(&self, ctx: &VisualContext) -> Result<StepDecision, A2gSdkError>;

    /// Displays the 4-second post-execution Undo toast (§8.2 step 6).
    fn show_undo_toast(&self, action_id: &str, description: &str);

    /// Dismisses active visual highlights or popovers for a request.
    fn cancel_visual(&self, request_id: &str);

    /// Resolves global screen-space `LogicalRect` geometry for `a2g.ui.locate` (§11.1, v0.3.0).
    async fn locate(
        &self,
        _target_uri: &str,
        _arguments: Option<&serde_json::Value>,
        _scroll_into_view: bool,
    ) -> Result<a2g_protocol::UiLocateResult, A2gSdkError> {
        Ok(a2g_protocol::UiLocateResult {
            target_rect: None,
            cursor_hint: None,
            reason: Some("no_visual_target".to_string()),
        })
    }
}

/// Default visual renderer for non-GUI headless processes, background workers, and testing.
#[derive(Debug, Clone, Default)]
pub struct HeadlessVisualRenderer {
    pub auto_confirm: bool,
}

impl HeadlessVisualRenderer {
    pub fn new() -> Self {
        Self { auto_confirm: true }
    }
}

#[async_trait::async_trait]
impl A2gVisualRenderer for HeadlessVisualRenderer {
    async fn telegraph(&self, ctx: &VisualContext) -> Result<(), A2gSdkError> {
        tracing::debug!(
            request_id = %ctx.request_id,
            target = %ctx.target_uri,
            reason = ?ctx.reason,
            "Headless visual telegraph"
        );
        Ok(())
    }

    async fn confirm(&self, ctx: &VisualContext) -> Result<ConfirmDecision, A2gSdkError> {
        tracing::info!(
            request_id = %ctx.request_id,
            target = %ctx.target_uri,
            "Headless visual confirm: approved"
        );
        if self.auto_confirm {
            Ok(ConfirmDecision::Approved)
        } else {
            Ok(ConfirmDecision::Rejected)
        }
    }

    async fn step_by_step(&self, ctx: &VisualContext) -> Result<StepDecision, A2gSdkError> {
        tracing::info!(
            request_id = %ctx.request_id,
            target = %ctx.target_uri,
            "Headless visual step_by_step: next"
        );
        Ok(StepDecision::Next)
    }

    fn show_undo_toast(&self, action_id: &str, description: &str) {
        tracing::debug!(action_id, description, "Headless visual undo toast");
    }

    fn cancel_visual(&self, request_id: &str) {
        tracing::debug!(request_id, "Headless visual cancel");
    }
}

pub type DynVisualRenderer = Arc<dyn A2gVisualRenderer>;
