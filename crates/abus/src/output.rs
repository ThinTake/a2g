//! Human tables vs `--json` raw output. Rule: `--json` prints exactly one
//! JSON document to stdout; everything else (hints, subscription ids,
//! offline notices) goes to stderr and never contaminates piped output.

use comfy_table::{Cell, Table};
use owo_colors::OwoColorize;

/// Print `value` as pretty JSON (human mode, still valid JSON).
#[allow(dead_code)]
pub fn print_json_pretty(value: &serde_json::Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_default()
    );
}

/// Print `value` as a single compact JSON line (`--json` mode, `jq`-safe).
pub fn print_json_raw(value: &serde_json::Value) {
    println!("{}", serde_json::to_string(value).unwrap_or_default());
}

/// Generic human table with the given header columns.
pub fn table(headers: impl IntoIterator<Item = &'static str>) -> Table {
    let mut t = Table::new();
    t.set_header(headers.into_iter().map(Cell::new).collect::<Vec<_>>());
    t
}

/// Identity today: `owo-colors` already suppresses ANSI on non-TTY / `NO_COLOR`,
/// and `comfy-table` handles width. Kept as a hook for future TTY styling.
fn plain(s: &str) -> String {
    s.to_string()
}

pub fn apps_table(apps: &[serde_json::Value]) -> String {
    let mut t = Table::new();
    t.set_header(vec![
        "INSTANCE URI",
        "TRUST",
        "PID",
        "STATE",
        "FOCUSED",
        "TOOLS",
        "STATES",
        "WINDOW BOUNDS",
    ]);
    let mut rows: Vec<&serde_json::Value> = apps.iter().collect();
    rows.sort_by_key(|a| {
        a.get("instanceUri")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    });
    for a in rows {
        let uri = a.get("instanceUri").and_then(|v| v.as_str()).unwrap_or("-");
        let trust = a.get("trustTier").and_then(|v| v.as_str()).unwrap_or("-");
        let pid = a
            .get("pid")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        let focused = a
            .get("focused")
            .and_then(|v| v.as_bool())
            .map(|b| if b { "yes" } else { "no" })
            .unwrap_or("-");
        let tools = a
            .get("toolCount")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        let states = a
            .get("stateCount")
            .map(|v| v.to_string())
            .unwrap_or_else(|| "-".into());
        let bounds = a
            .get("windowBounds")
            .map(|v| {
                if v.is_null() {
                    "-".to_string()
                } else {
                    serde_json::to_string(v).unwrap_or_else(|_| "-".into())
                }
            })
            .unwrap_or_else(|| "-".into());
        t.add_row(vec![
            Cell::new(plain(uri)),
            Cell::new(plain(trust)),
            Cell::new(plain(&pid)),
            Cell::new(plain("connected")),
            Cell::new(plain(focused)),
            Cell::new(plain(&tools)),
            Cell::new(plain(&states)),
            Cell::new(plain(&bounds)),
        ]);
    }
    if apps.is_empty() {
        t.add_row(vec![
            Cell::new("(no apps connected)"),
            Cell::new(""),
            Cell::new(""),
            Cell::new(""),
            Cell::new(""),
            Cell::new(""),
            Cell::new(""),
            Cell::new(""),
        ]);
    }
    format!("{t}")
}

