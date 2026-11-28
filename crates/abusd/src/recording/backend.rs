//! Screen capture and post-composite backends for `a2g.recording.*` (§11.4, v0.3.0).

use std::path::{Path, PathBuf};
use std::process::Stdio;

use a2g_protocol::{
    CursorRenderMode, DisplayInfo, LogicalRect, RecordingTimelineSidecar, RpcError, TimelineEvent,
};
use futures::future::BoxFuture;
use tokio::io::AsyncWriteExt;

use crate::recording::timeline::AssemblyPlan;

pub enum CaptureHandle {
    Mock,
    Ffmpeg {
        child: Box<tokio::process::Child>,
        stdin: Option<tokio::process::ChildStdin>,
        raw_path: PathBuf,
    },
}

/// Abstracts live desktop capture (`ffmpeg`) vs deterministic headless test mocks.
pub trait CaptureBackend: Send + Sync + 'static {
    fn start_capture<'a>(
        &'a self,
        display: &'a DisplayInfo,
        raw_path: &'a Path,
        output_path: &'a Path,
        fps: u32,
    ) -> BoxFuture<'a, Result<CaptureHandle, RpcError>>;

    #[allow(clippy::too_many_arguments)]
    fn stop_and_assemble<'a>(
        &'a self,
        handle: CaptureHandle,
        output_path: &'a Path,
        timeline_path: &'a Path,
        sidecar: &'a RecordingTimelineSidecar,
        plan: &'a AssemblyPlan,
        cursor_render_mode: CursorRenderMode,
        auto_zoom: bool,
    ) -> BoxFuture<'a, Result<(), RpcError>>;
}

/// Mock backend used in headless CI tests or when `AGENTBUS_RECORD_BACKEND=mock`.
pub struct MockCaptureBackend;

impl CaptureBackend for MockCaptureBackend {
    fn start_capture<'a>(
        &'a self,
        _display: &'a DisplayInfo,
        raw_path: &'a Path,
        output_path: &'a Path,
        _fps: u32,
    ) -> BoxFuture<'a, Result<CaptureHandle, RpcError>> {
        Box::pin(async move {
            if let Some(parent) = output_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        RpcError::recording_failed(format!("failed to create output dir: {e}"))
                    })?;
                }
            }
            if let Some(parent) = raw_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        RpcError::recording_failed(format!("failed to create raw dir: {e}"))
                    })?;
                }
            }
            Ok(CaptureHandle::Mock)
        })
    }

    fn stop_and_assemble<'a>(
        &'a self,
        _handle: CaptureHandle,
        output_path: &'a Path,
        timeline_path: &'a Path,
        sidecar: &'a RecordingTimelineSidecar,
        _plan: &'a AssemblyPlan,
        _cursor_render_mode: CursorRenderMode,
        _auto_zoom: bool,
    ) -> BoxFuture<'a, Result<(), RpcError>> {
        Box::pin(async move {
            if let Some(parent) = output_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        RpcError::recording_failed(format!("failed to create output dir: {e}"))
                    })?;
                }
            }
            let sidecar_json = serde_json::to_string_pretty(sidecar)
                .map_err(|e| RpcError::recording_failed(format!("sidecar encode error: {e}")))?;
            std::fs::write(timeline_path, sidecar_json + "\n").map_err(|e| {
                RpcError::recording_failed(format!("failed writing timeline sidecar: {e}"))
            })?;
            // Write a minimal placeholder output artifact if missing.
            if !output_path.exists() {
                std::fs::write(output_path, b"A2G_MOCK_RECORDING\n").map_err(|e| {
                    RpcError::recording_failed(format!("failed writing mock video: {e}"))
                })?;
            }
            Ok(())
        })
    }
}

/// Real desktop screen capture + FFmpeg post-assembly backend.
pub struct FfmpegCaptureBackend;

