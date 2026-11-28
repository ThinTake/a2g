//! Synthetic cursor engine & gesture coordinator (§11.1–§11.3, v0.3.0).

pub mod engine;

use std::sync::Arc;
use std::time::Duration;

use a2g_protocol::{
    CursorGestureParams, CursorGestureResult, CursorGestureType, SurfacePolicy, TimelineEvent,
};

use crate::broker::router::locate_ui;
use crate::broker::Broker;

/// Execute a standalone `a2g.cursor.gesture` RPC (§11.3).
/// If `target` is a canonical `a2g://` URI and `targetRect`/`fromRect` are omitted,
/// resolves target screen-space geometry via `a2g.ui.locate` (500ms timeout).
pub async fn execute_gesture(
    broker: &Arc<Broker>,
    mut params: CursorGestureParams,
    animate_sleep: bool,
) -> Result<CursorGestureResult, a2g_protocol::RpcError> {
    if let Some(ref target_uri) = params.target.clone() {
        // Ensure target window is visible when animating a live UI element.
        if let Ok((canonical, _)) = broker.resolve_target(target_uri) {
            crate::window::apply_surface_policy(
                broker,
                &canonical,
                Some(SurfacePolicy::EnsureVisible),
            );
        }
        if params.target_rect.is_none() && params.from_rect.is_none() {
            let located = locate_ui(broker, target_uri, None, true).await?;
            match located.target_rect {
                Some(r) => {
                    params.target_rect = Some(r);
                    if params.cursor_hint.is_none() {
                        params.cursor_hint = located.cursor_hint;
                    }
                }
                None => {
                    return Ok(CursorGestureResult {
                        performed: false,
                        gesture: params.gesture,
                        target_rect: None,
                        to_rect: None,
                        duration_ms: 0,
                        keyframes: vec![],
                    });
                }
            }
        }
    }

    let start_pos = *broker.last_cursor_pos.lock().await;
    let planned = engine::plan_gesture(start_pos, &params, 60)?;

    // §11.3: `gesture: "none"` is a no-op probe — never sleep, move, or pollute the timeline.
    if params.gesture == CursorGestureType::None {
        return Ok(CursorGestureResult {
            performed: false,
            gesture: params.gesture,
            target_rect: planned.target_rect,
            to_rect: planned.to_rect,
            duration_ms: 0,
            keyframes: vec![],
        });
    }

    let offset_start = broker.recording.elapsed_ms().await;
    if animate_sleep && planned.duration_ms > 0 {
        tokio::time::sleep(Duration::from_millis(planned.duration_ms)).await;
    }
    let offset_end = broker
        .recording
        .elapsed_ms()
        .await
        .map(|e| e.max(offset_start.unwrap_or(0) + planned.duration_ms));

    *broker.last_cursor_pos.lock().await = planned.end_pos;
    // Mirror to the live click-through overlay when recording with `live_overlay` (§11.4).
    broker.recording.update_live_cursor(planned.end_pos).await;

    if let (Some(start_ms), Some(end_ms), Some(rect)) =
        (offset_start, offset_end, planned.target_rect.clone())
    {
        broker
            .recording
            .push_event(TimelineEvent::CursorGesture {
                start_offset_ms: start_ms,
                end_offset_ms: end_ms,
                gesture: params.gesture,
                target_rect: rect,
                to_rect: planned.to_rect.clone(),
                ink_trail: params.ink_trail,
                reason: params.reason.clone(),
            })
            .await;
    }

    Ok(CursorGestureResult {
        performed: params.gesture != CursorGestureType::None,
        gesture: params.gesture,
        target_rect: planned.target_rect,
        to_rect: planned.to_rect,
        duration_ms: planned.duration_ms,
        keyframes: planned.keyframes,
    })
}
