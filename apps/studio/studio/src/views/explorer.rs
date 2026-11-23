//! Apps explorer sidebar + capability inspector (M6.3).

use rune::{col, icon, row, text, El};
use rune_kit::{Button, ButtonVariant, Kit, Sidebar, SidebarRow, SidebarSection};

use studio_core::messages::StudioCmd;
use studio_core::state::MainView;

use crate::icons;
use crate::shell::{issue_id, UiState};

/// Sidebar: connection header, view switcher, app list, footer actions.
pub fn app_sidebar(s: &UiState, kit: &Kit) -> El {
    let conn = match &s.core.connection {
        studio_core::messages::ConnectionState::Live { broker_version, .. } => {
            format!("broker {broker_version}")
        }
        studio_core::messages::ConnectionState::Connecting { .. } => "connecting…".into(),
        studio_core::messages::ConnectionState::Offline { .. } => "offline".into(),
    };
    let mut apps_section = SidebarSection::new("Apps").count(s.core.apps.len());
    if s.core.apps.is_empty() {
        apps_section = apps_section.row(
            text("No apps connected — start an app, then Refresh.")
                .key("apps-empty")
                .font(kit.ty.small)
                .color(kit.c.text_faint),
        );
    }
    for (uri, app) in &s.core.apps {
        let selected = s.core.selected_app.as_deref() == Some(uri.as_str());
        let focused = if app.focused { " · @focused" } else { "" };
        let counts = format!(
            "pid {} · {} tools{}{}",
            app.pid,
            app.tool_count(),
            focused,
            if app.inspected {
                ""
            } else {
                " · tap to inspect"
            }
        );
        let uri_c = uri.clone();
        apps_section = apps_section.row(
            SidebarRow::new(format!("{} — {}", app.app_id, app.window_title))
                .icon(&icons::APP_WINDOW)
                .subtitle(counts)
                .height(45.0)
                .selected(selected)
                .on_select(move |s: &mut UiState, _| {
                    s.core.selected_app = Some(uri_c.clone());
                    s.core.selected_tool = None;
                    let id = issue_id();
                    s.issue(StudioCmd::InspectApp {
                        req_id: id,
                        instance_uri: uri_c.clone(),
                    });
                })
                .build(kit)
                .key(uri.clone()),
        );
    }

    let views = SidebarSection::new("Views")
        .row(view_row(
            s,
            kit,
            "Explorer",
            &icons::APP_WINDOW,
            MainView::Explorer,
        ))
        .row(view_row(s, kit, "Runner", &icons::WRENCH, MainView::Runner))
        .row(view_row(
            s,
            kit,
            "Telemetry",
            &icons::ACTIVITY,
            MainView::Telemetry,
        ))
        .row(view_row(
            s,
            kit,
            "Audit",
            &icons::FILE_TEXT,
            MainView::Audit,
        ))
        .row(view_row(
            s,
            kit,
            "Workspace",
            &icons::LAYOUT_GRID,
            MainView::Workspace,
        ));

    Sidebar::new()
        .label("Studio sidebar")
        .header(
            row()
                .key("conn-header")
                .gap(6.0)
                .child(
                    text("AgentBus")
                        .key("t1")
                        .font(kit.ty.ui_medium)
                        .color(kit.c.text_base),
                )
                .child(
                    text(conn)
                        .key("t2")
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                ),
        )
        .section(views)
        .section(apps_section)
        .footer(
            Button::new("Refresh apps")
                .icon(&icons::REFRESH)
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut UiState| {
                    let id = issue_id();
                    s.issue(StudioCmd::ListApps { req_id: id });
                })
                .build(kit)
                .key("action-refresh"),
        )
        .build(kit)
}

fn view_row(s: &UiState, kit: &Kit, label: &str, ic: &'static rune::Icon, view: MainView) -> El {
    let label = label.to_string();
    let selected = s.core.main_view == view;
    let l2 = label.clone();
    SidebarRow::new(label)
        .icon(ic)
        .selected(selected)
        .on_select(move |s: &mut UiState, _| {
            s.core.main_view = view;
            let _ = l2;
        })
        .build(kit)
        .key(l2)
}

/// Inspector pane: selected app's tools/states/events.
pub fn inspector_pane(s: &UiState, kit: &Kit) -> El {
    inspector_main(s, kit)
}

