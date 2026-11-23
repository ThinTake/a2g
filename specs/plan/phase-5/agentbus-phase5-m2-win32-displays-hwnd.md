# M5.2 — Win32 Display Enumeration & PID→HWND Resolution

## Goal
Live read-path on Windows: enumerate physical displays with usable `workArea`
DPI-aware rectangles, and resolve a registered app's `verified_pid` to its
primary top-level HWND. Wire `a2g.window.list_displays` and
`abus window list-displays`. No moves/writes yet (M5.4).

## Current state
- `windows 0.61` with only `Win32_Foundation/Security/System_Pipes` features —
  none of the windowing APIs are available.
- `ConnectedApp.verified_pid: u32` exists (`registry.rs:21`) but nothing reads it
  for windowing.
- No `a2g.window.list_displays` arm, no `abus window list-displays` command
  (`cli.rs` has only `Window::Snap`; `Workspace::{Tile, Restore}`).

## Design
### `Cargo.toml` (EDIT)
- Add to `[target.'cfg(windows)'.dependencies.windows] features`:
  `Win32_UI_WindowsAndMessaging`, `Win32_Graphics_Gdi`, `Win32_UI_HiDpi`.
  Brief asks version `0.58`; tree has `0.61`. Build agent checks at build time
  whether `0.61` supports all three feature sets — if yes, keep `0.61` and just
  add features (preferred, smaller diff); else downgrade to `0.58` and note it
  in the commit message. Pin whatever is chosen in `Cargo.lock`.

### `crates/abusd/src/window/win32/mod.rs` (NEW)
- `pub struct Win32Adapter; impl OsWindowAdapter for Win32Adapter` with
  `list_displays` + `resolve_window` + `get_window_state` live; `apply_geometry`
  + `raise_window` return `WindowError::PlatformError("not yet implemented (M5.4)")`
  for now (NOT `UnsupportedPlatform` — that lie would break the M5.1 stub test).

### `win32/displays.rs` (NEW)
- `EnumDisplayMonitors(None, None, cb, 0)` → per monitor `GetMonitorInfoW` →
  `MONITORINFOEXW.rcMonitor` (full bounds) + `rcWork` (taskbar-excluded work area).
- DPI: `GetDpiForMonitor(hmon, MDT_EFFECTIVE_DPI, &x, &y)` → `scale = dpi/96.0`;
  fall back to `GetDpiForWindow` when a HWND is in scope, else 96. Record which
  source was used at `tracing::debug!`.
- Physical→logical: `logical = physical / scale` (DIP). `displayId`:
  `"display-primary"` for the primary, `"display-1"…` for the rest (stable order:
  primary first, then left-to-right by `rcMonitor.left`).
- `name`: `szDevice` (`\\.\DISPLAY1`) trimmed of trailing NULs.

### `win32/hwnd.rs` (NEW)
- `EnumWindows(cb, pid)` → per HWND: `GetWindowThreadProcessId == target pid`
  AND `IsWindowVisible` AND `GetWindow(hwnd, GW_OWNER).is_null()` (primary
  top-level only) AND `GetWindowRect` non-zero width/height (kills tooltips,
  helpers, off-screen shells).
- Multiple candidates → first in Z-order (EnumWindows order) wins; document it.
  None → `WindowError::NotFound(pid)`.
- `get_window_state`: `GetWindowRect` + DPI (via `GetDpiForWindow`) → DIP bounds;
  `IsZoomed`/`IsIconic` → maximized/minimized else normal; `GetForegroundWindow
  == hwnd` → focused; owning display = containing monitor by center point;
  `alwaysOnTop` via `GetWindowLongPtr(GWL_EXSTYLE) & WS_EX_TOPMOST`.

### Router + CLI (EDIT)
- `router.rs`: add `a2g.window.list_displays` arm → `adapter.list_displays()`
  → `Ok({displays})`; on non-Windows the stub error maps to `-32008` via M5.1.
- `cli.rs`: `WindowCommand::ListDisplays`; `commands/workspace.rs`:
  `window_list_displays()` printing a table (displayId, name, primary, scale
  e.g. `1.25x`, workArea `x,y WxH`) — same `comfy-table` style as `apps ls`.

## Tests
- `win32_integration.rs` (new, `#[cfg(windows)]`): `list_displays` returns ≥1
  display, primary present, `workArea ⊆ bounds`, `scaleFactor` in `[1.0, 4.0]`;
  `resolve_window(GetCurrentProcessId())` finds the test harness window OR
  returns `NotFound` (both acceptable — assert no panic, correct error shape).
- Non-Windows CI: `list_displays` RPC → `-32008` (add to M5.6 stub test).
- Existing suites green.

## Acceptance checklist
- [ ] Windows dev machine: `abus window list-displays` prints the primary monitor,
  real scale factor, and a workArea smaller than bounds when the taskbar is visible.
- [ ] Unknown display id downstream (M5.4) will yield `DisplayNotFound → -32008`.
- [ ] `cargo check --target x86_64-unknown-linux-gnu` still clean (no Win32 leakage).

## Risks
- `EnumDisplayMonitors` callback ABI (`unsafe extern "system"`) → keep the
  callback minimal (push rects into a `Vec` via `LPARAM` pointer); no allocation
  or logging inside the callback.
- DPI virtualization (process manifest unaware) → document that per-monitor V2
  awareness comes from the daemon manifest (out of scope to change here); the
  triple-fallback (window → monitor → 96) keeps values sane regardless.

## Dependencies
- Needs M5.1 (trait + factory + error mapping).
- Unblocks M5.4 (every write starts with `resolve_window` + `list_displays`).
