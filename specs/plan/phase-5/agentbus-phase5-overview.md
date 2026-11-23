# Phase 5 Overview — Window Management & Multi-App Workspace Orchestration (§10)

## Goal
Deliver live OS window control on Windows plus a fully unit-tested, OS-agnostic
tiling engine, while Linux/macOS compile clean and return `-32008` for every
window RPC. Un-stub `a2g.window.*` / `a2g.workspace.*`, the `agentbus_arrange_workspace`
MCP tool, and `abus window` / `abus workspace` so agents and operators can snap,
configure, tile, and restore real windows.

Out of scope: remote (non-loopback) exposure, multi-user ACLs, Wayland compositor
write-path beyond the stub, macOS `AXUIElement` write-path, animated transitions
beyond a best-effort `animate` flag, Phase 6 Studio UI.

## Prerequisites (verify before M5.1)
- Phases 1–4 done and green: IPC/WS transports, policy (`-32006`), e-stop
  (`-32007`), audit, MCP stdio + Streamable HTTP + Tier-2. HEAD committed, tree clean.
- Spec source of truth: `specs/A2G-Protocol-and-AgentBus-Specification.md`
  v0.2.0-draft — §10.1 dual-path model, §10.2 schemas, §10.3 `a2g.window.*`,
  §10.4 `a2g.workspace.*` + tiling formulas, §10.5 lifecycle events, §12
  (`-32008 WindowOperationFailed` — already in `rpc.rs`, verify before coding).
- Existing code to reuse (do not reinvent):
  - `crates/a2g-protocol/src/window.rs`: `LogicalRect`, `WindowLifecycleState`,
    `SnapZone` (10 zones), `WorkspaceLayoutPreset` (5 presets), `DisplayInfo`,
    `WindowGeometryState`, `MinMaxSize` — wire types live ONLY here.
  - `crates/a2g-protocol/src/methods.rs`: `WindowSnapParams {instance, zone}`,
    `WorkspaceTileParams {preset, instances}`, `WorkspaceRestoreParams {snapshot}`,
    `DeferredResult::phase5` — minimal stubs; M5.4/M5.5 extend these (see M5.4).
  - `crates/a2g-protocol/src/rpc.rs`: `RpcError::window_operation_failed`
    (`-32008`) already exists.
  - `crates/abusd/src/broker/router.rs`: stub arms `a2g.window.snap` (~line 374)
    and `a2g.workspace.tile|restore` (~line 451) returning `DeferredResult::phase5`.
  - `crates/abusd/src/broker/registry.rs`: `ConnectedApp {manifest, verified_pid,
    conn_id, canonical}` — `verified_pid` feeds PID→HWND resolution.
  - `crates/abusd/src/broker/router.rs::invoke()`: NO surface-policy hook today
    (grep for `surface|raise` finds nothing) — M5.4 adds it.
  - `crates/abusd/src/mcp/tools.rs`: `agentbus_arrange_workspace` deferred arm
    (~line 201) — M5.5 makes it live.
  - `crates/abus/src/cli.rs`: `WindowCommand::Snap`, `WorkspaceCommand::Tile|Restore`
    + `SnapZoneArg`/`TilePresetArg` value enums; `commands/workspace.rs`
    `render_deferred` — M5.6 replaces with live rendering + new arms.
  - `crates/abusd/Cargo.toml`: `windows 0.61` with `Win32_Foundation/Security/System_Pipes`.
  - `crates/abusd/src/lib.rs`: `broker, mcp, security, server, transport` — M5.1 adds `window`.

## Scope (6 milestones, in build order)
1. **M5.1 — Trait Abstraction & Non-Windows Stub**
   (`agentbus-phase5-m1-trait-stub.md`) `window/{mod,adapter,stub}.rs`,
   `WindowError → -32008` mapping, `cargo check --target x86_64-unknown-linux-gnu`.
2. **M5.2 — Win32 Display Enumeration & PID→HWND Resolution**
   (`agentbus-phase5-m2-win32-displays-hwnd.md`) `win32/{mod,displays,hwnd}.rs`,
   `a2g.window.list_displays`, `abus window list-displays`.
