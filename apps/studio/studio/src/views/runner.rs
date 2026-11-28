//! Interactive tool runner: schema form, execution bar, result drawer (M6.4).

use rune::{col, row, text, El, TextEdit};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use studio_core::messages::StudioCmd;
use studio_core::schema_form::{
    assemble_arguments, build_form, escalate, validate_form, FieldKind, FormField,
};

use super::explorer::section_title;
use crate::icons;
use crate::shell::{issue_id, UiState};

const VISUAL_MODES: &[&str] = &["fast", "telegraph", "confirm", "step_by_step"];
const SURFACE_POLICIES: &[&str] = &["ensure_visible", "focus_and_raise", "background"];

pub fn runner_main(s: &UiState, kit: &Kit) -> El {
    let Some(tool_name) = s.core.selected_tool.clone() else {
        return col().key("runner-empty").child(
            text("Select a tool in the Explorer to run it — no JSON typing required.")
                .key("hint")
                .font(kit.ty.ui)
                .color(kit.c.text_muted),
        );
    };
    let app = s.core.selected_app.clone().unwrap_or_default();
    let entry = s.core.apps.get(&app).and_then(|e| {
        e.tools
            .iter()
            .find(|t| Some(&t.name) == s.core.selected_tool.as_ref())
    });
    let Some(tool) = entry else {
        return col().key("runner-gone").child(
            text("Tool no longer mounted — capability patch removed it.")
                .key("hint")
                .font(kit.ty.ui)
                .color(kit.c.text_muted),
        );
    };

    let mut root = col().key("runner").gap(8.0);
    root = root.child(
        text(format!("{} — {}", tool.name, tool.description))
            .key("tool-title")
            .font(kit.ty.ui_medium)
            .color(kit.c.text_base),
    );
    let (vm, sp, forced) = escalate(
        &format!("{:?}", tool.tier).to_lowercase(),
        &s.core.visual_mode,
        &s.core.surface_policy,
    );
    root = root.child(
        text(format!(
            "tier {} · visual {} · surface {}{}{}",
            crate::shell::pretty_label(&format!("{:?}", tool.tier)),
            crate::shell::pretty_label(&vm),
            crate::shell::pretty_label(&sp),
            if forced {
                " (escalated: destructive ⇒ confirm + focus_and_raise)"
            } else {
                ""
            },
            if tool.undoable { " · undoable" } else { "" },
        ))
        .key("tool-meta")
        .font(kit.ty.small)
        .color(kit.c.text_muted),
    );

    let fields = build_form(&tool.input_schema);
    root = root.child(section_title(kit, "Arguments"));
    for f in &fields {
        root = root.child(field_el(s, kit, f));
    }
    if !s.core.form_errors.is_empty() {
        let mut errs = col().key("form-errors").gap(2.0);
        let mut paths: Vec<&String> = s.core.form_errors.keys().collect();
        paths.sort();
        for p in paths {
            for e in &s.core.form_errors[p] {
                errs = errs.child(
                    text(format!("{p}: {e}"))
                        .key(format!("err-{p}-{e}"))
                        .font(kit.ty.small)
                        .color(kit.c.danger.fg),
                );
            }
        }
        root = root.child(errs);
    }

    root = root.child(section_title(kit, "Execute"));
    root = root.child(
        row().key("reason-row").gap(6.0).center_y().child(
            TextInput::new(&s.reason_edit)
                .label("Reason")
                .placeholder("why is the agent doing this?")
                .on_edit(|s: &mut UiState| &mut s.reason_edit)
                .on_change(|s: &mut UiState, _| {
                    s.core.reason = s.reason_edit.text.clone();
                })
                .build(kit),
        ),
    );
    root = root.child(cycle_row(
        s,
        kit,
        "Visual",
        &s.core.visual_mode,
        VISUAL_MODES,
        CycleTarget::Visual,
    ));
    root = root.child(cycle_row(
        s,
        kit,
        "Surface",
        &s.core.surface_policy,
        SURFACE_POLICIES,
        CycleTarget::Surface,
    ));
    let valid = s.core.form_errors.is_empty();
    let frozen = s.core.frozen;
    let app_c = app.clone();
    let tool_c = tool_name.clone();
    root = root.child(
        Button::new(if frozen {
            "Frozen — resume first"
        } else {
            "Execute"
        })
        .icon(&icons::PLAY)
        .variant(ButtonVariant::Contrast)
        .disabled(!valid || frozen)
        .on_press(move |s: &mut UiState| {
            execute(s, app_c.clone(), tool_c.clone());
        })
        .build(kit)
        .key("action-execute"),
    );

    root = root.child(section_title(kit, "Result"));
    root = root.child(result_drawer(s, kit, &app));
    root
}

