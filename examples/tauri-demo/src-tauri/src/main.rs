//! Minimal Tauri Reference App backend with AgentBus plugin (§10, §13).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use a2g_sdk::tools::ToolOutput;
use a2g_sdk::A2gTool;
use tauri::Manager;
use tauri_plugin_agentbus::WebviewBridge;

#[derive(A2gTool)]
#[a2g(
    name = "backend.get_system_info",
    tier = "read",
    description = "Queries native system info from the Rust backend",
    visual_mode = "fast"
)]
struct GetSystemInfoTool;

#[derive(A2gTool)]
#[a2g(
    name = "backend.compute_checksum",
    tier = "mutate",
    description = "Computes a SHA-256 hash in native Rust code",
    visual_mode = "fast"
)]
struct ComputeChecksumTool;

fn main() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_agentbus::Builder::new("tauri.demo", "main")
                .app_name("AgentBus Tauri Reference App")
                .build(),
        )
        .setup(|app| {
            // Retrieve WebviewBridge from Tauri app state to register native backend tools
            if let Some(bridge) = app.try_state::<WebviewBridge<tauri::Wry>>() {
                let client = bridge.client().clone();
                tauri::async_runtime::spawn(async move {
                    // Register Native Read Tool: backend.get_system_info
                    client
                        .register_tool_meta::<GetSystemInfoTool, _, _>(|_args, _ctx| async move {
                            ToolOutput::json(serde_json::json!({
                                "os": std::env::consts::OS,
                                "arch": std::env::consts::ARCH,
                                "pid": std::process::id(),
                                "backend": "tauri-plugin-agentbus",
                            }))
                        })
                        .await;

                    // Register Native Mutate Tool: backend.compute_checksum
                    client
                        .register_tool_meta::<ComputeChecksumTool, _, _>(|args, _ctx| async move {
                            let text = args["input"].as_str().unwrap_or("agentbus");
                            let len = text.len();
                            ToolOutput::json(serde_json::json!({
                                "input": text,
                                "length": len,
                                "hash": format!("0x{:x}", len * 31337),
                            }))
                        })
                        .await;
                });
            }
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
