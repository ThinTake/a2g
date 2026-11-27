# Testing guide — Phases 1–8

Run everything from the repo root (`C:\Users\hardik\orca\projects\A2G`) in PowerShell.
Studio has its own workspace: run its gates from `apps/studio` (§7).
Tray has its own workspace: run its gates from `apps/tray` (§8).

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
#  a2g-protocol: 60 unit + 5 discovery + 5 schema + 4 uri
#  abus: 7 unit + 1 cli_e2e (full register→ls→inspect→read→call→undo→tail→window/tile/restore→offline matrix)
#  abusd lib: 21 (policy escalation + policy engine, undo, state_cache, events,
#    heartbeat request shape, audit rotation/tail, focused-tools slug, e-stop
#    freeze, absolute state/config path pin)
#  discovery: 2 (apps.list/inspect matrix + window live matrix; stale-disconnect ownership)
#  e2e_ipc: 1 (13-step full matrix, ~0.1 s)
#  ipc_framing: 4, mcp_smoke: 3 (arrange_workspace live), real_ipc: 1 (named pipe on Windows)
#  window_engine: 13 (10 snap zones + 5 presets + clamping + arity; all platforms)
#  win32_integration: 4 (displays/HWND shapes on Windows; -32008 stub pins off Windows)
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
# window snap → -32008 (fake HWND), tile arity → -32602 (Windows) /
# -32008 (stub), restore unknown → -32001, list_snapshots empty,
# list_displays live (Windows) / -32008 (stub), unknown method → -32601

cargo test -p abusd --test mcp_smoke
# 6 tool names exact, empty list, arrange_workspace live (slot-less → -32602,
# list_snapshots → [], unknown snapshot → -32001), read round-trip + -32001

cargo test -p abusd --test window_engine
# THE Phase-5 math gate. 10 snap zones pinned + G=0 halves + spec §10.4
# split-horizontal numbers + remainder absorption + vertical transpose +
# main-and-stack fill + grid non-overlap + PiP corner + arity/ratios errors +
# ratio normalization + min-size clamp + HiDPI fixture. Runs on Linux CI too.

cargo test -p abusd --test win32_integration
# Windows: list_displays sanity (≥1, primary, workArea ⊆ bounds, scale range),
# resolve(current pid) never panics, bogus-HWND apply errors cleanly.
# Non-Windows: stub returns -32008 for all 5 methods + all window RPCs
# with the exact stub message.
```

```powershell
cargo test -p abus --test cli_e2e -- --nocapture
# THE Phase-2 test. Spawns abusd on an isolated endpoint, connects a mock app,
# then drives the real `abus` binary: apps ls → inspect (@focused) → state read →
# call (inline/@file/stdin) → -32602 → -32009 → -32004 → undo top → re-undo -32004 →
# events tail --json line → window list-displays (live/-32008) → snap -32008 →
# tile -32602 → restore -32001 → snapshots [] → daemon status → offline exit 2.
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

Linux cross-compile (needs a Linux toolchain — this box has none, use WSL2):

