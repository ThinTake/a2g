# Testing guide — Phases 1–4

Run everything from the repo root (`C:\Users\hardik\orca\projects\A2G`) in PowerShell.

## 0. One-time setup

```powershell
cargo --version   # need 1.75+ (tested on 1.99.1)
node --version    # need 20+ (tested on 24.21.0)
pnpm --version    # need 9+ (tested on 10.19.0)
pnpm install
```

## 1. Full suite (the gate)

```powershell
cargo test --workspace
# expected: 0 failed
#  a2g-protocol: 58 unit + 5 discovery + 5 schema + 4 uri
#  abus: 6 unit + 1 cli_e2e (full register→ls→inspect→read→call→undo→tail→stubs→offline matrix)
#  abusd lib: 21 (policy escalation + policy engine, undo, state_cache, events,
#    heartbeat request shape, audit rotation/tail, focused-tools slug, e-stop
#    freeze, absolute state/config path pin)
#  discovery: 2 (apps.list/inspect matrix + deferred stubs; stale-disconnect ownership)
#  e2e_ipc: 1 (13-step full matrix, ~0.1 s)
#  ipc_framing: 4, mcp_smoke: 3, real_ipc: 1 (named pipe on Windows)
#  ws_auth: 8 (Origin/token matrix + register/apps.list over WS)
#    NOTE: ws_auth mutates AGENTBUS_STATE_DIR process-wide; run it
#    single-threaded if you see flakes: cargo test -p abusd --test ws_auth -- --test-threads=1
#  liveness: 1 (answered pings keep alive, stale conns purged)
#  security_and_mcp: 5 (policy deny + audit, e-stop cancel/resume,
#    MCP HTTP auth + stdio parity, Tier-2 mirroring + calls, SSE list_changed)

pnpm -r typecheck
pnpm -r build
pnpm -r test
# expected: core 28 vitest + react 7 RTL green, demo builds
```

## 2. Layer-by-layer (when something breaks, run the layer)

```powershell
cargo test -p a2g-protocol
# URI parse/format, @focused, * wildcards, spec fixtures, 10 error codes, NDJSON compactness

cargo test -p abusd --lib
# policy escalation table, LIFO transitions, patch apply/mismatch, glob matching

cargo test -p abusd --test e2e_ipc -- --nocapture
# THE test. 13 steps: register → patch → read → human delta → read →
#   -32009 stale → -32602 bad args → mutate invoke → destructive escalation →
#   -32004 LIFO ×2 → undo top → subscribe/emit/dispatch → debounce ×3→1 → snapshot resync

cargo test -p abusd --test ipc_framing
# 16 MB cap constant, rejection of oversize frame, no-newline invariant, ping shape

cargo test -p abusd --test real_ipc
# real OS IPC: register + ping over \\.\pipe\agentbus-test-<pid>-v1 (Windows)
# or a temp-dir Unix socket (Linux/macOS). Proves framing + accept loop, not just logic.

cargo test -p abusd --test discovery
# apps.list projection, inspect exact/@focused/bare-appId, unknown → -32005,
# window/workspace deferred Phase-5 shape, unknown method → -32601

cargo test -p abusd --test mcp_smoke
# 6 tool names exact, empty list, arrange stub shape, read round-trip + -32001
```

```powershell
cargo test -p abus --test cli_e2e -- --nocapture
# THE Phase-2 test. Spawns abusd on an isolated endpoint, connects a mock app,
# then drives the real `abus` binary: apps ls → inspect (@focused) → state read →
# call (inline/@file/stdin) → -32602 → -32009 → -32004 → undo top → re-undo -32004 →
# events tail --json line → window/workspace deferred → daemon status → offline exit 2.
# NOTE: children run via spawn_blocking (see 06-cli.md); never call Command::assert()
# inline on the test thread or the in-process broker starves.
```

## 3. Hygiene gates (CI runs these too)

```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo run -p a2g-protocol --bin generate-artifacts
git status --porcelain schemas/ packages/core/src/generated/
# ^ must print NOTHING (no drift). If it prints files, commit the regenerated output
# in the SAME commit as the protocol change (atomic protocol change rule).
```

## 4. Manual daemon test (two shells)

Shell A — start the daemon on an isolated pipe:

```powershell
cargo run -p abusd -- --socket-path '\\.\pipe\agentbus-manual-v1'
```

Shell B — register + ping with Python (stdlib only):

```powershell
python3 -c "
import socket
# Windows named pipes aren't sockets; use the project's real_ipc test as the pipe client reference.
# On Linux/macOS instead:
#   import socket; s = socket.socket(socket.AF_UNIX); s.connect('/tmp/agentbus-1000/abusd.sock')
print('Use cargo test -p abusd --test real_ipc for the live-socket path;')
print('for logic checks without sockets, see e2e_ipc.rs drive_invoke().')
"
```

Simpler manual path (no sockets): exercise the broker purely over MCP stdio —
see `05-mcp-bridge.md` for the three one-liners (`initialize`, `tools/list`,
`tools/call agentbus_read_state` on an unknown URI → `-32001`).

## 5. Reading a failure

- `e2e_ipc` timeout at `recv_value` → the previous step left the broker waiting
  (usually an un-answered app forward). Check: every `invoke`/`undo` forward must
  be answered with the correlation `id` before reading the controller reply.
- `-32009` where you expected success → `expectedStateRevisions` names the state
  *short* name (`timeline.selection`), not the full URI; compare against the
  current cached revision (read it first with `a2g.state.read`).
- `-32004` where you expected success → something newer (any mutating call or a
  human-origin delta) superseded your `actionId`. Only the stack top is undoable.
- `tools/call` over MCP returning `deferred: true` → correct Phase 1 behavior,
  not a bug. Live execution goes over `a2g.tool.invoke` IPC.

## 6. After changing `a2g-protocol`

1. `cargo run -p a2g-protocol --bin generate-artifacts`
2. `cargo test --workspace` (protocol + broker + drift-sensitive tests)
3. `git add schemas/ packages/core/src/generated/` **in the same commit**
