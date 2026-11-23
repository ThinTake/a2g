# 17 — AgentBus Studio (`apps/studio`)

Code: `apps/studio/{studio-core,studio}`. Spec: whole v0.2.0 contract as a
controller (no new protocol). Rune `dev` rev `c4b009a3` (2026-11-23).

## What it is

A standalone native desktop controller for `abusd`: sidebar of connected
apps, capability inspector, schema-generated tool runner with undo, live
event/state telemetry, audit viewer, e-stop banner, and workspace palette —
without hand-written JSON. Headless-first: every pane renders from named
fixture scenes (`studio --list-scenes`), so CI verifies Studio with no
display server and no daemon.

## Architecture (thread boundary is the feature)

```
UI thread (Rune)                Background IPC thread (own tokio runtime)
  view(state) ──read──▶ StudioState ◀──apply── worker Loop
     ▲ poll drains mpsc                  │ NDJSON over named pipe / UDS
     └── Waker ◀── wake per message ──────┘ connect → list → inspect each →
                                              subscribe(*) → displays →
                                              snapshots + audit tail seed
```

- Zero cost at rest: no messages → no wakes → `poll` returns false → Rune
  draws nothing. File/socket I/O never happens on the UI thread (Windows AV
  + sharing-violation rule).
- Bounded queues (1024, same policy as the broker audit channel):
  overflow drops and counts (`events_dropped`), never blocks.
- Studio is a **controller**: it never sends `a2g.session.register`. It sends
  `apps.list/inspect`, `tool.invoke/undo`, `events.subscribe`, `state.read/
  snapshot`, `window.*`, `workspace.*`, `broker.emergency_stop/resume`, and
  the internal `studio.audit.refresh` (intercepted by the worker; never hits
  the socket).
- Freeze (`-32007`) latches the banner; destructive tools escalate to
  `confirm` + `focus_and_raise` exactly like the broker path (§11.2).

## Panes

| View | What it does | Live RPCs |
|---|---|---|
| Explorer | App rows (appId, PID, title, `@focused`, tool/state/event badges); inspector by tier with visual-mode + undo dot; Read buttons jump to Telemetry | `apps.list`, `apps.inspect`, `state.read` |
| Runner | Recursive Draft 2020-12 form (text/number+stepper/integer/switch/enum/object section/list/raw-JSON fallback); reason + visualMode + surfacePolicy bar; Execute (disabled until valid); result drawer (latency, payload, `Δ` paths) + one-click Undo | `tool.invoke`, `tool.undo` |
| Telemetry | Event tail (glob filter, pause/resume/clear, 2000-ring), state tree with flashed delta paths + Read/Snapshot, resync note on unknown slices | `events.subscribe`, `state.read/snapshot` |
| Audit | Local `audit.jsonl` tail (rotation-aware: reads `.jsonl.1` first), agent filter, newest-first toggle, Refresh | file tail only |
| Workspace | Display list, snap grid (10 zones → focused app), tile presets (2–4 slots from first apps), snapshot name + minimize-others, per-snapshot Restore; partial `failed[]` renders per row | `window.list_displays/snap`, `workspace.tile/restore/list_snapshots` |

Form validation is local (type/required/min/max/enum/JSON); Execute stays
disabled until the form is valid. Exotic schemas (`$ref`, `allOf/oneOf`)
degrade to an explicitly-labelled raw-JSON field — the only place raw JSON
is acceptable. Errors show the code plus a plain-language line
(`-32006` denied, `-32007` frozen, `-32009` resync-and-retry, `-32010`
human preemption).

## How to test

Headless (no daemon, no display — the CI path):

```powershell
cd apps/studio
cargo test                       # core 24 + shell Runtime 8 + matrix 4
.\target\debug\studio.exe --list-scenes
.\target\debug\studio.exe --snap out.png --scene offline   # deterministic PNG
.\target\debug\studio.exe --tree --scene runner-result     # element tree JSON
```

