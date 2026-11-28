use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use a2g_sdk::error::A2gSdkError;
use a2g_sdk::protocol::manifest::{CapabilityTier, ExecutionMode, VisualMode};
use a2g_sdk::protocol::methods::StateDeltaOrigin;
use a2g_sdk::state::StateSync;
use a2g_sdk::tools::{A2gToolMeta, ToolOutput};
use a2g_sdk::undo::UndoRegistry;
use a2g_sdk::visual::{A2gVisualRenderer, ConfirmDecision, StepDecision, VisualContext};
use a2g_sdk::{A2gClient, A2gTool};

#[derive(A2gTool)]
#[a2g(
    name = "test.save_file",
    tier = "mutate",
    description = "Saves the current document",
    visual_mode = "telegraph",
    execution_mode = "sync",
    undoable = true
)]
struct SaveFileTool;

#[test]
fn test_derive_a2g_tool_meta() {
    assert_eq!(SaveFileTool::tool_name(), "test.save_file");
    let schema = SaveFileTool::tool_schema();
    assert_eq!(schema.name, "test.save_file");
    assert_eq!(schema.description, "Saves the current document");
    assert_eq!(schema.tier, CapabilityTier::Mutate);
    assert_eq!(schema.default_visual_mode, VisualMode::Telegraph);
    assert_eq!(schema.execution_mode, Some(ExecutionMode::Sync));
    assert!(schema.undoable);
}

#[tokio::test]
async fn test_undo_registry_strict_lifo() {
    let registry = UndoRegistry::new(10);
    assert!(registry.is_empty().await);

    let reverted_1 = Arc::new(AtomicBool::new(false));
    let reverted_2 = Arc::new(AtomicBool::new(false));

    let r1 = reverted_1.clone();
    registry
        .push(
            "act-1",
            Box::new(move || {
                Box::pin(async move {
                    r1.store(true, Ordering::SeqCst);
                    Ok(())
                })
            }),
        )
        .await;

    let r2 = reverted_2.clone();
    registry
        .push(
            "act-2",
            Box::new(move || {
                Box::pin(async move {
                    r2.store(true, Ordering::SeqCst);
                    Ok(())
                })
            }),
        )
        .await;

    assert_eq!(registry.len().await, 2);

    // Popping out of order (act-1 when act-2 is on top) must fail with UndoUnavailable
    let err = registry.pop_and_undo("act-1").await.unwrap_err();
    assert!(matches!(err, A2gSdkError::UndoUnavailable(_)));
    assert!(!reverted_1.load(Ordering::SeqCst));
    assert!(!reverted_2.load(Ordering::SeqCst));

    // Popping top item (act-2) succeeds
    registry.pop_and_undo("act-2").await.unwrap();
    assert!(reverted_2.load(Ordering::SeqCst));
    assert_eq!(registry.len().await, 1);

    // Now act-1 is on top and can be popped
    registry.pop_and_undo("act-1").await.unwrap();
    assert!(reverted_1.load(Ordering::SeqCst));
    assert!(registry.is_empty().await);

    // Popping empty stack fails
    let empty_err = registry.pop_and_undo("act-1").await.unwrap_err();
    assert!(matches!(empty_err, A2gSdkError::UndoUnavailable(_)));
}

#[tokio::test]
async fn test_state_sync_rfc6902_diffing() {
    let sync = StateSync::new();
    let uri = "a2g://test.app/win-1/states/document.state";

    let initial = serde_json::json!({
        "title": "Untitled",
        "word_count": 0,
        "tags": ["draft"]
    });

    let mount = sync
        .register_state(uri, "document.state", initial.clone(), None, None)
        .await
        .unwrap();

    assert_eq!(mount.revision, 1);
    assert_eq!(mount.initial_snapshot, initial);

    // 1. Identical snapshot produces None (no empty deltas emitted)
    let no_delta = sync
        .set_state(uri, initial.clone(), StateDeltaOrigin::Human)
        .await
        .unwrap();
    assert!(no_delta.is_none());

    // 2. Mutated snapshot produces RFC 6902 patch and bumps revision to 2
    let next = serde_json::json!({
        "title": "Chapter 1",
        "word_count": 120,
        "tags": ["draft", "novel"]
    });

    let delta = sync
        .set_state(uri, next.clone(), StateDeltaOrigin::Agent)
        .await
        .unwrap()
        .expect("Delta expected");

    assert_eq!(delta.base_revision, 1);
    assert_eq!(delta.revision, 2);
    assert_eq!(delta.origin, Some(StateDeltaOrigin::Agent));
    assert!(!delta.patch.is_empty());

    // 3. Snapshot recovery RPC returns latest revision and snapshot
    let snapshot = sync.snapshot_of(uri).await.expect("Snapshot exists");
    assert_eq!(snapshot.revision, 2);
    assert_eq!(snapshot.snapshot, next);
}

