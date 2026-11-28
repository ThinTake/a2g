//! Pure-Rust synthetic cursor trajectory engine (§11.3, v0.3.0).
//!
//! Computes human-like Cubic Bézier trajectories with perpendicular control-point
//! offsets, Fitts's Law duration scaling, steep ease-out deceleration, click
//! scale bounce/ripples, and tutorial gestures (`hover`, `click`, `circle`,
//! `underline`, `drag`).

use std::f64::consts::TAU;

use a2g_protocol::{
    CursorGestureParams, CursorGestureType, CursorHint, CursorKeyframe, LogicalRect, RpcError,
};

/// Fitts's Law duration scaling (§11.3):
/// T = clamp(180 + 120 * ln(d / 50 + 1), 200, 650) ms
pub fn fitts_duration_ms(distance_px: f64) -> u64 {
    let d = if distance_px.is_finite() && distance_px >= 0.0 {
        distance_px
    } else {
        0.0
    };
    let raw = 180.0 + 120.0 * (d / 50.0 + 1.0).ln();
    raw.clamp(200.0, 650.0).round() as u64
}

pub fn rect_center(rect: &LogicalRect) -> (f64, f64) {
    (rect.x + rect.width * 0.5, rect.y + rect.height * 0.5)
}

#[inline]
fn ease_out_cubic(t: f64) -> f64 {
    let inv = 1.0 - t.clamp(0.0, 1.0);
    1.0 - inv * inv * inv
}

#[inline]
fn cubic_bezier(
    p0: (f64, f64),
    p1: (f64, f64),
    p2: (f64, f64),
    p3: (f64, f64),
    u: f64,
) -> (f64, f64) {
    let v = 1.0 - u;
    let v2 = v * v;
    let u2 = u * u;
    let b0 = v2 * v;
    let b1 = 3.0 * v2 * u;
    let b2 = 3.0 * v * u2;
    let b3 = u2 * u;
    (
        b0 * p0.0 + b1 * p1.0 + b2 * p2.0 + b3 * p3.0,
        b0 * p0.1 + b1 * p1.1 + b2 * p2.1 + b3 * p3.1,
    )
}

/// Computes Cubic Bézier control points with a slight perpendicular arc offset
/// so motion never degenerates into mechanical straight-line `lerp` (§11.3).
pub fn bezier_control_points(start: (f64, f64), end: (f64, f64)) -> ((f64, f64), (f64, f64)) {
    let dx = end.0 - start.0;
    let dy = end.1 - start.1;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < 1.0 {
        return (start, end);
    }
    let perp = (-dy / dist, dx / dist);
    let arc = (dist * 0.14).clamp(6.0, 48.0);
    let p1 = (
        start.0 + dx * 0.28 + perp.0 * arc,
        start.1 + dy * 0.28 + perp.1 * arc,
    );
    let p2 = (
        start.0 + dx * 0.72 + perp.0 * (arc * 0.65),
        start.1 + dy * 0.72 + perp.1 * (arc * 0.65),
    );
    (p1, p2)
}

/// Samples a Cubic Bézier travel segment with ease-out deceleration at `fps`.
pub fn sample_bezier_travel(
    start: (f64, f64),
    end: (f64, f64),
    offset_start_ms: u64,
    duration_ms: u64,
    fps: u32,
    pressed: bool,
    ink_trail: Option<bool>,
) -> Vec<CursorKeyframe> {
    let fps = fps.max(15);
    let frame_step_ms = (1000.0 / fps as f64).max(1.0);
    let steps = ((duration_ms as f64 / frame_step_ms).ceil() as usize).max(2);
    let (p1, p2) = bezier_control_points(start, end);
    let scale = if pressed { 0.90 } else { 1.0 };

    let mut out = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f64 / steps as f64;
        let u = ease_out_cubic(t);
        let (x, y) = cubic_bezier(start, p1, p2, end, u);
        let offset_ms = offset_start_ms + (t * duration_ms as f64).round() as u64;
        out.push(CursorKeyframe {
            offset_ms,
            x,
            y,
            scale,
            pressed,
            ripple: false,
            ink_trail,
        });
    }
    out
}

pub struct PlannedGesture {
    pub keyframes: Vec<CursorKeyframe>,
    pub duration_ms: u64,
    pub end_pos: (f64, f64),
    pub target_rect: Option<LogicalRect>,
    pub to_rect: Option<LogicalRect>,
    pub cursor_hint: CursorHint,
}

