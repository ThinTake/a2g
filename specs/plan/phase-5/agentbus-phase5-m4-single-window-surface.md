# M5.4 — Single-Window Control & Surface-Policy Hook

## Goal
Live single-window moves on Windows: `a2g.window.snap`, `a2g.window.configure`,
and the missing `surfacePolicy` hook in the `a2g.tool.invoke` loop
(`ensure_visible` raises without stealing focus, `focus_and_raise` activates,
`background` does nothing). Frozen broker (`-32007`) fails closed first.

## Current state
- Router stubs return `DeferredResult::phase5` for `a2g.window.snap`;
  `a2g.window.configure` and `a2g.window.list_displays` (M5.2 adds the latter)
  have no arms at all.
- Protocol params are minimal: `WindowSnapParams {instance, zone}` — the spec
  examples (§10.3) use `targetInstance/displayId/gapPx/focus/animate` and
  configure uses `targetInstance/state/focused/alwaysOnTop/bounds/animate`.
  Extension with `#[serde(default)]` keeps old controllers working.
- `invoke()` has NO surface-policy code today — windows never move on tool calls.

## Design
### Protocol (EDIT `crates/a2g-protocol/src/methods.rs` + regenerate)
- Extend (all new fields `#[serde(default)]`, `ts-rs` + `schemars` derive kept):
  `WindowSnapParams { target_instance|instance (accept both, prefer target), zone,
  display_id: Option<String>, gap_px: f64 = 8.0, focus: bool = true, animate: bool = true }`,
  new `WindowConfigureParams { target_instance, bounds?, state?, focused?,
  always_on_top?, display_id?, animate = true }`.
- Keep `instance` as a deprecated alias (deserialize `targetInstance` with
  `alias = "instance"`) + compat test: old `{instance, zone}` payload still parses.
- Regenerate `schemas/` + `packages/core/src/generated/` in the same change.

### `win32/transform.rs` (NEW)
- `apply_geometry(handle, bounds, state, always_on_top, animate)`:
  DIP→physical `round(dip × scale)`; `SetWindowPos(hwnd, pos, x, y, w, h,
  SWP_NOACTIVATE | SWP_FRAMECHANGED)` for moves; `ShowWindow` for
  minimized/maximized/normal (`SW_MINIMIZE/SW_MAXIMIZE/SW_RESTORE`); `always_on_top`
  via `HWND_TOPMOST`/`HWND_NOTOPMOST`; `animate` is best-effort (no OS animation
  API — document that the flag is accepted and ignored on Win32).
- `raise_window(handle, focus)`:
  - `focus=false` (`ensure_visible`): `ShowWindow(SW_SHOWNOACTIVATE)` if minimized,
    then `SetWindowPos(HWND_TOP, SWP_NOACTIVATE|SWP_NOMOVE|SWP_NOSIZE)` — never
    steals typing focus.
  - `focus=true` (`focus_and_raise`): unminimize, then thread-attach workaround:
    `AttachThreadInput(GetWindowThreadProcessId(GetForegroundWindow()), current,
    TRUE)` → `SetForegroundWindow(hwnd)` → detach. Failure → `PlatformError`
    (caller sees `-32008`, window is at least unminimized and on top).
- Every failure → `WindowError::PlatformError(GetLastError context)` → `-32008`.

### Router (EDIT `router.rs`)
- Replace `a2g.window.snap` stub: resolve target (supports `@focused` via
  existing `resolve_target`), resolve display (named or the window's current),
  `engine::calculate_snap_rect`, `resolve_window(verified_pid)`,
  `apply_geometry`, optional `raise_window(focus)`, reply `{moved: true, bounds,
  displayId}` + audit record.
- New `a2g.window.configure` arm: same resolution, direct `apply_geometry` +
  optional raise, same reply shape.
- Order of checks per arm: frozen (`-32007`) → resolve → display → engine →
  adapter → audit. Controller/app split: apps may NOT move other instances
  (reuse the `conn_to_instance` guard pattern from `a2g.broker.*`); exact
  self-only vs controller-only rule documented in code.
- `invoke()` hook (after escalation, before app forward):
  `ensure_visible` → `raise_window(handle, false)`;
  `focus_and_raise` → `raise_window(handle, true)`;
  `background`/None → skip. Best-effort: hook failure logs a warning and the
  invoke proceeds (a stuck window must never fail a tool call); `NotFound`
  (app is a headless/WS mock with no HWND) is silently skipped at debug level.

### Audit
- New `eventType`s (frozen here, used by M5.5 too): `window.snap`,
  `window.configure` with `status: completed|error`, `targetUri`, `detail`
  (`{zone|state, displayId, bounds}`).

## Tests
- Unit (`engine` adjacency): snap rect → `apply_geometry` called with DIP→physical
  conversion (mock adapter recording calls; runs on all platforms).
- Router-level (in-process `handle_line`, Windows + stub): unknown instance →
  `-32005`; unknown display → `-32008`; unknown zone string → `-32602`;
  non-Windows → `-32008` with the exact stub message.
- No real `SetWindowPos` in tests (M5.6 `win32_integration` covers the live path
  manually + mock-HWND assertions only).

## Acceptance checklist
- [ ] `abus window snap <uri> left-half` moves a real window; bad zone/display
  produce `-32602`/`-32008`, never a panic.
- [ ] `a2g.tool.invoke` with `ensure_visible` on a minimized app unminimizes it
  WITHOUT moving keyboard focus; `focus_and_raise` activates it.
- [ ] Old `{instance, zone}` payloads still parse (compat test green).
- [ ] Schemas + TS generated files committed in the same change; drift check green.

## Risks
- HWND belongs to a dead process (`resolve_window` raced exit) → `apply_geometry`
  re-resolves once, then returns `NotFound → -32008`.
- `AttachThreadInput` abuse flags security software → scope it to the
  `focus=true` path only; `ensure_visible` never attaches.

## Dependencies
- Needs M5.1 (trait/errors), M5.2 (displays/HWND), M5.3 (snap math).
- Unblocks M5.5 (tile calls `apply_geometry` per slot; snapshots call
  `get_window_state`).