impl CaptureBackend for FfmpegCaptureBackend {
    fn start_capture<'a>(
        &'a self,
        display: &'a DisplayInfo,
        raw_path: &'a Path,
        output_path: &'a Path,
        fps: u32,
    ) -> BoxFuture<'a, Result<CaptureHandle, RpcError>> {
        Box::pin(async move {
            if let Some(parent) = output_path.parent() {
                if !parent.as_os_str().is_empty() {
                    std::fs::create_dir_all(parent).map_err(|e| {
                        RpcError::recording_failed(format!("failed to create output dir: {e}"))
                    })?;
                }
            }
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.arg("-y");
            #[cfg(windows)]
            {
                let px_x = (display.bounds.x * display.scale_factor).round() as i32;
                let px_y = (display.bounds.y * display.scale_factor).round() as i32;
                let px_w = ((display.bounds.width * display.scale_factor).round() as i32).max(2);
                let px_h = ((display.bounds.height * display.scale_factor).round() as i32).max(2);
                // Force even dimensions for libx264 yuv420p.
                let even_w = px_w - (px_w % 2);
                let even_h = px_h - (px_h % 2);
                cmd.args([
                    "-f",
                    "gdigrab",
                    "-framerate",
                    &fps.to_string(),
                    "-draw_mouse",
                    "0",
                    "-offset_x",
                    &px_x.to_string(),
                    "-offset_y",
                    &px_y.to_string(),
                    "-video_size",
                    &format!("{even_w}x{even_h}"),
                    "-i",
                    "desktop",
                ]);
            }
            #[cfg(target_os = "macos")]
            {
                let _ = display;
                cmd.args([
                    "-f",
                    "avfoundation",
                    "-framerate",
                    &fps.to_string(),
                    "-capture_cursor",
                    "0",
                    "-i",
                    "1:none",
                ]);
            }
            #[cfg(all(unix, not(target_os = "macos")))]
            {
                let disp = std::env::var("DISPLAY").unwrap_or_else(|_| ":0.0".to_string());
                let px_x = (display.bounds.x * display.scale_factor).round() as i32;
                let px_y = (display.bounds.y * display.scale_factor).round() as i32;
                let px_w = ((display.bounds.width * display.scale_factor).round() as i32).max(2);
                let px_h = ((display.bounds.height * display.scale_factor).round() as i32).max(2);
                let even_w = px_w - (px_w % 2);
                let even_h = px_h - (px_h % 2);
                cmd.args([
                    "-f",
                    "x11grab",
                    "-framerate",
                    &fps.to_string(),
                    "-draw_mouse",
                    "0",
                    "-video_size",
                    &format!("{even_w}x{even_h}"),
                    "-i",
                    &format!("{disp}+{px_x},{px_y}"),
                ]);
            }
            cmd.args([
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                raw_path.to_string_lossy().as_ref(),
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

            let mut child = cmd.spawn().map_err(|e| {
                RpcError::recording_failed(format!("failed to spawn ffmpeg capture: {e}"))
            })?;
            let stdin = child.stdin.take();

            Ok(CaptureHandle::Ffmpeg {
                child: Box::new(child),
                stdin,
                raw_path: raw_path.to_path_buf(),
            })
        })
    }

    fn stop_and_assemble<'a>(
        &'a self,
        handle: CaptureHandle,
        output_path: &'a Path,
        timeline_path: &'a Path,
        sidecar: &'a RecordingTimelineSidecar,
        plan: &'a AssemblyPlan,
        cursor_render_mode: CursorRenderMode,
        auto_zoom: bool,
    ) -> BoxFuture<'a, Result<(), RpcError>> {
        Box::pin(async move {
            let raw_path = match handle {
                CaptureHandle::Ffmpeg {
                    mut child,
                    mut stdin,
                    raw_path,
                } => {
                    if let Some(ref mut s) = stdin {
                        let _ = s.write_all(b"q\n").await;
                        let _ = s.flush().await;
                    }
                    drop(stdin);
                    match tokio::time::timeout(std::time::Duration::from_secs(6), child.wait())
                        .await
                    {
                        Ok(Ok(status)) => {
                            if !status.success() && !raw_path.exists() {
                                return Err(RpcError::recording_failed(format!(
                                    "ffmpeg capture exited with status {status}"
                                )));
                            }
                        }
                        Ok(Err(e)) => {
                            return Err(RpcError::recording_failed(format!(
                                "ffmpeg wait error: {e}"
                            )));
                        }
                        Err(_) => {
                            let _ = child.kill().await;
                        }
                    }
                    raw_path
                }
                CaptureHandle::Mock => return Ok(()),
            };

            // Write synchronized sidecar timeline JSON first.
            let sidecar_json = serde_json::to_string_pretty(sidecar)
                .map_err(|e| RpcError::recording_failed(format!("sidecar encode error: {e}")))?;
            std::fs::write(timeline_path, sidecar_json + "\n").map_err(|e| {
                RpcError::recording_failed(format!("failed writing timeline sidecar: {e}"))
            })?;

            if !raw_path.exists() {
                return Err(RpcError::recording_failed(
                    "raw capture file was not produced",
                ));
            }

            // Run FFmpeg post-assembly pipeline (trim dead air / prune undone + optional cursor overlay).
            let filter = build_ffmpeg_filter(plan, &sidecar.display, cursor_render_mode, auto_zoom);
            let mut cmd = tokio::process::Command::new("ffmpeg");
            cmd.arg("-y").arg("-i").arg(&raw_path);
            if let Some(fc) = filter {
                cmd.args(["-filter_complex", &fc, "-map", "[vout]"]);
            }
            cmd.args([
                "-r",
                &sidecar.fps.to_string(),
                "-c:v",
                "libx264",
                "-preset",
                "veryfast",
                "-pix_fmt",
                "yuv420p",
                output_path.to_string_lossy().as_ref(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped());

            let out = cmd.output().await.map_err(|e| {
                RpcError::recording_failed(format!("ffmpeg post-assembly spawn failed: {e}"))
            })?;
            if !out.status.success() {
                let err_txt = String::from_utf8_lossy(&out.stderr);
                return Err(RpcError::recording_failed(format!(
                    "ffmpeg post-assembly failed: {}",
                    err_txt.lines().last().unwrap_or("unknown error")
                )));
            }

            let _ = std::fs::remove_file(&raw_path);
            Ok(())
        })
    }
}

