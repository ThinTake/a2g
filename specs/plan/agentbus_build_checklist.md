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

- [ ] Isolated Cargo workspace setup for `apps/studio` pinned to Rune (`dev` branch) to prevent `[patch.crates-io]` collisions with the core daemon
- [ ] Background IPC worker task bridging `a2g-protocol` messages over Unix socket / Named Pipe to Rune state channels
- [ ] Desktop shell scaffolding using `rune-kit` (resizable split panes, sidebar navigation, top toolbar, bottom status bar)
- [ ] Emergency Stop banner and global panic button with instant halt and resume controls
- [ ] Live Connected Apps tree (PID, window title, capability badges, and real-time `@focused` indicator)
- [ ] Dynamic JSON Schema form generator (recursive mapping for strings, number/slider bounds, boolean toggles, enum pickers, and nested objects/arrays)
- [ ] Interactive Tool Runner (visual mode selector, reason input, execution latency badge, result inspector, and one-click Undo affordance)
- [ ] Reactive State Inspector with real-time JSON tree updates and visual diff highlighting on RFC 6902 deltas
- [ ] High-frequency Live Event Tailer (topic glob filtering, pause/resume feed, payload drawer, and JSON copy)
- [ ] Audit Log Viewer streaming directly from `~/.local/state/agentbus/audit.jsonl` with agent attribution filters
- [ ] Visual Workspace Palette (monitor picker, semantic snap zone grid, and tiling preset triggers)
- [ ] Headless verification harness (automated UI testing using Rune's virtual clock and layout/element tree dumps)