#[derive(Clone, Copy)]
enum CycleTarget {
    Visual,
    Surface,
}

fn cycle_row(
    _s: &UiState,
    kit: &Kit,
    label: &str,
    current: &str,
    options: &[&str],
    target: CycleTarget,
) -> El {
    let mut r = row()
        .key(format!("cycle-{label}"))
        .gap(4.0)
        .center_y()
        .flex_wrap()
        .child(
            text(format!("{label}:"))
                .key(format!("cycle-label-{label}"))
                .font(kit.ty.small)
                .color(kit.c.text_muted),
        );
    for opt in options {
        let o = opt.to_string();
        let selected = current == *opt;
        r = r.child(
            Button::new(crate::shell::pretty_label(&o))
                .variant(if selected {
                    ButtonVariant::Contrast
                } else {
                    ButtonVariant::Ghost
                })
                .on_press(move |s: &mut UiState| match target {
                    CycleTarget::Visual => s.core.visual_mode = o.clone(),
                    CycleTarget::Surface => s.core.surface_policy = o.clone(),
                })
                .build(kit),
        );
    }
    r
}

fn execute(s: &mut UiState, app: String, tool: String) {
    let schema = s
        .core
        .apps
        .get(&app)
        .and_then(|e| e.tools.iter().find(|t| t.name == tool))
        .map(|t| {
            (
                t.input_schema.clone(),
                format!("{:?}", t.tier).to_lowercase(),
            )
        });
    let Some((schema, tier)) = schema else { return };
    let fields = build_form(&schema);
    let errors = validate_form(&fields, &s.core.form_values);
    s.core.form_errors = errors;
    if !s.core.form_errors.is_empty() {
        return;
    }
    let arguments = assemble_arguments(&fields, &s.core.form_values);
    let reason = if s.reason_edit.text.trim().is_empty() {
        None
    } else {
        Some(s.reason_edit.text.clone())
    };
    let (vm, sp, _) = escalate(&tier, &s.core.visual_mode, &s.core.surface_policy);
    let ctx = a2g_protocol::ExecutionContext {
        agent_id: "studio".into(),
        visual_mode: match vm.as_str() {
            "telegraph" => Some(a2g_protocol::VisualMode::Telegraph),
            "fast" => Some(a2g_protocol::VisualMode::Fast),
            "confirm" => Some(a2g_protocol::VisualMode::Confirm),
            _ => Some(a2g_protocol::VisualMode::StepByStep),
        },
        cursor_gesture: None,
        surface_policy: match sp.as_str() {
            "ensure_visible" => Some(a2g_protocol::SurfacePolicy::EnsureVisible),
            "focus_and_raise" => Some(a2g_protocol::SurfacePolicy::FocusAndRaise),
            _ => Some(a2g_protocol::SurfacePolicy::Background),
        },
        reason,
    };
    let target = format!("{app}/tools/{tool}");
    let id = issue_id();
    s.issue(StudioCmd::InvokeTool {
        req_id: id,
        target,
        arguments,
        execution_context: serde_json::to_value(ctx).unwrap_or_default(),
    });
}

fn result_drawer(s: &UiState, kit: &Kit, app: &str) -> El {
    let Some(run) = s.core.runs.last() else {
        return text("No runs yet.")
            .key("no-runs")
            .font(kit.ty.ui)
            .color(kit.c.text_faint);
    };
    let mut root = col().key("result").gap(4.0);
    match &run.outcome {
        Ok(r) => {
            root = root.child(
                text(format!(
                    "completed · {}ms · action {}",
                    r.duration_ms.unwrap_or(0),
                    r.action_id.as_deref().unwrap_or("—")
                ))
                .key("run-ok")
                .font(kit.ty.ui)
                .color(kit.c.text_base),
            );
            if let Some(data) = &r.data {
                root = root.child(crate::shell::xscroll(
                    text(truncate(
                        &serde_json::to_string_pretty(data).unwrap_or_default(),
                        2000,
                    ))
                    .key("run-data")
                    .font(kit.ty.small)
                    .color(kit.c.text_base),
                    "run-data",
                    kit,
                ));
            }
            if let Some(delta) = &r.state_delta {
                for op in delta {
                    root = root.child(
                        text(format!("Δ {} {}", op.op, op.path))
                            .key(format!("delta-{}-{}", op.op, op.path))
                            .font(kit.ty.small)
                            .color(kit.c.text_muted),
                    );
                }
            }
            if let Some(action) = s.core.undo_available.get(app) {
                let a2 = action.clone();
                let app2 = app.to_string();
                root = root.child(
                    Button::new("Undo")
                        .icon(&icons::UNDO)
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut UiState| {
                            let id = issue_id();
                            s.issue(StudioCmd::UndoAction {
                                req_id: id,
                                target_instance: app2.clone(),
                                action_id: a2.clone(),
                            });
                        })
                        .build(kit)
                        .key("action-undo"),
                );
            }
        }
        Err(f) => {
            root = root.child(
                text(format!("E-{} {} — {}", f.code, f.message, f.explain()))
                    .key("run-err")
                    .font(kit.ty.ui)
                    .color(kit.c.danger.fg),
            );
        }
    }
    root
}

