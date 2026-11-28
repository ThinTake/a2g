# AgentBus & A2G Build Order Checklist

A high-level build order to track implementation progress from MVP to full v0.2.0 spec coverage.

---

## Phase 1: Protocol & Core Broker (`abusd`)

- [x] Shared protocol definitions and core data schemas
- [x] Local IPC server and session registration lifecycle
- [x] App and instance registry (including focused-window resolution)
- [x] Dynamic view-scoped capability patching (tools, states, events)
- [x] Tool invocation routing with per-instance serialization
- [x] Broker state cache, incremental state updates, and full resync
- [x] Strict LIFO undo tracking and rollback routing
- [x] Northbound MCP bridge with the 6 core meta-tools

## Phase 2: Developer CLI (`abus`)

- [x] List connected application instances and status
- [x] Inspect mounted tools, states, and events for an app
- [x] Manually invoke tools and trigger undo from the terminal
- [x] Tail live events and state updates across apps

## Phase 3: Client SDK & Visual Synchronizer

- [x] Core client SDK for connecting apps to the broker
- [x] Automatic capability mount/unmount patching and state syncing
- [x] Visual Synchronizer (smooth scroll, highlight ring, reason pill, inline undo)
- [x] Inline human confirmation and step-by-step approval overlays
- [x] Human-takeover preemption during visual telegraphing
- [x] React SDK hooks wrapper
- [x] Minimal reference test app to validate end-to-end control

## Phase 4: Security Hardening (M4.1–M4.5)

- [x] Structured audit trail (`audit.jsonl`, async writer, 20 MB rotation, `abus audit tail`)
- [x] Declarative policy engine (`policy.toml`, allow/deny/require_confirm, `-32006`, live reload)
- [x] Global Emergency Stop hotkey + broker freeze (`-32007`, `abus stop`/`resume`, event pause/flush)
- [x] Northbound MCP Streamable HTTP (`:4121/mcp`, SSE) + Tier-2 dynamic focused-app tools
- [x] Integration suite (`security_and_mcp.rs`: deny/audit, e-stop, HTTP auth/parity, Tier-2/SSE) + operator docs 11–14

## Phase 5: OS Windowing & Workspace Orchestration (M5.1–M5.6, live on Windows)

- [x] Platform seam: `OsWindowAdapter` trait + `WindowError → -32008` mapping (`crates/abusd/src/window/adapter.rs`); non-Windows stub returns the exact `"OS window management is not yet supported on this platform"` message
- [x] Win32 read path: display enumeration (DPI-aware work areas), PID→HWND resolution, `a2g.window.list_displays` + `abus window list-displays`
- [x] Pure-Rust tiling engine: 10 snap zones, 5 layout presets per §10.4, ratio splits, min-size clamping (`window/engine.rs`, 13 tests on all platforms)
- [x] Single-window control + surface-policy hook: `a2g.window.snap`/`configure`, `ensure_visible`/`focus_and_raise`/`background` in the invoke loop, freeze-first + app self-only guard, audit records
- [x] Multi-app tiling + snapshots + live MCP: `a2g.workspace.tile`/`restore`/`list_snapshots`, snapshot-then-arrange with partial-failure replies, `agentbus_arrange_workspace` (snap/tile/restore/list)
- [x] CLI un-stubbing + verification: live `abus window|workspace` arms, `window_engine.rs` + `win32_integration.rs`, legacy `cli_e2e`/`discovery`/`mcp_smoke` updated, full gates + WSL Linux check + live two-window smoke, operator docs 15–16

## Phase 6: Native Management Studio (`apps/studio` with Rune)

- [x] Isolated Cargo workspace (`apps/studio`, own lockfile) pinned to Rune `dev` rev `c4b009a3` with verbatim `vendor/*` patches (`[patch.crates-io]`, verified via `cargo tree -p winit`); `a2g-protocol` path dep, root lockfile/CI untouched
- [x] Background IPC worker (own tokio runtime): NDJSON IPC, reconnect loop, request correlation + 15 s timeouts, hydration (`apps.list` → `inspect` each → `events.subscribe(*)` → displays/snapshots + audit tail seed), per-message `Waker` wakes, malformed lines skipped
- [x] Desktop shell (`rune-kit` `SplitView`/`Sidebar`/`Toolbar`/`PaneState`, `Kit::neutral`): title bar, collapsible sidebar, resizable panes, toolbar e-stop, frozen banner, status bar (connection/socket/version/pending/drops)
- [x] Live Connected Apps explorer + capability inspector (PID/title/`@focused`/badges; tools by tier + undo dot, states + revisions, events + debounce)
- [x] Dynamic JSON-Schema form engine (text/number+stepper/integer/switch/enum/section/list/raw-JSON fallback) with local validation + `assemble_arguments`; execution bar (reason/visualMode/surfacePolicy + destructive escalation); result drawer (latency/payload/state deltas) + one-click Undo; `-32006…-32010` plain-language errors
- [x] Live telemetry (event tail with glob filter/pause/clear, 2000-ring + drop count), reactive state inspector (snapshot tree + flashed delta paths + resync note), audit viewer (rotation-aware file tail, agent filter, newest-first, Refresh)
- [x] Visual workspace controller (display list, 10-zone snap grid → focused app, 3 tile presets + snapshot name + minimize-others, per-snapshot Restore with partial-failure rows) + persistent e-stop banner with Resume
- [x] Headless verification: 14 scenes, `--list-scenes`/`--snap` (deterministic PNG)/`--tree` CLIs, Rune `Runtime` smoke tests per scene, form-matrix contract tests; operator doc `17-studio.md` + testing-guide §7