3. **M5.3 — Pure Rust Geometry & Tiling Engine**
   (`agentbus-phase5-m3-geometry-engine.md`) `window/engine.rs`, snap + preset
   math per §10.4 formulas, min-size clamping, 100% unit-tested, OS-independent.
4. **M5.4 — Single-Window Control & Surface-Policy Hook**
   (`agentbus-phase5-m4-single-window-surface.md`) `win32/transform.rs`,
   `a2g.window.snap|configure`, `raise_window`, invoke-loop `surfacePolicy` hook.
5. **M5.5 — Multi-App Tiling, Snapshots & MCP Un-stubbing**
   (`agentbus-phase5-m5-workspace-snapshots.md`) `window/snapshots.rs`,
   `a2g.workspace.tile|restore`, live `agentbus_arrange_workspace`.
6. **M5.6 — CLI Un-stubbing & Verification**
   (`agentbus-phase5-m6-cli-verification.md`) `abus window|workspace` live arms,
   `window_engine.rs` + `win32_integration.rs`, full gates, live smoke, checklist
   + docs close-out.

## Dependency DAG
```
M5.1 (trait + stub; nothing else compiles without it)
  → M5.2 (displays + HWND; needs adapter trait)
  → M5.3 (pure math engine; independent code, but router needs its signatures)
  → M5.4 (snap/configure + surface hook; needs M5.2 handles + M5.3 rects)
  → M5.5 (tile/restore + MCP live; needs M5.4 apply path + M5.3 tiling)
    → M5.6 (CLI + tests + smoke over all of the above)
```
- M5.3 (engine) can be written in parallel with M5.2 (Win32) — different files,
  no shared code. Freeze `engine.rs` function signatures early so M5.4/M5.5 can
  start against stubs.
- Do NOT wire router arms live before the `WindowError → -32008` mapping lands —
  otherwise non-Windows builds return the wrong shape.
- Protocol param extension (M5.4) must land before CLI new flags (M5.6) are parsed.

## Crates & Libraries (frozen for Phase 5 — additions only)
| Crate / feature | Use | Notes |
|---|---|---|
| `windows` Win32 features | `Win32_UI_WindowsAndMessaging` (EnumWindows, SetWindowPos, ShowWindow, SetForegroundWindow, GetWindowRect), `Win32_Graphics_Gdi` (EnumDisplayMonitors, GetMonitorInfoW), `Win32_UI_HiDpi` (GetDpiForMonitor/Window) | Currently `0.61` + Foundation/Security/Pipes; brief asks `0.58` — build agent verifies at build time and keeps whichever version satisfies all four feature sets; ADD features, never remove |
| std only (engine) | `f64`/`i32` arithmetic on `a2g-protocol` types | No new crates for tiling math |
| existing `dashmap` | Snapshot store (`snapshots.rs`) | Same pattern as `undo_stacks`/`sub_buffers` |

## Target Tree (new / changed files)
```
crates/abusd/src/
├── lib.rs                   # ADD: pub mod window
├── broker/router.rs         # REPLACE stubs → live arms; ADD surface-policy hook in invoke()
├── mcp/tools.rs             # REPLACE arrange_workspace deferred arm → live
└── window/                  # NEW module
    ├── mod.rs               # router handlers (snap/configure/list_displays/tile/restore)
    ├── adapter.rs           # OsWindowAdapter trait + WindowError (-32008 mapping)
    ├── engine.rs            # pure math: snap rects, preset layouts, clamping
    ├── snapshots.rs         # DashMap<String, Vec<WindowGeometryState>>
    ├── stub.rs              # #[cfg(not(windows))] → UnsupportedPlatform
    └── win32/               # #[cfg(windows)]
        ├── mod.rs           # Win32Adapter impl
        ├── displays.rs      # EnumDisplayMonitors + GetMonitorInfoW + DPI
        ├── hwnd.rs          # PID → HWND (EnumWindows + filters)
        └── transform.rs     # SetWindowPos/ShowWindow/SetForegroundWindow + thread-attach
crates/abus/src/
├── cli.rs                   # ADD: list-displays/configure arms, gap/display/focus/animate flags
└── commands/workspace.rs    # REPLACE render_deferred → live rendering
crates/abusd/tests/
├── window_engine.rs         # NEW: OS-independent math tests (all platforms)
└── win32_integration.rs     # NEW: #[cfg(windows)] displays + mock HWND
```