/// Builds an FFmpeg `-filter_complex` string that trims keep segments, optionally
/// applies Screen Studio–style smooth auto-zoom plus target drawbox / cursor
/// indicator in `post_composite`.
///
/// Filter order (all in output/trimmed timebase, which matches
/// `plan.surviving_events` remapped offsets):
/// `[0:v]trim/concat[trimmed] -> drawbox/cursor overlays[overlaid] -> crop+scale auto-zoom[vout]`.
/// Overlays are applied *before* zoom so highlight + synthetic cursor zoom together
/// with the content (Screen Studio behavior). `live_overlay` skips both overlays and
/// post zoom because the cursor is rendered live via the OS click-through overlay
/// tracked by `RecordingManager` (§11.4).
fn build_ffmpeg_filter(
    plan: &AssemblyPlan,
    display: &DisplayInfo,
    cursor_render_mode: CursorRenderMode,
    auto_zoom: bool,
) -> Option<String> {
    if plan.segments.is_empty() {
        return None;
    }

    let mut parts = Vec::new();
    let mut concat_inputs = Vec::new();
    for (idx, seg) in plan.segments.iter().enumerate() {
        let s_sec = seg.start_ms as f64 / 1000.0;
        let e_sec = seg.end_ms as f64 / 1000.0;
        parts.push(format!(
            "[0:v]trim=start={s_sec:.3}:end={e_sec:.3},setpts=PTS-STARTPTS[seg{idx}]"
        ));
        concat_inputs.push(format!("[seg{idx}]"));
    }

    let concat_label = if plan.segments.len() == 1 {
        "[seg0]".to_string()
    } else {
        parts.push(format!(
            "{}concat=n={}:v=1:a=0[trimmed]",
            concat_inputs.join(""),
            plan.segments.len()
        ));
        "[trimmed]".to_string()
    };

    // Post-composite overlays only (live_overlay renders live, no post work).
    let mut overlay_filters = Vec::new();
    if cursor_render_mode == CursorRenderMode::PostComposite {
        let scale = display.scale_factor.max(0.5);
        for ev in &plan.surviving_events {
            let (start_ms, end_ms, rect): (u64, u64, &LogicalRect) = match ev {
                TimelineEvent::ToolAction {
                    start_offset_ms,
                    end_offset_ms,
                    target_rect: Some(r),
                    ..
                } => (*start_offset_ms, *end_offset_ms, r),
                TimelineEvent::CursorGesture {
                    start_offset_ms,
                    end_offset_ms,
                    target_rect,
                    ..
                } => (*start_offset_ms, *end_offset_ms, target_rect),
                _ => continue,
            };
            let cx = ((rect.x + rect.width * 0.5 - display.bounds.x) * scale).round() as i32;
            let cy = ((rect.y + rect.height * 0.5 - display.bounds.y) * scale).round() as i32;
            let bx = ((rect.x - display.bounds.x) * scale).round().max(0.0) as i32;
            let by = ((rect.y - display.bounds.y) * scale).round().max(0.0) as i32;
            let bw = (rect.width * scale).round().max(4.0) as i32;
            let bh = (rect.height * scale).round().max(4.0) as i32;
            let t0 = start_ms as f64 / 1000.0;
            let t1 = (end_ms.max(start_ms + 200)) as f64 / 1000.0;

            // Highlight ring around the target while the action is active.
            overlay_filters.push(format!(
                "drawbox=x={bx}:y={by}:w={bw}:h={bh}:color=#0075ff@0.65:t=3:enable='between(t,{t0:.3},{t1:.3})'"
            ));
            overlay_filters.push(format!(
                "drawbox=x={}:y={}:w=16:h=16:color=white@0.95:t=fill:enable='between(t,{t0:.3},{t1:.3})'",
                (cx - 8).max(0),
                (cy - 8).max(0),
            ));
        }
    }

    let overlaid_label = if overlay_filters.is_empty() {
        concat_label.clone()
    } else {
        parts.push(format!(
            "{concat_label}{}[overlaid]",
            overlay_filters.join(",")
        ));
        "[overlaid]".to_string()
    };

    // Screen Studio–style auto-zoom (post_composite only): 1.8x crop centered on the
    // active target, scaled back to full display size. Time-conditional so the
    // frame eases in/out around each action; overlays zoom together with content.
    if auto_zoom && cursor_render_mode == CursorRenderMode::PostComposite {
        if let Some(zoom) = build_auto_zoom_filter(plan, display, &overlaid_label) {
            parts.push(zoom);
            return Some(parts.join(";"));
        }
    }

    if overlay_filters.is_empty() {
        parts.push(format!("{concat_label}null[vout]"));
    } else {
        parts.push(format!("{concat_label}{}[vout]", overlay_filters.join(",")));
    }

    Some(parts.join(";"))
}

