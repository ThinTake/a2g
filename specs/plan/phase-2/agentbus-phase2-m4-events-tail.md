# Milestone 2.4 — Live Event Tailing

**Goal:** `abus events tail` — watch state deltas + semantic events without an LLM.
**Spec refs:** §7 (emit/subscribe/dispatch), §10.5 (window lifecycle topics), §14 tail example. Needs M2.1 streaming.

## Tasks

1. **`abus events tail [patterns...]`** (`commands/events.rs`)
   - Default pattern when none given: `a2g://*/*/events/**` (matches §14 `abus events tail "a2g://*/*/events/**"`).
   - Flags: `--debounce <ms>` (default `0` — immediate, best for CLI debugging; broker coalesces when `>0`), `--json` (raw NDJSON `dispatch` lines for `jq`), `--socket`, plus global `--json`.
   - Flow: `a2g.events.subscribe {patterns, debounceMs}` → print subscription id to stderr (keeps stdout pure) → loop over `a2g.events.dispatch` notifications until Ctrl+C.
2. **Rendering**
   - Human: one compact line per event: `[HH:MM:SS.mmm] <topic> <compact-json-payload>`.
   - `--json`: one raw `dispatch` JSON object per line (no timestamps added, no color, pipe-safe).
3. **Shutdown**
   - `tokio::signal::ctrl_c()` breaks the loop, closes the connection, exits `0` with a short stderr note (`unsubscribed`). No panic, no broken-pipe error when piped to `head`/`Select-Object -First`.
   - Slow-consumer safety inherits the broker's per-connection backpressure; CLI documents "tail is lossy under burst" if dispatch lags.

## Acceptance criteria

- [ ] `abus events tail` with no args subscribes to the default pattern and prints mock-app emits.
- [ ] Non-matching topics are filtered (emit `timeline.seek`, tail `render.*` → nothing printed).
- [ ] `--debounce 80` + 3 rapid emits → 1 coalesced dispatch with 3 events (mirrors `e2e_ipc` step 12).
- [ ] `--json` output is line-delimited JSON parseable by `jq`; Ctrl+C exits `0` cleanly.

## Tests to write

- Unit: line formatter (human vs `--json`), default-pattern constant, debounce flag plumbing.
- E2E (`cli_e2e.rs`): spawn `abus events tail --json` as a child process, emit from mock app, assert the line arrives on stdout within timeout, then SIGINT/kill and assert clean exit (no panic text).
