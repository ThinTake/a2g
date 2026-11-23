//! Recursive Draft 2020-12 → form model. Pure logic (no Rune imports).
//!
//! Local form model only — wire types stay in `a2g-protocol`. Exotic schemas
//! (`$ref`, `allOf`/`oneOf`/`anyOf`) degrade to an optional raw-JSON escape
//! hatch per field, never a hard failure.

use serde_json::Value;

/// One form control.
#[derive(Debug, Clone, PartialEq)]
pub struct FormField {
    /// JSON-pointer-ish path (`/address/zip`), also the values-map key.
    pub path: String,
    pub title: String,
    pub description: String,
    pub kind: FieldKind,
    pub required: bool,
    pub default: Option<Value>,
}

/// Control kinds the runner can render.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    Text,
    Number {
        minimum: Option<f64>,
        maximum: Option<f64>,
    },
    Integer {
        minimum: Option<i64>,
        maximum: Option<i64>,
    },
    Boolean,
    Enum {
        options: Vec<String>,
    },
    Object {
        children: Vec<FormField>,
    },
    Array {
        item: Box<FormField>,
    },
    /// Fallback: raw JSON textarea for this subtree.
    RawJson {
        reason: String,
    },
}

impl FieldKind {
    pub fn control_name(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Number { .. } => "number",
            Self::Integer { .. } => "integer",
            Self::Boolean => "switch",
            Self::Enum { .. } => "select",
            Self::Object { .. } => "section",
            Self::Array { .. } => "list",
            Self::RawJson { .. } => "raw-json",
        }
    }
}

/// Build a form for an object schema (the common `inputSchema` shape).
/// Non-object roots become a single RawJson field so nothing is un-runnable.
pub fn build_form(schema: &Value) -> Vec<FormField> {
    build_fields(schema, "", true).unwrap_or_else(|| {
        vec![FormField {
            path: String::new(),
            title: "arguments".into(),
            description: "Raw JSON arguments (schema shape not recognized).".into(),
            kind: FieldKind::RawJson {
                reason: "root schema is not an object".into(),
            },
            required: false,
            default: None,
        }]
    })
}

fn build_fields(schema: &Value, base: &str, _root: bool) -> Option<Vec<FormField>> {
    if has_combinators(schema) || schema.get("$ref").is_some() {
        return None;
    }
    let obj = schema.as_object()?;
    let type_is = |t: &str| {
        obj.get("type")
            .map(|v| match v {
                Value::String(s) => s == t,
                Value::Array(a) => a.iter().any(|x| x.as_str() == Some(t)),
                _ => false,
            })
            .unwrap_or(false)
    };
    // Schemaless object (properties without type) still renders.
    if !(type_is("object") || obj.contains_key("properties")) {
        return None;
    }
    let required: Vec<&str> = obj
        .get("required")
        .and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_str()).collect())
        .unwrap_or_default();
    let props = obj.get("properties")?.as_object()?;
    let mut out = Vec::new();
    for (name, sub) in props {
        let path = format!("{base}/{name}");
        out.push(build_field(
            name,
            &path,
            sub,
            required.iter().any(|r| *r == name),
        ));
    }
    Some(out)
}

fn build_field(name: &str, path: &str, schema: &Value, required: bool) -> FormField {
    let title = schema
        .get("title")
        .and_then(|v| v.as_str())
        .unwrap_or(name)
        .to_string();
    let description = schema
        .get("description")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let default = schema.get("default").cloned();
    let kind = field_kind(&format!("{path}/items"), schema);
    FormField {
        path: path.to_string(),
        title,
        description,
        kind,
        required,
        default,
    }
}

