//! Tier-2 dynamic focused-app tool projection (M4.4, spec §9 Tier 2).
//!
//! When `--expose-focused-tools` is on, the `@focused` instance of every app
//! gets its mounted tools mirrored as native top-level MCP tools named
//! `app_<slug>__<tool_name>`, where `slug` is the lowercased app id with
//! non-alphanumeric runs collapsed to `_` (max 32 chars) plus a numeric
//! suffix on collision. Only the CURRENT focused instance per app id is
//! projected — unfocused apps never leak. Names are resolved at `tools/list`
//! time AND re-resolved at `tools/call` time (focus may have moved).

use serde_json::{json, Value};

use crate::broker::Broker;

/// Compute the slug for an app id.
pub fn slugify(app_id: &str) -> String {
    let mut s = String::new();
    let mut prev_underscore = false;
    for c in app_id.chars() {
        if c.is_ascii_alphanumeric() {
            s.push(c.to_ascii_lowercase());
            prev_underscore = false;
        } else if !prev_underscore {
            s.push('_');
            prev_underscore = true;
        }
    }
    let s = s.trim_matches('_').to_string();
    let s = if s.is_empty() { "app".to_string() } else { s };
    if s.len() > 32 {
        s[..32].to_string()
    } else {
        s
    }
}

/// All Tier-2 projected tools for the current focus set, sorted by name.
pub fn focused_tools(broker: &Broker) -> Vec<Value> {
    // Collect focused canonicals deterministically (sorted app ids).
    let mut app_ids: Vec<String> = broker.focus.iter().map(|e| e.key().clone()).collect();
    app_ids.sort();
    // Track slug collisions.
    let mut slug_use: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    let mut out = vec![];
    for app_id in app_ids {
        let Some(canonical) = broker.focus.get(&app_id).map(|v| v.clone()) else {
            continue;
        };
        let Some(app) = broker.registry.get(&canonical) else {
            continue;
        };
        let base = slugify(&app_id);
        let n = slug_use.entry(base.clone()).or_insert(0);
        *n += 1;
        let slug = if *n == 1 {
            base.clone()
        } else {
            format!("{base}__{n}")
        };
        let mut names: Vec<String> = app.tools.keys().cloned().collect();
        names.sort();
        // instance short id for the description bracket.
        let inst = canonical.rsplit('/').next().unwrap_or("");
        for tool_name in names {
            let t = &app.tools[&tool_name];
            out.push(json!({
                "name": format!("app_{slug}__{tool_name}"),
                "description": format!("[{app_id}/{inst}] {}", t.description),
                "inputSchema": t.input_schema,
            }));
        }
    }
    out.sort_by(|a, b| {
        a.get("name")
            .and_then(|v| v.as_str())
            .cmp(&b.get("name").and_then(|v| v.as_str()))
    });
    out
}

/// Split `app_<slug>__<tool>` into `(slug, tool)`. Returns `None` when the
/// name is not a Tier-2 projection.
pub fn split_projection(name: &str) -> Option<(String, String)> {
    let rest = name.strip_prefix("app_")?;
    let (slug, tool) = rest.rsplit_once("__")?;
    if slug.is_empty() || tool.is_empty() {
        return None;
    }
    Some((slug.to_string(), tool.to_string()))
}

/// Reverse-lookup the live focused instance for a slug at CALL time.
/// Re-resolves focus (may have moved since `tools/list`).
pub fn resolve_slug(broker: &Broker, slug: &str) -> Option<(String, String)> {
    let mut app_ids: Vec<String> = broker.focus.iter().map(|e| e.key().clone()).collect();
    app_ids.sort();
    let mut slug_use: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for app_id in app_ids {
        let base = slugify(&app_id);
        let n = slug_use.entry(base.clone()).or_insert(0);
        *n += 1;
        let s = if *n == 1 {
            base.clone()
        } else {
            format!("{base}__{n}")
        };
        if s == slug {
            let canonical = broker.focus.get(&app_id).map(|v| v.clone())?;
            if broker.registry.contains_key(&canonical) {
                return Some((canonical, app_id));
            }
            return None;
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugify_basics() {
        assert_eq!(slugify("studio.j2v.editor"), "studio_j2v_editor");
        assert_eq!(slugify("My App!!"), "my_app");
        assert_eq!(slugify(""), "app");
        assert_eq!(slugify(&"a".repeat(40)).len(), 32);
    }

    #[test]
    fn split_projection_round_trip() {
        assert_eq!(
            split_projection("app_studio__timeline.seek"),
            Some(("studio".into(), "timeline.seek".into()))
        );
        assert_eq!(split_projection("agentbus_list_apps"), None);
        assert_eq!(split_projection("app___x"), None);
    }
}
