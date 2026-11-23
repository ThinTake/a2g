# 16 — Workspace Tiling, Snapshots & `agentbus_arrange_workspace` (§10.4)

Code: `crates/abusd/src/window/{engine,snapshots}.rs`, router
`a2g.workspace.*` arms, `mcp/tools.rs::arrange_workspace`. Spec §10.4.

## Tiling math (`window/engine.rs`, pure std, OS-agnostic)

All rects in DIPs, rounded to whole pixels. Given work area
$(W_x, W_y, W_w, W_h)$ and gap $G$:

- **`split-horizontal`** (2–3 windows): $A_w = W_w-(n+1)G$, $A_h = W_h-2G$;
  widths `round(Aw·ri)` (default even; ratios normalized when $\sum r \ne 1$),
  last window absorbs the rounding remainder so the row exactly fills $A_w$.
- **`split-vertical`**: transpose of the above.
- **`main-and-stack`** (1 main + N stack): main column
  `round(Aw·r_main) × Ah`, each stack window `round(Aw·r_stack)` ×
  `floor((Ah−(N−1)G)/N)`; ratios are `[main, stack]`, default `[0.65, 0.35]`
  per the spec example.
- **`grid-2x2`** (1–4 windows): 2×2 quadrants with `G` gutters, row-major.
- **`pip-companion`** (exactly 2): slot 0 = full work area inset by `G`;
  slot 1 = bottom-right PiP `max(320×180, 25% of work area)` inset by `G`.
- **Min-size clamping**: a slot smaller than the window's `minSize` expands
  from the slot origin (overlaps gracefully, never fails, never < 1px).

Arity/ratio/name violations are `EngineError` → `-32602` (caller bug, not
an OS failure). The worked `split-horizontal` example in
`crates/abusd/tests/window_engine.rs` reproduces the spec §10.4 numbers
exactly (`Aw = 1896`, `1232 + 664` on a 1920-wide area with `G = 8`).

## RPCs (`a2g.workspace.*`)

Freeze (`-32007`) is checked first; both tile and restore are
**controller-only** (app conns get `-32006`).

### `a2g.workspace.tile`

```json
{"layout": "main-and-stack", "displayId": "display-primary",
 "ratios": [0.65, 0.35], "gapPx": 10, "minimizeOthers": false,
 "saveSnapshotAs": "pre-agent-session",
 "slots": [{"role": "main", "targetInstance": "a2g://a/win-1", "focus": true},
           {"role": "stack-1", "targetInstance": "a2g://b/win-2"}]}
```

- Legacy `{preset, instances[]}` still parses (instances map to `slot-i`).
- **Snapshot-then-arrange**: current geometries are captured via
  `get_window_state` BEFORE any move and saved under `saveSnapshotAs`
  (default `auto-<epoch>`). A mid-tile failure leaves earlier windows moved
  and reports them — partial results, never a half-written snapshot:
  `{"tiled": n, "snapshotId", "displayId", "slots": [{targetInstance, bounds}], "failed": [{targetInstance, code, message}]}` (missing instance → whole RPC `-32005`).
- `minimizeOthers` minimizes every non-slot window (best-effort, default
  **off** — it can hide the terminal you are typing in).

### `a2g.workspace.restore` → `{"restored": n, "snapshotId", "failed": [...]}`

`{"snapshotId": "pre-agent-session"}` (legacy `snapshot` alias works).
Unknown id → `-32001 ElementNotMounted`. Per-window staleness (closed
window, dead HWND) lands in `failed[]`; other windows still restore.

### `a2g.workspace.list_snapshots` → `{"snapshots": ["pre-agent-session", …]}`

Sorted ids. No params, controller or app, never fails on empty.

## MCP: `agentbus_arrange_workspace` (live, one tool, four operations)

Same `crate::window::execute_*` core as the RPCs, so both surfaces agree.
Errors surface as MCP `-32008`/`-32602`/`-32001` identically.

| Arguments | Operation |
|---|---|
| `{"zone": "left-half", "targetInstance": …}` (+ `displayId/gapPx/focus/animate`) | `a2g.window.snap` |
| `{"layout"/"preset", "slots"/"instances", …}` | `a2g.workspace.tile` |
| `{"snapshotId": …}` (no zone/layout keys) | `a2g.workspace.restore` |
| `{"action": "list_snapshots"}` | snapshot id list |

Frozen broker → `-32007`. Every operation audits (`window.snap`,
`workspace.tile`, `workspace.restore`) with the MCP agent id.

## CLI (`abus workspace`)

```powershell
abus workspace tile split-horizontal <uri…> [--display ID] [--ratios 0.65,0.35] [--gap-px 10] [--minimize-others] [--save-snapshot-as NAME]
abus workspace restore <snapshot>     # accepts auto-<epoch> ids too
abus workspace snapshots
```

`--minimize-others` is opt-in (default off) — see warning above.
If the broker still answers the old deferred shape, the CLI prints it
instead of crashing (old-daemon fallback).

## How to test

```powershell
# Two real windows (throwaway notepad + charmap), registered with their pids:
abus --json workspace tile split-horizontal a2g://smoke.notepad/win-1 a2g://smoke.notepad/win-2 --gap-px 10 --save-snapshot-as pre-agent-session
# {"tiled":2,"snapshotId":"pre-agent-session","slots":[…],"failed":[]}
#   slot rects: 785x932 at x=10 and x=805 on a 1600x952 work area (Aw = 1600-30 = 1570)

abus workspace snapshots        # → pre-agent-session
abus --json workspace restore pre-agent-session
# {"restored":2,"snapshotId":"pre-agent-session","failed":[]}

# Error paths (no windows needed):
abus workspace tile main-and-stack <one-uri>   # → E-32602 (needs ≥2)
abus workspace restore nope                    # → E-32001
abus workspace tile split-horizontal <fake>    # → E-32008 (no HWND) on Windows,
                                               #   E-32008 (stub) off Windows
```

Unit/integration: `window_engine.rs` (13 tests incl. spec-formula
conformance), `win32_integration.rs`, `discovery.rs` (live tile/restore/snap
matrix), `mcp_smoke.rs` (`arrange_workspace` live paths).