struct MockVisualRenderer {
    telegraph_called: Arc<AtomicBool>,
    confirm_called: Arc<AtomicBool>,
    confirm_decision: ConfirmDecision,
}

#[async_trait::async_trait]
impl A2gVisualRenderer for MockVisualRenderer {
    async fn telegraph(&self, _ctx: &VisualContext) -> Result<(), A2gSdkError> {
        self.telegraph_called.store(true, Ordering::SeqCst);
        Ok(())
    }

    async fn confirm(&self, _ctx: &VisualContext) -> Result<ConfirmDecision, A2gSdkError> {
        self.confirm_called.store(true, Ordering::SeqCst);
        Ok(self.confirm_decision)
    }

    async fn step_by_step(&self, _ctx: &VisualContext) -> Result<StepDecision, A2gSdkError> {
        Ok(StepDecision::Next)
    }

    fn show_undo_toast(&self, _action_id: &str, _description: &str) {}

    fn cancel_visual(&self, _request_id: &str) {}
}

#[tokio::test]
async fn test_client_builder_and_registration() {
    let telegraph_called = Arc::new(AtomicBool::new(false));
    let confirm_called = Arc::new(AtomicBool::new(false));

    let renderer = MockVisualRenderer {
        telegraph_called: telegraph_called.clone(),
        confirm_called: confirm_called.clone(),
        confirm_decision: ConfirmDecision::Approved,
    };

    let client = A2gClient::builder("com.example.editor", "main-win")
        .app_name("Example Editor")
        .app_version("1.0.0")
        .visual_renderer(renderer)
        .build();

    assert_eq!(
        client.canonical_instance_uri(),
        "a2g://com.example.editor/main-win"
    );

    // Register a tool using function helper
    client
        .register_tool_meta::<SaveFileTool, _, _>(|_args, _ctx| async move {
            ToolOutput::json(serde_json::json!({ "saved": true }))
        })
        .await;

    // Register a state
    let state = client
        .register_state("count.state", 42, Some("Item count".into()), None)
        .await
        .unwrap();

    assert_eq!(state.get().await, 42);
    state
        .update(|c| *c += 1, StateDeltaOrigin::Human)
        .await
        .unwrap();
    assert_eq!(state.get().await, 43);

    // Register an event
    let event = client.register_event::<String>("saved", None, None).await;
    assert_eq!(
        event.topic(),
        "a2g://com.example.editor/main-win/events/saved"
    );
}

#[derive(A2gTool)]
#[a2g(
    name = "test.wipe_database",
    tier = "destructive",
    description = "Wipes all project data",
    visual_mode = "fast"
)]
struct WipeDatabaseTool;