fn field_el(s: &UiState, kit: &Kit, f: &FormField) -> El {
    match &f.kind {
        FieldKind::Object { children } => {
            let mut c = col().key(format!("obj-{}", f.path)).gap(4.0).child(
                text(if f.title.is_empty() {
                    f.path.clone()
                } else {
                    f.title.clone()
                })
                .key(format!("objtitle-{}", f.path))
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
            );
            for ch in children {
                c = c.child(field_el(s, kit, ch));
            }
            c
        }
        FieldKind::Text => {
            let edit = s
                .field_edits
                .get(&f.path)
                .cloned()
                .unwrap_or_else(|| TextEdit::new(""));
            let path = f.path.clone();
            let path2 = f.path.clone();
            let title = if f.title.is_empty() {
                f.path.clone()
            } else {
                f.title.clone()
            };
            let desc = f.description.clone();
            let req = if f.required { " *" } else { "" };
            row()
                .key(format!("text-{}", f.path))
                .gap(6.0)
                .center_y()
                .child(
                    TextInput::new(&edit)
                        .label(format!("{title}{req}"))
                        .placeholder(desc)
                        .on_edit(move |s: &mut UiState| {
                            s.field_edits
                                .entry(path.clone())
                                .or_insert_with(|| TextEdit::new(""))
                        })
                        .on_change(move |s: &mut UiState, _| {
                            if let Some(e) = s.field_edits.get(&path2) {
                                s.core.form_values.insert(
                                    path2.clone(),
                                    serde_json::Value::String(e.text.clone()),
                                );
                            }
                        })
                        .build(kit),
                )
        }
        FieldKind::RawJson { reason } => {
            let edit = s
                .field_edits
                .get(&f.path)
                .cloned()
                .unwrap_or_else(|| TextEdit::new(""));
            let path = f.path.clone();
            let path2 = f.path.clone();
            row()
                .key(format!("raw-{}", f.path))
                .gap(6.0)
                .center_y()
                .child(
                    TextInput::new(&edit)
                        .label(format!("{} (JSON — {reason})", f.title))
                        .on_edit(move |s: &mut UiState| {
                            s.field_edits
                                .entry(path.clone())
                                .or_insert_with(|| TextEdit::new(""))
                        })
                        .on_change(move |s: &mut UiState, _| {
                            if let Some(e) = s.field_edits.get(&path2) {
                                let v: serde_json::Value = serde_json::from_str(&e.text)
                                    .unwrap_or(serde_json::Value::String(e.text.clone()));
                                s.core.form_values.insert(path2.clone(), v);
                            }
                        })
                        .build(kit),
                )
        }
        FieldKind::Boolean => {
            let on = s
                .core
                .form_values
                .get(&f.path)
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let path = f.path.clone();
            row()
                .key(format!("bool-{}", f.path))
                .gap(6.0)
                .center_y()
                .child(
                    text(f.title.clone())
                        .key(format!("booltitle-{}", f.path))
                        .font(kit.ty.ui)
                        .color(kit.c.text_base),
                )
                .child(
                    Button::new(if on { "on" } else { "off" })
                        .variant(if on {
                            ButtonVariant::Contrast
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_press(move |s: &mut UiState| {
                            let cur = s
                                .core
                                .form_values
                                .get(&path)
                                .and_then(|v| v.as_bool())
                                .unwrap_or(false);
                            s.core
                                .form_values
                                .insert(path.clone(), serde_json::Value::Bool(!cur));
                        })
                        .build(kit),
                )
        }
        FieldKind::Number { minimum, maximum } => stepper_row(s, kit, f, 1.0, *minimum, *maximum),
        FieldKind::Integer { minimum, maximum } => stepper_row(
            s,
            kit,
            f,
            1.0,
            minimum.map(|v| v as f64),
            maximum.map(|v| v as f64),
        ),
        FieldKind::Enum { options } => {
            let mut r = row()
                .key(format!("enum-{}", f.path))
                .gap(4.0)
                .center_y()
                .flex_wrap()
                .child(
                    text(f.title.clone())
                        .key(format!("enumtitle-{}", f.path))
                        .font(kit.ty.ui)
                        .color(kit.c.text_base),
                );
            for opt in options {
                let o = opt.clone();
                let path = f.path.clone();
                let selected = s
                    .core
                    .form_values
                    .get(&f.path)
                    .and_then(|v| v.as_str())
                    .is_some_and(|v| v == o);
                r = r.child(
                    Button::new(crate::shell::pretty_label(&o))
                        .variant(if selected {
                            ButtonVariant::Contrast
                        } else {
                            ButtonVariant::Ghost
                        })
                        .on_press(move |s: &mut UiState| {
                            s.core
                                .form_values
                                .insert(path.clone(), serde_json::Value::String(o.clone()));
                        })
                        .build(kit),
                );
            }
            r
        }
        FieldKind::Array { .. } => {
            let (items, path) = (
                s.core
                    .form_values
                    .get(&f.path)
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default(),
                f.path.clone(),
            );
            let mut c = col().key(format!("arr-{}", f.path)).gap(2.0).child(
                text(f.title.clone())
                    .key(format!("arrtitle-{}", f.path))
                    .font(kit.ty.ui)
                    .color(kit.c.text_base),
            );
            for (i, item) in items.iter().enumerate() {
                c = c.child(
                    text(format!("[{i}] {item}"))
                        .key(format!("arritem-{}-{i}", f.path))
                        .font(kit.ty.small)
                        .color(kit.c.text_muted),
                );
            }
            let p2 = path.clone();
            c.child(
                row()
                    .key(format!("arractions-{}", f.path))
                    .gap(4.0)
                    .child(
                        Button::new("Add item")
                            .icon(&icons::PLUS)
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut UiState| {
                                let mut arr = s
                                    .core
                                    .form_values
                                    .get(&path)
                                    .and_then(|v| v.as_array())
                                    .cloned()
                                    .unwrap_or_default();
                                arr.push(serde_json::Value::String(String::new()));
                                s.core
                                    .form_values
                                    .insert(path.clone(), serde_json::Value::Array(arr));
                            })
                            .build(kit),
                    )
                    .child(
                        Button::new("Remove last")
                            .icon(&icons::X)
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut UiState| {
                                let mut arr = s
                                    .core
                                    .form_values
                                    .get(&p2)
                                    .and_then(|v| v.as_array())
                                    .cloned()
                                    .unwrap_or_default();
                                arr.pop();
                                s.core
                                    .form_values
                                    .insert(p2.clone(), serde_json::Value::Array(arr));
                            })
                            .build(kit),
                    ),
            )
        }
    }
}

