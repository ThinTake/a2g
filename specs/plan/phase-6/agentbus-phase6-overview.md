# Phase 6 Overview — AgentBus Studio (`apps/studio`) with Rune

## Goal
Build a standalone native desktop app that makes `abusd` observable and
operable without hand-written JSON: a Rune GPU-rendered controller that
connects over local IPC, hydrates apps/capabilities/state/events, runs tools
through generated forms with undo, tails telemetry and audit, tiles windows,
and exposes Emergency Stop — all verified headlessly.

Out of scope: remote (non-loopback) control, multi-user ACLs, Wayland/macOS
window write-paths (Phase 5 stub stays), Studio auto-update, plugin system,
Phase 7 SDKs (Rust/Tauri/Flutter).

## Prerequisites (verify before M6.1)
- Phases 1–5 done and green; HEAD committed, tree clean.
- Spec: `specs/A2G-Protocol-and-AgentBus-Specification.md` v0.2.0-draft —
  §3 transports/framing, §5 methods, §6 state/RFC 6902, §7 events,
  §8 visual/HITL, §10 windowing, §11 security, §12 error codes, §14 `abus` CLI.
- Rune source of truth (researched 2026-11-23, `dev` branch of
  `https://github.com/anomalyco/rune`):
  - Add it as `rune = { git = "https://github.com/anomalyco/rune", rev = "<dev rev>" }`.
    Pin a `dev` rev; `dev` is never rewritten. Same rev for `rune-kit`.
  - Start from `examples/hello` (`hello/Cargo.toml` depends on `rune` with
    `workspace = true, default-features = true`) + `crates/rune/README.md`.
  - View API: `fn view(s: &S, cx: &mut Cx<S>) -> El` with
    `row()/col()/el()/text()`, `.key(..)`, style/layout methods,
    `.on_press(|s: &mut S| ..)`, handlers queued and run between frames.
  - Shell/components live in `rune-kit`: `shell::{SplitView, Sidebar,
    SidebarRow, SidebarSection, Toolbar, Page}`, `PaneState::new(w).range()`,
    `Button/Switch/Select/TextInput/TextArea/Menu/Tree/Table/Markdown`,
    builders end in `.build(&kit)` (overlays `.build(&kit, &mut layer)`).
    Themes as data: `Theme::from_json`; `Kit::neutral` /
    `Kit::from_palette(PaletteSeed { bg, fg, accent })` (the `opencode` theme
    crate is OpenCode-specific — do NOT depend on it).
  - App lifetime: `rune::run(spec)` or `rune::App` (`AppSpec::setup` once with
    a `Waker` for background threads, `poll(state, clock, tx)` before every
    frame, `on_key`, `extra_args()`); `AppSpec { fonts, families }` embeds
    fonts. Zero cost at rest: `poll` returns true only when visible state
    changed; no ticks/GPU submissions once settled; `Tx::live_only()` for
    camera-only handler updates.
  - Headless (every app, same renderer, fixed virtual clock):
    `--snap out.png [--scene ..] [--at ..] [--size WxH] [--scale N]
    [--theme dark|light]`, `--tree tree.json`, `--script s.json --frames N
    --out dir/`, `--trace run.jsonl`, `--video`, `--list-scenes`,
    `rune::is_headless()`, `tooling::headless_run()`. Script inputs include
    `{"tap":..}`, `{"scroll":[..]}`, `{"pause":..}`, `{"step":..}`,
    `{"type":"shortcut","chord":".."}`, `mark` + `--at mark:NAME`.
    `--tree` carries key/path/role/label/text/rect/opacity/colors plus an
    `accessibility` subtree (role/key/name/value/states/actions/bounds).
  - Rune repo rules that apply to Studio code: Rust files under 800
    non-test lines (1,500 hard cap), folders shaped by capability,
    `mod`/`pub use` lists one item per line sorted, state machines as
    explicit `enum State + step()`, no file I/O on the UI thread during
    frames/input/animation (Windows AV/filter + sharing-violation risk),
    no `expect`/`unwrap` (clippy `warn`), `unsafe_op_in_unsafe_fn` deny.
  - Windows: MSVC toolchain (`x86_64-pc-windows-msvc`) + VS C++ build tools
    only (GNU needs MinGW `dlltool` — avoid). Rune's `.cargo/config.toml`
    sets `rust-lld` for MSVC targets; mirror it in Studio.
  - **Vendor patches propagate**: an app that builds Rune must repeat its
    `[patch.crates-io]` entries (`wgpu-hal`, `winit`, `sctk-adwaita`,
    `parley_engine`, `accesskit_windows`, `accesskit_macos`) with the same
    revs, or the build silently uses unpatched crates.io sources. M6.1 copies
    them verbatim from the pinned Rune rev.