#[tokio::test]
async fn test_inbound_dispatch_and_destructive_escalation() {
    let telegraph_called = Arc::new(AtomicBool::new(false));
    let confirm_called = Arc::new(AtomicBool::new(false));

    let renderer = MockVisualRenderer {
        telegraph_called: telegraph_called.clone(),
        confirm_called: confirm_called.clone(),
        confirm_decision: ConfirmDecision::Approved,
    };

    let client = A2gClient::builder("com.example.app", "win-1")
        .visual_renderer(renderer)
        .build();

    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel::<String>();
    client.set_outbound_channel(out_tx).await;

    // 1. Test ping
    client
        .handle_inbound_line(r#"{"jsonrpc":"2.0","id":1,"method":"a2g.session.ping","params":{}}"#)
        .await;
    let ping_reply = out_rx.recv().await.expect("Ping response expected");
    let ping_val: serde_json::Value = serde_json::from_str(&ping_reply).unwrap();
    assert_eq!(ping_val["result"]["ok"], true);

    // 2. Register tool with undo
    let doc_content = Arc::new(tokio::sync::RwLock::new("initial".to_string()));
    let doc_c = doc_content.clone();
    client
        .register_tool_meta::<SaveFileTool, _, _>(move |args, _ctx| {
            let dc = doc_c.clone();
            async move {
                let prev = { dc.read().await.clone() };
                let new_text = args["text"].as_str().unwrap_or("saved").to_string();
                *dc.write().await = new_text;

                let dc_revert = dc.clone();
                let undo_fn = Box::new(move || {
                    Box::pin(async move {
                        *dc_revert.write().await = prev;
                        Ok(())
                    })
                        as futures::future::BoxFuture<'static, Result<(), A2gSdkError>>
                });

                Ok(ToolOutput::json(serde_json::json!({ "success": true }))?.with_undo(undo_fn))
            }
        })
        .await;

    // 3. Invoke SaveFileTool
    let invoke_msg = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "inv-1",
        "method": "a2g.tool.invoke",
        "params": {
            "target": "a2g://com.example.app/win-1/tools/test.save_file",
            "arguments": { "text": "modified" },
            "executionContext": {
                "agentId": "agent-1",
                "visualMode": "fast"
            }
        }
    });

    client.handle_inbound_line(&invoke_msg.to_string()).await;
    let invoke_reply = out_rx.recv().await.expect("Invoke response expected");
    let invoke_val: serde_json::Value = serde_json::from_str(&invoke_reply).unwrap();

    assert_eq!(invoke_val["result"]["status"], "completed");
    assert_eq!(invoke_val["result"]["undoAvailable"], true);
    let action_id = invoke_val["result"]["actionId"]
        .as_str()
        .unwrap()
        .to_string();
    assert_eq!(*doc_content.read().await, "modified");

    // 4. Test undo
    let undo_msg = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "undo-1",
        "method": "a2g.tool.undo",
        "params": {
            "targetInstance": "a2g://com.example.app/win-1",
            "actionId": action_id
        }
    });

    client.handle_inbound_line(&undo_msg.to_string()).await;
    let undo_reply = out_rx.recv().await.expect("Undo response expected");
    let undo_val: serde_json::Value = serde_json::from_str(&undo_reply).unwrap();
    assert_eq!(undo_val["result"]["reverted"], true);
    assert_eq!(*doc_content.read().await, "initial");

    // 5. Test destructive tier escalation (§11.2 invariant)
    // Caller requests "fast", but destructive tool MUST force "confirm" + "focus_and_raise"
    client
        .register_tool_meta::<WipeDatabaseTool, _, _>(|_args, _ctx| async move {
            ToolOutput::json(serde_json::json!({ "wiped": true }))
        })
        .await;

    confirm_called.store(false, Ordering::SeqCst);
    let wipe_msg = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "inv-2",
        "method": "a2g.tool.invoke",
        "params": {
            "target": "a2g://com.example.app/win-1/tools/test.wipe_database",
            "arguments": {},
            "executionContext": {
                "agentId": "agent-1",
                "visualMode": "fast" // Caller requests fast
            }
        }
    });

    client.handle_inbound_line(&wipe_msg.to_string()).await;
    let wipe_reply = out_rx.recv().await.expect("Wipe response expected");
    let wipe_val: serde_json::Value = serde_json::from_str(&wipe_reply).unwrap();
    assert_eq!(wipe_val["result"]["status"], "completed");
    // Confirm MUST have been invoked despite caller asking for "fast"!
    assert!(confirm_called.load(Ordering::SeqCst));

    // 6. Test human preemption (-32010) during telegraph
    client.signal_human_takeover();
    let preempt_msg = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "inv-3",
        "method": "a2g.tool.invoke",
        "params": {
            "target": "a2g://com.example.app/win-1/tools/test.save_file",
            "arguments": { "text": "should_preempt" },
            "executionContext": {
                "agentId": "agent-1",
                "visualMode": "telegraph"
            }
        }
    });

    client.handle_inbound_line(&preempt_msg.to_string()).await;
    let preempt_reply = out_rx.recv().await.expect("Preempt response expected");
    let preempt_val: serde_json::Value = serde_json::from_str(&preempt_reply).unwrap();
    assert_eq!(preempt_val["error"]["code"], -32010);
    assert_eq!(preempt_val["error"]["message"], "HumanPreempted");
}

#[derive(A2gTool)]
#[a2g(
    name = "test.point_tool",
    tier = "mutate",
    default_cursor_hint = "pointer",
    visual_mode = "telegraph"
)]
struct PointTool;

#[tokio::test]
async fn test_ui_locate_graceful_null_fallback_and_cursor_hint() {
    assert_eq!(
        PointTool::tool_schema().default_cursor_hint,
        Some(a2g_sdk::protocol::CursorHint::Pointer)
    );
    let client = A2gClient::builder("com.example.locate", "win-1").build();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::unbounded_channel();
    client.set_outbound_channel(out_tx).await;
    client
        .register_tool_meta::<PointTool, _, _>(|_args, _ctx| async {
            ToolOutput::json(serde_json::json!({"ok": true}))
        })
        .await;

    let locate_req = serde_json::json!({
        "jsonrpc": "2.0",
        "id": "loc-1",
        "method": "a2g.ui.locate",
        "params": {
            "target": "a2g://com.example.locate/win-1/tools/test.point_tool",
            "scrollIntoView": true
        }
    });
    client.handle_inbound_line(&locate_req.to_string()).await;
    let reply = out_rx.recv().await.expect("locate reply expected");
    let val: serde_json::Value = serde_json::from_str(&reply).unwrap();
    assert_eq!(val["id"], "loc-1");
    assert!(val["result"]["targetRect"].is_null());
    assert_eq!(val["result"]["reason"], "no_visual_target");
}
