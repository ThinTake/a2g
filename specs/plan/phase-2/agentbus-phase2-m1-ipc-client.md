# Milestone 2.1 — IPC Client, Broker Discovery Gap & Error Ergonomics

**Goal:** `abus` can talk NDJSON IPC to `abusd` on either platform, with clean
"daemon offline" UX — and the two missing discovery RPCs exist for it to call.
**Spec refs:** §§3.1, 3.3 (endpoints/framing), §12 (errors), §14 (CLI surface).

## Tasks

### 2.1.0 Broker+protocol gap closure (do first — `abus` depends on it)

1. **`a2g-protocol` new types** (serde-only, no tokio):
   - `AppsListResult { apps: Vec<AppSummary> }` with `AppSummary { instanceUri, appId?, trustTier, pid, windowTitle, focused, state?, toolCount, stateCount, eventCount, windowBounds? }`.
   - `AppsInspectParams { instanceUri }`, `AppsInspectResult { instanceUri, tools, states, events }` (reuse `GuiToolSchema` / `StateMountSchema` / `EventTopicSchema`).
   - `WindowSnapParams { instance, zone }`, `WorkspaceTileParams { preset, instances }`, `WorkspaceRestoreParams { snapshot }`, deferred result `{deferred:true, phase:"Phase 5", reason}`.
   - `DaemonStatusResult { brokerVersion, socketPath, appCount }` — computed client-side from `session.ping` + `apps.list`; no new wire method needed.
2. **Regen + tests per `AGENTS.md`:** `cargo run -p a2g-protocol --bin generate-artifacts`, commit `schemas/` + `generated/` same change; unit test in `a2g-protocol`, framing test in `abusd/tests/`.
3. **`abusd` router additions** (`crates/abusd/src/broker/router.rs`):
   - `a2g.apps.list` → project registry: canonical URI, trustTier, pid, title, focus, counts (+ lifecycle/bounds when known).
   - `a2g.apps.inspect` → accept full instance URI **or** `@focused` alias (`a2g://app/@focused`); unknown → `-32005`; return full mounted schemas.
   - `a2g.window.snap`, `a2g.workspace.tile`, `a2g.workspace.restore` → return deferred Phase-5 shape (never move a window; same shape the MCP `agentbus_arrange_workspace` stub uses).
   - Reuse existing `@focused` resolution and error constructors; no policy change.

### 2.1.1 `crates/abus` client (`client.rs`)

- `BusClient::connect(socket_override: Option<String>)`:
  - Unix: `tokio::net::UnixStream`; Windows: `tokio::net::windows::named_pipe::ClientOptions`.
  - Endpoint resolution **identical** to `abusd::transport::default_ipc_endpoint()` — either extract a shared helper both crates use or duplicate + parity unit test (both acceptable; document choice).
- Two modes on one connection:
  - `call(method, params) -> Result<Value>`: write one NDJSON line, read until matching `id` (skip interleaved `a2g.session.ping` notifications and unrelated pushes).
  - `subscribe_events(patterns, debounceMs)` → stream of `a2g.events.dispatch` payloads (used by M2.4; implement the read-loop primitive here).
- `LinesCodec::new_with_max_length(16MB)` both directions; never log to the `--json` stdout stream.

### 2.1.2 Errors, exit codes, `daemon status`

- Connection-refused / pipe-not-found / ENOENT → stderr: `abusd is not running at <path>. Start it with 'abusd'.` → exit `2`.
- RPC `error` → stderr `E<code> <message> (<detail>)` → exit `1`. Success → exit `0`. Map in `main.rs` centrally (not per-command).
- `abus daemon status`: `session.ping` + `apps.list` → print broker version (`0.2.0`), socket path, app count. Human table + `--json`.

## Acceptance criteria

- [ ] `abus daemon status` against a live daemon prints version/path/count; against a dead path prints the offline hint and exits `2`.
- [ ] `a2g.apps.list/inspect` round-trip over real socket AND real Named Pipe (reuse `real_ipc.rs` pattern).
- [ ] Codegen drift check clean after protocol addition.
- [ ] No `--json` run ever mixes log lines into stdout.

## Tests to write

- `a2g-protocol`: new types round-trip; `@focused` inspect param parses.
- `abusd`: router unit/integration for `apps.list/inspect` (+ `@focused`), deferred window/workspace shape.
- `abus`: `client.rs` offline-hint test (connect to bogus `--socket`, assert exit `2` + message); `daemon status --json` shape test.