```powershell
wsl bash -lc "cd /mnt/c/Users/hardik/orca/projects/A2G && CARGO_TARGET_DIR=~/a2g-target ~/.cargo/bin/cargo check --workspace --all-targets"
wsl bash -lc "cd /mnt/c/Users/hardik/orca/projects/A2G && CARGO_TARGET_DIR=~/a2g-target ~/.cargo/bin/cargo clippy --workspace --all-targets -- -D warnings"
# WSL /tmp is tiny (linker Bus error when full) — use ~/a2g-target, never /tmp.
# Known pre-existing fixes this gate caught: abusd/src/main.rs tail-expression
# (unix-only type error), cli_e2e to_path_buf, real_ipc saw_register (new-rustc lints).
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
- `tools/call` over MCP returning `deferred: true` → correct Phase 1 behavior
  for `agentbus_call_tool`, not a bug. Live execution goes over
  `a2g.tool.invoke` IPC. (`agentbus_arrange_workspace` IS live since Phase 5.)
- Window `-32008` with `Target window HWND/handle not found` → the registered
  pid has no visible top-level window (headless mock, background broker
  process, UWP frame-host mismatch). The broker is honest: register the pid
  that actually owns the HWND.
- Window `-32008` with the stub message on Linux/macOS → correct: OS window
  management is Windows-only in Phase 5. Test the math via `window_engine`
  instead.

## 6. Live window smoke (Windows, throwaway windows only)

Full runbook: `specs/plan/docs/15-window-management.md` + `16-workspace-tiling.md`.
Short version — start the daemon, register two throwaway windows by pid
(see `cli_e2e` mock-app pattern or a Node `net.connect(pipe)` holder; the
registration dies with the connection, so hold it open), then:

```powershell
.\target\debug\abus.exe window list-displays
.\target\debug\abus.exe --json window snap <uri-1> left-half
.\target\debug\abus.exe --json workspace tile split-horizontal <uri-1> <uri-2> --gap-px 10 --save-snapshot-as pre-agent-session
.\target\debug\abus.exe workspace snapshots
.\target\debug\abus.exe --json workspace restore pre-agent-session
.\target\debug\abus.exe audit tail --limit 6   # window.snap/tile/restore records
```

## 7. Studio (`apps/studio` — isolated workspace, run from `apps/studio`)

```powershell
cd apps/studio
cargo test
# expected: 0 failed
#  studio-core: 28 (framing/classify, payload names incl. catch-all
#    subscribe shape, schema build/validate/assemble/escalate, store apply
#    incl. deltas/flash/ring-drops, pending cleared on every success arm +
#    offline drop, disconnect/focus lifecycle events, audit tail + rotation,
#    headless tree, scene registry sanity)
#  studio shell: 10 headless Rune Runtime (every scene mounts mainpad +
#    status; snap grid wraps with humanized labels; payload/snapshot blocks
#    mount their own horizontal viewports; frozen/undo/pause/refresh keys;
#    shell scenes == core registry) + 1 label unit test
#  form_matrix: 4 (schema class → control kind contract)

cargo fmt --check --all
cargo clippy --all-targets -- -D warnings

.\target\debug\studio.exe --list-scenes
.\target\debug\studio.exe --snap out.png --scene offline   # byte-deterministic PNG
.\target\debug\studio.exe --tree --scene runner-result     # element-tree JSON
```

Live (from the repo root): start `abusd`, then `studio --once` must print
the same rows as `abus apps ls` (verified: probe app row identical,
PID/focus/counts); `studio --socket <endpoint>` opens the GUI (needs a
display). If the daemon is down, `--once` errors cleanly and the GUI shows
the offline card + Retry — never a hang. Runbook: `specs/plan/docs/17-studio.md`.
Root gates never enter `apps/studio` (separate workspace + lockfile), and
Studio gates never touch the root lockfile.

## 8. Tray (`apps/tray` — isolated workspace, run from `apps/tray`)

```powershell
cd apps/tray
cargo test
# expected: 0 failed
#  tray-core: 25 (desktop.json load/save/fallback, IPC endpoint shape,
#    menu render offline/frozen/live, -32007 tracking, MCP goldens +
#    missing-token errors, fs2 lock exclusivity, restart-policy bounds +
#    backoff, resolve fallbacks)

cargo fmt --check --all
cargo clippy --all-targets -- -D warnings

cargo run -q -p agentbus-tray -- --dump-menu
cargo run -q -p agentbus-tray -- --check-single-instance
```

Live (Windows, from the repo root): start `abusd`, then `--dump-menu`
must print `AgentBus: 0 apps connected` (or the real count with apps
registered) — byte-comparable to `abus apps ls`; `--print-mcp-config
claude` must emit the `mcpServers.agentbus` JSON with the live
`session.token` bearer against `http://127.0.0.1:4121/mcp`. If the daemon
is down, `--dump-menu` shows the offline card with the exact endpoint —
never a hang. The GUI itself (`agentbus-tray.exe` with no flags) needs a
display and is verified manually, not in CI. Runbook + release/packaging
flow: `specs/plan/docs/18-tray.md`.

## 9. After changing `a2g-protocol`

1. `cargo run -p a2g-protocol --bin generate-artifacts`
2. `cargo test --workspace` (protocol + broker + drift-sensitive tests)
3. `git add schemas/ packages/core/src/generated/` **in the same commit**
