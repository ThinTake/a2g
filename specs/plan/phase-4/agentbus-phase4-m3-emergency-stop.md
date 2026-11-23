# M4.3 — Global Emergency Stop & Broker Freeze (`-32007`)

## Goal
A cross-platform OS hotkey that instantly freezes the broker: cancels all
in-flight `a2g.tool.invoke` calls with `-32007 EmergencyStop`, pauses event
dispatches, blocks new invokes while frozen, and resumes cleanly via
`abus resume`. A manual `abus stop` RPC path must work identically for headless
environments and tests where no hotkey exists.

## Current state
- No freeze state: `Broker` has `pending_invokes: DashMap<correlation, PendingInvoke>`
  (`PendingInvoke { controller_conn, original_id, instance_uri, responder, is_mutating }`),
  `subs`/`sub_buffers` for events, per-instance FIFO `Mutex`. Cancellation today is
  per-call (`a2g.tool.cancel` → remove + forward cancel to app).
- No `global-hotkey` dep, no `--no-hotkey` flag, no `security/emergency_stop.rs`,
  no `a2g.broker.*` RPCs, no `abus stop|resume` commands.
- Hotkey spec: `Ctrl+Alt+Shift+Escape` (Windows/Linux), `Cmd+Opt+Backspace` (macOS).

## Design
### `crates/abusd/src/security/emergency_stop.rs` (NEW)
- `pub static EMERGENCY_FROZEN: AtomicBool` — or preferably a field on `Broker`:
  `pub frozen: AtomicBool` (better for tests with multiple brokers; static leaks
  across parallel tests — choose the field, expose `broker.is_frozen()`).
- `pub fn freeze(broker: &Arc<Broker>)` (async):
  1. `frozen.store(true)` FIRST (so races fail closed — new invokes block).
  2. Snapshot `pending_invokes` entries; for each: send `a2g.tool.cancel` line to
     the owning app conn (`send_to_conn(&instance_conn, cancel_line)` — resolve
     app conn via `conn_to_instance` inverse or store app conn in `PendingInvoke`
     at admission; check what `invoke()` records today and add the field if missing),
     then resolve the controller side: if `responder` oneshot present, send
     `Err(RpcError { code: -32007, message: "EmergencyStop", ... })` through it;
     else synthesize the JSON-RPC error line to `controller_conn`. Remove entry.
  3. Pause EventBus: set `events_paused: AtomicBool` on `Broker` (new field);
     the dispatch task checks it before flushing `sub_buffers` (buffer keeps
     accumulating, nothing is delivered while frozen).
  4. Audit `emergency_stop` record (M4.1 schema: `status: "frozen"`,
     `detail: {inflight_cancelled: N, source: "hotkey"|"rpc"}`).
- `pub fn resume(broker: &Arc<Broker>)`: `frozen.store(false)`,
  `events_paused.store(false)`, flush buffered events normally, audit `resume`.
  In-flight calls cancelled during freeze are NOT retried (caller must re-issue).
- Hotkey thread: `pub fn spawn_hotkey_listener(broker: Weak<Broker>, tx: mpsc::Sender<FreezeCmd>)`
  on a **dedicated OS thread** (`std::thread::spawn`, not Tokio) using
  `global-hotkey` crate; thread sends `FreezeCmd::Toggle` over an
  `mpsc::channel` to an async task on the Tokio runtime that calls
  `freeze()`/`resume()`. Rationale: `global-hotkey` requires an OS event loop on
  Windows/macOS; never block the Tokio runtime. Disabled by `--no-hotkey` flag
  or `AGENTBUS_NO_HOTKEY=1` env (CI/headless). Hotkey registration failure logs
  a warning and degrades to RPC-only (never crash).
- While frozen, `router.rs::invoke()` admission: immediately after parsing (before
  policy, FIFO, or forwarding) check `broker.is_frozen()` ⇒ reply `-32007` with
  `data: {frozen: true}`, audit `tool.result status=frozen` (sample, not every
  keystroke — still log each denied invoke; volume is low while frozen by definition).

