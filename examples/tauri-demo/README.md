# AgentBus Tauri Reference App (`tauri-demo`)

Minimal Tauri v2 reference application demonstrating **Phase 7** integration:
- **Rust Native SDK (`crates/a2g-sdk`)**: Authoritative kernel-attested local IPC connection to `abusd` (Named Pipe on Windows / Unix domain socket on macOS/Linux).
- **Tauri Plugin (`crates/tauri-plugin-agentbus`)**: Multiplexes native Rust backend tools and webview DOM tools under the canonical URI `a2g://tauri.demo/main`.
- **Window Management Adapter**: Direct control of Tauri's `WebviewWindow` handles via `a2g.window.snap` and `a2g.window.configure`.
- **Webview DOM Bridge (`@agentbus/core`)**: In-DOM visual synchronizer overlays (telegraph highlight rings, reason pill, 4-second undo toast) and destructive confirmation modals.

---

## Quick Start

### 1. Start the AgentBus Broker (`abusd`)
In your first terminal, launch the broker:

```powershell
cargo run -p abusd
```

The broker opens the local IPC endpoint:
- **Windows**: `\\.\pipe\agentbus-<USERNAME>-v1`
- **Linux / macOS**: `$XDG_RUNTIME_DIR/agentbus/abusd.sock` or `/tmp/agentbus-<uid>/abusd.sock`

---

### 2. Run the Tauri Desktop App
In a second terminal, start the Tauri development runner:

```powershell
# From the repository root:
pnpm --filter tauri-demo tauri dev

# Or navigate directly into this directory:
cd examples/tauri-demo
pnpm tauri dev
```

This compiles the Rust backend (`src-tauri`), starts the Vite frontend dev server on `http://localhost:5174`, and launches the native desktop window.

> **Note for Browser-Only Dev**:
> If you only want to test or style the React frontend in a standard web browser (without desktop windowing or native Rust tools), run:
> ```powershell
> pnpm dev
> ```

---

### 3. Drive the App via `abus` CLI

While the Tauri application is running, open a third terminal to interact with it via the developer CLI:

#### 1. Inspect registered capabilities
```powershell
# List connected applications
cargo run -p abus -- apps

# Inspect manifest, tools, and window state of the running Tauri instance
cargo run -p abus -- inspect a2g://tauri.demo/main
```

#### 2. Execute Native Rust Backend Tools
Call the read-tier tool to query system stats computed in Rust:
```powershell
cargo run -p abus -- call a2g://tauri.demo/main backend.get_system_info
```

Call the mutate-tier tool to compute a checksum in Rust:
```powershell
cargo run -p abus -- call a2g://tauri.demo/main backend.compute_checksum '{"input": "AgentBus Rocks"}'
```

#### 3. Execute Webview DOM Tools (Visual Highlighting & Undo)
Call the mutate-tier editor headline tool:
```powershell
cargo run -p abus -- call a2g://tauri.demo/main editor.set_headline '{"text": "Headline modified by AI Agent!"}'
```
*Notice the animated visual highlight ring around the headline, reason banner, and the 4-second rollback toast affordance in the app.*

#### 4. Snap and Position the Desktop Window
Test the window tiling engine via the native window adapter:
```powershell
# Snap to the left half of the display
cargo run -p abus -- snap a2g://tauri.demo/main left_half

# Snap to the right half of the display
cargo run -p abus -- snap a2g://tauri.demo/main right_half

# Snap to top-left quadrant with an 8px padding
cargo run -p abus -- snap a2g://tauri.demo/main top_left --gap-px 8
```

---

## Registered Capabilities

| Capability | Tier | Provider | Description |
| :--- | :--- | :--- | :--- |
| `backend.get_system_info` | `read` | Rust Backend | Returns OS name, architecture, and backend PID |
| `backend.compute_checksum` | `mutate` | Rust Backend | Computes input string length and hash |
| `editor.set_headline` | `mutate` | Webview DOM | Updates editor title with telegraph animation and undo |
| `editor.reset_workspace` | `destructive` | Webview DOM | Clears workspace with user confirmation prompt |
| `a2g.window.snap` | — | Window Adapter | Snaps desktop window into 1 of 10 tiling zones |
| `a2g.window.configure` | — | Window Adapter | Resizes, minimizes, maximizes, or focuses the window |

---

## File Structure

- `src/App.tsx` — React UI using `TauriBridge` to register DOM tools and render live state.
- `src-tauri/src/main.rs` — Tauri v2 backend registering native Rust tools via `a2g-sdk` and mounting `tauri-plugin-agentbus`.
- `src-tauri/tauri.conf.json` — Tauri configuration (window size, identifier `tauri.demo`, dev URLs).
- `src-tauri/icons/` — Application icon bundle (`icon.ico`, `icon.png`, multi-resolution assets).
