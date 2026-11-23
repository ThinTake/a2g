# M5.5 — Multi-App Workspace Tiling, Snapshots & MCP Un-stubbing

## Goal
Live multi-window orchestration: `a2g.workspace.tile` (snapshot-then-arrange),
`a2g.workspace.restore`, and a real `agentbus_arrange_workspace` MCP tool —
all computed by the M5.3 engine and applied through the M5.4 write path.

## Current state
- `router.rs ~451`: `a2g.workspace.tile|restore` return `DeferredResult::phase5`.
- `mcp/tools.rs ~201`: `agentbus_arrange_workspace` returns the same deferred shape.
- Protocol: `WorkspaceTileParams {preset, instances}` / `WorkspaceRestoreParams
  {snapshot}` are stubs; spec §10.4 uses
  `{layout, displayId, ratios, gapPx, minimizeOthers, saveSnapshotAs, slots[]}`
  and restore uses `{snapshotId}`.
- No snapshot store exists (`undo_stacks` in `broker/mod.rs` is the pattern to copy).

## Design
### Protocol (EDIT `methods.rs` + regenerate, builds on M5.4)
- `WorkspaceTileParams`: `{ layout (alias "preset"), display_id?, ratios?,
  gap_px = 8.0, minimize_others = false, save_snapshot_as?,
  slots: Vec<{ role?, target_instance, focus? }> }`; legacy `{preset, instances[]}`
  still parses (map `instances[i]` → slot with role `slot-i`).
- `WorkspaceRestoreParams`: `{ snapshot_id (alias "snapshot") }`.
- Compat tests for both legacy shapes.

### `window/snapshots.rs` (NEW)
- `pub struct SnapshotStore { inner: DashMap<String, Vec<WindowGeometryState>> }`
  with `save(id, states)`, `get(id) -> Option<Vec<...>>`, `list() -> Vec<String>`.
- Broker field `pub snapshots: SnapshotStore` (or `Arc<...>`; construction in
  `with_options` + `Default`, mirroring `undo_stacks`).
- Snapshot capture uses `adapter.get_window_state(handle, uri)` per slot BEFORE
  any move (save-then-arrange is atomic from the operator's view; a mid-tile
  failure leaves earlier windows moved — return partial `{moved[], failed{}}`
  rather than rolling back, and document it).

### Router (EDIT)
- `a2g.workspace.tile`: frozen check → resolve display → resolve every slot
  (`@focused` supported) → capture snapshot (when `saveSnapshotAs` present, or
  auto-save as `auto-<epoch>` — always save; restores depend on it) →
  `engine::calculate_tiling_layout` → per-slot `resolve_window` +
  `apply_geometry` + optional `raise_window(focus)` → reply
  `{tiled: n, snapshotId, slots: [{targetInstance, bounds}]}` + `workspace.tile`
  audit record. `minimizeOthers` → minimize all registry windows not in the slot
  set (best-effort, failures collected not fatal).
- `a2g.workspace.restore`: frozen check → `snapshots.get(id)` (missing →
  `-32001` "unknown snapshot") → per entry `resolve_window` + `apply_geometry`
  (bounds+state) → reply `{restored: n}` + `workspace.restore` audit record.
- Same controller/app guard as M5.4 (spec §11: policies MAY restrict
  `unattested_ws` from `a2g.workspace.*` — enforce at least the app-side `-32006`).

### MCP (EDIT `mcp/tools.rs`)
- `agentbus_arrange_workspace` stops returning deferred: it calls the same
  internal tile/restore helpers as the router (shared `window::tile(...)` function,
  not duplicated logic), with `inputSchema` extended to the new params.
  Errors surface as MCP `-32008`/`-32602` identically to RPC.

## Tests
- Snapshot store unit: save/get/list/overwrite/missing (all platforms).
- Tile routing with a RECORDING mock adapter (all platforms): legacy
  `{preset, instances}` maps to slots; new `{layout, slots, ratios}` passes
  through; snapshot captured before any apply; arity error → `-32602`;
  missing snapshot restore → `-32001`.
- `agentbus_arrange_workspace` dispatches to the live path (mock adapter) and no
  longer contains the string `"Phase 5"`.
- Non-Windows: tile/restore → `-32008` stub message.

## Acceptance checklist
- [ ] Two real windows tile side-by-side with the requested gap; restore returns
  both to prior bounds+state.
- [ ] `saveSnapshotAs` round-trips: tile with a name → restore with that name.
- [ ] Mid-tile failure returns partial results, never a half-written snapshot.
- [ ] MCP `tools/call agentbus_arrange_workspace` performs the same layout as RPC.

## Risks
- Snapshot HWND staleness (window closed between tile and restore) → per-window
  `NotFound` collected into `failed[]`, other windows still restore.
- `minimizeOthers` minimizing the operator's own terminal → document the flag
  loudly; default `false`; CLI asks for explicit opt-in (`--[no-]minimize-others`).

## Dependencies
- Needs M5.3 (tiling math), M5.4 (apply/resolve/audit pattern, protocol regen flow).
- Unblocks M5.6 (CLI tile/restore flags map 1:1 to these params).