- AgentBus code to reuse (do not redefine):
  - `crates/a2g-protocol`: ALL wire types (`methods.rs` — `AppsListResult`,
    `AppsInspectResult`, `ToolInvokeParams/Result`, `ToolUndoParams`,
    `StateReadResult`, `EventsSubscribeParams`, `WindowSnapParams`,
    `WindowConfigureParams`, `WorkspaceTileParams/RestoreParams`, …;
    `manifest.rs` — `GuiToolSchema`, `CapabilityTier`, `VisualMode`,
    `SurfacePolicy`, `ExecutionContext`; `rpc.rs` — error codes
    `-32001…-32010`; `window.rs` — `DisplayInfo`, `LogicalRect`,
    `WorkspaceLayoutPreset`). Studio imports the crate by path, never
    redefines a wire type.
  - `crates/abusd/src/transport/mod.rs`: `default_ipc_endpoint()`
    (Windows `\\.\pipe\agentbus-<user>-v1`, Unix socket path),
    `MAX_LINE_LEN` (16 MB NDJSON cap).
  - `crates/abusd/src/security/audit.rs`: `AuditEvent` JSONL schema,
    `~/.local/state/agentbus/audit.jsonl` path convention, tail/rotation
    semantics (Studio tails the file itself; never asks the broker).
  - `crates/abus/src/commands/*` + `specs/plan/docs/11–16`: the exact RPC
    shapes the CLI already proves live — Studio sends the same payloads.

## Scope (7 milestones, in build order)
1. **M6.1 — Isolated workspace + base shell** (`agentbus-phase6-m1-workspace-shell.md`):
   `apps/studio` workspace, pinned Rune rev + vendor patches, `a2g-protocol`
   path dep, `rune-kit` shell (sidebar/split panes/toolbar/status bar).
2. **M6.2 — IPC bridge + reactive hydration** (`agentbus-phase6-m2-ipc-bridge.md`):
   background worker (own tokio runtime), NDJSON IPC, reconnect loop,
   request correlation, store hydration (`apps.list`, capability patches,
   window lifecycle/focus events), `poll`-drain into Rune state.
3. **M6.3 — Apps explorer + capability inspector**
   (`agentbus-phase6-m3-explorer.md`): app tree (appId/PID/title/focus/badges),
   tool/state/event inspector by tier.
4. **M6.4 — Tool runner + HITL controls** (`agentbus-phase6-m4-tool-runner.md`):
   recursive Draft 2020-12 form engine, execution bar
   (reason/visualMode/surfacePolicy), result + state-delta drawer, one-click undo.
5. **M6.5 — Telemetry, state inspector, audit viewer**
   (`agentbus-phase6-m5-telemetry-audit.md`): event tail (glob/pause/clear),
   state tree with delta flash, audit file streamer with filters.
6. **M6.6 — E-stop banner + workspace palette**
   (`agentbus-phase6-m6-workspace-estop.md`): global freeze/resume,
   monitor picker + snap grid + tile/restore triggers.
7. **M6.7 — Headless verification harness**
   (`agentbus-phase6-m7-headless-verification.md`): scenes, `--snap`/`--tree`
   goldens, layout assertions, form-matrix tests, CI without a display server.

