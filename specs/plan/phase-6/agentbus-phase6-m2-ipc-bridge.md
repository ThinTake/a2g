# M6.2 — IPC Bridge & Reactive Hydration

## Goal
Studio connects to a live `abusd` over native IPC as a controller, survives
drops with auto-reconnect, and hydrates the store: full app list on connect,
capability add/remove as views navigate, window lifecycle + focus updates —
with UI-thread requests rendered via async correlation handles.

## Current state
- M6.1 shell shows offline status; no socket code; `ipc.rs` stubbed.

## Design
### Worker architecture (thread boundary is the feature)
- `ipc.rs`: `std::thread` spawn owning its own `tokio::Runtime`
  (`new_multi_thread`, 1–2 workers). Connects to
  `default_ipc_endpoint()`-equivalent path (reimplement the same rules:
  `\\.\pipe\agentbus-<user>-v1` on Windows via
  `tokio::net::windows::named_pipe::ClientOptions`, Unix socket elsewhere;
  `--socket` overrides). Compact NDJSON write + line reader with the same
  16 MB cap; never panic on a malformed line (warn + skip, like the broker).
- Queues (bounded, `tokio::sync::mpsc`, depth ~1024 mirroring the audit
  channel): `StudioCmd` UI→worker (invoke/undo/subscribe/state-read/window/
  workspace/freeze calls with correlation `id`), `StudioMsg` worker→UI
  (parsed replies, `a2g.events.dispatch` batches, capability-patch
  notices, focus/lifecycle notices, connection up/down).
- Wake: worker `tx` wakes the UI via the `Waker` captured in
  `AppSpec::setup`; `poll(state, clock, tx)` drains `StudioMsg::try_recv`
  (non-blocking) and returns true only when state visibly changed (idle =
  zero frames).
- Requests: `RpcRequest::new(id, method, params)` with UUID-ish ids;
  pending map `id → oneshot`/callback populates the result drawer / status
  latency. Timeouts surface as failed results, never hangs.
- Handshake: validate by sending `a2g.apps.list` (not
  `a2g.session.register` — Studio is a controller, not an app); tolerate
  id-less notifications (`a2g.session.ping`, event dispatches) without
  correlation errors. Reconnect loop with backoff; status bar transitions
  `connecting → live → offline(retrying)` with a manual Retry button.
- No UI-thread I/O: all socket/file work stays on the worker; `poll` only
  swaps ready structs.

### Hydration sequence
1. Connect → `a2g.apps.list` → populate `apps` map (instanceUri, appId,
   PID, title, focus, tool/state/event counts).
2. For each app (bounded concurrency): `a2g.apps.inspect` → tools/states/
   events registry.
3. `a2g.events.subscribe { patterns: ["*"], debounceMs }` → live dispatch
   into the event ring (M6.5 renders it).
4. Window lifecycle + focus notices update `apps[].focused` and display
   data (`a2g.window.list_displays` on connect for the M6.6 picker).

## Target tree
`src/ipc.rs` (worker + framing), `src/messages.rs` (`StudioMsg`/`StudioCmd`
enums — frozen early, M6.3–M6.6 build on them), `src/state.rs` (store +
`apply(StudioMsg)`), `main.rs` (`setup`/`poll` wiring).

## Tests
- Unit (stubbed transport behind a trait): NDJSON split/16 MB cap, id
  correlation incl. out-of-order replies, reconnect backoff, `apps.list →
  inspect` hydration ordering, malformed-line skip.
- Headless: `offline` scene (`--snap` shows clean error + Retry, no panic);
  `hydrated-fixture` scene (canned `StudioMsg`s, no socket) renders explorer
  counts deterministically.

## Acceptance
- [ ] Daemon down → clean offline card with socket path + Retry (no stack
      trace, no hang); daemon up → full app list <100 ms after connect.
- [ ] Killing `abusd` mid-session → `offline(retrying)` banner; restart →
      auto re-hydrate with no duplicate rows.
- [ ] UI never blocks on the socket (frame budget holds while reconnecting).

## Risks
- Heartbeat/transport asymmetry (broker expects app-style pings) → Studio
  answers nothing it didn't ask for; verify against `transport/` + `abus`
  client behavior at build time.
- Message floods (event storms) → bounded channels + drop-and-count (same
  policy as `AuditLogger`), ring buffer caps in M6.5.
