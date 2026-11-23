# 10 — Timeline demo: live E2E you can drive with `abus` and MCP

Source: `examples/timeline-demo/`. Spec: §§8, 13, 14.

Status: **implemented (Phase 3 M3.5)**. `pnpm --filter timeline-demo typecheck/build` green. Manual smoke below is the acceptance gate.

## What it is

Minimal Vite + React app (no UI framework) modeling the §13 J2V example:

- Playhead slider + clip list bound via `useA2GState("timeline.state")` (`debounceMs: 100`).
- `timeline.seek` (`tier: "mutate"`, `telegraph`, undoable via handler-returned `undo` + `prevRef`).
- `timeline.delete_clip` (`tier: "destructive"` → forced `confirm` popover).
- `render.completed` event button via `useA2GEvent`.
- Connection badge (`useAgentBusStatus`), dev-only token gate (env `VITE_A2G_TOKEN` or `localStorage a2g.token`; never commit a token).

## Run it (two shells + browser, <10 min)

Shell A — daemon (IPC + WS):

```powershell
cargo run -p abusd -- --ws-port 4120
# stderr: agentbus session token: C:\Users\…\.config\agentbus\session.token (port 4120)
#         agentbus WS: ws://127.0.0.1:4120/v1/a2g
$tok = (Get-Content "$env:USERPROFILE\.config\agentbus\session.token").Trim()
```

Shell B — demo:

```powershell
pnpm install
$env:VITE_A2G_TOKEN = $tok
pnpm --filter timeline-demo dev
# open http://localhost:5173, paste token if prompted, Connect
```

Shell C — drive with `abus` (needs `abusd` IPC socket too; same daemon serves both):

```powershell
cargo build -p abus
.\target\debug\abus.exe apps ls
# a2g://studio.j2v.editor/win-1 appears (trust tier unclassified on WS path until Phase 4 attestation)

.\target\debug\abus.exe call a2g://studio.j2v.editor/@focused/tools/timeline.seek --args '{"timestampMs":2400}' --reason "Jumping to 2.4s"
# browser: scrolls, #0075ff ring + reason pill, playhead moves, 4s Undo toast

.\target\debug\abus.exe call a2g://studio.j2v.editor/@focused/tools/timeline.delete_clip --args '{"clipId":"c1"}'
# browser: Approve/Reject popover. Reject -> abus exits 1 with E-32002 UserRejectedAction. Approve -> clip removed.

.\target\debug\abus.exe events tail --json
# click "Simulate render done" in the browser -> NDJSON line with render.completed arrives

.\target\debug\abus.exe undo a2g://studio.j2v.editor/win-1 <actionId-from-seek>
# playhead reverts; or click the inline Undo toast instead
```

MCP spot-check: `abusd --mcp-stdio` → `tools/list` shows the 6 meta-tools; `agentbus_list_apps` includes the demo while it is connected.

## Files

| File | Purpose |
|---|---|
| `vite.config.ts` | port 5173 (in WS Origin allowlist) |
| `.env.example` | `VITE_A2G_URL` + empty `VITE_A2G_TOKEN` template |
| `src/App.tsx` | provider + workspace (seek/delete/render), `prevRef` stale-closure guard |
| `src/main.tsx` | StrictMode root |

## Known limits (not bugs)

- Token in `localStorage`/env is dev-only and visible in DevTools — acceptable loopback-only; big warning banner in the gate screen.
- Destructive `delete_clip` has no local undo (handler returns data only); broker LIFO still records it as superseding.
- Headless CI does not run the visual smoke (scroll/ring need a real browser); CI covers `typecheck/build/test` and the Rust WS matrix. Visual assertions are manual with screenshots.

## Troubleshooting: `apps ls` shows no apps

This almost always means the demo tab never finished `register` (the table only lists *registered* instances). Check in order:

1. **Demo badge**: the page header shows `status: …`. You need `ready`. `connecting`/`reconnecting` = WS dial failing (wrong URL/token); `error` = register rejected. Open DevTools → Console for the WS close/error line.
2. **Token path**: `abusd` stderr prints the exact file it generated, e.g. `agentbus session token: C:\Users\…\.config\agentbus\session.token`. Paste from *that* file (trim whitespace — the app trims automatically since Phase 3 fix). A token from a different `AGENTBUS_STATE_DIR` run will 401.
3. **URL/port**: `VITE_A2G_URL` (or default `ws://127.0.0.1:4120/v1/a2g`) must match the `--ws-port` the daemon printed (`agentbus WS: ws://127.0.0.1:<port>/v1/a2g`).
4. **IPC vs WS**: `abus apps ls` queries over IPC (Named Pipe `\\.\pipe\agentbus-<USERNAME>-v1`), while the demo connects over WS — same daemon serves both, so first confirm the daemon is the same one: `abus daemon status --json` should show the socket path, and the demo tab must still be open (closing the tab unregisters instantly).
5. **Restart dev after updating**: the demo runs under `StrictMode` in dev; if you updated `@agentbus/react`/`@agentbus/core`, stop `vite dev`, run `pnpm -r build` (dev serves `dist`, which is gitignored), start it again, then re-paste the token and check the badge flips to `ready` before running `apps ls`.

If the badge is `ready`, events flow, but `apps ls` is still empty and `call` fails `-32005` for an instance that *did* register: the socket dropped and redialed without restoring the session (fixed: the client now re-registers plus re-publishes tools/states/events on every redial, and the broker only purges a registration when the owning socket disconnects). Refresh the tab once after updating.

## Connection counts in DevTools (what is normal)

- `ws://localhost:5173/?token=…` — **Vite HMR**, not AgentBus. That `token=` is Vite's own hot-reload token. Normal in `vite dev`, gone in `vite preview`/production.
- `ws://127.0.0.1:4120/v1/a2g` — the AgentBus socket. **Steady state is exactly 1** per open tab. During `StrictMode` remount you may briefly see 2 (old closing + new opening); the superseded one closes itself.
- Seeing **2 persistent** `/v1/a2g` connections means either two tabs are open (each tab is its own client; same `instanceId` means the broker shows one app entry, last-writer-wins) or a pre-fix client leaked a ghost socket — update past the dial-generation fix and close the extra tab.
