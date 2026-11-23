# M6.7 — Headless Verification & Snapshot Harness

## Goal
Studio proves itself without a display server: `--snap` PNG goldens,
`--tree`/layout assertions, and a schema→form expansion matrix — wired so
CI fails on visual, structural, or mapping regressions.

## Current state
- M6.1–M6.6 leave scenes as ad-hoc fixtures; no golden policy, no CI job.

## Design
- `src/scenes.rs`: named scene registry (every M6.2–M6.6 headless scene:
  `offline`, `hydrated-fixture`, `explorer-populated/empty`,
  `inspector-tool`, `runner-complex/result/error`, `telemetry-stream`,
  `state-delta`, `audit-filter`, `estop-frozen`, `workspace-palette`,
  `tile-partial`). Scenes = fixture `StudioState` + selected view, zero
  sockets, zero daemon. `studio --list-scenes` enumerates them.
- Golden policy: `studio --snap <scene>.png --size 1280x800 --scale 2
  --theme dark|light` + `--tree <scene>.json [--at T]`; check in
  `apps/studio/tests/goldens/{dark,light}/` PNG + redacted tree JSON.
  Deterministic: fixture data only, fixed virtual clock, seeded RNG, pinned
  fonts; per-platform tolerance bands (not bit-exact cross-OS).
- Assertions (not just pixels): `--tree` key/path/role/text/rect checks
  (e.g. focused row selected, Undo enabled, frozen controls disabled),
  layout-lint rules (no overlap/overflow/hard-clip at 1280×800 AND 900×600,
  tap targets ≥44pt), `accessibility` subtree roles/names.
- `tests/headless_scenes.rs`: snapshot runner (renders each scene, diffs
  PNG + asserts tree predicates); `tests/form_matrix.rs`: every schema
  class → expected control kinds (the M6.4 contract, no window at all).
- CI: Studio job runs `cargo test -p studio`, `--snap`/`--tree` goldens,
  `fmt`, `clippy -D warnings` — no GPU window, no daemon, no display
  server. Failures save expected/actual/diff + tree (Rune convention).
- Rune-loyalty checks: `poll`-at-rest asserts (idle scene schedules zero
  frames), file-size/folder-shape scripts respected.

## Target tree
`src/scenes.rs` (registry), `tests/headless_scenes.rs`,
`tests/form_matrix.rs`, `tests/goldens/**` (generated, reviewed like code).

## Tests
- The harness IS the test: scene count == registry count (no orphan scenes),
  golden refresh is explicit (`STUDIO_BLESS=1`), diffs explain themselves
  (pixel diff + tree diff, node → source line where Rune provides it).

## Acceptance
- [ ] Full suite green on a headless CI box (Windows + Linux): unit +
      goldens + form matrix + fmt + clippy.
- [ ] A deliberate UI regression (moved button, dropped validation, renamed
      role) fails with the exact scene + node named.
- [ ] Form-matrix covers every M6.4 schema class; adding a schema class
      without a matrix row fails (registry-count check).
- [ ] Phase 6 done-definition met: checklist checked, Studio operator docs
      under `specs/plan/docs/` + testing-guide section written, tree clean.

## Risks
- Golden flakiness (font raster/AA across machines) → tolerance bands +
  tree-assertions as the primary gate, PNGs as the secondary.
- Scene rot (fixtures drift from live broker shapes) → fixtures built from
  real `a2g-protocol` types + a scheduled live-hydration smoke (manual, on
  Windows) separate from deterministic CI.
