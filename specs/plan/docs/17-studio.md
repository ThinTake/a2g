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