## Dependency DAG
```
M6.1 (workspace + shell; nothing compiles without it)
  → M6.2 (IPC bridge + store; needs shell status-bar + poll wiring)
  → M6.3 (explorer; needs hydrated store)
  → M6.4 (runner; needs inspector selection + invoke path)
  → M6.5 (telemetry/state/audit; needs event+state plumbing from M6.2)
  → M6.6 (estop/workspace; needs invoke path + Phase 5 RPC shapes)
    → M6.7 (headless scenes/asserts over all of the above)
```
- M6.3/M6.5 can proceed in parallel once M6.2's store + message enums land —
  freeze `StudioMsg`/`StudioState` field names early.
- Do NOT build M6.4's form widgets before M6.3's tool-selection model exists;
  the form renders "no tool selected" until then.
- M6.6's tile/restore payloads reuse the exact Phase 5 shapes the CLI proves
  (`layout/slots/ratios/gapPx/minimizeOthers/saveSnapshotAs`, `snapshotId`).

## Crates & deps (Studio workspace ONLY — root lockfile untouched)
| Crate | Use | Notes |
|---|---|---|
| `rune` + `rune-kit` (git, same pinned `dev` rev) | UI framework + components/shell | Pre-release; rev recorded in `apps/studio/Cargo.lock`. `rune-kit` features only as needed (`markdown` for payload viewer if cheap). |
| `a2g-protocol` (path `../../crates/a2g-protocol`) | 100% wire-type alignment | Never copy a struct; import. |
| `tokio` (own version, `rt-multi-thread/net/sync/io-util`) + `futures` | background IPC worker runtime | Worker thread owns its `Runtime`; UI thread never blocks. |
| `serde` / `serde_json` | NDJSON framing, form values, audit lines | Same framing rules as broker: compact UTF-8, `\n`-terminated, 16 MB cap. |
| `directories` | audit/state path resolution | Same `~/.local/state/agentbus/audit.jsonl` convention. |
| Windows: `tokio` named-pipe client; Unix: `tokio::net::UnixStream` | IPC transport | No WS, no browser, no `Origin` — controller over native socket. |

## Target tree
```
apps/studio/                  # ISOLATED workspace root (own [workspace], own Cargo.lock)
├── Cargo.toml                # [workspace] + [patch.crates-io] (Rune vendors) + deps above
├── Cargo.lock                # Studio-only (Rune rev pinned here)
├── .cargo/config.toml        # rust-lld for MSVC targets (mirror Rune)
├── src/
│   ├── main.rs               # rune::run(spec) + extra_args (--socket, --scene wiring)
│   ├── state.rs              # StudioState store (connection/apps/tools/events/states/audit/displays/selection)
│   ├── ipc.rs                # worker: connect/handshake/reconnect, NDJSON, correlation ids
│   ├── messages.rs           # StudioMsg (worker→UI) + StudioCmd (UI→worker) enums
│   ├── views/
│   │   ├── shell.rs          # SplitView/Sidebar/Toolbar/status bar composition
│   │   ├── explorer.rs       # M6.3 app tree + capability inspector
│   │   ├── runner.rs         # M6.4 form engine + execution bar + result drawer
│   │   ├── telemetry.rs      # M6.5 event tail + state tree + audit viewer
│   │   └── workspace.rs      # M6.6 e-stop banner + snap/tiling palette
│   ├── schema_form.rs        # M6.4 recursive Draft 2020-12 → form model + validation
│   └── scenes.rs             # M6.7 scene registry (headless fixtures)
└── tests/
    ├── headless_scenes.rs    # --snap/--tree golden + layout assertions
    └── form_matrix.rs        # schema→controls expansion matrix (no window)
```

## Invariants
- Root `Cargo.lock` / root CI never change because of Studio; `cargo test
  --workspace` at root ignores `apps/studio` (it is not under `crates/*`
  and carries its own `[workspace]`).