pub fn inspect_human(result: &serde_json::Value, show_schema: bool) -> String {
    use std::fmt::Write;
    let mut out = String::new();
    let uri = result
        .get("instanceUri")
        .and_then(|v| v.as_str())
        .unwrap_or("-");
    let _ = writeln!(out, "{} {uri}", "Instance:".bold());
    // Tools
    let tools = result
        .get("tools")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let _ = writeln!(out, "\n{} ({})", "Tools".bold(), tools.len());
    if tools.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        let mut t = Table::new();
        t.set_header(vec![
            "NAME",
            "TIER",
            "VISUAL MODE",
            "UNDOABLE",
            "DESCRIPTION",
        ]);
        for tool in &tools {
            t.add_row(vec![
                Cell::new(tool.get("name").and_then(|v| v.as_str()).unwrap_or("-")),
                Cell::new(tool.get("tier").and_then(|v| v.as_str()).unwrap_or("-")),
                Cell::new(
                    tool.get("defaultVisualMode")
                        .and_then(|v| v.as_str())
                        .unwrap_or("-"),
                ),
                Cell::new(
                    tool.get("undoable")
                        .and_then(|v| v.as_bool())
                        .map(|b| if b { "yes" } else { "no" })
                        .unwrap_or("-"),
                ),
                Cell::new(
                    tool.get("description")
                        .and_then(|v| v.as_str())
                        .unwrap_or("-"),
                ),
            ]);
        }
        let _ = writeln!(out, "{t}");
        if show_schema {
            for tool in &tools {
                let name = tool.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                let _ = writeln!(out, "  schema {name}.inputSchema:");
                let schema = tool.get("inputSchema").unwrap_or(&serde_json::Value::Null);
                let _ = writeln!(
                    out,
                    "    {}",
                    serde_json::to_string_pretty(schema)
                        .unwrap_or_default()
                        .replace('\n', "\n    ")
                );
            }
        }
    }
    // States
    let states = result
        .get("states")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let _ = writeln!(out, "{} ({})", "States".bold(), states.len());
    if states.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        let mut t = Table::new();
        t.set_header(vec!["NAME", "REVISION", "URI"]);
        for s in &states {
            t.add_row(vec![
                Cell::new(s.get("name").and_then(|v| v.as_str()).unwrap_or("-")),
                Cell::new(
                    s.get("revision")
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".into()),
                ),
                Cell::new(s.get("uri").and_then(|v| v.as_str()).unwrap_or("-")),
            ]);
        }
        let _ = writeln!(out, "{t}");
        if show_schema {
            for s in &states {
                let name = s.get("name").and_then(|v| v.as_str()).unwrap_or("?");
                let _ = writeln!(out, "  schema {name}.schema:");
                let schema = s.get("schema").unwrap_or(&serde_json::Value::Null);
                let _ = writeln!(
                    out,
                    "    {}",
                    serde_json::to_string_pretty(schema)
                        .unwrap_or_default()
                        .replace('\n', "\n    ")
                );
            }
        }
    }
    // Events
    let events = result
        .get("events")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let _ = writeln!(out, "{} ({})", "Events".bold(), events.len());
    if events.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        let mut t = Table::new();
        t.set_header(vec!["TOPIC", "DEBOUNCE", "DESCRIPTION"]);
        for e in &events {
            t.add_row(vec![
                Cell::new(e.get("topic").and_then(|v| v.as_str()).unwrap_or("-")),
                Cell::new(
                    e.get("defaultDebounceMs")
                        .map(|v| v.to_string())
                        .unwrap_or_else(|| "-".into()),
                ),
                Cell::new(e.get("description").and_then(|v| v.as_str()).unwrap_or("-")),
            ]);
        }
        let _ = writeln!(out, "{t}");
        if show_schema {
            for e in &events {
                let topic = e.get("topic").and_then(|v| v.as_str()).unwrap_or("?");
                let _ = writeln!(out, "  schema {topic}.payloadSchema:");
                let schema = e.get("payloadSchema").unwrap_or(&serde_json::Value::Null);
                let _ = writeln!(
                    out,
                    "    {}",
                    serde_json::to_string_pretty(schema)
                        .unwrap_or_default()
                        .replace('\n', "\n    ")
                );
            }
        }
    }
    out
}

/// `[HH:MM:SS.mmm] <topic> <compact-json>` for `events tail` human mode.
pub fn format_event_line(topic: &str, timestamp_ms: i64, payload: &serde_json::Value) -> String {
    let (hh, mm, ss, ms) = split_ms(timestamp_ms);
    format!(
        "[{hh:02}:{mm:02}:{ss:02}.{ms:03}] {topic} {}",
        serde_json::to_string(payload).unwrap_or_default()
    )
}

fn split_ms(ts: i64) -> (i64, i64, i64, i64) {
    let ts = ts.max(0);
    let ms = ts % 1000;
    let s = (ts / 1000) % 60;
    let m = (ts / 60_000) % 60;
    let h = (ts / 3_600_000) % 24;
    (h, m, s, ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn event_line_format() {
        let line = format_event_line("a2g://a/b/events/x", 3_661_001, &json!({"n": 1}));
        assert!(line.starts_with("[01:01:01.001]"), "{line}");
        assert!(line.contains("{\"n\":1}"));
    }

    #[test]
    fn apps_table_has_spec_columns() {
        let out = apps_table(&[
            json!({"instanceUri": "a2g://a/b", "trustTier": "attested_local",
            "pid": 1, "focused": true, "toolCount": 2, "stateCount": 1}),
        ]);
        for col in [
            "INSTANCE URI",
            "TRUST",
            "PID",
            "STATE",
            "FOCUSED",
            "TOOLS",
            "STATES",
            "WINDOW BOUNDS",
        ] {
            assert!(out.contains(col), "missing {col} in:\n{out}");
        }
    }
}
