//! Regenerates `schemas/*.schema.json` (schemars, Draft 2020-12)
//! and `packages/core/src/generated/*.ts` (ts-rs).
//! Run: `cargo run -p a2g-protocol --bin generate-artifacts`

use schemars::JsonSchema;
use std::path::PathBuf;

fn workspace_root() -> PathBuf {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    manifest.parent().unwrap().parent().unwrap().to_path_buf()
}

fn write_schema<T: JsonSchema>(root: &std::path::Path, name: &str) {
    let schema = schemars::schema_for!(T);
    let mut value = serde_json::to_value(&schema).expect("schema to json");
    // Ensure explicit $schema dialect marker for Draft 2020-12.
    if value.get("$schema").is_none() {
        value["$schema"] = serde_json::json!("https://json-schema.org/draft/2020-12/schema");
    }
    let text = serde_json::to_string_pretty(&value).expect("pretty schema");
    std::fs::write(
        root.join("schemas").join(format!("{name}.schema.json")),
        text + "\n",
    )
    .expect("write schema");
}

fn main() {
    let root = workspace_root();
    std::fs::create_dir_all(root.join("schemas")).unwrap();
    std::fs::create_dir_all(
        root.join("packages")
            .join("core")
            .join("src")
            .join("generated"),
    )
    .unwrap();

    write_schema::<a2g_protocol::AppInstanceManifest>(&root, "AppInstanceManifest");
    write_schema::<a2g_protocol::GuiToolSchema>(&root, "GuiToolSchema");
    write_schema::<a2g_protocol::StateMountSchema>(&root, "StateMountSchema");
    write_schema::<a2g_protocol::EventTopicSchema>(&root, "EventTopicSchema");
    write_schema::<a2g_protocol::ToolInvokeParams>(&root, "ToolInvokeParams");
    write_schema::<a2g_protocol::ToolInvokeResult>(&root, "ToolInvokeResult");
    write_schema::<a2g_protocol::ToolUndoParams>(&root, "ToolUndoParams");
    write_schema::<a2g_protocol::StateDeltaParams>(&root, "StateDeltaParams");
    write_schema::<a2g_protocol::StateReadResult>(&root, "StateReadResult");
    write_schema::<a2g_protocol::EventsSubscribeParams>(&root, "EventsSubscribeParams");
    write_schema::<a2g_protocol::EventsDispatchParams>(&root, "EventsDispatchParams");
    write_schema::<a2g_protocol::AppsListResult>(&root, "AppsListResult");
    write_schema::<a2g_protocol::AppsInspectResult>(&root, "AppsInspectResult");
    write_schema::<a2g_protocol::DeferredResult>(&root, "DeferredResult");
    write_schema::<a2g_protocol::RpcRequest>(&root, "RpcRequest");
    write_schema::<a2g_protocol::RpcResponse>(&root, "RpcResponse");
    write_schema::<a2g_protocol::A2gUri>(&root, "A2gUri");
    write_schema::<a2g_protocol::WindowGeometryState>(&root, "WindowGeometryState");
    write_schema::<a2g_protocol::WindowSnapParams>(&root, "WindowSnapParams");
    write_schema::<a2g_protocol::WindowConfigureParams>(&root, "WindowConfigureParams");
    write_schema::<a2g_protocol::WorkspaceTileParams>(&root, "WorkspaceTileParams");
    write_schema::<a2g_protocol::WorkspaceRestoreParams>(&root, "WorkspaceRestoreParams");
    write_schema::<a2g_protocol::TileSlot>(&root, "TileSlot");
    write_schema::<a2g_protocol::DisplayInfo>(&root, "DisplayInfo");
    write_schema::<a2g_protocol::UiLocateParams>(&root, "UiLocateParams");
    write_schema::<a2g_protocol::UiLocateResult>(&root, "UiLocateResult");
    write_schema::<a2g_protocol::CursorGestureParams>(&root, "CursorGestureParams");
    write_schema::<a2g_protocol::CursorGestureResult>(&root, "CursorGestureResult");
    write_schema::<a2g_protocol::RecordingStartParams>(&root, "RecordingStartParams");
    write_schema::<a2g_protocol::RecordingStartResult>(&root, "RecordingStartResult");
    write_schema::<a2g_protocol::RecordingStopResult>(&root, "RecordingStopResult");
    write_schema::<a2g_protocol::RecordingTimelineSidecar>(&root, "RecordingTimelineSidecar");

    // TypeScript projections via ts-rs.
    let gen = root
        .join("packages")
        .join("core")
        .join("src")
        .join("generated");
    export::<a2g_protocol::A2gUri>(&gen, "A2gUri.ts");
    export::<a2g_protocol::RpcId>(&gen, "RpcId.ts");
    export::<a2g_protocol::RpcRequest>(&gen, "RpcRequest.ts");
    export::<a2g_protocol::RpcNotification>(&gen, "RpcNotification.ts");
    export::<a2g_protocol::RpcResponse>(&gen, "RpcResponse.ts");
    export::<a2g_protocol::RpcError>(&gen, "RpcError.ts");
    export::<a2g_protocol::CursorHint>(&gen, "CursorHint.ts");
    export::<a2g_protocol::CursorGestureType>(&gen, "CursorGestureType.ts");
    export::<a2g_protocol::CursorRenderMode>(&gen, "CursorRenderMode.ts");
    export::<a2g_protocol::AppInstanceManifest>(&gen, "AppInstanceManifest.ts");
    export::<a2g_protocol::GuiToolSchema>(&gen, "GuiToolSchema.ts");
    export::<a2g_protocol::StateMountSchema>(&gen, "StateMountSchema.ts");
    export::<a2g_protocol::EventTopicSchema>(&gen, "EventTopicSchema.ts");
    export::<a2g_protocol::ToolInvokeParams>(&gen, "ToolInvokeParams.ts");
    export::<a2g_protocol::ToolInvokeResult>(&gen, "ToolInvokeResult.ts");
    export::<a2g_protocol::ToolUndoParams>(&gen, "ToolUndoParams.ts");
    export::<a2g_protocol::StateDeltaParams>(&gen, "StateDeltaParams.ts");
    export::<a2g_protocol::StateReadResult>(&gen, "StateReadResult.ts");
    export::<a2g_protocol::EventsSubscribeParams>(&gen, "EventsSubscribeParams.ts");
    export::<a2g_protocol::EventsDispatchParams>(&gen, "EventsDispatchParams.ts");
    export::<a2g_protocol::AppsListResult>(&gen, "AppsListResult.ts");
    export::<a2g_protocol::AppsInspectResult>(&gen, "AppsInspectResult.ts");
    export::<a2g_protocol::DeferredResult>(&gen, "DeferredResult.ts");
    export::<a2g_protocol::WindowGeometryState>(&gen, "WindowGeometryState.ts");
    export::<a2g_protocol::WindowSnapParams>(&gen, "WindowSnapParams.ts");
    export::<a2g_protocol::WindowConfigureParams>(&gen, "WindowConfigureParams.ts");
    export::<a2g_protocol::WorkspaceTileParams>(&gen, "WorkspaceTileParams.ts");
    export::<a2g_protocol::WorkspaceRestoreParams>(&gen, "WorkspaceRestoreParams.ts");
    export::<a2g_protocol::TileSlot>(&gen, "TileSlot.ts");
    export::<a2g_protocol::LogicalRect>(&gen, "LogicalRect.ts");
    export::<a2g_protocol::DisplayInfo>(&gen, "DisplayInfo.ts");
    export::<a2g_protocol::UiLocateParams>(&gen, "UiLocateParams.ts");
    export::<a2g_protocol::UiLocateResult>(&gen, "UiLocateResult.ts");
    export::<a2g_protocol::CursorKeyframe>(&gen, "CursorKeyframe.ts");
    export::<a2g_protocol::CursorGestureParams>(&gen, "CursorGestureParams.ts");
    export::<a2g_protocol::CursorGestureResult>(&gen, "CursorGestureResult.ts");
    export::<a2g_protocol::RecordingStartParams>(&gen, "RecordingStartParams.ts");
    export::<a2g_protocol::RecordingStartResult>(&gen, "RecordingStartResult.ts");
    export::<a2g_protocol::RecordingMarkChapterParams>(&gen, "RecordingMarkChapterParams.ts");
    export::<a2g_protocol::RecordingMarkChapterResult>(&gen, "RecordingMarkChapterResult.ts");
    export::<a2g_protocol::RecordingStatusResult>(&gen, "RecordingStatusResult.ts");
    export::<a2g_protocol::RecordingStopParams>(&gen, "RecordingStopParams.ts");
    export::<a2g_protocol::RecordingStopResult>(&gen, "RecordingStopResult.ts");
    export::<a2g_protocol::ToolActionOutcome>(&gen, "ToolActionOutcome.ts");
    export::<a2g_protocol::TimelineEvent>(&gen, "TimelineEvent.ts");
    export::<a2g_protocol::RecordingTimelineSidecar>(&gen, "RecordingTimelineSidecar.ts");

    println!("artifacts written to schemas/ and packages/core/src/generated/");
}

fn export<T: ts_rs::TS + 'static>(dir: &std::path::Path, file: &str) {
    let cfg = ts_rs::Config::default();
    let decl = T::export_to_string(&cfg).expect("ts export");
    let path = dir.join(file);
    std::fs::write(&path, decl).expect("write ts");
}