/// Main pane when Explorer is active (same content as the inspector).
pub fn inspector_main(s: &UiState, kit: &Kit) -> El {
    let Some(uri) = s.core.selected_app.clone() else {
        return col().key("inspector-empty").gap(6.0).child(
            text("Select an app to inspect its tools, states and events.")
                .key("hint")
                .font(kit.ty.ui)
                .color(kit.c.text_muted),
        );
    };
    let Some(app) = s.core.apps.get(&uri) else {
        return col().key("inspector-gone").child(
            text("App disconnected.")
                .key("hint")
                .font(kit.ty.ui)
                .color(kit.c.text_muted),
        );
    };
    let mut root = col().key("inspector").gap(10.0).child(
        row()
            .key("app-head")
            .gap(8.0)
            .center_y()
            .child(
                icon(&icons::APP_WINDOW, 20.0)
                    .key("app-icon")
                    .color(kit.c.icon_base),
            )
            .child(
                text(format!("{} — {}", app.app_id, app.window_title))
                    .key("app-title")
                    .font(kit.ty.ui_medium)
                    .color(kit.c.text_base),
            ),
    );
    root = root.child(
        text(format!(
            "pid {} · {} tools · {} states · {} events{}",
            app.pid,
            app.tool_count(),
            app.state_count(),
            app.event_count(),
            if app.focused { " · @focused" } else { "" },
        ))
        .key("app-meta")
        .font(kit.ty.small)
        .color(kit.c.text_muted),
    );
    root = root.child(section_title(kit, &format!("Tools ({})", app.tools.len())));
    for t in &app.tools {
        let tier = format!("{:?}", t.tier).to_lowercase();
        let name = t.name.clone();
        let undo = if t.undoable { " · undo" } else { "" };
        let label = format!("{} [{tier}]{undo}", t.name);
        let n2 = name.clone();
        root = root.child(
            row()
                .key(format!("tool-{name}"))
                .gap(6.0)
                .center_y()
                .flex_wrap()
                .child(
                    Button::new(label)
                        .icon(&icons::WRENCH)
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut UiState| s.select_tool(n2.clone()))
                        .build(kit),
                )
                .child(
                    text(format!("{:?} · {}", t.default_visual_mode, t.description))
                        .key(format!("toolmeta-{name}"))
                        .font(kit.ty.small)
                        .color(kit.c.text_faint),
                ),
        );
    }
    root = root.child(section_title(
        kit,
        &format!("States ({})", app.states.len()),
    ));
    for st in &app.states {
        let uri_c = st.uri.clone();
        root = root.child(
            row()
                .key(format!("state-{uri_c}"))
                .gap(6.0)
                .center_y()
                .flex_wrap()
                .child(
                    text(format!("{} · rev {}", st.name, st.revision))
                        .key(format!("statemeta-{uri_c}"))
                        .font(kit.ty.ui)
                        .color(kit.c.text_base),
                )
                .child(
                    icon(&icons::DATABASE, 14.0)
                        .key(format!("stateicon-{uri_c}"))
                        .color(kit.c.icon_muted),
                )
                .child(
                    Button::new("Read")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut UiState| {
                            let id = issue_id();
                            s.issue(StudioCmd::ReadState {
                                req_id: id,
                                uri: uri_c.clone(),
                            });
                            s.core.main_view = MainView::Telemetry;
                        })
                        .build(kit),
                ),
        );
    }
    root = root.child(section_title(
        kit,
        &format!("Events ({})", app.events.len()),
    ));
    for e in &app.events {
        root = root.child(
            row()
                .key(format!("eventrow-{}", e.topic))
                .gap(6.0)
                .center_y()
                .child(
                    icon(&icons::ACTIVITY, 14.0)
                        .key(format!("eventicon-{}", e.topic))
                        .color(kit.c.icon_muted),
                )
                .child(
                    text(format!(
                        "{} · debounce {}ms",
                        e.topic,
                        e.default_debounce_ms.unwrap_or(0)
                    ))
                    .key(format!("event-{}", e.topic))
                    .font(kit.ty.ui)
                    .color(kit.c.text_base),
                ),
        );
    }
    root
}

pub fn section_title(kit: &Kit, title: &str) -> El {
    col()
        .key(format!("section-{title}"))
        .w_full()
        .gap(4.0)
        .child(
            text(title.to_string())
                .key(format!("section-text-{title}"))
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            row()
                .key(format!("section-div-{title}"))
                .h(1.0)
                .w_full()
                .fill(kit.c.border_muted),
        )
}
