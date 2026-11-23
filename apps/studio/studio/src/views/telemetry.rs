//! Live telemetry, state inspector, audit viewer (M6.5).

use rune::{col, row, text, El};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use studio_core::messages::StudioCmd;

use super::explorer::section_title;
use crate::icons;
use crate::shell::{issue_id, UiState};

pub fn telemetry_main(s: &UiState, kit: &Kit) -> El {
    let mut root = col().key("telemetry").gap(8.0);
    root = root.child(section_title(
        kit,
        &format!(
            "Events ({} buffered, {} dropped{})",
            s.core.events.len(),
            s.core.events_dropped,
            if s.core.events_paused { ", paused" } else { "" },
        ),
    ));
    root = root.child(
        row()
            .key("event-bar")
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(
                TextInput::new(&s.filter_edit)
                    .label("Topic glob filter (comma-separated)")
                    .placeholder("a2g://*/*/state/*")
                    .leading_icon(&icons::SEARCH)
                    .on_edit(|s: &mut UiState| &mut s.filter_edit)
                    .on_change(|s: &mut UiState, _| {
                        s.core.event_filter = s.filter_edit.text.clone();
                    })
                    .build(kit),
            )
            .child(
                Button::new(if s.core.events_paused {
                    "Resume"
                } else {
                    "Pause"
                })
                .icon(if s.core.events_paused {
                    &icons::PLAY
                } else {
                    &icons::PAUSE
                })
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut UiState| {
                    s.core.events_paused = !s.core.events_paused;
                })
                .build(kit),
            )
            .child(
                Button::new("Clear")
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut UiState| {
                        s.core.events.clear();
                        s.core.events_dropped = 0;
                    })
                    .build(kit),
            ),
    );
    let rows: Vec<_> = s
        .core
        .filtered_events()
        .into_iter()
        .rev()
        .take(50)
        .collect();
    if rows.is_empty() {
        root = root.child(
            text("No events match — subscribe is automatic on connect.")
                .key("events-empty")
                .font(kit.ty.ui)
                .color(kit.c.text_faint),
        );
    }
    for e in rows {
        let payload = serde_json::to_string(&e.payload).unwrap_or_default();
        root = root.child(
            text(format!("{} · {}", e.topic, truncate(&payload, 120)))
                .key(format!("ev-{}-{}", e.topic, e.timestamp))
                .font(kit.ty.small)
                .color(kit.c.text_base),
        );
    }

    root = root.child(section_title(
        kit,
        &format!("States ({})", s.core.states.len()),
    ));
    let mut uris: Vec<&String> = s.core.states.keys().collect();
    uris.sort();
    for uri in uris {
        let entry = &s.core.states[uri];
        let uri_c = uri.clone();
        let uri_c2 = uri.clone();
        let mut block = col().key(format!("state-{uri}")).gap(2.0).child(
            text(format!(
                "{uri} · rev {}{}",
                entry.revision,
                if entry.resynced { " · resynced" } else { "" }
            ))
            .key(format!("statehead-{uri}"))
            .font(kit.ty.ui_medium)
            .color(kit.c.text_base),
        );
        if !entry.flashed_paths.is_empty() {
            block = block.child(
                text(format!("flashed: {}", entry.flashed_paths.join(", ")))
                    .key(format!("flash-{uri}"))
                    .font(kit.ty.small)
                    .color(kit.c.text_accent),
            );
        }
        block = block.child(crate::shell::xscroll(
            text(truncate(
                &serde_json::to_string_pretty(&entry.snapshot).unwrap_or_default(),
                800,
            ))
            .key(format!("snap-{uri}"))
            .font(kit.ty.small)
            .color(kit.c.text_muted),
            &format!("snap-{uri}"),
            kit,
        ));
        block = block.child(
            row()
                .key(format!("stateactions-{uri}"))
                .gap(4.0)
                .flex_wrap()
                .child(
                    Button::new("Read")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut UiState| {
                            let id = issue_id();
                            s.issue(StudioCmd::ReadState {
                                req_id: id,
                                uri: uri_c.clone(),
                            });
                        })
                        .build(kit),
                )
                .child(
                    Button::new("Snapshot")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut UiState| {
                            let id = issue_id();
                            s.issue(StudioCmd::SnapshotState {
                                req_id: id,
                                uri: uri_c2.clone(),
                            });
                        })
                        .build(kit),
                ),
        );
        root = root.child(block);
    }
    root
}

pub fn audit_main(s: &UiState, kit: &Kit) -> El {
    let mut root = col().key("audit").gap(8.0);
    root = root.child(section_title(
        kit,
        &format!("Audit ({} rows)", s.core.audit_rows.len()),
    ));
    root = root.child(
        row()
            .key("audit-bar")
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(
                TextInput::new(&s.audit_edit)
                    .label("Agent filter")
                    .placeholder("alice")
                    .leading_icon(&icons::SEARCH)
                    .on_edit(|s: &mut UiState| &mut s.audit_edit)
                    .on_change(|s: &mut UiState, _| {
                        s.core.audit_agent_filter = s.audit_edit.text.clone();
                    })
                    .build(kit),
            )
            .child(
                Button::new("Refresh")
                    .icon(&icons::REFRESH)
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut UiState| {
                        let id = issue_id();
                        s.issue(StudioCmd::RefreshAudit { req_id: id });
                    })
                    .build(kit),
            )
            .child(
                Button::new(if s.core.audit_newest_first {
                    "Newest first"
                } else {
                    "Oldest first"
                })
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut UiState| {
                    s.core.audit_newest_first = !s.core.audit_newest_first;
                })
                .build(kit),
            ),
    );
    let rows = s.core.filtered_audit();
    if rows.is_empty() {
        root = root.child(
            text("No audit rows — run a tool or press Refresh.")
                .key("audit-empty")
                .font(kit.ty.ui)
                .color(kit.c.text_faint),
        );
    }
    for r in rows.into_iter().take(50) {
        root = root.child(
            text(format!(
                "{} · {} · {} → {}",
                r.timestamp, r.event_type, r.agent_id, r.target_uri
            ))
            .key(format!(
                "audit-{}-{}-{}",
                r.timestamp, r.event_type, r.target_uri
            ))
            .font(kit.ty.small)
            .color(kit.c.text_base),
        );
    }
    root
}

fn truncate(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.to_string()
    } else {
        format!("{}…", &s[..n])
    }
}