## Phase 7: Multi-Language SDKs (Rust & Flutter)

### Track A: Rust Native SDK (`crates/a2g-sdk`)
- [x] Core Rust client library connecting directly over local IPC (Unix Domain Socket / Windows Named Pipe) reusing `a2g-protocol`
- [x] Declarative builder and derive macros (`#[derive(A2gTool)]` / `a2g_state!`) for registering typed tools, states, and event emitters with zero boilerplate
- [x] State synchronization engine utilizing `json-patch` to compute and transmit RFC 6902 diffs on mutable structs
- [x] Trait-based Visual Synchronizer interface (`A2gVisualRenderer`) allowing native UI toolkits (egui, Iced, Slint, Rune) to hook highlight animations, reason banners, and confirmation prompts into their own render loops
- [x] Headless/daemon mode support for non-GUI background Rust processes that only expose semantic tools and events

### Track B: Tauri Plugin (`crates/tauri-plugin-agentbus`)
- [x] Official Tauri v2 plugin wrapping `crates/a2g-sdk` with direct access to Tauri's `WebviewWindow` handles
- [x] Native-to-Webview bridge forwarding A2G tool invocations to webview DOM elements via `@agentbus/core`
- [x] Bidirectional IPC multiplexing allowing the Rust backend and the frontend webview to register capabilities under the same `a2g://` instance URI
- [x] Window adapter implementation routing `a2g.window.*` actions directly through Tauri's window positioning and lifecycle APIs

### Track C: Flutter / Dart SDK (`packages/agentbus_flutter`)
- [ ] Pure Dart protocol layer (`agentbus_client`) handling JSON-RPC 2.0 framing, reconnection, and WebSocket transport (`ws://127.0.0.1:4120/v1/a2g`) with session bearer token auth
- [ ] Dart RFC 6902 JSON Patch differ for observable application state models
- [ ] `AgentBusProvider` and widget bindings (`A2gToolWidget`, `useA2GTool` / `AgentBusController`) with automated lifecycle mounting and capability patching
- [ ] Flutter Visual Synchronizer overlay:
  - Global `OverlayEntry` rendering animated highlight borders around target widgets resolved via `GlobalKey`
  - Automatic `Scrollable.ensureVisible` alignment for off-screen widgets
  - Floating reason banner, inline Approve/Reject dialogs for destructive actions, and undo `SnackBar` affordance
  - Gesture absorption during the telegraph window for human-takeover detection
- [ ] Native desktop IPC transport fallback for Flutter Desktop (Windows Named Pipes via `dart:ffi` / win32, Unix Domain Sockets on macOS/Linux)

### Track D: Verification & Reference Apps
- [x] Minimal Tauri reference app demonstrating mixed Rust backend commands and web frontend visual highlights
- [ ] Minimal Flutter Desktop reference app demonstrating `GlobalKey` target resolution, smooth scrolling, and reactive state diffing
- [ ] End-to-end integration tests driving both apps via `abus call` and MCP

## Phase 8: Desktop Packaging & Ambient System Tray (`apps/tray`)

- [x] Lightweight native tray supervisor binary using `tray-icon` and `muda`
- [x] Single-instance mutex enforcement preventing duplicate daemon processes
- [x] Dynamic tray menu (real-time connected app count, Emergency Stop / Resume triggers)
- [x] 1-click "Copy MCP Config" clipboard generator (Claude Desktop / Cursor format)
- [x] OS autostart manager using `auto-launch` with settings toggle in `desktop.json`
- [x] Studio lifecycle orchestrator (launch on click, single-window focus raising, auto-open preference)
- [x] Windows installer pipeline (Inno Setup script adding `abus` to User PATH)
- [x] CI workflow building unsigned, SHA256-published Windows installer artifacts
  (signing via signtool / Azure Trusted Signing is a follow-up)

---

## v0.3.0 Protocol Update: Screen-Space Locate, Synthetic Cursor & Hybrid Recording

- [x] `a2g-protocol` bumped to `0.3.0` (`CursorHint`, `CursorGestureType`, `UiLocateParams`/`UiLocateResult`, `CursorGestureParams`/`CursorGestureResult`, `Recording*`, `RecordingTimelineSidecar`, `-32011 RecordingFailed`) + regenerated JSON Schemas & TS types
- [x] Screen-space coordinate reporting (`a2g.ui.locate`) across `abusd` (`500ms` timeout), `@agentbus/core` (`locateDomElement` + Chrome/Tauri screen offsets), `@agentbus/react` (`defaultCursorHint`, `locateTarget`, `useA2GState({ targetRef })`), `a2g-sdk` + `a2g-sdk-macros`, and `tauri-plugin-agentbus` (`WebviewBridge` + `complete_ui_locate`)
- [x] 2-Phase Tool Execution Handshake (Surface Window → Locate → Cubic Bézier + Fitts's Law Animate → Execute) and standalone `a2g.cursor.gesture` engine (`hover`, `click`, `circle`, `underline`, `drag`, `inkTrail`)
- [x] Hybrid Screen Recording & `recording.timeline.json` sidecar (`a2g.recording.start`/`mark_chapter`/`status`/`stop`) with automatic LLM dead-air trimming, undone/failed pruning, `unattested_ws` enforcement, and `ffmpeg`/mock capture backends
- [x] Northbound MCP Tier-1 expansion to 8 meta-tools (`agentbus_cursor_gesture`, `agentbus_recording`, `cursorGesture` on `agentbus_call_tool`) & `abus` CLI (`abus call --cursor`, `abus cursor gesture`, `abus record start|chapter|status|stop`)