fn field_kind(item_base: &str, schema: &Value) -> FieldKind {
    if schema.get("$ref").is_some() {
        return FieldKind::RawJson {
            reason: "$ref not resolved in Studio v0.1".into(),
        };
    }
    if has_combinators(schema) {
        return FieldKind::RawJson {
            reason: "allOf/oneOf/anyOf need manual JSON in v0.1".into(),
        };
    }
    let types: Vec<String> = match schema.get("type") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(|s| s.to_string()))
            .collect(),
        _ => vec![],
    };
    if let Some(e) = schema.get("enum").and_then(|v| v.as_array()) {
        let options: Vec<String> = e
            .iter()
            .map(|v| {
                v.as_str()
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| v.to_string())
            })
            .collect();
        return FieldKind::Enum { options };
    }
    // No type but has properties → object; has items → array.
    if types.contains(&"object".to_string()) || schema.get("properties").is_some() {
        let children = build_fields(
            schema,
            &item_base[..item_base.len().saturating_sub(6)],
            false,
        )
        .unwrap_or_default();
        return FieldKind::Object { children };
    }
    if types.contains(&"array".to_string()) || schema.get("items").is_some() {
        let item_schema = schema.get("items").cloned().unwrap_or(Value::Bool(true));
        let item = build_field("item", item_base, &item_schema, false);
        return FieldKind::Array {
            item: Box::new(item),
        };
    }
    if types.contains(&"boolean".to_string()) {
        return FieldKind::Boolean;
    }
    if types.contains(&"integer".to_string()) {
        return FieldKind::Integer {
            minimum: schema.get("minimum").and_then(as_i64),
            maximum: schema.get("maximum").and_then(as_i64),
        };
    }
    if types.contains(&"number".to_string()) {
        return FieldKind::Number {
            minimum: schema.get("minimum").and_then(|v| v.as_f64()),
            maximum: schema.get("maximum").and_then(|v| v.as_f64()),
        };
    }
    // typeless schemas (e.g. `true`, `{}`) accept anything → raw JSON.
    if types.is_empty()
        && schema.get("properties").is_none()
        && schema.get("items").is_none()
        && (schema == &Value::Bool(true) || schema == &Value::Object(Default::default()))
    {
        return FieldKind::RawJson {
            reason: "free-form value".into(),
        };
    }
    FieldKind::Text
}

fn has_combinators(schema: &Value) -> bool {
    schema.get("allOf").is_some() || schema.get("oneOf").is_some() || schema.get("anyOf").is_some()
}

fn as_i64(v: &Value) -> Option<i64> {
    v.as_i64().or_else(|| v.as_f64().map(|f| f as i64))
}

/// Validate one flat values-map against the form. Returns path → errors.
pub fn validate_form(
    fields: &[FormField],
    values: &std::collections::HashMap<String, Value>,
) -> std::collections::HashMap<String, Vec<String>> {
    let mut errors = std::collections::HashMap::new();
    for f in fields {
        validate_field(f, values, &mut errors);
    }
    errors
}

fn validate_field(
    f: &FormField,
    values: &std::collections::HashMap<String, Value>,
    errors: &mut std::collections::HashMap<String, Vec<String>>,
) {
    let mut errs = Vec::new();
    let v = values.get(&f.path);
    match &f.kind {
        FieldKind::Object { children } => {
            for c in children {
                validate_field(c, values, errors);
            }
        }
        FieldKind::Array { item } => {
            if let Some(Value::Array(a)) = v {
                for (i, el) in a.iter().enumerate() {
                    let mut sub_errs: std::collections::HashMap<String, Vec<String>> =
                        std::collections::HashMap::new();
                    validate_value(item, el, &mut sub_errs);
                    for (k, mut es) in sub_errs {
                        let key = k.replace(&item.path, &format!("{}/[{i}]", f.path));
                        let _ = &i;
                        errors.entry(key).or_default().append(&mut es);
                    }
                }
            } else if f.required && v.is_none() {
                errs.push("required list is missing".into());
            } else if let Some(other) = v {
                if !other.is_null() {
                    errs.push("expected a list".into());
                }
            }
        }
        _ => {
            if f.required && v.is_none_or(|x| x.is_null()) {
                errs.push("required field is missing".into());
            } else if let Some(val) = v {
                validate_value(f, val, &mut std::collections::HashMap::new());
                // Re-run capturing errors for this path.
                let mut tmp = std::collections::HashMap::new();
                validate_value(f, val, &mut tmp);
                if let Some(es) = tmp.remove(&f.path) {
                    errs.extend(es);
                }
            }
        }
    }
    if !errs.is_empty() {
        errors.entry(f.path.clone()).or_default().extend(errs);
    }
}

