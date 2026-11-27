//! Tauri window adapter routing `a2g.window.*` actions directly through Tauri APIs (§10.1, §10.3).

use a2g_protocol::methods::{WindowConfigureParams, WindowSnapParams};
use a2g_protocol::window::{LogicalRect, SnapZone, WindowLifecycleState};
use a2g_sdk::client::WindowDispatchDelegate;
use a2g_sdk::error::A2gSdkError;
use tauri::{AppHandle, LogicalPosition, LogicalSize, Manager, Runtime, WebviewWindow};

pub fn compute_snap_rect(zone: SnapZone, work_area: &LogicalRect, gap_px: f64) -> LogicalRect {
    match zone {
        SnapZone::LeftHalf => LogicalRect {
            x: work_area.x + gap_px,
            y: work_area.y + gap_px,
            width: (work_area.width / 2.0) - (gap_px * 1.5),
            height: work_area.height - (gap_px * 2.0),
        },
        SnapZone::RightHalf => LogicalRect {
            x: work_area.x + (work_area.width / 2.0) + (gap_px * 0.5),
            y: work_area.y + gap_px,
            width: (work_area.width / 2.0) - (gap_px * 1.5),
            height: work_area.height - (gap_px * 2.0),
        },
        SnapZone::TopHalf => LogicalRect {
            x: work_area.x + gap_px,
            y: work_area.y + gap_px,
            width: work_area.width - (gap_px * 2.0),
            height: (work_area.height / 2.0) - (gap_px * 1.5),
        },
        SnapZone::BottomHalf => LogicalRect {
            x: work_area.x + gap_px,
            y: work_area.y + (work_area.height / 2.0) + (gap_px * 0.5),
            width: work_area.width - (gap_px * 2.0),
            height: (work_area.height / 2.0) - (gap_px * 1.5),
        },
        SnapZone::TopLeft => LogicalRect {
            x: work_area.x + gap_px,
            y: work_area.y + gap_px,
            width: (work_area.width / 2.0) - (gap_px * 1.5),
            height: (work_area.height / 2.0) - (gap_px * 1.5),
        },
        SnapZone::TopRight => LogicalRect {
            x: work_area.x + (work_area.width / 2.0) + (gap_px * 0.5),
            y: work_area.y + gap_px,
            width: (work_area.width / 2.0) - (gap_px * 1.5),
            height: (work_area.height / 2.0) - (gap_px * 1.5),
        },
        SnapZone::BottomLeft => LogicalRect {
            x: work_area.x + gap_px,
            y: work_area.y + (work_area.height / 2.0) + (gap_px * 0.5),
            width: (work_area.width / 2.0) - (gap_px * 1.5),
            height: (work_area.height / 2.0) - (gap_px * 1.5),
        },
        SnapZone::BottomRight => LogicalRect {
            x: work_area.x + (work_area.width / 2.0) + (gap_px * 0.5),
            y: work_area.y + (work_area.height / 2.0) + (gap_px * 0.5),
            width: (work_area.width / 2.0) - (gap_px * 1.5),
            height: (work_area.height / 2.0) - (gap_px * 1.5),
        },
        SnapZone::Center80 => {
            let w = work_area.width * 0.8;
            let h = work_area.height * 0.8;
            LogicalRect {
                x: work_area.x + (work_area.width - w) / 2.0,
                y: work_area.y + (work_area.height - h) / 2.0,
                width: w,
                height: h,
            }
        }
        SnapZone::Center60 => {
            let w = work_area.width * 0.6;
            let h = work_area.height * 0.6;
            LogicalRect {
                x: work_area.x + (work_area.width - w) / 2.0,
                y: work_area.y + (work_area.height - h) / 2.0,
                width: w,
                height: h,
            }
        }
    }
}

pub struct TauriWindowAdapter<R: Runtime> {
    app: AppHandle<R>,
    window_label: String,
}

impl<R: Runtime> TauriWindowAdapter<R> {
    pub fn new(app: AppHandle<R>, window_label: impl Into<String>) -> Self {
        Self {
            app,
            window_label: window_label.into(),
        }
    }

    fn window(&self) -> Result<WebviewWindow<R>, A2gSdkError> {
        self.app
            .get_webview_window(&self.window_label)
            .ok_or_else(|| {
                A2gSdkError::WindowOperationFailed(format!(
                    "Window '{}' not found",
                    self.window_label
                ))
            })
    }
}

#[async_trait::async_trait]
impl<R: Runtime> WindowDispatchDelegate for TauriWindowAdapter<R> {
    async fn handle_window_snap(
        &self,
        params: WindowSnapParams,
    ) -> Result<serde_json::Value, A2gSdkError> {
        let window = self.window()?;
        let gap_px = params.gap_px;
        let work_area = if let Ok(Some(m)) = window.current_monitor() {
            let size = m.size();
            let pos = m.position();
            let scale = m.scale_factor();
            LogicalRect {
                x: pos.x as f64 / scale,
                y: pos.y as f64 / scale,
                width: size.width as f64 / scale,
                height: size.height as f64 / scale,
            }
        } else {
            LogicalRect {
                x: 0.0,
                y: 0.0,
                width: 1920.0,
                height: 1080.0,
            }
        };

        let zone: SnapZone = serde_json::from_value(serde_json::Value::String(params.zone.clone()))
            .unwrap_or(SnapZone::LeftHalf);

        let target_rect = compute_snap_rect(zone, &work_area, gap_px);

        window
            .set_position(LogicalPosition::new(target_rect.x, target_rect.y))
            .map_err(|e| A2gSdkError::WindowOperationFailed(e.to_string()))?;

        window
            .set_size(LogicalSize::new(target_rect.width, target_rect.height))
            .map_err(|e| A2gSdkError::WindowOperationFailed(e.to_string()))?;

        if params.focus {
            let _ = window.set_focus();
        }

        Ok(serde_json::json!({
            "ok": true,
            "rect": target_rect,
            "displayId": params.display_id.unwrap_or_else(|| "display-primary".to_string()),
        }))
    }

    async fn handle_window_configure(
        &self,
        params: WindowConfigureParams,
    ) -> Result<serde_json::Value, A2gSdkError> {
        let window = self.window()?;
        if let Some(ref bounds) = params.bounds {
            window
                .set_position(LogicalPosition::new(bounds.x, bounds.y))
                .map_err(|e| A2gSdkError::WindowOperationFailed(e.to_string()))?;
            window
                .set_size(LogicalSize::new(bounds.width, bounds.height))
                .map_err(|e| A2gSdkError::WindowOperationFailed(e.to_string()))?;
        }

        if let Some(state) = params.state {
            match state {
                WindowLifecycleState::Normal => {
                    let _ = window.unminimize();
                    let _ = window.unmaximize();
                }
                WindowLifecycleState::Minimized => {
                    let _ = window.minimize();
                }
                WindowLifecycleState::Maximized => {
                    let _ = window.maximize();
                }
                WindowLifecycleState::Fullscreen => {
                    let _ = window.set_fullscreen(true);
                }
                _ => {}
            }
        }

        if let Some(always_on_top) = params.always_on_top {
            let _ = window.set_always_on_top(always_on_top);
        }

        if let Some(true) = params.focused {
            let _ = window.set_focus();
        }

        Ok(serde_json::json!({ "ok": true }))
    }
}
