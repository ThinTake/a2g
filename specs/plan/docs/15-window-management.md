# 15 — Window Management & Single-Window Control (§10.3)

Code: `crates/abusd/src/window/{mod,adapter,engine,snapshots,stub,win32/*}.rs`.
Spec §10. Wire types live in `a2g-protocol` (`window.rs`, `methods.rs`).

## Architecture: one trait, two backends

`OsWindowAdapter` (`window/adapter.rs`) is the only platform seam:

| Method | Purpose |
|---|---|
| `list_displays` | monitors + DIP `workArea` (taskbar-excluded) + `scaleFactor` |
| `resolve_window(pid)` | PID → top-level HWND (`usize`) |
| `get_window_state(handle, uri)` | DIP bounds, state, focus, display, always-on-top |
| `apply_geometry(handle, bounds, state, always_on_top, animate)` | move/resize/restore/minimize/topmost |
| `raise_window(handle, focus)` | `false` = raise without stealing focus, `true` = activate |

- **Windows** (`window/win32/`): `EnumDisplayMonitors` + `GetMonitorInfoW` +
  `GetDpiForMonitor` (DIP = physical ÷ dpi/96); PID→HWND via `EnumWindows`
  (visible + `GW_OWNER`-null + non-zero area; first in Z-order wins);
  writes via `SetWindowPos`/`ShowWindow`; `focus_and_raise` uses the
  `AttachThreadInput` workaround, `ensure_visible` uses `SW_SHOWNOACTIVATE` +
  `SWP_NOACTIVATE` only.
- **Linux/macOS** (`window/stub.rs`): every method returns
  `WindowError::UnsupportedPlatform` → JSON-RPC `-32008 WindowOperationFailed`
  with `data.detail = "OS window management is not yet supported on this platform"`.
  Never a panic, never fake success.

`WindowError → -32008` mapping: `NotFound(pid)` → detail
`"Target window HWND/handle not found for pid {pid}"`; `DisplayNotFound` /
`PlatformError` → their message. Arity/name bugs are `-32602`, NOT `-32008`
(see `engine::EngineError`).

## RPCs (`a2g.window.*`)

All arms check **freeze first** (`-32007` while frozen). Apps may move only
their **own** window (`-32006` otherwise); `workspace.*` is controller-only.

### `a2g.window.list_displays` → `{"displays": DisplayInfo[]}`

No params. `displayId` is `"display-primary"` for the primary monitor,
`"display-1"…` for the rest (stable: primary first, then left-to-right).

### `a2g.window.snap`

```json
{"targetInstance": "a2g://studio.j2v.editor/win-1", "zone": "left-half",
 "displayId": "display-primary", "gapPx": 8, "focus": true, "animate": true}
```

- Legacy `{instance, zone}` still parses (`instance` is a serde alias).
- Unknown zone → `-32602`; unknown instance → `-32005`;
  unknown display / OS failure / stub → `-32008`.
- Snap always unminimizes; `focus` decides activation vs no-focus raise.
- Reply: `{"moved": true, "targetInstance", "displayId", "bounds"}`.

### `a2g.window.configure`

```json
{"targetInstance": "…", "bounds": {"x":12,"y":36,"width":1260,"height":1368},
 "state": "normal", "focused": true, "alwaysOnTop": false, "animate": true}
```

All of `bounds/state/focused/alwaysOnTop` optional, at least one required
(empty → `-32602`). `state` is `normal|minimized|maximized` (`fullscreen`
maps to maximize, `hidden` to minimize). Reply echoes `bounds`/`state` when set.

## Surface policy hook (in the `a2g.tool.invoke` path)

After tier escalation and before app forwarding, the broker raises the
target window best-effort (a stuck window never fails the call; headless/WS
apps with no HWND are skipped at debug level):

| `surfacePolicy` | Action |
|---|---|
| `ensure_visible` | unminimize + raise, never steals typing focus |
| `focus_and_raise` | unminimize + thread-attach + `SetForegroundWindow` |
| `background` / absent | nothing |

## CLI (`abus window`)

```powershell
abus window list-displays [--json]
abus window snap a2g://app/@focused left-half [--display ID] [--gap-px 8] [--focus true|false] [--animate true|false]
abus window configure a2g://app/@focused --bounds x,y,WxH [--state normal|minimized|maximized] [--focused|--focused=false] [--always-on-top|--always-on-top=false] [--display ID]
```

`--focus`/`--animate` take an explicit bool (`--focus false`); configure's
`--focused`/`--always-on-top` are optional tri-states (absent = don't touch).

## Audit

`window.snap` / `window.configure` emit `completed|error|frozen` records with
`targetUri` and `detail` (`{"zone":…}` / `{"code":…}`).

## How to test

```powershell
# 1. Real displays (scale, taskbar-excluded workArea):
abus window list-displays
# DISPLAY=display-primary PRIMARY=yes SCALE=1.00x WORKAREA=0,0,1600x952

# 2. Snap a registered window (needs a real HWND; fake pids fail honestly):
abus --json window snap a2g://smoke.notepad/win-2 left-half
# {"bounds":{"height":936.0,"width":788.0,"x":8.0,"y":8.0},"displayId":"display-primary","moved":true,…}
abus window snap a2g://no/such left-half   # → E-32005
abus window snap a2g://app/win-1 diagonal  # → E-32602 (bad zone)

# 3. Minimize then re-surface without stealing focus:
abus window configure a2g://smoke.notepad/win-2 --state minimized
abus --json window snap a2g://smoke.notepad/win-2 center-60 --focus false
# → moved:true, window visible again, terminal keeps focus

# 4. Non-Windows (or CI): same calls → E-32008 + the exact stub message.
```

Unit/integration: `cargo test -p abusd --test window_engine` (13 tests, all
platforms), `--test win32_integration` (live shapes on Windows, `-32008`
pins off Windows).