fn validate_value(
    f: &FormField,
    val: &Value,
    errors: &mut std::collections::HashMap<String, Vec<String>>,
) {
    let mut fail = |msg: &str| {
        errors.entry(f.path.clone()).or_default().push(msg.into());
    };
    match &f.kind {
        FieldKind::Text => {
            if !val.is_string() && !val.is_null() {
                fail("expected text");
            }
        }
        FieldKind::Boolean => {
            if !val.is_boolean() && !val.is_null() {
                fail("expected true/false");
            }
        }
        FieldKind::Enum { options } => {
            let s = val
                .as_str()
                .map(|s| s.to_string())
                .unwrap_or_else(|| val.to_string());
            if !val.is_null() && !options.contains(&s) {
                fail("value is not one of the allowed options");
            }
        }
        FieldKind::Number { minimum, maximum } => match val.as_f64() {
            None if !val.is_null() => fail("expected a number"),
            Some(n) => {
                if minimum.is_some_and(|m| n < m) {
                    fail("below the minimum");
                }
                if maximum.is_some_and(|m| n > m) {
                    fail("above the maximum");
                }
            }
            _ => {}
        },
        FieldKind::Integer { minimum, maximum } => {
            let n = val
                .as_i64()
                .or_else(|| val.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64));
            match n {
                None if !val.is_null() => fail("expected a whole number"),
                Some(n) => {
                    if minimum.is_some_and(|m| n < m) {
                        fail("below the minimum");
                    }
                    if maximum.is_some_and(|m| n > m) {
                        fail("above the maximum");
                    }
                }
                _ => {}
            }
        }
        FieldKind::Array { .. } | FieldKind::Object { .. } => {}
        FieldKind::RawJson { .. } => {
            if let Value::String(s) = val {
                if serde_json::from_str::<Value>(s).is_err() {
                    fail("not valid JSON");
                }
            }
        }
    }
}

/// Assemble nested `arguments` from the flat values-map.
pub fn assemble_arguments(
    fields: &[FormField],
    values: &std::collections::HashMap<String, Value>,
) -> Value {
    let mut root = serde_json::Map::new();
    for f in leaf_fields(fields) {
        if f.path.is_empty() {
            continue;
        }
        // Path form: /a/b/c → segments.
        let segs: Vec<&str> = f.path.split('/').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            continue;
        }
        let val = values.get(&f.path).cloned().or_else(|| f.default.clone());
        if let Some(v) = val {
            let parsed = match &f.kind {
                FieldKind::RawJson { .. } => match &v {
                    Value::String(s) if !s.trim().is_empty() => {
                        serde_json::from_str(s).unwrap_or(Value::String(s.clone()))
                    }
                    other => other.clone(),
                },
                _ => v,
            };
            insert_path(&mut root, &segs, parsed);
        } else if f.required {
            insert_path(&mut root, &segs, Value::Null);
        }
    }
    Value::Object(root)
}

/// All settable leaves (descends into Object sections; arrays stay whole).
fn leaf_fields(fields: &[FormField]) -> Vec<&FormField> {
    let mut out = Vec::new();
    for f in fields {
        match &f.kind {
            FieldKind::Object { children } => out.extend(leaf_fields(children)),
            _ => out.push(f),
        }
    }
    out
}