### New RPCs (`router.rs` arms, controller-side only)
- `a2g.broker.emergency_stop` → calls `freeze()`, replies `{frozen: true, cancelled: N}`.
- `a2g.broker.resume` → calls `resume()`, replies `{frozen: false}`.
- Guard: reject when caller is an app connection (`conn_to_instance.contains_key(conn_id)`)
  with `-32006` (apps must not freeze each other); controllers (abus/MCP) allowed.
- Verify `-32007` numeric code against spec §12 before coding (user brief says
  `-32007 EmergencyStop`; confirm no collision with existing `-32007` usage —
  grep shows none today, but check `a2g-protocol` error constructors).

### `abus stop` / `abus resume` (`crates/abus/src/commands/emergency.rs` NEW)
- `abus stop [--reason TEXT]` → sends `a2g.broker.emergency_stop`, prints
  `{frozen, cancelled}` table/JSON.
- `abus resume` → sends `a2g.broker.resume`, prints status.
- Both honor `--socket` + `--json` globals like every other command.

### `main.rs` flags
- `--no-hotkey`: skip hotkey thread (default: hotkey ON when a display session
  exists, but always skippable). Log at startup which mode is active.

## Tests (hotkey-independent — CI uses RPC path)
- Unit: `freeze()` on a broker with 2 fabricated `pending_invokes` (oneshot
  responders) resolves both with `-32007`, clears the map, sets frozen; new
  `invoke()` admission helper returns frozen-error; `resume()` clears flags.
- Unit: event pause — insert a `sub_buffers` entry, set paused, run the flush
  path, assert nothing delivered; resume delivers.
- Integration (`security_and_mcp.rs` case 2, M4.5): mock app with a slow tool
  (never answers), controller invokes, test triggers `a2g.broker.emergency_stop`
  mid-flight ⇒ caller gets `-32007`, app receives `a2g.tool.cancel`, subsequent
  invoke immediately `-32007`, `a2g.broker.resume` ⇒ next invoke succeeds.
  Assert `audit.jsonl` contains `emergency_stop` + `resume` records.
- Manual (no test): real hotkey → same observable behavior as RPC path.

## Acceptance checklist
- [ ] Slow `abus call` mid-flight + hotkey (or `abus stop`) ⇒ caller gets
      `-32007` within ~1 s, app gets cancel, `abus audit tail` shows
      `emergency_stop{cancelled: N}`.
- [ ] While frozen: `abus call` ⇒ instant `-32007`; events stop arriving in
      `abus events tail` (buffered, not lost — verify burst delivery on resume).
- [ ] `abus resume` ⇒ calls work again, no daemon restart, no stale frozen flag.
- [ ] `abusd --no-hotkey` starts clean in headless CI; hotkey failure degrades to
      warning, never crash.
- [ ] `cargo test`, `fmt`, `clippy -D warnings` clean.

## Risks
- `global-hotkey` platform quirks (Wayland, macOS permissions) → RPC path is the
  guaranteed interface; hotkey is best-effort convenience. Document OS permission
  notes in the operator doc.
- Responder vs. line-reply duality in `pending_invokes` (some entries have
  `responder`, some rely on `controller_conn` lines — see router response path
  ~lines 552–620) → handle BOTH in `freeze()` or some callers hang. Read that
  code carefully before writing `freeze()`.
- Deadlock: `freeze()` iterates `pending_invokes` while `invoke()` inserts →
  `DashMap` iteration + removal is safe, but collect keys first, then remove, to
  avoid holding shards across `.await` (cancel sends).

## Dependencies
- Needs M4.1 audit records (`emergency_stop`, `resume`, frozen `tool.result`).
- Interacts with M4.2: freeze check runs BEFORE policy check (freeze is absolute;
  even allowed tools block). Policy-denied calls never create pending entries so
  freeze never sees them.
- Needs `global-hotkey = "0.6"` (verify latest 0.6.x at build time) in
  `crates/abusd/Cargo.toml`.
