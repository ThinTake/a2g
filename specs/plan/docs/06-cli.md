# 06 — Developer CLI (`abus`): how it works and how to test it

Source: `crates/abus/src/`. Spec: `specs/A2G-Protocol-and-AgentBus-Specification.md` §14 (+ §§3, 5–7, 12).
Status: **implemented (Phase 2)**. `cargo test --workspace` green (96 tests, incl. `crates/abus/tests/cli_e2e.rs`).

## What was built

| Piece | File | Contents |
|---|---|---|
| CLI surface | `src/cli.rs` | `apps ls`, `inspect`, `state read`, `call`, `undo`, `events tail`, `daemon status`, `window snap`, `workspace tile/restore`; global `--socket`, `--json` |
| IPC client | `src/client.rs` | Cross-platform NDJSON client (Unix socket / Windows Named Pipe), request/response + `subscribe`/`next_dispatch` streaming, offline hint, exit-2 mapping |
| Output | `src/output.rs` | Human tables (`comfy-table`) / pretty sections vs `--json` raw result; `[HH:MM:SS.mmm] <topic> <json>` tail lines |
| Commands | `src/commands/{apps,state,call,events,daemon,workspace}.rs` | One module per command group |
| Broker gap closure | `crates/abusd/src/broker/router.rs` + `crates/a2g-protocol/src/methods.rs` | `a2g.apps.list` / `a2g.apps.inspect` (exact, `@focused`, bare appId; unknown → `-32005`), `a2g.window.snap` / `a2g.workspace.tile|restore` → `{deferred: true, phase: "Phase 5"}` |
| Tests | `crates/abusd/tests/discovery.rs`, `crates/a2g-protocol/tests/discovery_tests.rs`, `crates/abus/tests/cli_e2e.rs` | Router matrix, wire-type round-trips, full CLI-against-daemon run |

## Global contract (every command)

```powershell
abus [--socket <path>] [--json] <subcommand>
```

- `--socket` overrides the endpoint (isolated test runs). Defaults are identical to
  `abusd`: Unix `$XDG_RUNTIME_DIR/agentbus/abusd.sock` (macOS `~/Library/…`, else
  `/tmp/agentbus-<uid>/…`), Windows `\\.\pipe\agentbus-<USERNAME>-v1`.
  The resolution is duplicated in `client.rs` (not shared) so `abus` never depends
  on the `abusd` binary crate; `client::tests` guards the shape per platform.
- `--json` prints the raw RPC `result` as one compact JSON line (pipe-safe for `jq`).
  Everything else (hints, `subscribed …`, offline errors) goes to stderr.
- Exit codes: `0` ok · `1` runtime/RPC error (`error: E<code> <message> <detail>`,
  e.g. `E-32004 UndoUnavailable`) · `2` daemon unreachable
  (`abusd is not running at <path>. Start it with 'abusd'.`).

## Command reference

```powershell
# Who is connected?
abus apps ls
abus apps ls --json
# INSTANCE URI | TRUST | PID | STATE | FOCUSED | TOOLS | STATES | WINDOW BOUNDS

# What does one app expose? (@focused resolves broker-side)
abus inspect a2g://studio.j2v.editor/win-1
abus inspect a2g://studio.j2v.editor/@focused --schema   # full inputSchema/schema/payloadSchema
abus inspect a2g://studio.j2v.editor/win-1 --json | jq .tools

# What is the live state?
abus state read a2g://studio.j2v.editor/win-1/states/timeline.selection
abus state read a2g://studio.j2v.editor/@focused/states/timeline.selection --json

# Run a tool (flags mirror executionContext; destructive calls escalate broker-side)
abus call a2g://studio.j2v.editor/win-1/tools/timeline.seek --args '{"timestampMs":2400}'
abus call …/tools/timeline.seek --args @args.json --visual telegraph --reason "seek to intro"
abus call …/tools/timeline.seek --args - < args.json      # stdin (PowerShell quoting escape hatch)
abus call … --args '{}' --expected-revisions '{"timeline.selection": 14}'  # -32009 on stale

# Revert (strict LIFO — only the stack top is undoable, else -32004)
abus undo a2g://studio.j2v.editor/win-1 <actionId>

# Watch live events (default pattern a2g://*/*/events/**)
abus events tail
abus events tail "a2g://*/*/events/render.*" --debounce 80
abus events tail --json | jq .                              # NDJSON for scripting

# Is the daemon alive?
abus daemon status
abus daemon status --json   # {ok, brokerVersion, socketPath, appCount}

# Phase-5 surface (return the broker's deferred stub, exit 0 — never a fake move)
abus window snap a2g://studio.j2v.editor/win-1 left-half
abus workspace tile main-and-stack a2g://studio.j2v.editor/win-1
abus workspace restore pre-agent-session
```

Notes:

