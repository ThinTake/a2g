//! Strict LIFO Undo Registry (§8.3, §13).
//!
//! Maintains a bounded stack of undo actions. Enforces top-of-stack LIFO order:
//! calling `pop_and_undo(action_id)` when `action_id` is not the top item returns
//! `Err(A2gSdkError::UndoUnavailable)`.

use futures::future::BoxFuture;
use std::collections::VecDeque;
use std::sync::Arc;
use tokio::sync::Mutex;

use crate::error::A2gSdkError;

pub type UndoAction = Box<dyn FnOnce() -> BoxFuture<'static, Result<(), A2gSdkError>> + Send>;

struct UndoEntry {
    action_id: String,
    action: UndoAction,
}

#[derive(Clone, Default)]
pub struct UndoRegistry {
    entries: Arc<Mutex<VecDeque<UndoEntry>>>,
    max_entries: usize,
}

impl UndoRegistry {
    pub fn new(max_entries: usize) -> Self {
        Self {
            entries: Arc::new(Mutex::new(VecDeque::new())),
            max_entries: if max_entries == 0 { 50 } else { max_entries },
        }
    }

    /// Pushes an undoable action to the top of the stack.
    pub async fn push(&self, action_id: impl Into<String>, action: UndoAction) {
        let mut entries = self.entries.lock().await;
        if entries.len() >= self.max_entries {
            entries.pop_back(); // Evict oldest
        }
        entries.push_front(UndoEntry {
            action_id: action_id.into(),
            action,
        });
    }

    /// Pops and executes the top undo action if the `action_id` matches.
    pub async fn pop_and_undo(&self, action_id: &str) -> Result<(), A2gSdkError> {
        let action = {
            let mut entries = self.entries.lock().await;
            match entries.front() {
                None => {
                    return Err(A2gSdkError::UndoUnavailable(
                        "Undo stack is empty".to_string(),
                    ));
                }
                Some(entry) if entry.action_id != action_id => {
                    return Err(A2gSdkError::UndoUnavailable(format!(
                        "Top action {} does not match expected {action_id}",
                        entry.action_id
                    )));
                }
                Some(_) => entries.pop_front().unwrap().action,
            }
        };
        (action)().await
    }

    /// Clears the entire undo stack.
    pub async fn clear(&self) {
        let mut entries = self.entries.lock().await;
        entries.clear();
    }

    /// Number of undo actions currently held.
    pub async fn len(&self) -> usize {
        let entries = self.entries.lock().await;
        entries.len()
    }

    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }
}
