# M6.6 — Emergency Stop Bar & Workspace Controller

## Goal
A persistent global panic header (freeze + resume) and a visual workspace
palette (monitor picker, snap grid, tile presets, snapshot restore) that
reuses the exact live Phase 5 RPC shapes — no new protocol.

## Current state
- M6.4 proves the invoke path; Phase 5 RPCs are live in the broker/CLI but
  Studio doesn't call them.

## Design
- **Panic header** (`views/workspace.rs`, always mounted above content):
  red Emergency Stop button → freeze control (exact method/payload verified
  at build time against `security/emergency_stop.rs` + `abus stop` — the
  `-32007` path), aborts in-flight calls, pauses event routing (broker-side
  semantics; Studio mirrors the state); frozen banner + one-click Resume.
  While frozen, invoke/tile/snap controls disable with the `-32007`
  explanation (fail closed in UI, not just in RPC errors). Confirm-guard
  against accidental clicks, but one click to actually stop once confirmed.
- **Workspace palette**:
  - Monitor picker: `a2g.window.list_displays` rows (id, resolution, scale,
    primary) → `displayId` for all calls below.
  - Snap grid: visual buttons for `left-half/right-half/top-left/…/
    center-80` → `a2g.window.snap { targetInstance (focused app),
    zone, displayId, gapPx, focus, animate }` on the focused instance.
  - Tile presets: `split-horizontal / main-and-stack / grid-2x2` (+ ratios
    + gap + `minimizeOthers` with the "may hide your terminal" warning
    carried over from the CLI) → `a2g.workspace.tile { layout, slots[],
    ratios, gapPx, minimizeOthers, saveSnapshotAs }`.
  - Snapshot restore: snapshot id list (`a2g.workspace.list_snapshots`) +
    Restore → `a2g.workspace.restore { snapshotId }`; partial `failed[]`
    entries render per-window, never as a blanket error.
- Audit: every freeze/resume/snap/tile/restore emits the same broker audit
  records the CLI path produces; Studio shows the resulting status inline.

## Target tree
`src/views/workspace.rs` (banner + palette), payload builders reusing
`a2g-protocol` structs (zero local wire types).

## Tests
- Unit: payload assembly (legacy alias shapes NOT needed — Studio always
  sends the new `targetInstance/layout/snapshotId` names), `minimizeOthers`
  default-off, frozen-disables-controls logic.
- Headless scenes: `estop-frozen` (banner + disabled controls in `--tree`),
  `workspace-palette` (picker + grid + presets render at 1280×800),
  `tile-partial` (mixed `failed[]` renders per-row honestly).

## Acceptance
- [ ] E-stop freezes the broker (verified via `abus`/`audit`), banner
      appears, Resume restores; in-flight Studio call reports `-32007`
      cleanly.
- [ ] One click snaps the focused app; one click tiles two apps and lists
      the snapshot id; restore puts windows back (same numbers the CLI
      smoke proved in Phase 5).
- [ ] Frozen Studio cannot issue a move (controls disabled AND broker
      rejects — defense in depth).

## Risks
- `SetForegroundWindow` denial → same honest-failure contract as Phase 5;
  surface errors name the window, never pretend success.
- Panic-button discoverability vs accidents → persistent but guarded
  (confirm inline, keyboard shortcut documented, matching the OS hotkey
  convention where feasible).