/// Real auto-zoom `crop` + `scale` for `post_composite` (§11.4).
/// Returns a filter snippet mapping `input_label -> [vout)`, or `None` when no
/// zoomable target exists. Zooms 1.8x into the active event's center while
/// `between(t,T0,T1)`, full-frame otherwise. Capped at 16 events to bound
/// expression length; extra events keep highlight overlays only.
fn build_auto_zoom_filter(
    plan: &AssemblyPlan,
    display: &DisplayInfo,
    input_label: &str,
) -> Option<String> {
    const ZOOM: f64 = 1.8;
    const MAX_ZOOM_EVENTS: usize = 16;

    let scale = display.scale_factor.max(0.5);
    let disp_w = ((display.bounds.width * scale).round() as i32).max(320);
    let disp_h = ((display.bounds.height * scale).round() as i32).max(200);

    let mut targets: Vec<(f64, f64, i32, i32)> = Vec::new();
    for ev in &plan.surviving_events {
        let (s_ms, e_ms, rect): (u64, u64, &LogicalRect) = match ev {
            TimelineEvent::ToolAction {
                start_offset_ms,
                end_offset_ms,
                target_rect: Some(r),
                ..
            } => (*start_offset_ms, *end_offset_ms, r),
            TimelineEvent::CursorGesture {
                start_offset_ms,
                end_offset_ms,
                target_rect,
                ..
            } => (*start_offset_ms, *end_offset_ms, target_rect),
            _ => continue,
        };
        let t0 = s_ms as f64 / 1000.0;
        let t1 = (e_ms.max(s_ms + 200)) as f64 / 1000.0;
        let cx = ((rect.x + rect.width * 0.5 - display.bounds.x) * scale).round() as i32;
        let cy = ((rect.y + rect.height * 0.5 - display.bounds.y) * scale).round() as i32;
        // Clamp centers into the frame so crop windows stay valid.
        let cx = cx.clamp(0, disp_w);
        let cy = cy.clamp(0, disp_h);
        targets.push((t0, t1, cx, cy));
        if targets.len() >= MAX_ZOOM_EVENTS {
            break;
        }
    }
    if targets.is_empty() {
        return None;
    }

    let inside = targets
        .iter()
        .map(|(t0, t1, _, _)| format!("between(t,{t0:.3},{t1:.3})"))
        .collect::<Vec<_>>()
        .join("+");

    // Nested selector for the active event's center (innermost default = frame center).
    let mut cx_expr = "iw/2".to_string();
    let mut cy_expr = "ih/2".to_string();
    for (t0, t1, cx, cy) in targets.iter().rev() {
        cx_expr = format!("if(between(t,{t0:.3},{t1:.3}),{cx},{cx_expr})");
        cy_expr = format!("if(between(t,{t0:.3},{t1:.3}),{cy},{cy_expr})");
    }

    // Conditional crop: full-frame normally, 1/ZOOM window centered on target during events.
    // `w`/`h` use `iw`/`ih` so the filter is resolution-independent; `scale` restores full size.
    let zoom_recip = format!("{ZOOM:.1}");
    let w_expr = format!("if(gt({inside},0),iw/{zoom_recip},iw)");
    let h_expr = format!("if(gt({inside},0),ih/{zoom_recip},ih)");
    let x_expr = format!(
        "if(gt({inside},0),min(max(({cx_expr})-iw/{zoom_recip}/2,0),iw-iw/{zoom_recip}),0)"
    );
    let y_expr = format!(
        "if(gt({inside},0),min(max(({cy_expr})-ih/{zoom_recip}/2,0),ih-ih/{zoom_recip}),0)"
    );

    Some(format!(
        "{input_label}crop=w='{w_expr}':h='{h_expr}':x='{x_expr}':y='{y_expr}',scale={disp_w}:{disp_h}[vout]"
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recording::timeline::{compute_assembly_plan, KeepSegment};
    use a2g_protocol::{CursorGestureType, CursorHint, ToolActionOutcome};

    fn headless_display() -> DisplayInfo {
        DisplayInfo {
            display_id: "display-primary".into(),
            name: "HEADLESS".into(),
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

    fn rect() -> LogicalRect {
        LogicalRect {
            x: 420.0,
            y: 680.0,
            width: 140.0,
            height: 36.0,
        }
    }

    fn plan_with_action() -> AssemblyPlan {
        let events = vec![TimelineEvent::ToolAction {
            action_id: "act-1".into(),
            target_uri: "a2g://app/win/tools/seek".into(),
            start_offset_ms: 400,
            end_offset_ms: 750,
            target_rect: Some(rect()),
            cursor_hint: Some(CursorHint::Pointer),
            cursor_gesture: CursorGestureType::Click,
            reason: None,
            outcome: ToolActionOutcome::Completed,
        }];
        compute_assembly_plan(10_000, &events, true, true)
    }

    #[test]
    fn post_composite_with_zoom_has_crop_scale_and_overlays() {
        let plan = plan_with_action();
        let f = build_ffmpeg_filter(
            &plan,
            &headless_display(),
            CursorRenderMode::PostComposite,
            true,
        )
        .expect("filter");
        assert!(f.contains("trim="), "trims raw capture: {f}");
        assert!(f.contains("drawbox"), "highlight + cursor overlays: {f}");
        assert!(f.contains("crop="), "real auto-zoom crop: {f}");
        assert!(
            f.contains("scale=1920:1080"),
            "zoom restores full size: {f}"
        );
        assert!(f.contains("iw/1.8"), "1.8x zoom factor: {f}");
        assert!(
            f.contains("between(t,0.400,0.750)"),
            "event-conditional zoom: {f}"
        );
    }

    #[test]
    fn post_composite_without_zoom_has_no_crop() {
        let plan = plan_with_action();
        let f = build_ffmpeg_filter(
            &plan,
            &headless_display(),
            CursorRenderMode::PostComposite,
            false,
        )
        .expect("filter");
        assert!(f.contains("drawbox"), "overlays remain: {f}");
        assert!(!f.contains("crop="), "no zoom when autoZoom=false: {f}");
    }

    #[test]
    fn live_overlay_skips_post_overlays_and_zoom() {
        let plan = plan_with_action();
        let f = build_ffmpeg_filter(
            &plan,
            &headless_display(),
            CursorRenderMode::LiveOverlay,
            true,
        )
        .expect("filter");
        assert!(
            !f.contains("drawbox"),
            "live renders OS overlay, no post drawbox: {f}"
        );
        assert!(!f.contains("crop="), "live has no post zoom: {f}");
        assert!(f.contains("trim="), "live still trims dead air: {f}");
    }

    #[test]
    fn empty_segments_returns_none() {
        let plan = AssemblyPlan {
            segments: vec![],
            final_duration_ms: 0,
            trimmed_dead_air_ms: 0,
            pruned_action_count: 0,
            surviving_events: vec![],
        };
        assert!(build_ffmpeg_filter(
            &plan,
            &headless_display(),
            CursorRenderMode::PostComposite,
            true
        )
        .is_none());
    }

    #[test]
    fn zoom_targets_are_clamped_and_capped() {
        let events = vec![TimelineEvent::CursorGesture {
            start_offset_ms: 1000,
            end_offset_ms: 1900,
            gesture: CursorGestureType::Circle,
            target_rect: LogicalRect {
                x: -5000.0,
                y: -5000.0,
                width: 80.0,
                height: 30.0,
            },
            to_rect: None,
            ink_trail: true,
            reason: None,
        }];
        let plan = compute_assembly_plan(10_000, &events, true, true);
        let f = build_auto_zoom_filter(&plan, &headless_display(), "[overlaid]").expect("zoom");
        // Clamped to frame (0) rather than negative -4960.
        assert!(!f.contains("-4960"), "centers clamped: {f}");
        assert!(f.contains("[overlaid]crop="), "maps input label: {f}");

        // KeepSegment direct construction covers Eq derive.
        let seg = KeepSegment {
            start_ms: 0,
            end_ms: 100,
            out_start_ms: 0,
        };
        assert_eq!(seg.len_ms(), 100);
    }
}
