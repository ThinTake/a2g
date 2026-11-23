use a2g_protocol::*;
use serde_json::Value;

/// In-memory JSON state slice (§6).
#[derive(Debug, Clone)]
pub struct StateEntry {
    pub revision: u64,
    pub value: Value,
    pub dirty: bool,
}

pub enum ApplyOutcome {
    Applied {
        new_revision: u64,
    },
    /// Caller must send `a2g.state.snapshot` to the app.
    NeedResync {
        cached_revision: u64,
    },
}

/// Apply an RFC 6902 patch. `test`-op failure counts as mismatch.
pub fn apply_patch(
    entry: &mut StateEntry,
    base_revision: u64,
    revision: u64,
    patch: &[Rfc6902PatchOperation],
) -> ApplyOutcome {
    if base_revision != entry.revision {
        entry.dirty = true;
        return ApplyOutcome::NeedResync {
            cached_revision: entry.revision,
        };
    }
    let patch_value = serde_json::to_value(patch).unwrap_or(Value::Null);
    let jp: Result<json_patch::Patch, _> = serde_json::from_value(patch_value);
    let jp = match jp {
        Ok(p) => p,
        Err(_) => {
            entry.dirty = true;
            return ApplyOutcome::NeedResync {
                cached_revision: entry.revision,
            };
        }
    };
    let mut next = entry.value.clone();
    if json_patch::patch(&mut next, &jp).is_err() {
        entry.dirty = true;
        return ApplyOutcome::NeedResync {
            cached_revision: entry.revision,
        };
    }
    entry.value = next;
    entry.revision = revision;
    entry.dirty = false;
    ApplyOutcome::Applied {
        new_revision: revision,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn applies_replace() {
        let mut e = StateEntry {
            revision: 14,
            value: json!({"playheadMs": 2400}),
            dirty: false,
        };
        let patch = vec![Rfc6902PatchOperation {
            op: "replace".into(),
            path: "/playheadMs".into(),
            from: None,
            value: Some(json!(4150)),
        }];
        match apply_patch(&mut e, 14, 15, &patch) {
            ApplyOutcome::Applied { new_revision } => assert_eq!(new_revision, 15),
            _ => panic!("should apply"),
        }
        assert_eq!(e.value["playheadMs"], 4150);
    }
    #[test]
    fn mismatch_needs_resync() {
        let mut e = StateEntry {
            revision: 15,
            value: json!({}),
            dirty: false,
        };
        let patch = vec![];
        match apply_patch(&mut e, 14, 16, &patch) {
            ApplyOutcome::NeedResync { cached_revision } => assert_eq!(cached_revision, 15),
            _ => panic!("should resync"),
        }
        assert!(e.dirty);
    }
    #[test]
    fn failing_test_op_needs_resync() {
        let mut e = StateEntry {
            revision: 1,
            value: json!({"a": 1}),
            dirty: false,
        };
        let patch = vec![Rfc6902PatchOperation {
            op: "test".into(),
            path: "/a".into(),
            from: None,
            value: Some(json!(2)),
        }];
        match apply_patch(&mut e, 1, 2, &patch) {
            ApplyOutcome::NeedResync { .. } => {}
            _ => panic!("test op failure should resync"),
        }
    }
}