fn stepper_row(
    s: &UiState,
    kit: &Kit,
    f: &FormField,
    step: f64,
    min: Option<f64>,
    max: Option<f64>,
) -> El {
    let cur = s
        .core
        .form_values
        .get(&f.path)
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let path = f.path.clone();
    let p2 = f.path.clone();
    let bounds = match (min, max) {
        (Some(a), Some(b)) => format!(" [{a}..{b}]"),
        (Some(a), None) => format!(" [≥{a}]"),
        (None, Some(b)) => format!(" [≤{b}]"),
        _ => String::new(),
    };
    row()
        .key(format!("num-{}", f.path))
        .gap(4.0)
        .center_y()
        .child(
            text(format!("{}{bounds}", f.title))
                .key(format!("numtitle-{}", f.path))
                .font(kit.ty.ui)
                .color(kit.c.text_base),
        )
        .child(
            Button::new("−")
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut UiState| {
                    bump(s, &path, -step, min, max);
                })
                .build(kit),
        )
        .child(
            text(format!("{cur}"))
                .key(format!("numval-{}", f.path))
                .font(kit.ty.ui_medium)
                .color(kit.c.text_base),
        )
        .child(
            Button::new("+")
                .variant(ButtonVariant::Ghost)
                .on_press(move |s: &mut UiState| {
                    bump(s, &p2, step, min, max);
                })
                .build(kit),
        )
}

fn bump(s: &mut UiState, path: &str, delta: f64, min: Option<f64>, max: Option<f64>) {
    let cur = s
        .core
        .form_values
        .get(path)
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let mut v = cur + delta;
    if let Some(m) = min {
        v = v.max(m);
    }
    if let Some(m) = max {
        v = v.min(m);
    }
    s.core
        .form_values
        .insert(path.to_string(), serde_json::json!(v));
}

fn truncate(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.to_string()
    } else {
        format!("{}…", &s[..n])
    }
}
