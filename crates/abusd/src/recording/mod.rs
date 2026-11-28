//! Hybrid Screen Recording & Timeline Sidecar Engine (§11.4, v0.3.0).

pub mod backend;
pub mod timeline;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use a2g_protocol::{
    CursorRenderMode, DisplayInfo, LogicalRect, RecordingMarkChapterParams,
    RecordingMarkChapterResult, RecordingStartParams, RecordingStartResult, RecordingStatusResult,
    RecordingStopParams, RecordingStopResult, RecordingTimelineSidecar, RpcError, TimelineEvent,
    ToolActionOutcome,
};
use tokio::sync::Mutex;
use uuid::Uuid;

use backend::{CaptureBackend, CaptureHandle, FfmpegCaptureBackend, MockCaptureBackend};

pub struct ActiveRecording {
    pub recording_id: String,
    pub started_at: Instant,
    pub started_at_unix_ms: i64,
    pub display: DisplayInfo,
    pub output_path: PathBuf,
    pub raw_path: PathBuf,
    pub timeline_path: PathBuf,
    pub cursor_render_mode: CursorRenderMode,
    pub auto_zoom: bool,
    pub trim_dead_air: bool,
    pub prune_undone_actions: bool,
    pub fps: u32,
    pub events: Vec<TimelineEvent>,
    /// Last synthetic cursor position in global DIPs for `live_overlay` mode (§11.4).
    /// Updated on every `a2g.cursor.gesture` and 2-phase `a2g.tool.invoke` while
    /// recording. The OS click-through overlay window (when supported) reads this;
    /// on headless/stub platforms it is tracked logically so post-fallback stays exact.
    pub live_cursor: Option<(f64, f64)>,
    pub handle: CaptureHandle,
    pub backend: Arc<dyn CaptureBackend>,
}

/// Manages at most one active recording session on a `Broker`.
pub struct RecordingManager {
    inner: Mutex<Option<ActiveRecording>>,
    default_backend: Mutex<Option<Arc<dyn CaptureBackend>>>,
}

impl Default for RecordingManager {
    fn default() -> Self {
        Self::new()
    }
}

