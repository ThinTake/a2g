# 13 — Global Emergency Stop & broker freeze (`-32007`)

Code: `crates/abusd/src/security/emergency_stop.rs`, router
`a2g.broker.emergency_stop/resume`, `crates/abus/src/commands/emergency.rs`.
Spec §8 (human panic kill) + §12 (`-32007 EmergencyStop`).

## Triggering it

| Path | Command | Notes |
|---|---|---|
| OS hotkey | `Ctrl+Alt+Shift+Escape` (Win/Linux), `Cmd+Opt+Backspace` (macOS) | Toggles freeze/resume; best-effort (needs a desktop session) |
| CLI (manual) | `abus stop [--reason TEXT]` / `abus resume` | Always works, incl. headless CI |
| RPC | `a2g.broker.emergency_stop` / `a2g.broker.resume` | Controller-side connections only; apps get `-32006` |

Disable the hotkey thread (headless CI): `abusd --no-hotkey` or
`AGENTBUS_NO_HOTKEY=1`. Registration failure degrades to a warning —
RPC/`abus` always works. The hotkey listener runs on a dedicated OS thread so
the Tokio runtime is never blocked.

## Freeze semantics

1. The flag is set **first** (fail closed): new `a2g.tool.invoke` calls
   (IPC/WS) and MCP `tools/call`s immediately return `-32007` — nothing queues.
2. Every in-flight invoke is cancelled: the app gets an `a2g.tool.cancel`
   notification (`{requestId: <correlation>, reason: "emergency_stop"}`) and
   the waiting controller resolves with `-32007 EmergencyStop`.
   Cancelled calls are **not** retried — callers must re-issue.
3. Event dispatch is **paused, not dropped**: matching events accumulate in the
   subscription buffers; `resume` flushes one coalesced dispatch per
   subscription. Debounce timers that fire mid-freeze keep their events buffered
   instead of delivering.
4. `emergency_stop` (`{inflight_cancelled, source}`) and `resume` audit records
   are written.

Freezing twice cancels nothing the second time (idempotent);
`resume` clears both flags and flushes.

## Operator runbook

```powershell
# 1. start the daemon (note the hotkey line in stderr, or --no-hotkey)
.\target\debug\abusd.exe --expose-focused-tools

# 2. start a slow/confirm call, then freeze mid-flight:
abus call a2g://studio.j2v.editor/@focused/tools/timeline.seek --args '{"timestampMs":2400}' --reason smoke --json
#    ^ press Ctrl+Alt+Shift+Escape (or in another shell: abus stop)
#    → error: E-32007 EmergencyStop

# 3. frozen: further calls fail instantly, events stop
abus call a2g://.../tools/timeline.seek --args '{}' --json   # E-32007

# 4. inspect + resume
abus audit tail --limit 5        # emergency_stop{cancelled: 1}
abus resume                      # frozen: no — broker resumed
abus call ... --json             # works again
```

## How to test

```powershell
cargo test -p abusd --lib security::emergency_stop   # responder -32007, idempotent freeze
cargo test -p abusd --test security_and_mcp emergency_stop   # cancel at app, -32007 at caller, pause, resume flush, app-side -32006
```
