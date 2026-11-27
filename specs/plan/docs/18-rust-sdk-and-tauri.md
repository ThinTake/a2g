# 18 — Rust Native SDK (`a2g-sdk`) & Tauri v2 Plugin (`tauri-plugin-agentbus`)

Source: `crates/a2g-sdk`, `crates/a2g-sdk-macros`, `crates/tauri-plugin-agentbus`, `packages/core/src/tauri.ts`, `examples/tauri-demo`.
Spec: §§3.1, 5, 6, 8, 10, 11, 13.

Status: **implemented (Phase 7 Track A & Track B & Tauri Demo)**.

---

## Architecture Overview

AgentBus Phase 7 introduces native Rust desktop capabilities alongside official Tauri v2 integration:

```text
+-------------------------------------------------------------------------------+
|                       NORTHBOUND CONTROLLERS & AI AGENTS                      |
|                  [ Claude / Cursor ]   [ abus CLI ]                           |
+---------------------------------------+---------------------------------------+
                                        | JSON-RPC 2.0
                                        v
+-------------------------------------------------------------------------------+
|                         CENTRAL BROKER (`abusd`)                              |
|           Registry  |  Event Bus  |  Window & Workspace Tiling Engine         |
+---------------------------------------+---------------------------------------+
                                        | NDJSON local IPC (attested_local)
                                        | Windows Named Pipe / Unix Socket
                                        v
+-------------------------------------------------------------------------------+
|               TAURI DESKTOP APPLICATION (`a2g://tauri.demo/main`)            |
|                                                                               |
|   +-----------------------------------------------------------------------+   |
|   |                       TAURI RUST BACKEND                              |   |
|   |  - crates/a2g-sdk (Authoritative IPC Connection)                      |   |
|   |  - tauri-plugin-agentbus (Multiplexer & Window Adapter)               |   |
|   |  - Native Tools (e.g. backend.get_system_info)                        |   |
|   |  - Native States & RFC 6902 Diffing (json-patch)                      |   |
|   |  - Direct Tauri WebviewWindow manipulation (snap/configure)           |   |
|   +-----------------------------------+-----------------------------------+   |
|                                       | Bidirectional Tauri IPC               |
|                                       | (Commands & Events)                   |
|   +-----------------------------------v-----------------------------------+   |
|   |                       WEBVIEW DOM FRONTEND                            |   |
|   |  - @agentbus/core (TauriBridge) / @agentbus/react                     |   |
|   |  - DOM Tools (e.g. editor.set_headline)                               |   |
|   |  - Visual Synchronizer Overlay (highlight rings, reason pill, undo)   |   |
|   +-----------------------------------------------------------------------+   |
+-------------------------------------------------------------------------------+
```

---

## 1. Rust Native SDK (`crates/a2g-sdk`)

### 1.1 Wire Transport & Framing
- Connects directly to the local broker over OS IPC (`attested_local`):
  - Windows: `\\.\pipe\agentbus-<safe_username>-v1`
  - Linux/macOS: `$XDG_RUNTIME_DIR/agentbus/abusd.sock` or `/tmp/agentbus-<uid>/abusd.sock`
- Framing: UTF-8 NDJSON lines delimited by `\n`, capped at 16 MB (`MAX_LINE_LEN`).
- Auto-reconnect with exponential backoff and session re-synchronization (`resync_session`).

### 1.2 Declarative Derive Macros (`a2g-sdk-macros`)
Declaratively specify tools with zero boilerplate:

```rust
use a2g_sdk::A2gTool;

#[derive(A2gTool)]
#[a2g(
    name = "backend.get_system_info",
    tier = "read",
    description = "Queries system metrics",
    visual_mode = "fast"
)]
struct GetSystemInfoTool;
```

### 1.3 Reactive State Diffing
- Uses `json-patch` to compute minimal RFC 6902 patches on state changes.
- Automatically increments `revision` and emits `a2g.state.delta` with proper attribution (`origin: "human" | "agent" | "system"`).
- Responds to `a2g.state.snapshot` resync requests from the broker.

### 1.4 Trait-Based Visual Synchronizer (`A2gVisualRenderer`)
GUI frameworks (egui, Iced, Slint, Rune, Tauri) implement `A2gVisualRenderer`:
- `telegraph`: Renders highlight rings and reason pills; detects human preemption (`-32010 HumanPreempted`).
- `confirm`: Displays interactive confirmation modals; rejects with `-32002 UserRejected`.
- `step_by_step`: Step approval workflows.
- `show_undo_toast`: Post-execution 4-second rollback affordance.
- `HeadlessVisualRenderer`: Default for non-GUI headless processes and daemons.

---

## 2. Tauri v2 Plugin (`crates/tauri-plugin-agentbus`)

### 2.1 Single Authoritative Connection with Webview Multiplexing
Instead of requiring the Webview to connect over WebSocket with token parsing, the Tauri plugin maintains the single kernel-attested `attested_local` IPC connection to `abusd`. Both native Rust backend capabilities and Webview DOM capabilities are multiplexed under the same `a2g://<app_id>/<instance_id>` URI.

### 2.2 Direct Window Manipulation
Implements `WindowDispatchDelegate` directly routing `a2g.window.*` actions to Tauri's `WebviewWindow`:
- `a2g.window.snap`: Computes exact pixel coordinates from `SnapZone` (10 zones) and calls `set_position`/`set_size`.
- `a2g.window.configure`: Sets logical coordinates, minimizes, maximizes, unminimizes, fullscreen, and focus.
- Automatically tracks and emits §10.5 window lifecycle events (`window.focus_changed`, `window.bounds_changed` debounced at 250ms, `window.state_changed`).

---

## 3. Webview Integration (`packages/core/src/tauri.ts`)

Webview apps use `TauriBridge` to integrate DOM tools with the Tauri backend:

```tsx
import { TauriBridge } from "@agentbus/core";

const bridge = new TauriBridge();
await bridge.init();

bridge.registerTool(
  "editor.set_headline",
  async (args) => {
    setHeadline(args.text);
    return { data: { success: true }, undo: () => setHeadline(prev) };
  },
  { tier: "mutate", visualMode: "telegraph", target: headlineElement }
);
```

---

## 4. Verification

Run the full verification matrix:

```powershell
# 1. Rust Workspace tests
cargo test -p a2g-sdk
cargo test -p tauri-plugin-agentbus

# 2. Clippy warning check
cargo clippy -p a2g-sdk -p a2g-sdk-macros -p tauri-plugin-agentbus --all-targets -- -D warnings

# 3. TypeScript unit tests
pnpm --filter @agentbus/core test
```