`--snap` is byte-deterministic (same tree → same PNG); `--tree` asserts
key/role/text/selection sanity (`assert_tree_sane`). The shell tests drive
the real Rune `Runtime` headlessly (frame + `find(key)`), mirroring
`examples/hello`'s own test style.

Live (Windows, needs a display for the GUI; `--once` needs none):

```powershell
.\target\debug\abusd.exe --no-hotkey          # from repo root
.\target\debug\studio.exe --once              # {"apps": [...]} — M6.2 path
.\target\debug\studio.exe --socket <endpoint> # full GUI
```

Verified 2026-11-23: `--once` against a live broker returned the registered
probe app byte-identical to `abus apps ls` (instanceUri, PID 4242, focused,
tool/state/event counts); offline broker yields the offline card, never a
hang. E-stop: press the banner button (or `abus stop`), banner latches,
controls disable; Resume restores.

## Freshness model (no manual refresh needed)

- **Event-driven**: the worker subscribes `a2g://*/*/*/*` on connect (note:
  bare `"*"` never parses as an `A2gPattern` and would match nothing).
  `session.disconnected` removes the app instantly; `window.focus_changed`
  moves `@focused`; deltas/state notifications stream in.
- **Polling**: every 5 s the worker silently re-runs `apps.list` (idempotent
  read). This picks up new registrations — the broker emits no register
  event — and heals rows missed by a dropped broadcast.
- **Auto re-inspect**: when the selected app's counts change (or it was never
  inspected), the shell re-issues `apps.inspect`, throttled to 10 s per
  instance. Manual **Refresh apps** forces an immediate list.
- **Pending hygiene**: every success reply clears its request id, so the
  status-bar `pending` count always returns to zero. Fire-and-forget
  internals (audit refresh) are never tracked; queued commands dropped
  while offline fail fast instead of leaking; a disconnect fails orphaned
  in-flights; a 30 s UI safety sweep catches anything else. A `pending`
  that never clears plus `E-32000 Request timed out` means the broker never
  answered — check the daemon is alive (offline banner shows the socket +
  Retry).

## Icons

Lucide glyphs ([lucide-static](https://github.com/lucide-icons/lucide), ISC,
© Lucide contributors), vendored as Rune `Icon` statics in
`studio/src/icons.rs` with per-element stroke attributes (Rune renders `body`
fragments without the svg root's inherited attributes).

## Windows console

`studio.exe` is a GUI-subsystem binary
(`#![windows_subsystem = "windows")]`): double-clicking opens no terminal.
All CLI flags (`--once`, `--tree`, `--list-scenes`, `--snap`) still print
when launched from a terminal (inherited console).

## Scrolling & wrapping

Yes — Rune is Taffy flexbox, including `flex_wrap`. Panes use wrap-first
layout: the outer pane is a vertical viewport (bounded height, vertical
overlay bar) whose content lays out at the viewport width, so control rows
(snap grid, tile presets, visual/surface pickers, enum options, action bars)
wrap onto the next line with `.flex_wrap()` instead of clipping off-screen.
Long button labels are humanized (`left-half` → **Left Half**,
`center-80` → **Center 80%**, `split-horizontal` → **Split Horizontal**).
Wide preformatted blocks (tool payloads, state snapshots) opt into their
own horizontal viewport + overlay bar via `shell::xscroll`, shown only while
the pointer is over the block or it scrolls. On Windows, Shift + mouse wheel
pans horizontally.

## Known v0.1 limits (follow-ups, not bugs)

- Vendor patches: `vendor-rune/` carries Rune's `vendor/*` verbatim
  (required for resolution), but Studio builds the published feature set —
  no extra patch-specific tuning.
- Poll-while-live cadence: per-message `Waker` wakes (no polling loop);
  while connected with zero traffic the UI is fully idle.
- Array items edit as JSON values (Add appends `""`, Remove pops); rich
  per-item forms come later.
- `main-and-stack` ratios and tile `displayId` are defaults (primary);
  the CLI covers the exotic combinations.
- No `--video`/frame-strip goldens yet — PNG + tree + matrix carry M6.7.
