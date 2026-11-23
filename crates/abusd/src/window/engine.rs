//! Pure-Rust tiling math engine (§10.3–10.4). OS-agnostic: std only,
//! no `cfg`, no OS imports. All outputs rounded to whole DIPs.

use a2g_protocol::window::{LogicalRect, MinMaxSize, SnapZone, WorkspaceLayoutPreset};

/// One tiling assignment: which instance gets which computed rect.
#[derive(Debug, Clone, PartialEq)]
pub struct TilingSlot {
    pub target_instance: String,
    pub role: String,
    pub focus: bool,
}

impl TilingSlot {
    pub fn new(target_instance: impl Into<String>, role: impl Into<String>, focus: bool) -> Self {
        Self {
            target_instance: target_instance.into(),
            role: role.into(),
            focus,
        }
    }
}

/// Caller bugs (wrong arity/ratios/unknown names). The router maps these to
/// `-32602`, NOT `-32008` (an OS failure would be `-32008`).
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum EngineError {
    #[error("preset '{preset}' needs {expected}, got {got}")]
    Arity {
        preset: &'static str,
        expected: &'static str,
        got: usize,
    },
    #[error("unknown snap zone '{0}'")]
    UnknownZone(String),
    #[error("unknown layout preset '{0}'")]
    UnknownPreset(String),
    #[error("invalid ratios: {0}")]
    InvalidRatios(String),
}

fn r(x: f64, y: f64, w: f64, h: f64) -> LogicalRect {
    LogicalRect {
        x: x.round(),
        y: y.round(),
        width: w.max(1.0).round(),
        height: h.max(1.0).round(),
    }
}

/// Parse a kebab-case zone name (`left-half`, `center-80`, …).
pub fn parse_zone(s: &str) -> Result<SnapZone, EngineError> {
    match s {
        "left-half" => Ok(SnapZone::LeftHalf),
        "right-half" => Ok(SnapZone::RightHalf),
        "top-half" => Ok(SnapZone::TopHalf),
        "bottom-half" => Ok(SnapZone::BottomHalf),
        "top-left" => Ok(SnapZone::TopLeft),
        "top-right" => Ok(SnapZone::TopRight),
        "bottom-left" => Ok(SnapZone::BottomLeft),
        "bottom-right" => Ok(SnapZone::BottomRight),
        "center-80" => Ok(SnapZone::Center80),
        "center-60" => Ok(SnapZone::Center60),
        other => Err(EngineError::UnknownZone(other.to_string())),
    }
}

/// Parse a kebab-case layout preset name.
pub fn parse_preset(s: &str) -> Result<WorkspaceLayoutPreset, EngineError> {
    match s {
        "split-horizontal" => Ok(WorkspaceLayoutPreset::SplitHorizontal),
        "split-vertical" => Ok(WorkspaceLayoutPreset::SplitVertical),
        "main-and-stack" => Ok(WorkspaceLayoutPreset::MainAndStack),
        "grid-2x2" => Ok(WorkspaceLayoutPreset::Grid2x2),
        "pip-companion" => Ok(WorkspaceLayoutPreset::PipCompanion),
        other => Err(EngineError::UnknownPreset(other.to_string())),
    }
}

/// Semantic snap rect inside `work_area` (§10.3).
///
/// Halves split the indicated axis: each half is `(W-3G)/2` wide with `G`
/// outer insets and a `G` center gutter. Quadrants compose both axes.
/// `center-80`/`center-60` center 80%/60% of the work area (gap ignored;
/// results clamped to ≥1px).
pub fn calculate_snap_rect(work_area: &LogicalRect, zone: SnapZone, gap_px: f64) -> LogicalRect {
    let g = gap_px.max(0.0);
    let (wx, wy, ww, wh) = (work_area.x, work_area.y, work_area.width, work_area.height);
    let half_w = (ww - 3.0 * g) / 2.0;
    let half_h = (wh - 3.0 * g) / 2.0;
    match zone {
        SnapZone::LeftHalf => r(wx + g, wy + g, half_w, wh - 2.0 * g),
        SnapZone::RightHalf => r(wx + g + half_w + g, wy + g, half_w, wh - 2.0 * g),
        SnapZone::TopHalf => r(wx + g, wy + g, ww - 2.0 * g, half_h),
        SnapZone::BottomHalf => r(wx + g, wy + g + half_h + g, ww - 2.0 * g, half_h),
        SnapZone::TopLeft => r(wx + g, wy + g, half_w, half_h),
        SnapZone::TopRight => r(wx + g + half_w + g, wy + g, half_w, half_h),
        SnapZone::BottomLeft => r(wx + g, wy + g + half_h + g, half_w, half_h),
        SnapZone::BottomRight => r(wx + g + half_w + g, wy + g + half_h + g, half_w, half_h),
        SnapZone::Center80 => {
            let w = ww * 0.8;
            let h = wh * 0.8;
            r(wx + (ww - w) / 2.0, wy + (wh - h) / 2.0, w, h)
        }
        SnapZone::Center60 => {
            let w = ww * 0.6;
            let h = wh * 0.6;
            r(wx + (ww - w) / 2.0, wy + (wh - h) / 2.0, w, h)
        }
    }
}

