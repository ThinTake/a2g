#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UndoEntry {
    pub action_id: String,
    pub tool: String,
    pub superseded: bool,
}

/// Push a new mutating action; it becomes the only undoable entry.
pub fn push_action(stack: &mut Vec<UndoEntry>, action_id: String, tool: String) {
    for e in stack.iter_mut() {
        e.superseded = true;
    }
    stack.push(UndoEntry {
        action_id,
        tool,
        superseded: false,
    });
}

/// Mark all entries superseded (e.g. human edited the same slice).
#[allow(clippy::ptr_arg)]
pub fn supersede_all(stack: &mut Vec<UndoEntry>) {
    for e in stack.iter_mut() {
        e.superseded = true;
    }
}

/// Validate an undo request against strict LIFO: only the top,
/// non-superseded entry may be reverted.
pub fn check_undo(stack: &[UndoEntry], action_id: &str) -> Result<(), String> {
    match stack.last() {
        None => Err("empty undo stack".to_string()),
        Some(top) if top.action_id != action_id => {
            Err(format!("not top of stack (top is {})", top.action_id))
        }
        Some(top) if top.superseded => Err(format!("action {action_id} superseded")),
        Some(_) => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lifo_only_top_undoable() {
        let mut s = vec![];
        push_action(&mut s, "a1".into(), "t".into());
        push_action(&mut s, "a2".into(), "t".into());
        assert!(check_undo(&s, "a1").is_err());
        assert!(check_undo(&s, "a2").is_ok());
    }
    #[test]
    fn human_edit_supersedes() {
        let mut s = vec![];
        push_action(&mut s, "a1".into(), "t".into());
        supersede_all(&mut s);
        assert!(check_undo(&s, "a1").is_err());
    }
}