fn insert_path(root: &mut serde_json::Map<String, Value>, segs: &[&str], v: Value) {
    let first = segs[0];
    if segs.len() == 1 {
        root.insert(first.to_string(), v);
        return;
    }
    let entry = root
        .entry(first.to_string())
        .or_insert(Value::Object(Default::default()));
    if let Value::Object(m) = entry {
        insert_path(m, &segs[1..], v);
    }
}

/// Effective escalation for destructive tools (§11.2): always
/// `confirm` + `focus_and_raise`, regardless of picker state.
pub fn escalate(tier: &str, visual_mode: &str, surface_policy: &str) -> (String, String, bool) {
    if tier == "destructive" {
        ("confirm".into(), "focus_and_raise".into(), true)
    } else {
        (visual_mode.into(), surface_policy.into(), false)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    fn kitchen_sink() -> Value {
        json!({
            "type": "object",
            "required": ["name", "count"],
            "properties": {
                "name": {"type": "string", "title": "Name"},
                "count": {"type": "integer", "minimum": 1, "maximum": 10},
                "ratio": {"type": "number", "minimum": 0.0, "maximum": 1.0},
                "enabled": {"type": "boolean"},
                "mode": {"type": "string", "enum": ["fast", "slow"]},
                "addr": {"type": "object", "properties": {
                    "zip": {"type": "string"}
                }},
                "tags": {"type": "array", "items": {"type": "string"}},
                "anything": true
            }
        })
    }

    #[test]
    fn all_kinds_expand() {
        let fields = build_form(&kitchen_sink());
        let kinds: Vec<(&str, &str)> = fields
            .iter()
            .map(|f| (f.path.as_str(), f.kind.control_name()))
            .collect();
        assert!(kinds.contains(&("/name", "text")));
        assert!(kinds.contains(&("/count", "integer")));
        assert!(kinds.contains(&("/ratio", "number")));
        assert!(kinds.contains(&("/enabled", "switch")));
        assert!(kinds.contains(&("/mode", "select")));
        assert!(kinds.contains(&("/addr", "section")));
        assert!(kinds.contains(&("/tags", "list")));
        assert!(kinds.contains(&("/anything", "raw-json")));
    }

    #[test]
    fn required_and_bounds_validate() {
        let fields = build_form(&kitchen_sink());
        let values = std::collections::HashMap::new();
        let errs = validate_form(&fields, &values);
        assert!(errs.contains_key("/name"));
        assert!(errs.contains_key("/count"));

        let mut ok = std::collections::HashMap::new();
        ok.insert("/name".into(), json!("x"));
        ok.insert("/count".into(), json!(99));
        let errs = validate_form(&fields, &ok);
        assert!(errs["/count"]
            .iter()
            .any(|e| e.contains("above the maximum")));
    }

    #[test]
    fn assemble_nests_objects() {
        let fields = build_form(&kitchen_sink());
        let mut values = std::collections::HashMap::new();
        values.insert("/name".into(), json!("n"));
        values.insert("/count".into(), json!(3));
        values.insert("/addr/zip".into(), json!("12345"));
        let args = assemble_arguments(&fields, &values);
        assert_eq!(args["name"], "n");
        assert_eq!(args["addr"]["zip"], "12345");
    }

    #[test]
    fn combinator_degrades_to_raw_json() {
        let schema = json!({
            "type": "object",
            "properties": {"weird": {"oneOf": [{"type": "string"}]}}
        });
        let fields = build_form(&schema);
        assert_eq!(fields[0].kind.control_name(), "raw-json");
    }

    #[test]
    fn destructive_always_escalates() {
        let (v, s, forced) = escalate("destructive", "fast", "background");
        assert_eq!((v.as_str(), s.as_str()), ("confirm", "focus_and_raise"));
        assert!(forced);
        let (v, _, forced) = escalate("mutate", "fast", "background");
        assert_eq!(v, "fast");
        assert!(!forced);
    }
}