/// Expand `rect` to `min` when the slot is smaller (anchored at the slot
/// origin). Spec §10.4: "shifts adjacent slots or overlaps gracefully rather
/// than failing". Never shrinks; never below 1px.
pub fn clamp_to_min(rect: LogicalRect, min: Option<&MinMaxSize>) -> LogicalRect {
    match min {
        None => rect,
        Some(m) => LogicalRect {
            x: rect.x,
            y: rect.y,
            width: rect.width.max(m.width).max(1.0),
            height: rect.height.max(m.height).max(1.0),
        },
    }
}

/// Normalize ratio weights: default equal shares when `None`; scale so they
/// sum to 1. Errors when empty, wrong length, non-finite, or all zero.
fn normalize_ratios(n: usize, ratios: Option<&[f64]>) -> Result<Vec<f64>, EngineError> {
    match ratios {
        None => Ok(vec![1.0 / n as f64; n]),
        Some(rs) => {
            if rs.len() != n {
                return Err(EngineError::InvalidRatios(format!(
                    "expected {n} ratios, got {}",
                    rs.len()
                )));
            }
            if rs.iter().any(|v| !v.is_finite() || *v < 0.0) {
                return Err(EngineError::InvalidRatios(
                    "ratios must be finite and non-negative".into(),
                ));
            }
            let sum: f64 = rs.iter().sum();
            if sum <= 0.0 {
                return Err(EngineError::InvalidRatios(
                    "ratios must sum to a positive value".into(),
                ));
            }
            Ok(rs.iter().map(|v| v / sum).collect())
        }
    }
}

const SPLIT_H: &str = "split-horizontal";
const SPLIT_V: &str = "split-vertical";
const MAIN_STACK: &str = "main-and-stack";
const GRID: &str = "grid-2x2";
const PIP: &str = "pip-companion";

