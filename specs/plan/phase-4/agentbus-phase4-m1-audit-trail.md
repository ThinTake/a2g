# M4.1 — Structured Audit Trail (`audit.jsonl` + `abus audit tail`)

## Goal
Replace the current synchronous `Broker::audit()` (blocking `std::fs` append on
the routing path, `crates/abusd/src/broker/mod.rs:153`) with an async,
bounded, non-blocking audit pipeline, and give operators `abus audit tail` for
inspection. M4.2 (policy denials) and M4.3 (e-stop) both emit into this schema,
so freeze the event shape here.

## Current state
- `Broker { audit_path: Option<PathBuf> }` + `Broker::audit(event: Value)` adds
  a millis `timestamp` and appends one JSON line synchronously. Called once in
  `router.rs` (`tool.invoke` line ~786). No buffering, no rotation, no reader.
- No `security/` module yet; no `abus audit` subcommand (`crates/abus/src/`
  has `apps/call/undo/events/daemon/window/workspace` only).

## Design
### `crates/abusd/src/security/mod.rs` (NEW)
- Re-export: `pub mod audit; pub mod policy; pub mod emergency_stop;`
- Owns path resolution helpers shared by all security pieces:
  - `config_dir()` → `~/.config/agentbus/` (via `directories` crate; honor
    `AGENTBUS_CONFIG_DIR` override for tests/CI).
  - `state_dir()` → `~/.local/state/agentbus/` (honor `AGENTBUS_STATE_DIR`).

### `crates/abusd/src/security/audit.rs` (NEW)
- `AuditEvent` struct (serde, `#[serde(tag = "eventType")]` or plain struct):
  ```
  timestamp: String      # RFC 3339 millis, chrono::Utc
  eventType: "tool.invoke" | "tool.result" | "tool.undo" | "tool.cancel"
           | "policy.deny" | "emergency_stop" | "resume" | "state.revision_conflict"
  agentId: String         # executionContext.agent_id or "mcp"/"abus"
  trustLevel: String      # "ipc" | "websocket" | "mcp-stdio" | "mcp-http"
  targetUri: String       # canonical tool/state/instance URI ("" when n/a)
  actionId: Option<String>
  visualMode: Option<String>
  status: Option<String>  # "started" | "completed" | "denied" | "cancelled" | "frozen" | "error"
  durationMs: Option<u64>
  stateDelta: Option<Value>  # compact: {uri, revision, ops} — never full snapshots over 4KB (truncate + mark)
  detail: Option<String>  # error code/message, policy rule id, etc.
  ```
- `AuditLogger`:
  - `AuditLogger::spawn(path: PathBuf, max_bytes: u64) -> (AuditLogger, JoinHandle)` —
    owns a bounded `tokio::sync::mpsc::channel<Value>(1024)`, background task
    owns the file handle (`tokio::fs::OpenOptions append`), writes NDJSON lines.
  - `log(&self, event: Value)` — `try_send`; on full, increment
    `dropped: AtomicU64` and emit a `tracing::warn!` (never block routing).
  - Rotation: before each write, if `metadata().len() + line.len() > 20MB`,
    rename `audit.jsonl` → `audit.jsonl.1` (overwrite single backup), reopen.
    Document: one backup only; no compression in Phase 4.
  - Keep the existing `Broker::audit(Value)` signature as a thin shim routing
    into the logger when present, else old behavior in tests that construct
    `Broker` without a logger — avoids churning every call site on day one.
- `Broker` changes (`broker/mod.rs`):
  - Add `pub audit_logger: Option<AuditLoggerHandle>` (cloneable sender) +
    keep `audit_path` for compat; `Broker::with_options` gains no new required
    args (default: logger spawned for the real daemon, `None` in unit tests).
  - Wire daemon startup (`main.rs`): resolve state dir, `AuditLogger::spawn`,
    pass handle into `Broker`.

### Emission points (this milestone wires invoke/undo/cancel only)
- `router.rs::invoke()`: `tool.invoke started` at admission + `tool.result` on
  response (status/completed|error, `durationMs` from `Instant::now()` at
  admission — add `started_at: Instant` to `PendingInvoke`).
- `router.rs::a2g.tool.undo` + `a2g.tool.cancel` paths: `tool.undo` /
  `tool.cancel` records with `actionId`, `targetUri`, outcome.
- `on_disconnect` pending-fail path: `tool.result status=cancelled detail=-32005`.
- Trust level: thread the transport tag through `handle_line` — today IPC and WS
  share `handle_line(broker, conn_id, line)`; add a `conn_trust: DashMap<conn_id,
  String>` set at accept time (`"ipc"` in `server.rs::handle_stream`,
  `"websocket"` in `transport/ws.rs::handle_socket`) and read it at emit time.
  MCP-embedded calls tag `"mcp-stdio"` / `"mcp-http"` at the dispatcher.

### `abus audit tail` (`crates/abus/src/commands/audit.rs`, NEW + `cli.rs` arm)
- `abus audit tail [--limit N default 20] [--agent <id>] [--json]`
- Reads `~/.local/state/agentbus/audit.jsonl` (same `AGENTBUS_STATE_DIR`
  override), takes the last N matching lines (efficient tail: read file, iterate
  rev — files are ≤20 MB, no need for seek index in Phase 4), optional
  `--agent` substring filter, human table by default (`timestamp eventType
  agent target status duration`), `--json` prints raw lines.
- Reuse `crates/abus/src/output.rs` table helpers; follow `apps ls` patterns.

## Tests (all must pass; hotkey-independent)
- Unit (`security/audit.rs`): rotation at tiny `max_bytes` (e.g. 1 KB) creates
  `.1` and keeps writing; `try_send` full-queue drops without blocking
  (fill channel, assert `log()` returns immediately, `dropped > 0`).
- Unit (`commands/audit.rs` or `abus` tests): tail filter/limit logic on a
  temp dir with fabricated `audit.jsonl` (use `tempfile`, `AGENTBUS_STATE_DIR`).
- Integration (extend existing `crates/abusd/tests/e2e_ipc.rs` pattern, or a new
  `audit.rs` test): register → invoke → undo over real IPC with a temp audit
  path; assert file contains `tool.invoke` + `tool.result` + `tool.undo` with
  required fields and RFC 3339 timestamps.
- Existing suites stay green: `cargo test --workspace`.

## Acceptance checklist
- [ ] `abusd` creates/appends `~/.local/state/agentbus/audit.jsonl` on every
      `call`/`undo`/`cancel` with all schema fields; no router stall under a
      burst of 500 invokes (manual: loop `abus call` × 50, watch latency).
- [ ] File rotates at ~20 MB (test with temp small limit; prod default 20 MB).
- [ ] `abus audit tail`, `--limit`, `--agent`, `--json` all work against the
      real log.
- [ ] `cargo test --workspace`, `fmt --check`, `clippy -D warnings` clean.

## Risks
- Blocking I/O regression → strict `try_send` + background task; add a debug
  assertion/test that `log()` never `.await`s on the routing path.
- Log volume from heartbeats → never audit pings/sweeps; only the 8 eventTypes
  above.
- Windows file rename while open → close handle before rename; retry once on
  `PermissionDenied`.

## Dependencies
- Blocks M4.2/M4.3/M4.4 (they all emit into this schema).
- Needs `chrono` (+ `toml` NOT needed here — M4.2). Add `chrono = "0.4"` to
  `crates/abusd/Cargo.toml` (workspace or crate-local — follow existing style:
  crate-local like `tokio-tungstenite` in dev-deps, or promote to workspace).
