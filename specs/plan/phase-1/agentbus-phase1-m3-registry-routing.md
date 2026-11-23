# Milestone 1.3 — App Registry, Capabilities & Tool Routing

**Goal:** Route `invoke`/`undo`/`cancel` correctly with policy + serialization.
**Spec refs:** §§2.2, 5.1–5.5, 8.3, 11.1–11.2, 12.

## Tasks

1. **`broker/registry.rs` — `AppRegistry`**
   - `DashMap<CanonicalInstanceUri, ConnectedApp>` holding manifest, live tool/state/event maps, focus state, `mpsc::Sender<String>` back to socket, `verifiedPid` + `trustTier`.
   - `a2g.session.register`: attach kernel-verified `pid` (never trust client-claimed `pid`; `attested_local` only in Phase 1), return `canonicalInstanceUri`, `trustTier`, `brokerVersion`.
   - `@focused` resolution: track per-`appId` most-recently-focused instance (via manifest `focused` flag + `window.focus_changed` events from M4).
   - Reject `unattested_ws` registration under an `appId` already claimed by `attested_local` (stub until WS lands, but keep the check).

2. **`broker/policy.rs` — tier escalation + audit**
   - `tier == "destructive"` ALWAYS rewritten to `visualMode: "confirm"` + `surfacePolicy: "focus_and_raise"` before forwarding (§11.2), even if caller passed `fast`/`telegraph`/`background`.
   - Append every invocation + args + `stateDelta` + geometry change to `~/.local/state/agentbus/audit.jsonl` with timestamp, `trustTier`, `agentId` (§11.4).
   - (Phase 4 hardens: permission elevation, `unattested_ws` admin restrictions.)

3. **`broker/router.rs` — `a2g.tool.invoke` path**
   1. Resolve `@focused` → concrete instance; missing → `-32001 ElementNotMounted` or `-32005 InstanceDisconnected` as appropriate.
   2. `expectedStateRevisions` guard: compare against `StateCache` (M4); mismatch → immediate `-32009 StateRevisionConflict`, GUI untouched.
   3. Validate `arguments` against tool `inputSchema` via `jsonschema` crate; failure → JSON-RPC `InvalidParams`.
   4. Apply policy escalation (above).
   5. Per-instance FIFO: `mutate`/`destructive` calls for the same `canonicalInstanceUri` serialize strictly (§8.3); `read` calls run concurrently. Implement as per-instance `tokio::sync::Mutex` (or mpsc queue) + lock-free fast path for reads.
   6. Rewrite JSON-RPC `id` to internal correlation ID (`uuid`), store `oneshot::Sender` in pending-calls `DashMap`, forward to host app, relay response; support both `completed` (sync) and `accepted`+`jobId` (async_job) shapes (full progress streaming completes in M4/Phase 4).
   7. `-32010 HumanPreempted` is returned BY the host SDK during telegraph; broker just relays it (no retry).

4. **`a2g.capabilities.patch`**
   - Apply `toolsAdded/toolsRemoved/statesAdded/statesRemoved/eventsAdded/eventsRemoved` to registry live maps; removing a tool fails its queued (not yet forwarded) invocations with `-32001`.

5. **`broker/undo.rs` — strict LIFO + `cancel`**
   - Per-instance LIFO stack of mutating `actionId`s; only the top is undoable. Newer mutate/destructive call OR human-origin state delta (`origin: "human"`, see M4) marks older entries superseded → `undo` on them returns `-32004 UndoUnavailable`.
   - `a2g.tool.undo { targetInstance, actionId }` routes like invoke; relays `stateDelta` on success.
   - `a2g.tool.cancel { requestId, jobId?, reason }` forwards to host app (wired to SDK `AbortSignal` in Phase 3); e-stop broadcast (`-32007`) full wiring is Phase 5, but the cancel path must exist now.

## Acceptance criteria

- [ ] Register → patch → invoke → undo round-trip works over IPC between a mock app and mock controller.
- [ ] `@focused` resolves to the focused instance; disconnecting it re-resolves or errors cleanly.
- [ ] Two concurrent `mutate` calls to the same instance execute in FIFO order; two `read` calls overlap.
- [ ] `destructive` tool invoked with `visualMode: "fast"` arrives at the mock app as `confirm` + `focus_and_raise`.
- [ ] Stale `expectedStateRevisions` rejected with `-32009` without touching the app.
- [ ] Undo of non-top `actionId` returns `-32004`.
- [ ] `inputSchema` violation rejected before forwarding.

## Tests to write

- Unit: policy escalation table, LIFO stack transitions (incl. human-edit supersede), `@focused` resolution.
- Integration (extends `e2e_ipc.rs` in M5): invoke routing with correlation IDs, schema validation, serialization order assertion, undo/cancel paths.
