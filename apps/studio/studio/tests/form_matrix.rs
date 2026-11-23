//! M6.7 form matrix: every schema class expands to the expected control
//! kind (no window, no GPU — pure `studio-core` mapping contract).

use studio_core::schema_form::{build_form, FieldKind, FormField};

fn kinds_of(schema: &serde_json::Value) -> Vec<(String, &'static str)> {
    build_form(schema)
        .iter()
        .map(|f| (f.path.clone(), f.kind.control_name()))
        .collect()
}

fn has(kinds: &[(String, &'static str)], path: &str, control: &'static str) -> bool {
    kinds.iter().any(|(p, c)| p == path && *c == control)
}

#[test]
fn matrix_text_number_bool_enum() {
    let schema = serde_json::json!({
        "type": "object",
        "required": ["name"],
        "properties": {
            "name": {"type": "string"},
            "age": {"type": "integer", "minimum": 0, "maximum": 150},
            "score": {"type": "number", "minimum": 0.0, "maximum": 1.0},
            "active": {"type": "boolean"},
            "mode": {"type": "string", "enum": ["a", "b"]},
        }
    });
    let kinds = kinds_of(&schema);
    assert!(has(&kinds, "/name", "text"));
    assert!(has(&kinds, "/age", "integer"));
    assert!(has(&kinds, "/score", "number"));
    assert!(has(&kinds, "/active", "switch"));
    assert!(has(&kinds, "/mode", "select"));
}

#[test]
fn matrix_nested_and_list() {
    let schema = serde_json::json!({
        "type": "object",
        "properties": {
            "addr": {"type": "object", "properties": {"zip": {"type": "string"}}},
            "tags": {"type": "array", "items": {"type": "string"}},
        }
    });
    let kinds = kinds_of(&schema);
    assert!(has(&kinds, "/addr", "section"));
    assert!(has(&kinds, "/tags", "list"));
}

#[test]
fn matrix_exotic_falls_back_to_raw_json() {
    for schema in [
        serde_json::json!({"type": "object", "properties": {"w": {"oneOf": [{"type": "string"}]}}}),
        serde_json::json!({"type": "object", "properties": {"w": {"$ref": "#/$defs/x"}}}),
        serde_json::json!({"type": "object", "properties": {"w": true}}),
    ] {
        let kinds = kinds_of(&schema);
        assert_eq!(kinds, vec![("/w".to_string(), "raw-json")], "{schema}");
    }
}

#[test]
fn matrix_control_names_are_stable_contract() {
    // If this list changes, the runner views and docs must change with it.
    let all = [
        FieldKind::Text,
        FieldKind::Number {
            minimum: None,
            maximum: None,
        },
        FieldKind::Integer {
            minimum: None,
            maximum: None,
        },
        FieldKind::Boolean,
        FieldKind::Enum { options: vec![] },
        FieldKind::Object { children: vec![] },
        FieldKind::Array {
            item: Box::new(FormField {
                path: String::new(),
                title: String::new(),
                description: String::new(),
                kind: FieldKind::Text,
                required: false,
                default: None,
            }),
        },
        FieldKind::RawJson {
            reason: String::new(),
        },
    ];
    let names: Vec<&str> = all.iter().map(|k| k.control_name()).collect();
    assert_eq!(
        names,
        vec!["text", "number", "integer", "switch", "select", "section", "list", "raw-json"]
    );
}
