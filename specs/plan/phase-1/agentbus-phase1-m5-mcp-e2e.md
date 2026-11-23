# Milestone 1.5 — Northbound MCP Bridge & Integration Tests

**Goal:** AI agents (Claude/Cursor/OpenCode) can drive the broker on day one; E2E proves it.
**Spec refs:** §§9.1, 14. Invariants: stdin/stdout reservation, 6 meta-tools, NDJSON E2E.

## Tasks

1. **Dual MCP entrypoints (keep both, share code)**
   - `abusd --mcp-stdio`: in-process bridge reading MCP JSON-RPC lines from `stdin`, writing to `stdout`. ALL `tracing` logs → `stderr`/files only — never `stdout` (framing corruption = hard failure; add a test asserting `stdout` is pure JSON-RPC).
   - `abusd mcp`: thin client-bridge connecting to the already-running IPC socket (auto-spawns daemon if absent) — the multi-agent mode from the request tip. Shares the same tool-handler code as `--mcp-stdio`.
   - Implement MCP handshake minimally: `initialize`, `tools/list`, `tools/call` (+ `notifications/tools/list_changed` emission stub; full Tier-2 `--expose-focused-tools` mirroring `app_<slug>__<tool>` defers to Phase 5).

2. **6 Tier-1 meta-tools (exact names)**
   1. `agentbus_list_apps` → instances, `trustTier`, titles, focus, counts of tools/states/events.
   2. `agentbus_inspect_app` (`instanceUri` or `appId`) → full schemas for mounted tools/states/events in that view.
   3. `agentbus_call_tool` (`target`, `arguments`, `expectedStateRevisions?`, `visualMode?`, `surfacePolicy?`, `reason?`) → wraps `a2g.tool.invoke` incl. `-32009`/`-32010` surfacing.
   4. `agentbus_undo_action` → wraps `a2g.tool.undo` incl. `-32004` surfacing.
   5. `agentbus_read_state` → wraps `a2g.state.read`.
   6. `agentbus_arrange_workspace` → STUB in Phase 1 returning a structured "deferred to Phase 5" response (keeps the 6-tool surface stable for agents without faking window moves).

3. **`crates/abusd/tests/e2e_ipc.rs` suite**
   1. Spawn `abusd` on an isolated test socket/pipe (temp dir; never the real `$XDG_RUNTIME_DIR` path).
   2. Connect mock GUI app → `register` (tool + state slice) → `capabilities.patch` (add tool).
   3. Connect mock controller → `state.read` (from cache) → `state.delta` (human + agent origins) → `tool.invoke` → verify `destructive` escalation → `tool.undo` (+ superseded-undo `-32004` case) → event subscribe/emit/dispatch round-trip.
   4. MCP smoke: spawn `abusd --mcp-stdio`, assert `tools/list` returns exactly the 6 meta-tools and `agentbus_read_state` returns the seeded snapshot.

4. **CI + docs**
   - GitHub Actions (or equivalent): `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace`, schema drift check, plus a Windows job for the Named Pipe build (at minimum `cargo check`).
   - Short `docs/mcp-smoke.md`: how to run `abusd --mcp-stdio` from Claude/Cursor/OpenCode + `echo '{"jsonrpc":"2.0",...}' | abusd --mcp-stdio` manual check.

## Acceptance criteria

- [ ] `tools/list` returns exactly 6 tools; `tools/call agentbus_read_state` round-trips through a live `abusd` + mock app.
- [ ] `e2e_ipc.rs` passes on Linux/macOS and at least `cargo check` + framing tests pass on Windows.
- [ ] No log line ever appears on MCP `stdout` (dedicated test).
- [ ] `agentbus_arrange_workspace` stub response matches the documented Phase-5-deferred shape (agents don't see a fake success).

## Exit criteria for ALL of Phase 1

- All 8 Phase-1 checklist boxes checkable: protocol schemas, IPC + registration, registry + focused, capability patching, serialized routing, state cache + resync, LIFO undo, 6-tool MCP bridge.
- `cargo test --workspace` green; drift check green; E2E green.
- Hand off to Phase 2 (CLI), Phase 3 (SDK/visual), Phase 4 (events/concurrency/security hardening), Phase 5 (windowing) per `agentbus_build_checklist.md`.
