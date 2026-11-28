//! Pure-Rust timeline sidecar planning: LLM dead-air trimming and undone/failed
//! segment pruning (§11.4, v0.3.0).

use a2g_protocol::{TimelineEvent, ToolActionOutcome};

pub const PRE_ACTION_PAD_MS: u64 = 400;
pub const POST_ACTION_PAD_MS: u64 = 600;
pub const CHAPTER_PAD_BEFORE_MS: u64 = 300;
pub const CHAPTER_PAD_AFTER_MS: u64 = 700;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeepSegment {
    pub start_ms: u64,
    pub end_ms: u64,
    pub out_start_ms: u64,
}

impl KeepSegment {
    pub fn len_ms(&self) -> u64 {
        self.end_ms.saturating_sub(self.start_ms)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct AssemblyPlan {
    pub segments: Vec<KeepSegment>,
    pub final_duration_ms: u64,
    pub trimmed_dead_air_ms: u64,
    pub pruned_action_count: usize,
    pub surviving_events: Vec<TimelineEvent>,
}

fn merge_intervals(mut raw: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    raw.sort_by_key(|a| (a.0, a.1));
    let mut merged: Vec<(u64, u64)> = Vec::new();
    for (s, e) in raw {
        if e <= s {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if s <= last.1 {
                last.1 = last.1.max(e);
                continue;
            }
        }
        merged.push((s, e));
    }
    merged
}

fn map_timestamp(orig_ms: u64, segments: &[KeepSegment]) -> u64 {
    for seg in segments {
        if orig_ms >= seg.start_ms && orig_ms <= seg.end_ms {
            return seg.out_start_ms + (orig_ms - seg.start_ms);
        }
    }
    segments
        .iter()
        .min_by_key(|seg| {
            if orig_ms < seg.start_ms {
                seg.start_ms - orig_ms
            } else {
                orig_ms - seg.end_ms
            }
        })
        .map(|seg| {
            if orig_ms < seg.start_ms {
                seg.out_start_ms
            } else {
                seg.out_start_ms + seg.len_ms()
            }
        })
        .unwrap_or(0)
}

/// Computes which intervals of the raw screen recording survive dead-air trimming
/// and undone/failed action pruning (§11.4).
pub fn compute_assembly_plan(
    raw_duration_ms: u64,
    events: &[TimelineEvent],
    trim_dead_air: bool,
    prune_undone_actions: bool,
) -> AssemblyPlan {
    let mut pruned_action_count = 0usize;
    let mut kept_raw_events = Vec::with_capacity(events.len());
    let mut excluded_spans: Vec<(u64, u64)> = Vec::new();

    for ev in events {
        match ev {
            TimelineEvent::ToolAction {
                start_offset_ms,
                end_offset_ms,
                outcome,
                ..
            } if prune_undone_actions
                && matches!(
                    outcome,
                    ToolActionOutcome::Undone | ToolActionOutcome::Failed
                ) =>
            {
                pruned_action_count += 1;
                excluded_spans.push((*start_offset_ms, *end_offset_ms));
            }
            other => kept_raw_events.push(other.clone()),
        }
    }

    let intervals: Vec<(u64, u64)> = if trim_dead_air {
        let mut active = Vec::new();
        for ev in &kept_raw_events {
            match ev {
                TimelineEvent::ToolAction {
                    start_offset_ms,
                    end_offset_ms,
                    ..
                }
                | TimelineEvent::CursorGesture {
                    start_offset_ms,
                    end_offset_ms,
                    ..
                } => {
                    let s = start_offset_ms.saturating_sub(PRE_ACTION_PAD_MS);
                    let e = (*end_offset_ms)
                        .saturating_add(POST_ACTION_PAD_MS)
                        .min(raw_duration_ms);
                    active.push((s, e));
                }
                TimelineEvent::Chapter { offset_ms, .. } => {
                    let s = offset_ms.saturating_sub(CHAPTER_PAD_BEFORE_MS);
                    let e = (*offset_ms)
                        .saturating_add(CHAPTER_PAD_AFTER_MS)
                        .min(raw_duration_ms);
                    active.push((s, e));
                }
            }
        }
        if active.is_empty() && pruned_action_count == 0 && raw_duration_ms > 0 {
            vec![(0, raw_duration_ms)]
        } else {
            merge_intervals(active)
        }
    } else if prune_undone_actions && !excluded_spans.is_empty() {
        let ex = merge_intervals(excluded_spans);
        let mut keep = Vec::new();
        let mut cursor = 0u64;
        for (es, ee) in ex {
            if es > cursor {
                keep.push((cursor, es.min(raw_duration_ms)));
            }
            cursor = cursor.max(ee).min(raw_duration_ms);
        }
        if cursor < raw_duration_ms {
            keep.push((cursor, raw_duration_ms));
        }
        keep
    } else if raw_duration_ms > 0 {
        vec![(0, raw_duration_ms)]
    } else {
        vec![]
    };

    let mut out_cursor = 0u64;
    let mut segments = Vec::with_capacity(intervals.len());
    for (start_ms, end_ms) in intervals {
        let len = end_ms.saturating_sub(start_ms);
        if len == 0 {
            continue;
        }
        segments.push(KeepSegment {
            start_ms,
            end_ms,
            out_start_ms: out_cursor,
        });
        out_cursor += len;
    }

    let final_duration_ms = out_cursor;
    let trimmed_dead_air_ms = raw_duration_ms.saturating_sub(final_duration_ms);

    let surviving_events = kept_raw_events
        .into_iter()
        .map(|ev| match ev {
            TimelineEvent::ToolAction {
                action_id,
                target_uri,
                start_offset_ms,
                end_offset_ms,
                target_rect,
                cursor_hint,
                cursor_gesture,
                reason,
                outcome,
            } => TimelineEvent::ToolAction {
                action_id,
                target_uri,
                start_offset_ms: map_timestamp(start_offset_ms, &segments),
                end_offset_ms: map_timestamp(end_offset_ms, &segments),
                target_rect,
                cursor_hint,
                cursor_gesture,
                reason,
                outcome,
            },
            TimelineEvent::CursorGesture {
                start_offset_ms,
                end_offset_ms,
                gesture,
                target_rect,
                to_rect,
                ink_trail,
                reason,
            } => TimelineEvent::CursorGesture {
                start_offset_ms: map_timestamp(start_offset_ms, &segments),
                end_offset_ms: map_timestamp(end_offset_ms, &segments),
                gesture,
                target_rect,
                to_rect,
                ink_trail,
                reason,
            },
            TimelineEvent::Chapter { offset_ms, title } => TimelineEvent::Chapter {
                offset_ms: map_timestamp(offset_ms, &segments),
                title,
            },
        })
        .collect();

    AssemblyPlan {
        segments,
        final_duration_ms,
        trimmed_dead_air_ms,
        pruned_action_count,
        surviving_events,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use a2g_protocol::{CursorGestureType, CursorHint, LogicalRect};

    #[test]
    fn trims_dead_air_and_prunes_undone_actions() {
        let base_rect = LogicalRect {
            x: 100.0,
            y: 100.0,
            width: 80.0,
            height: 30.0,
        };
        let events = vec![
            // Active action 1: [1000..1200] -> keep window [600..1800] (1200ms)
            TimelineEvent::ToolAction {
                action_id: "act-1".into(),
                target_uri: "a2g://app/win/tools/seek".into(),
                start_offset_ms: 1000,
                end_offset_ms: 1200,
                target_rect: Some(base_rect.clone()),
                cursor_hint: Some(CursorHint::Pointer),
                cursor_gesture: CursorGestureType::Click,
                reason: None,
                outcome: ToolActionOutcome::Completed,
            },
            // Undone action at [3000..3300] -> pruned!
            TimelineEvent::ToolAction {
                action_id: "act-2".into(),
                target_uri: "a2g://app/win/tools/bad".into(),
                start_offset_ms: 3000,
                end_offset_ms: 3300,
                target_rect: Some(base_rect.clone()),
                cursor_hint: None,
                cursor_gesture: CursorGestureType::Click,
                reason: None,
                outcome: ToolActionOutcome::Undone,
            },
            // Active gesture 2: [6000..6500] -> keep window [5600..7100] (1500ms)
            TimelineEvent::CursorGesture {
                start_offset_ms: 6000,
                end_offset_ms: 6500,
                gesture: CursorGestureType::Circle,
                target_rect: base_rect,
                to_rect: None,
                ink_trail: true,
                reason: None,
            },
        ];

        let plan = compute_assembly_plan(10_000, &events, true, true);
        assert_eq!(plan.pruned_action_count, 1);
        assert_eq!(plan.segments.len(), 2);
        assert_eq!(plan.segments[0].start_ms, 600);
        assert_eq!(plan.segments[0].end_ms, 1800);
        assert_eq!(plan.segments[1].start_ms, 5600);
        assert_eq!(plan.segments[1].end_ms, 7100);
        assert_eq!(plan.final_duration_ms, 2700);
        assert_eq!(plan.trimmed_dead_air_ms, 7300);
        assert_eq!(plan.surviving_events.len(), 2);
    }
}
