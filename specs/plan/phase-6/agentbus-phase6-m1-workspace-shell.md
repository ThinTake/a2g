# M6.1 — Isolated Workspace + Base Shell

## Goal
`apps/studio` builds standalone against a pinned Rune `dev` rev without
touching the root workspace/lockfile/CI, and opens the base shell: custom
title bar (min/max/close), collapsible sidebar, resizable multi-pane
workspace, persistent status bar (connection health, socket address, broker
version).

## Current state
- No `apps/` dir exists; root `Cargo.toml` has `members = ["crates/*"]`.
- No Rune dependency anywhere; no Studio code, scenes, or tests.

## Design
### Workspace isolation
- `apps/studio/Cargo.toml` starts with its own `[workspace]` (empty
  `members` or `exclude` as needed) so cargo never walks up to the root
  workspace. Package `studio`, `edition = "2021"` (match root), `version =
  "0.1.0"`.
- Deps: `rune` + `rune-kit` (git, **same pinned rev** — record rev + date in
  this file and in `apps/studio/README.md`), `a2g-protocol = { path =
  "../../crates/a2g-protocol" }`, `tokio`, `serde/serde_json`, `directories`,
  `futures`. No `windows` direct dep unless the IPC worker needs it
  (prefer `tokio`'s named-pipe client).
- Copy Rune's `[patch.crates-io]` vendor entries verbatim at pin time
  (`wgpu-hal`, `winit`, `sctk-adwaita`, `parley_engine`,
  `accesskit_windows`, `accesskit_macos` + revs). Verify with
  `cargo tree -p winit` showing a `path+` source.
- `apps/studio/.cargo/config.toml`: `rust-lld` linker for both MSVC targets
  (mirror Rune). Native toolchain: Windows MSVC + VS C++ build tools; do
  NOT use GNU/`dlltool` path.
- MSVC/DX12 is the Windows target (default wgpu backend picks it up); no
  Studio-side GPU code — Rune owns adapter selection.

### Base shell (rune-kit only, no custom chrome yet)
- `main.rs`: `rune::run(spec)` with `AppSpec { fonts, families }`
  (use `rune_kit` neutral typography; do NOT pull `rune-theme-opencode`).
  `extra_args()` for `--socket <endpoint>` (override) and anything headless
  needs (`--scene/--size/--scale/--theme` pass through to Rune tooling).
- `views/shell.rs`: `SplitView::new(main)` + `.sidebar(&s.sidebar, …)` with
  `PaneState::new(276.0).range(136.0, 640.0)`, `Toolbar` (title + trailing
  connection dot), `titlebar_inset(cx.titlebar_inset())`, custom title-bar
  row with min/max/close wired to window controls, status bar showing
  `connection: offline • socket: <endpoint> • broker: —` (live values land
  in M6.2; M6.1 shows the offline state honestly).
- `state.rs`: minimal `StudioState` (`connection: Offline`, `sidebar:
  PaneState`, `inspector: PaneState`, `selected_view`) + `poll` returning
  false at rest (prove zero-cost idle from day one).
- Kit: `Kit::neutral(dark)` or `Kit::from_palette(PaletteSeed { bg, fg,
  accent })`; follow `rune-kit` README token rules (no raw style literals).

## Target tree (new)
```
apps/studio/{Cargo.toml,Cargo.lock,.cargo/config.toml,README.md,src/main.rs,
  src/state.rs,src/views/shell.rs,src/messages.rs,src/ipc.rs (stub)}
```

## Tests
- `cargo check && cargo build` in `apps/studio/` (Windows MSVC).
- `cargo tree -p winit | findstr path` (patched source in use).
- Root untouched: `git status --porcelain Cargo.lock` empty;
  root `cargo test --workspace` still green.
- Headless smoke: `studio --list-scenes` runs (empty registry ok),
  `studio --snap shell.png --size 1280x800` produces a PNG of the offline shell.

## Acceptance
- [ ] Studio workspace builds without modifying root `Cargo.lock`/CI.
- [ ] Window opens: title bar controls, collapsible sidebar, resizable panes,
      status bar with socket address + offline state.
- [ ] `--snap` renders the shell with no window; `--tree` dumps element tree.
- [ ] No `a2g-protocol` type redefined (grep `struct.*Params` in studio → only
      local form models, zero wire structs).

## Risks
- Pinned rev goes stale → acceptable; bumps are explicit, recorded, re-tested.
- Missing vendor patch → build still succeeds but subtly wrong (taskbar/COM,
  present rects) → the `cargo tree` check is mandatory, not advisory.