- `--args` accepts inline JSON, `@file.json`, or `-` (stdin). Use `@file`/`-` whenever
  PowerShell quoting fights you; all three produce identical params (asserted in E2E).
- `call` prints `status / actionId / undoAvailable / durationMs / data`, plus
  `Run 'abus undo <instance> <actionId>' to revert.` on stderr when undoable.
- Ctrl+C during `call` sends `a2g.tool.cancel` (with the in-flight request id) on a
  fresh connection, then exits `1`. Ctrl+C during `events tail` unsubscribes (exit `0`).
- `window snap` zones: `left-half right-half top-half bottom-half top-left top-right
  bottom-left bottom-right center-80 center-60`; `workspace tile` presets:
  `split-horizontal split-vertical main-and-stack grid-2x2 pip-companion`.
  Both are validated client-side and forwarded; the broker answers `{deferred, phase}`.

## Manual smoke test (two shells, isolated pipe)

Shell A — daemon on an isolated endpoint (never the real one):

```powershell
cargo run -p abusd -- --socket-path '\\.\pipe\agentbus-manual-v1'
# Linux/macOS instead: cargo run -p abusd -- --socket-path /tmp/agentbus-manual/abusd.sock
```

Shell B — drive every command against it (needs one mock app; the E2E test at
`crates/abus/tests/cli_e2e.rs` is that mock — read `spawn_mock_app` for the minimal
register + invoke/undo answer loop). Expected results:

```powershell
$env:ABUS=".\target\debug\abus.exe --socket '\\.\pipe\agentbus-manual-v1'"
cargo build -p abus
& $env:ABUS.Split(' ') daemon status --json        # {ok:true, appCount:0}
# connect the mock app (see cli_e2e.rs), then:
abus ... apps ls --json                            # mock appears, exit 0
abus ... inspect a2g://studio.j2v.editor/@focused  # Tools/States/Events sections
abus ... state read <uri> --json                   # {revision:14, snapshot:{…}}
abus ... call <target> --args '{"timestampMs":2400}' --json   # {actionId:"act-N",…}
abus ... undo <instance> <actionId> --json         # {reverted:true}
abus ... undo <instance> <actionId>                # second time → exit 1, -32004
abus ... events tail --json                        # emit from mock → NDJSON line arrives
abus ... window snap <inst> left-half --json       # {deferred:true, phase:"Phase 5"}
```

Offline path: point at a bogus socket and confirm exit `2` + the hint:

```powershell
abus --socket '\\.\pipe\agentbus-test-bogus-offline-v1' apps ls
# error: abusd is not running at \\.\pipe\agentbus-test-bogus-offline-v1. Start it with 'abusd'.
# exit code 2
```

## Test map (what proves what)

| Test | Proves |
|---|---|
| `cargo test -p a2g-protocol --test discovery_tests` (5) | `AppSummary`/`AppsInspect*`/`WindowSnap*`/`Workspace*`/`DeferredResult` wire round-trips, camelCase names, optional elision |
| `cargo test -p abusd --test discovery` (1) | `apps.list` projection, `inspect` exact/`@focused`/bare-appId + unknown → `-32005`, deferred stubs, unknown method still `-32601` |
| `cargo test -p abus` (5 unit + 1 E2E) | Endpoint shape, `--args` inline/file/stdin, `--json` purity, table columns; `cli_e2e_full`: register → `apps ls` → `inspect` → `state read` (±`-32001`) → `call` (inline/`@file`/stdin, `-32602`, `-32009`) → `undo` (`-32004`, `reverted:true`, re-undo `-32004`) → `events tail --json` line → deferred stubs → `daemon status` → offline exit `2` |
| Existing suites unchanged | `e2e_ipc` (13-step broker matrix), `real_ipc`, `ipc_framing`, `mcp_smoke` still green |

## Known test harness quirk (documented, not a product bug)

`cli_e2e.rs` drives the in-process broker + mock app on a single-threaded tokio
runtime while each `abus` invocation is a real child process. `Command::output()`
blocks the calling thread, so every child runs inside `tokio::task::spawn_blocking`
(`run_abus`/`stdout_json`); calling it inline deadlocks the broker until the
client's 35 s timeout. If you add CLI test steps, keep using those helpers.

## Phase 2 deviations (all covered by tests/docs, none silent)

1. `state read`, `undo`, `daemon status` have no §14 example but real wire methods —
   intentional debugging superset, documented in `--help` and here.
2. `window`/`workspace` return `{deferred: true, phase: "Phase 5"}` — same shape as the
   MCP `agentbus_arrange_workspace` stub. Real tiling is Phase 5.
3. `agentbus_call_tool` / `agentbus_undo_action` over MCP remain validating-only
   (Phase 1 deviation, unchanged). Live execution goes over `a2g.tool.invoke` IPC —
   which is exactly what `abus call` exercises.