impl RecordingManager {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(None),
            default_backend: Mutex::new(None),
        }
    }

    /// Override the capture backend (used in integration tests).
    pub async fn set_backend(&self, backend: Arc<dyn CaptureBackend>) {
        *self.default_backend.lock().await = Some(backend);
    }

    async fn resolve_backend(&self) -> Arc<dyn CaptureBackend> {
        if let Some(b) = self.default_backend.lock().await.clone() {
            return b;
        }
        if std::env::var("AGENTBUS_RECORD_BACKEND")
            .map(|v| v.eq_ignore_ascii_case("mock"))
            .unwrap_or(false)
        {
            Arc::new(MockCaptureBackend)
        } else {
            Arc::new(FfmpegCaptureBackend)
        }
    }

    pub async fn is_active(&self) -> bool {
        self.inner.lock().await.is_some()
    }

    pub async fn elapsed_ms(&self) -> Option<u64> {
        self.inner
            .lock()
            .await
            .as_ref()
            .map(|s| s.started_at.elapsed().as_millis() as u64)
    }

    pub async fn push_event(&self, event: TimelineEvent) {
        if let Some(ref mut rec) = *self.inner.lock().await {
            rec.events.push(event);
        }
    }

    /// Tracks the live synthetic cursor for `cursorRenderMode: "live_overlay"` (§11.4).
    /// Called after every planned gesture / 2-phase animation while recording so a
    /// transparent always-on-top click-through OS overlay (where supported) can mirror
    /// the cursor in real time. Headless/stub platforms keep the logical position so
    /// the timeline sidecar stays exact even without an OS window.
    pub async fn update_live_cursor(&self, pos: (f64, f64)) {
        if let Some(ref mut rec) = *self.inner.lock().await {
            if rec.cursor_render_mode == CursorRenderMode::LiveOverlay {
                rec.live_cursor = Some(pos);
            }
        }
    }

    /// Current live-overlay cursor in global DIPs, if a `live_overlay` session is active.
    pub async fn live_cursor_pos(&self) -> Option<(f64, f64)> {
        self.inner.lock().await.as_ref().and_then(|r| r.live_cursor)
    }

    /// Marks any recorded `ToolAction` with matching `action_id` as `Undone` (§11.4).
    pub async fn mark_action_undone(&self, action_id: &str) {
        if let Some(ref mut rec) = *self.inner.lock().await {
            for ev in rec.events.iter_mut().rev() {
                if let TimelineEvent::ToolAction {
                    action_id: aid,
                    outcome,
                    ..
                } = ev
                {
                    if aid == action_id {
                        *outcome = ToolActionOutcome::Undone;
                        break;
                    }
                }
            }
        }
    }

    pub async fn start(
        &self,
        params: RecordingStartParams,
    ) -> Result<RecordingStartResult, RpcError> {
        let mut guard = self.inner.lock().await;
        if guard.is_some() {
            return Err(RpcError::recording_failed(
                "recording session already active",
            ));
        }

        let display = pick_recording_display(params.display_id.as_deref());
        let output_path = PathBuf::from(&params.output_path);
        let raw_path = derive_raw_path(&output_path);
        let timeline_path = derive_timeline_path(&output_path);
        let cursor_render_mode = params
            .cursor_render_mode
            .unwrap_or(CursorRenderMode::PostComposite);
        let fps = params.fps.unwrap_or(60).clamp(15, 120);
        let backend = self.resolve_backend().await;

        let handle = backend
            .start_capture(&display, &raw_path, &output_path, fps)
            .await?;

        let recording_id = format!("rec-{}", &Uuid::new_v4().to_string()[..8]);
        let started_at_unix_ms = chrono::Utc::now().timestamp_millis();

        let res = RecordingStartResult {
            recording_id: recording_id.clone(),
            started_at_unix_ms,
            display: display.clone(),
            output_path: output_path.to_string_lossy().to_string(),
            cursor_render_mode,
        };

        *guard = Some(ActiveRecording {
            recording_id,
            started_at: Instant::now(),
            started_at_unix_ms,
            display,
            output_path,
            raw_path,
            timeline_path,
            cursor_render_mode,
            auto_zoom: params.auto_zoom,
            trim_dead_air: params.trim_dead_air,
            prune_undone_actions: params.prune_undone_actions,
            fps,
            events: Vec::new(),
            live_cursor: None,
            handle,
            backend,
        });

        Ok(res)
    }

    pub async fn mark_chapter(
        &self,
        params: RecordingMarkChapterParams,
    ) -> Result<RecordingMarkChapterResult, RpcError> {
        let mut guard = self.inner.lock().await;
        let rec = guard
            .as_mut()
            .ok_or_else(|| RpcError::recording_failed("no active recording session"))?;
        let offset_ms = params
            .offset_ms
            .unwrap_or_else(|| rec.started_at.elapsed().as_millis() as u64);
        rec.events.push(TimelineEvent::Chapter {
            offset_ms,
            title: params.title.clone(),
        });
        Ok(RecordingMarkChapterResult {
            recording_id: rec.recording_id.clone(),
            offset_ms,
            title: params.title,
        })
    }

    pub async fn status(&self) -> RecordingStatusResult {
        let guard = self.inner.lock().await;
        match guard.as_ref() {
            Some(rec) => {
                let chapters = rec
                    .events
                    .iter()
                    .filter(|e| matches!(e, TimelineEvent::Chapter { .. }))
                    .count();
                RecordingStatusResult {
                    active: true,
                    recording_id: Some(rec.recording_id.clone()),
                    elapsed_ms: Some(rec.started_at.elapsed().as_millis() as u64),
                    output_path: Some(rec.output_path.to_string_lossy().to_string()),
                    event_count: Some(rec.events.len()),
                    chapter_count: Some(chapters),
                }
            }
            None => RecordingStatusResult {
                active: false,
                recording_id: None,
                elapsed_ms: None,
                output_path: None,
                event_count: None,
                chapter_count: None,
            },
        }
    }

    pub async fn stop(&self, params: RecordingStopParams) -> Result<RecordingStopResult, RpcError> {
        let rec = {
            let mut guard = self.inner.lock().await;
            let Some(current) = guard.as_ref() else {
                return Err(RpcError::recording_failed("no active recording session"));
            };
            if let Some(ref want) = params.recording_id {
                if want != &current.recording_id {
                    return Err(RpcError::recording_failed(format!(
                        "recordingId mismatch (active {}, got {want})",
                        current.recording_id
                    )));
                }
            }
            guard.take().unwrap()
        };

        let raw_duration_ms = (rec.started_at.elapsed().as_millis() as u64).max(1);
        let plan = timeline::compute_assembly_plan(
            raw_duration_ms,
            &rec.events,
            rec.trim_dead_air,
            rec.prune_undone_actions,
        );

        let sidecar = RecordingTimelineSidecar {
            recording_id: rec.recording_id.clone(),
            started_at_unix_ms: rec.started_at_unix_ms,
            display: rec.display.clone(),
            fps: rec.fps,
            events: rec.events.clone(),
        };

        rec.backend
            .stop_and_assemble(
                rec.handle,
                &rec.output_path,
                &rec.timeline_path,
                &sidecar,
                &plan,
                rec.cursor_render_mode,
                rec.auto_zoom,
            )
            .await?;

        Ok(RecordingStopResult {
            output_path: rec.output_path.to_string_lossy().to_string(),
            timeline_path: rec.timeline_path.to_string_lossy().to_string(),
            duration_ms: plan.final_duration_ms,
            trimmed_dead_air_ms: plan.trimmed_dead_air_ms,
            pruned_action_count: plan.pruned_action_count,
        })
    }
}

fn pick_recording_display(display_id: Option<&str>) -> DisplayInfo {
    let adapter = crate::window::window_adapter();
    if let Ok(displays) = adapter.list_displays() {
        if let Some(want) = display_id {
            if let Some(found) = displays
                .iter()
                .find(|d| d.display_id == want || d.name == want)
            {
                return found.clone();
            }
        }
        if let Some(primary) = displays.iter().find(|d| d.is_primary).or(displays.first()) {
            return primary.clone();
        }
    }
    // Synthetic headless fallback display when OS window adapter is unsupported.
    DisplayInfo {
        display_id: display_id.unwrap_or("display-primary").to_string(),
        name: "HEADLESS".to_string(),
        is_primary: true,
        scale_factor: 1.0,
        bounds: LogicalRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1080.0,
        },
        work_area: LogicalRect {
            x: 0.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        },
    }
}

fn derive_raw_path(output_path: &Path) -> PathBuf {
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("recording");
    let ext = output_path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("mp4");
    output_path.with_file_name(format!("{stem}.raw.{ext}"))
}

fn derive_timeline_path(output_path: &Path) -> PathBuf {
    let stem = output_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");
    if stem.is_empty() {
        output_path.with_file_name("recording.timeline.json")
    } else {
        output_path.with_file_name(format!("{stem}.recording.timeline.json"))
    }
}
