# M6.5 — Live Telemetry, State Inspector & Audit Streamer

## Goal
Three live panes: event tail (glob filter, pause/resume/clear), reactive
state inspector (tree + delta flash), audit viewer (file tail + filters) —
all updating through `poll` with zero cost at rest.

## Current state
- M6.2 subscribes and buffers dispatches; nothing renders them yet.

## Design
- `views/telemetry.rs`:
  - **Event tail**: live-scrolling list (timestamp/topic/instance/payload
    summary), URI glob filter bar (same glob semantics as subscribe
    patterns), pause/resume + clear + copy-payload. Bounded ring (e.g.
    1–5k entries, drop-and-count); `stick_bottom` scroll that respects manual
    scroll-up (don't yank). Payload opens in a drawer, never inline-wrapped
    into unreadability.
  - **State inspector**: tree of mounted slices (`uri` + `revision`);
    expanding shows the JSON value; arriving `a2g.state.delta` patches apply
    to the cached snapshot and the touched paths flash (presence/transition
    on `GROWTH`-style springs, reduced-motion safe). Full resync
    (`a2g.state.snapshot`) on `baseRevision` mismatch, surfaced as a subtle
    "resynced" note, not an error.
  - **Audit viewer**: background-thread tail of
    `~/.local/state/agentbus/audit.jsonl` (same path convention as
    `security::default_audit_path`; watch for `.jsonl.1` rotation), parsed
    into `AuditEvent` rows; filters: agent substring, target URI substring,
    trust tier; newest-first toggle; corrupt lines skipped (broker contract).
- Threading: event/state application may parse on the worker; the UI thread
  only swaps ready snapshots in `poll` (no file/socket I/O on UI thread —
  Rune hard rule + Windows AV risk).

## Target tree
`src/views/telemetry.rs` (+ splits `events.rs`/`states.rs`/`audit.rs` if the
800-line cap demands), ring-buffer + audit-tail helpers unit-tested.

## Tests
- Unit: glob matching, ring cap/drop count, delta-apply + flash-set
  computation, audit `tail(limit, agent)` parity with broker semantics.
- Headless scenes: `telemetry-stream` (canned burst → order + filter narrows
  correctly), `state-delta` (flash marks on touched paths in `--tree`),
  `audit-filter` (agent filter isolates rows). Pause asserted by stepping
  the virtual clock with no list mutation.

## Acceptance
- [ ] 100-event burst renders incrementally, filter narrows live,
      pause freezes without losing buffered items, clear resets.
- [ ] State delta visibly flashes the changed field; revision mismatch
      resyncs silently-correctly.
- [ ] Audit pane shows real daemon rows with agent/target filters; rotation
      (`audit.jsonl.1`) doesn't lose the tail.

## Risks
- Update storms breaking frame budget → cap rows, `virtualize` lists,
  `Tx::live_only()` for scroll-only updates; measure with the burst scene.
- Clock/timestamp skew (broker `timestamp` vs UI clock) → display broker
  timestamps verbatim; never reorder by local arrival time.