## Invariants (carry over + new)
- Wire types live only in `a2g-protocol`; `window/` uses them, never redefines.
  Any param extension regenerates artifacts in the same change
  (`git diff --exit-code schemas/ packages/core/src/generated/`).
- Loopback-only; no new network surface. Window RPCs honor the same
  controller/app split as broker RPCs (apps must not move each other's windows —
  exact guard chosen in M5.4; policy MAY restrict `unattested_ws` from
  `a2g.workspace.*` per spec §11).
- `destructive ⇒ confirm + focus_and_raise` still runs before the surface hook.
- Freeze (`-32007`) beats window ops: while frozen, window/workspace RPCs fail
  closed like invokes (M5.4 wires the check first).
- Audit every window mutation (`window.snap/configure`, `workspace.tile/restore`)
  into the M4.1 schema (M5.4/M5.5 emit records; exact `eventType` names frozen in M5.4).
- `background` surface policy never touches OS focus. `ensure_visible` never
  steals typing focus (`SWP_NOACTIVATE` / `SW_SHOWNOACTIVATE`).
- Non-Windows: every window RPC returns `-32008` with message
  `"OS window management is not yet supported on this platform"` — never panic,
  never fake success.

## Test Gates (must stay green after every milestone)
- `cargo test --workspace` (pure-math `window_engine.rs` runs on ALL platforms;
  `win32_integration.rs` is `#[cfg(windows)]`-gated; non-Windows CI exercises stub `-32008`s).
- `cargo check --target x86_64-unknown-linux-gnu` clean after M5.1 and M5.6.
- `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- Live smoke on Windows (M5.6): list-displays → snap left-half → tile
  split-horizontal → restore → `ensure_visible` pop-front without focus steal.
- Codegen drift: `git diff --exit-code schemas/ packages/core/src/generated/`
  after any protocol change (change expected in M5.4 — commit generated files).

## Risks & Mitigations
- `windows` crate version churn (0.58 vs 0.61 API drift) → verify feature names
  at build time against the locked version; pin exact version in `Cargo.lock`.
- Focus-stealing blocks (`SetForegroundWindow` denied) → thread-attach workaround
  for `focus_and_raise` only; `ensure_visible` path never requests focus.
- Wayland/macOS write-path envy → stub returns `-32008` honestly; dual-path
  (app-SDK self-move) stays a documented fallback, not a Phase 5 promise.
- HWND ambiguity (one PID, many top-level windows) → GW_OWNER-null + visible +
  non-zero-area filters; document last-resort first-match rule in M5.2.
- DPI virtualization lies (per-monitor V1 vs V2) → prefer `GetDpiForWindow`,
  fall back to `GetDpiForMonitor(MDT_EFFECTIVE_DPI)`, fall back to 96; log which
  source was used at debug level.
- Existing minimal protocol params (`WindowSnapParams{instance, zone}`) underspecify
  the spec examples (`displayId/gapPx/focus/animate`, slots/ratios) → M5.4 extends
  with `#[serde(default)]` + compat tests so old controllers keep working.

## Done Definition
- All M5.1–M5.6 acceptance checklists pass.
- `specs/plan/agentbus_build_checklist.md` Phase 5 rewritten (current boxes are
  stale: e-stop hotkey and Tier-2 shipped in Phase 4) then checked.
- Operator docs (`15-window-management`, `16-workspace-tiling` or adjacent —
  exact paths at build agent's discretion under `specs/plan/docs/`) + testing-guide
  counts updated.
- Commit when green; working tree clean.