- Wire types live only in `a2g-protocol`. Studio renders them; it never
  redefines them. No protocol change is expected in Phase 6 (read-only
  consumer); if one becomes necessary, the root codegen-drift rule applies.
- Loopback IPC only. Studio is a controller: it NEVER sends
  `a2g.session.register` (that is the app handshake); it sends
  `a2g.apps.list/inspect`, `a2g.tool.invoke/undo`, `a2g.events.subscribe`,
  `a2g.state.read/snapshot`, `a2g.window.*`, `a2g.workspace.*`, and the
  freeze/resume control the e-stop subsystem defines (exact method verified
  in M6.6 against `security/emergency_stop.rs` + `abus stop`).
- No file I/O on the UI thread (Rune rule + Windows AV risk): IPC parse,
  audit tailing, and snapshot PNG writes all happen on background threads;
  the UI thread only drains ready messages in `poll`.
- Freeze beats everything: while frozen, invoke/tile/snap paths fail closed
  (`-32007`) and the banner is the only prominent action besides Resume.
- Destructive tools escalate (`confirm` + `focus_and_raise`) exactly like the
  broker/CLI path; Studio surfaces the escalation, never silently downgrades.
- Deterministic headless: scenes use fixture data only, fixed clock, seeded
  randomness; no live-daemon dependence in golden tests (M6.2's worker is
  stubbed behind the message enums in tests).

## Test gates (green after every milestone)
- `cargo check && cargo build` inside `apps/studio/` (Windows MSVC;
  `cargo check` on Linux/macOS where applicable).
- Root gates unaffected: `cargo test --workspace`, `cargo fmt --check`,
  `cargo clippy --workspace --all-targets -- -D warnings` at root still pass
  with zero Studio-related diffs.
- Studio hygiene: `cargo fmt --check`, `cargo clippy --all-targets --
  -D warnings` inside `apps/studio/`; Rune file-size/folder-shape rules
  respected (≤800-line files, capability folders).
- From M6.2: `cargo test -p studio` (bridge/store unit tests with stubbed
  transport). From M6.7: headless suite (`--snap` PNG goldens + `--tree`
  assertions + form matrix) passes in CI with no display server.

## Risks & mitigations
- Rune pre-release churn → pin exact `dev` rev in `apps/studio/Cargo.lock`;
  record rev in M6.1; bump only deliberately.
- `[patch.crates-io]` forgetting (silent unpatched winit/wgpu) → M6.1
  copies all vendor entries verbatim and adds a build smoke asserting the
  patched source is used (e.g. `cargo tree -p winit` shows path).
- IPC framing drift (16 MB cap, heartbeat `a2g.session.ping` tolerance) →
  M6.2 mirrors `transport/mod.rs` constants and ignores/tolerates
  notifications without ids.
- Focus-steal denial on tile/raise → surface-policy semantics from Phase 5
  (`ensure_visible` never steals focus); Studio never promises focus it
  cannot take.
- Headless GPU in CI (no display server) → Rune renders offscreen with the
  same renderer; M6.7 pins `--size/--scale/--theme` and per-platform
  tolerances instead of demanding bit-exact cross-OS PNGs.
- Scope creep (Studio becomes a second broker) → Studio is presentation
  only: no registry, no routing, no policy decisions; all enforcement stays
  in `abusd`.

## Done definition
- All M6.1–M6.7 acceptance checklists pass.
- `specs/plan/agentbus_build_checklist.md` Phase 6 boxes checked; operator
  docs for Studio added under `specs/plan/docs/` (paths at build agent's
  discretion) + testing-guide Studio section.
- `apps/studio` builds/runs on Windows (MSVC/DX12), `check`s elsewhere;
  connects to a live `abusd`, hydrates <100 ms after connect, runs a tool
  through a generated form + undo, tails events/audit, tiles/restores, and
  e-stops/resumes — all without hand-written JSON.
- Two lockfiles, two workspaces, zero interference; tree clean.