/// Plans full 60fps cursor keyframes for a gesture request starting from `start_pos`.
pub fn plan_gesture(
    start_pos: (f64, f64),
    params: &CursorGestureParams,
    fps: u32,
) -> Result<PlannedGesture, RpcError> {
    let fps = fps.max(15);
    let cursor_hint = params.cursor_hint.unwrap_or(CursorHint::Pointer);

    if params.gesture == CursorGestureType::None {
        return Ok(PlannedGesture {
            keyframes: vec![],
            duration_ms: 0,
            end_pos: start_pos,
            target_rect: params.target_rect.clone(),
            to_rect: params.to_rect.clone(),
            cursor_hint,
        });
    }

    if params.gesture == CursorGestureType::Drag {
        let from_rect = params
            .from_rect
            .as_ref()
            .or(params.target_rect.as_ref())
            .ok_or_else(|| RpcError::new(-32602, "drag gesture requires fromRect (or targetRect)"))?
            .clone();
        let to_rect = params
            .to_rect
            .as_ref()
            .ok_or_else(|| RpcError::new(-32602, "drag gesture requires toRect"))?
            .clone();

        let p_from = rect_center(&from_rect);
        let p_to = rect_center(&to_rect);
        let d1 = ((p_from.0 - start_pos.0).hypot(p_from.1 - start_pos.1)).max(0.0);
        let d2 = ((p_to.0 - p_from.0).hypot(p_to.1 - p_from.1)).max(0.0);
        let t_move = fitts_duration_ms(d1);
        let t_drag = params.duration_ms.unwrap_or_else(|| fitts_duration_ms(d2));

        let mut frames = sample_bezier_travel(start_pos, p_from, 0, t_move, fps, false, None);
        frames.push(CursorKeyframe {
            offset_ms: t_move,
            x: p_from.0,
            y: p_from.1,
            scale: 0.90,
            pressed: true,
            ripple: false,
            ink_trail: None,
        });
        let drag_frames = sample_bezier_travel(
            p_from,
            p_to,
            t_move + 40,
            t_drag,
            fps,
            true,
            if params.ink_trail { Some(true) } else { None },
        );
        frames.extend(drag_frames);
        let total = t_move + 40 + t_drag + 40;
        frames.push(CursorKeyframe {
            offset_ms: total,
            x: p_to.0,
            y: p_to.1,
            scale: 1.0,
            pressed: false,
            ripple: false,
            ink_trail: None,
        });
        return Ok(PlannedGesture {
            keyframes: frames,
            duration_ms: total,
            end_pos: p_to,
            target_rect: Some(from_rect),
            to_rect: Some(to_rect),
            cursor_hint,
        });
    }

    let target_rect = params
        .target_rect
        .as_ref()
        .ok_or_else(|| RpcError::new(-32602, "gesture requires resolved targetRect"))?
        .clone();
    let center = rect_center(&target_rect);
    let dist = (center.0 - start_pos.0).hypot(center.1 - start_pos.1);

    match params.gesture {
        CursorGestureType::Hover => {
            let t_move = params
                .duration_ms
                .unwrap_or_else(|| fitts_duration_ms(dist));
            let frames = sample_bezier_travel(start_pos, center, 0, t_move, fps, false, None);
            Ok(PlannedGesture {
                keyframes: frames,
                duration_ms: t_move,
                end_pos: center,
                target_rect: Some(target_rect),
                to_rect: None,
                cursor_hint,
            })
        }
        CursorGestureType::Click => {
            let t_move = params
                .duration_ms
                .map(|d| d.saturating_sub(80).max(120))
                .unwrap_or_else(|| fitts_duration_ms(dist));
            let mut frames = sample_bezier_travel(start_pos, center, 0, t_move, fps, false, None);
            // §11.3: scale cursor down to 0.85x for 80ms with expanding click ripple.
            frames.push(CursorKeyframe {
                offset_ms: t_move + 10,
                x: center.0,
                y: center.1,
                scale: 0.85,
                pressed: true,
                ripple: true,
                ink_trail: None,
            });
            let total = t_move + 80;
            frames.push(CursorKeyframe {
                offset_ms: total,
                x: center.0,
                y: center.1,
                scale: 1.0,
                pressed: false,
                ripple: false,
                ink_trail: None,
            });
            Ok(PlannedGesture {
                keyframes: frames,
                duration_ms: total,
                end_pos: center,
                target_rect: Some(target_rect),
                to_rect: None,
                cursor_hint,
            })
        }
        CursorGestureType::Circle => {
            let pad = params.padding_px.unwrap_or(12.0).max(0.0);
            let loops = params.loops.unwrap_or(1).max(1);
            let rx = (target_rect.width * 0.5) + pad;
            let ry = (target_rect.height * 0.5) + pad;
            let entry = (center.0 + rx, center.1);
            let d_entry = (entry.0 - start_pos.0).hypot(entry.1 - start_pos.1);
            let t_entry = fitts_duration_ms(d_entry);
            let t_orbit = params.duration_ms.unwrap_or(450 * loops as u64);

            let mut frames = sample_bezier_travel(start_pos, entry, 0, t_entry, fps, false, None);
            let orbit_steps = ((t_orbit as f64 / (1000.0 / fps as f64)).ceil() as usize).max(16);
            for i in 1..=orbit_steps {
                let frac = i as f64 / orbit_steps as f64;
                let angle = frac * (loops as f64) * TAU;
                let x = center.0 + rx * angle.cos();
                let y = center.1 + ry * angle.sin();
                frames.push(CursorKeyframe {
                    offset_ms: t_entry + (frac * t_orbit as f64).round() as u64,
                    x,
                    y,
                    scale: 1.0,
                    pressed: false,
                    ripple: false,
                    ink_trail: Some(params.ink_trail),
                });
            }
            let total = t_entry + t_orbit;
            Ok(PlannedGesture {
                keyframes: frames,
                duration_ms: total,
                end_pos: entry,
                target_rect: Some(target_rect),
                to_rect: None,
                cursor_hint,
            })
        }
        CursorGestureType::Underline => {
            let pad = params.padding_px.unwrap_or(6.0).max(0.0);
            let y_line = target_rect.y + target_rect.height + pad;
            let left = (target_rect.x, y_line);
            let right = (target_rect.x + target_rect.width, y_line);
            let d_entry = (left.0 - start_pos.0).hypot(left.1 - start_pos.1);
            let t_entry = fitts_duration_ms(d_entry);
            let t_sweep = params
                .duration_ms
                .unwrap_or_else(|| fitts_duration_ms(target_rect.width));

            let mut frames = sample_bezier_travel(start_pos, left, 0, t_entry, fps, false, None);
            let sweep_frames = sample_bezier_travel(
                left,
                right,
                t_entry,
                t_sweep,
                fps,
                false,
                Some(params.ink_trail),
            );
            frames.extend(sweep_frames);
            let total = t_entry + t_sweep;
            Ok(PlannedGesture {
                keyframes: frames,
                duration_ms: total,
                end_pos: right,
                target_rect: Some(target_rect),
                to_rect: None,
                cursor_hint,
            })
        }
        CursorGestureType::None | CursorGestureType::Drag => unreachable!(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fitts_law_bounds_and_monotonicity() {
        assert_eq!(fitts_duration_ms(0.0), 200);
        let mid = fitts_duration_ms(50.0);
        assert!((260..=266).contains(&mid), "mid={mid}");
        assert_eq!(fitts_duration_ms(50_000.0), 650);
        assert!(fitts_duration_ms(400.0) > fitts_duration_ms(100.0));
    }

    #[test]
    fn bezier_path_is_nonlinear_with_ease_out() {
        let frames = sample_bezier_travel((0.0, 0.0), (400.0, 0.0), 0, 300, 60, false, None);
        assert!(frames.len() >= 10);
        // Perpendicular arc ensures y != 0 midway (not linear lerp).
        let mid = &frames[frames.len() / 2];
        assert!(mid.y.abs() > 1.0, "expected curved y offset, got {}", mid.y);
        // Ease-out: >50% of X distance covered in first half of frames.
        assert!(
            mid.x > 200.0,
            "expected ease-out progress > 200, got {}",
            mid.x
        );
    }

    #[test]
    fn click_has_085x_scale_bounce_and_ripple() {
        let params = CursorGestureParams {
            target: None,
            gesture: CursorGestureType::Click,
            target_rect: Some(LogicalRect {
                x: 200.0,
                y: 200.0,
                width: 100.0,
                height: 40.0,
            }),
            from_rect: None,
            to_rect: None,
            loops: None,
            duration_ms: None,
            padding_px: None,
            ink_trail: false,
            reason: None,
            cursor_hint: Some(CursorHint::Pointer),
            agent_id: None,
        };
        let planned = plan_gesture((0.0, 0.0), &params, 60).unwrap();
        assert!(planned
            .keyframes
            .iter()
            .any(|k| (k.scale - 0.85).abs() < 1e-6 && k.ripple));
        assert_eq!(planned.end_pos, (250.0, 220.0));
    }

    #[test]
    fn circle_and_underline_respect_ink_trail() {
        let rect = LogicalRect {
            x: 420.0,
            y: 680.0,
            width: 140.0,
            height: 36.0,
        };
        let circle = CursorGestureParams {
            target: None,
            gesture: CursorGestureType::Circle,
            target_rect: Some(rect.clone()),
            from_rect: None,
            to_rect: None,
            loops: Some(2),
            duration_ms: Some(900),
            padding_px: Some(12.0),
            ink_trail: true,
            reason: None,
            cursor_hint: None,
            agent_id: None,
        };
        let planned = plan_gesture((100.0, 100.0), &circle, 60).unwrap();
        assert!(planned.keyframes.iter().any(|k| k.ink_trail == Some(true)));
        assert!(planned.duration_ms >= 900);

        let underline = CursorGestureParams {
            gesture: CursorGestureType::Underline,
            target_rect: Some(rect),
            loops: None,
            duration_ms: Some(300),
            padding_px: Some(4.0),
            ink_trail: true,
            ..circle
        };
        let u_plan = plan_gesture((100.0, 100.0), &underline, 60).unwrap();
        assert_eq!(u_plan.end_pos, (560.0, 720.0));
    }
}
