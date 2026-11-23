//! Visual workspace controller: snap grid, tile presets, snapshots (M6.6).

use rune::{col, icon, row, text, El};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use studio_core::messages::StudioCmd;

use super::explorer::section_title;
use crate::icons;
use crate::shell::{issue_id, UiState};

const ZONES: &[&str] = &[
    "left-half",
    "right-half",
    "top-half",
    "bottom-half",
    "top-left",
    "top-right",
    "bottom-left",
    "bottom-right",
    "center-80",
    "center-60",
];

const PRESETS: &[(&str, usize)] = &[
    ("split-horizontal", 2),
    ("main-and-stack", 2),
    ("grid-2x2", 4),
];

pub fn workspace_main(s: &UiState, kit: &Kit) -> El {
    let mut root = col().key("workspace").gap(8.0);
    root = root.child(section_title(
        kit,
        &format!("Displays ({})", s.core.displays.len()),
    ));
    if s.core.displays.is_empty() {
        root = root.child(
            text("No display data — connect to a live broker.")
                .key("displays-empty")
                .font(kit.ty.ui)
                .color(kit.c.text_faint),
        );
    }
    for d in &s.core.displays {
        root = root.child(
            row()
                .key(format!("displayrow-{}", d.display_id))
                .gap(6.0)
                .center_y()
                .child(
                    icon(&icons::MONITOR, 16.0)
                        .key(format!("displayicon-{}", d.display_id))
                        .color(kit.c.icon_muted),
                )
                .child(
                    text(format!(
                        "{} · {} · {}x{} work {}x{} @{}x{}",
                        d.display_id,
                        if d.is_primary { "primary" } else { "secondary" },
                        d.bounds.width,
                        d.bounds.height,
                        d.work_area.width,
                        d.work_area.height,
                        d.scale_factor,
                        d.scale_factor,
                    ))
                    .key(format!("display-{}", d.display_id))
                    .font(kit.ty.ui)
                    .color(kit.c.text_base),
                ),
        );
    }

    root = root.child(section_title(kit, "Snap focused app"));
    {
        let mut grid = row().key("snap-grid").gap(4.0).flex_wrap();
        for zone in ZONES {
            let z = zone.to_string();
            grid = grid.child(
                Button::new(crate::shell::pretty_label(&z))
                    .variant(ButtonVariant::Ghost)
                    .disabled(s.core.frozen)
                    .on_press(move |s: &mut UiState| {
                        let target = match s.core.focused_instance() {
                            Some(v) => v.to_string(),
                            None => {
                                s.core.status_note = "No focused app to snap.".into();
                                return;
                            }
                        };
                        let params =
                            studio_core::payloads::snap_window(&target, &z, None, 8.0, true).1;
                        let id = issue_id();
                        s.issue(StudioCmd::SnapWindow { req_id: id, params });
                    })
                    .build(kit),
            );
        }
        root = root.child(grid);
    }

    root = root.child(section_title(kit, "Tile workspace"));
    {
        let mut presets = row().key("tile-presets").gap(4.0).flex_wrap();
        for (preset, want) in PRESETS {
            let p = preset.to_string();
            let n = *want;
            presets = presets.child(
                Button::new(format!("{} ×{n}", crate::shell::pretty_label(&p)))
                    .variant(ButtonVariant::Ghost)
                    .disabled(s.core.frozen)
                    .on_press(move |s: &mut UiState| {
                        tile_first_n(s, &p, n);
                    })
                    .build(kit),
            );
        }
        root = root.child(presets);
    }
    root = root.child(
        row()
            .key("tile-opts")
            .gap(6.0)
            .center_y()
            .flex_wrap()
            .child(
                TextInput::new(&s.snap_edit)
                    .label("Snapshot name")
                    .on_edit(|s: &mut UiState| &mut s.snap_edit)
                    .build(kit),
            )
            .child(
                Button::new(if s.core.frozen {
                    "Frozen"
                } else if s.minimize_others {
                    "minimize-others: on"
                } else {
                    "minimize-others: off"
                })
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut UiState| {
                    s.minimize_others = !s.minimize_others;
                })
                .build(kit),
            ),
    );
    root = root.child(
        text("minimize-others hides every window outside the layout — including this one. Off by default.")
            .key("minimize-warn")
            .font(kit.ty.small)
            .color(kit.c.text_muted),
    );

    root = root.child(section_title(
        kit,
        &format!("Snapshots ({})", s.core.snapshots.len()),
    ));
    if s.core.snapshots.is_empty() {
        root = root.child(
            text("No snapshots yet — tiling saves one automatically.")
                .key("snapshots-empty")
                .font(kit.ty.ui)
                .color(kit.c.text_faint),
        );
    }
    for snap in s.core.snapshots.clone() {
        let sn = snap.clone();
        root = root.child(
            row()
                .key(format!("snaprow-{snap}"))
                .gap(6.0)
                .center_y()
                .flex_wrap()
                .child(
                    text(snap.clone())
                        .key(format!("snapshot-{snap}"))
                        .font(kit.ty.ui)
                        .color(kit.c.text_base),
                )
                .child(
                    Button::new("Restore")
                        .variant(ButtonVariant::Outline)
                        .disabled(s.core.frozen)
                        .on_press(move |s: &mut UiState| {
                            let params = studio_core::payloads::restore_workspace(&sn).1;
                            let id = issue_id();
                            s.issue(StudioCmd::RestoreWorkspace { req_id: id, params });
                        })
                        .build(kit),
                ),
        );
    }
    if let Some(err) = &s.core.last_error {
        root = root.child(
            text(format!(
                "E-{} {} — {}",
                err.code,
                err.message,
                err.explain()
            ))
            .key("ws-error")
            .font(kit.ty.ui)
            .color(kit.c.danger.fg),
        );
    }
    root
}

fn tile_first_n(s: &mut UiState, preset: &str, n: usize) {
    let mut uris: Vec<String> = s.core.apps.keys().cloned().collect();
    uris.sort();
    uris.truncate(n);
    if uris.len() < 2.min(n) {
        s.core.status_note = "Need at least 2 connected apps to tile.".into();
        return;
    }
    let slots: Vec<(String, String, bool)> = uris
        .into_iter()
        .enumerate()
        .map(|(i, uri)| (format!("slot-{i}"), uri, i == 0))
        .collect();
    let name = if s.snap_edit.text.trim().is_empty() {
        format!("studio-{}", s.core.runs.len())
    } else {
        s.snap_edit.text.clone()
    };
    let params = studio_core::payloads::tile_workspace(
        preset,
        slots,
        None,
        None,
        8.0,
        s.minimize_others,
        Some(name),
    )
    .1;
    let id = issue_id();
    s.issue(StudioCmd::TileWorkspace { req_id: id, params });
}