/// Multi-window tiling layout (§10.4). Returns `(target_instance, rect)` pairs
/// in slot order. Spec formulas generalized to N windows with rounding-
/// remainder absorption by the last slot so rows/columns exactly fill `Aw`.
pub fn calculate_tiling_layout(
    work_area: &LogicalRect,
    preset: WorkspaceLayoutPreset,
    slots: &[TilingSlot],
    ratios: Option<&[f64]>,
    gap_px: f64,
) -> Result<Vec<(String, LogicalRect)>, EngineError> {
    let g = gap_px.max(0.0);
    let (wx, wy, ww, wh) = (work_area.x, work_area.y, work_area.width, work_area.height);
    let n = slots.len();
    match preset {
        WorkspaceLayoutPreset::SplitHorizontal => {
            if !(2..=3).contains(&n) {
                return Err(EngineError::Arity {
                    preset: SPLIT_H,
                    expected: "2-3 windows",
                    got: n,
                });
            }
            let rs = normalize_ratios(n, ratios)?;
            let aw = ww - (n as f64 + 1.0) * g;
            let ah = wh - 2.0 * g;
            let mut widths: Vec<f64> = rs.iter().map(|v| (aw * v).round()).collect();
            // Absorb rounding remainder in the last window.
            let used: f64 = widths.iter().sum();
            if let Some(last) = widths.last_mut() {
                *last += aw - used;
            }
            let mut x = wx + g;
            Ok(slots
                .iter()
                .zip(widths)
                .map(|(s, w)| {
                    let rect = r(x, wy + g, w, ah);
                    x += w + g;
                    (s.target_instance.clone(), rect)
                })
                .collect())
        }
        WorkspaceLayoutPreset::SplitVertical => {
            if !(2..=3).contains(&n) {
                return Err(EngineError::Arity {
                    preset: SPLIT_V,
                    expected: "2-3 windows",
                    got: n,
                });
            }
            let rs = normalize_ratios(n, ratios)?;
            let aw = ww - 2.0 * g;
            let ah = wh - (n as f64 + 1.0) * g;
            let mut heights: Vec<f64> = rs.iter().map(|v| (ah * v).round()).collect();
            let used: f64 = heights.iter().sum();
            if let Some(last) = heights.last_mut() {
                *last += ah - used;
            }
            let mut y = wy + g;
            Ok(slots
                .iter()
                .zip(heights)
                .map(|(s, h)| {
                    let rect = r(wx + g, y, aw, h);
                    y += h + g;
                    (s.target_instance.clone(), rect)
                })
                .collect())
        }
        WorkspaceLayoutPreset::MainAndStack => {
            if n < 2 {
                return Err(EngineError::Arity {
                    preset: MAIN_STACK,
                    expected: "1 main + 1 or more stack windows",
                    got: n,
                });
            }
            // Ratios are [r_main, r_stack]; default 65/35 per the spec example.
            let (r_main, r_stack) = match ratios {
                None => (0.65, 0.35),
                Some(rs) => {
                    if rs.len() != 2 {
                        return Err(EngineError::InvalidRatios(format!(
                            "main-and-stack needs 2 ratios [main, stack], got {}",
                            rs.len()
                        )));
                    }
                    if rs.iter().any(|v| !v.is_finite() || *v < 0.0)
                        || rs.iter().sum::<f64>() <= 0.0
                    {
                        return Err(EngineError::InvalidRatios(
                            "ratios must be finite, non-negative, and sum positive".into(),
                        ));
                    }
                    let sum: f64 = rs.iter().sum();
                    (rs[0] / sum, rs[1] / sum)
                }
            };
            let aw = ww - 3.0 * g;
            let ah = wh - 2.0 * g;
            let main_w = (aw * r_main).round();
            let stack_w = (aw * r_stack).round();
            let nstack = n - 1;
            let stack_h = ((ah - (nstack as f64 - 1.0) * g) / nstack as f64).floor();
            let mut out = Vec::with_capacity(n);
            out.push((
                slots[0].target_instance.clone(),
                r(wx + g, wy + g, main_w, ah),
            ));
            let mut y = wy + g;
            for s in &slots[1..] {
                out.push((
                    s.target_instance.clone(),
                    r(wx + g + main_w + g, y, stack_w, stack_h),
                ));
                y += stack_h + g;
            }
            Ok(out)
        }
        WorkspaceLayoutPreset::Grid2x2 => {
            if n == 0 || n > 4 {
                return Err(EngineError::Arity {
                    preset: GRID,
                    expected: "1-4 windows",
                    got: n,
                });
            }
            let cell_w = (ww - 3.0 * g) / 2.0;
            let cell_h = (wh - 3.0 * g) / 2.0;
            Ok(slots
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    let col = (i % 2) as f64;
                    let row = (i / 2) as f64;
                    let rect = r(
                        wx + g + col * (cell_w + g),
                        wy + g + row * (cell_h + g),
                        cell_w,
                        cell_h,
                    );
                    (s.target_instance.clone(), rect)
                })
                .collect())
        }
        WorkspaceLayoutPreset::PipCompanion => {
            if n != 2 {
                return Err(EngineError::Arity {
                    preset: PIP,
                    expected: "exactly 2 windows (primary + PiP)",
                    got: n,
                });
            }
            let primary = r(wx + g, wy + g, ww - 2.0 * g, wh - 2.0 * g);
            let pip_w = (ww * 0.25).max(320.0);
            let pip_h = (wh * 0.25).max(180.0);
            let pip = r(wx + ww - pip_w - g, wy + wh - pip_h - g, pip_w, pip_h);
            Ok(vec![
                (slots[0].target_instance.clone(), primary),
                (slots[1].target_instance.clone(), pip),
            ])
        }
    }
}
