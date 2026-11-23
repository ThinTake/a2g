# M5.6 — CLI Un-stubbing & Verification

## Goal
Replace every Phase 1/2 deferred CLI surface with live operators, lock behavior
with `window_engine.rs` + `win32_integration.rs`, run the full gates plus the
Windows live smoke, then close out Phase 5 (checklist + docs + counts). Like
M4.5, this milestone writes no new product code except test helpers — bugs found
here send fixes back into M5.1–M5.5 with regression tests.

## Current state
- `cli.rs`: `Window::Snap {instance, zone}`, `Workspace::Tile {preset, instances}`,
  `Workspace::Restore {snapshot}` — all deferred-shaped; no `list-displays`,
  no `configure`, no gap/display/focus/animate/ratio/snapshot flags.
- `commands/workspace.rs`: `render_deferred` prints `deferred/phase/reason` only.
- No `window_engine.rs` / `win32_integration.rs` tests.

## Design
### CLI (EDIT `cli.rs` + `commands/workspace.rs`)
- `abus window list-displays [--json]` (M5.2 backend): table
  `DISPLAY | NAME | PRIMARY | SCALE | WORKAREA`.
- `abus window snap <instance> <zone> [--display ID] [--gap-px N=8]
  [--focus/--no-focus] [--animate/--no-animate]` → `a2g.window.snap` (new names;
  keep `instance` positional for compat).
- `abus window configure <instance> [--bounds x,y,WxH] [--state normal|minimized|
  maximized] [--focus/--no-focus] [--always-on-top/--no-always-on-top]
  [--display ID] [--animate/--no-animate]` → `a2g.window.configure`.
- `abus workspace tile <preset> <instances...> [--display ID] [--ratios a,b]
  [--gap-px N] [--minimize-others] [--save-snapshot-as NAME]` →
  `a2g.workspace.tile` (legacy positionals still work; new flags fill the §10.4
  params).
- `abus workspace restore <snapshot>` → `a2g.workspace.restore` (accepts the
  auto-`auto-<epoch>` ids too); add `abus workspace snapshots [--json]` listing
  stored ids (new, cheap, operators need it).
- Replace `render_deferred` with live renderers: human tables
  (`moved tiled restored bounds displayId snapshotId`) + `--json` passthrough.
  Keep a graceful fallback: if the broker still returns `deferred` (old daemon),
  print it instead of crashing.

### Tests (NEW)
- `window_engine.rs` (all platforms, from M5.3): snap + preset + clamp + arity —
  the OS-independent contract. Must pass on Linux CI.
- `win32_integration.rs` (`#[cfg(windows)]` only): `list_displays` sanity
  (≥1, primary, workArea⊆bounds, scale range); mock-HWND assertions for
  resolve filters (no real `SetWindowPos` in CI); non-Windows stub test lives
  here as `#[cfg(not(windows))]`: all five adapter methods + the three RPCs
  return `-32008` with the exact message.
- Ephemeral ports / temp dirs only; never hardcode 4120/4121; hotkey thread
  never started in tests (same rule as M4.5).

### Gates (run in order; all green = done)
```powershell
cargo test --workspace
cargo check --target x86_64-unknown-linux-gnu
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

### Live smoke script (Windows operator, mirrors §6 of the brief)
1. `cargo build -p abusd -p abus`; start `abusd`; launch two test windows
   (timeline-demo in a browser + Notepad/VS Code); register/focus both.
2. `abus window list-displays` → primary monitor, scale (e.g. 1.25x), resolution,
   taskbar-excluded `workArea`. Record output.
3. `abus window snap a2g://studio.j2v.editor/@focused left-half` → browser snaps left.
4. `abus workspace tile split-horizontal <editor-uri> <vscode-uri> [--gap-px 10]` →
   side-by-side; then `abus workspace restore pre-agent-session` → original
   coordinates/sizes back. Record outputs.
5. Minimize the browser; `abus call … --surface ensure-visible` (mutating tool) →
   browser unminimizes and pops to front WITHOUT stealing terminal focus.
   Repeat with `focus-and-raise` → browser gains keyboard focus.
6. Non-Windows check (CI or WSL): same RPCs → `-32008` + exact message.

### Close-out (build agent, not this plan)
- Rewrite the stale Phase 5 checklist section (current boxes name e-stop hotkey
  and Tier-2 — both shipped in Phase 4) to the six real deliverables
  (trait/stub, displays/HWND, engine, single-window+surface, tile/snapshots+MCP,
  CLI+tests) and check them — same treatment M4.5 gave Phase 4.
- Operator docs under `specs/plan/docs/`: new `15-window-management.md` (adapter
  model, `list-displays`, snap/configure reference, focus semantics, `-32008`
  stub) + `16-workspace-tiling.md` (presets, ratios/gaps, snapshots, MCP tool,
  `minimize-others` warning); extend testing-guide counts.
- Commit when green; tree clean. Suggested message:
  `Phase 5: Win32 window management, tiling engine, workspace snapshots, live CLI/MCP`.

## Acceptance checklist (whole of Phase 5)
- [ ] `window_engine.rs` green on Windows + Linux; `win32_integration.rs` green
  on Windows; stub `-32008`s green off-Windows.
- [ ] `fmt` + `clippy -D warnings` + `x86_64-unknown-linux-gnu` check clean.
- [ ] Live smoke 1–6 performed on real Windows with outputs recorded.
- [ ] Checklist Phase 5 rewritten + checked; docs + testing-guide updated.
- [ ] No hardcoded ports/HWNDs in tests; `--no-hotkey`-style headless rule
  respected (no OS window moves in CI).

## Risks
- CI has no real windows (headless) → `win32_integration` asserts shapes and
  error paths only; live moves are operator-smoke, never CI-gated.
- `bounds x,y,WxH` CLI parsing edge cases → strict `i32` parse with a clear
  `expected x,y,WxH` error; covered by a unit test on the parser.
- Old daemon + new CLI (or vice versa) → legacy param aliases (M5.4/M5.5) plus
  the deferred-fallback renderer keep upgrades non-breaking.
