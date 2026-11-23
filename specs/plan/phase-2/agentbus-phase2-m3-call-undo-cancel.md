# Milestone 2.3 — Tool Execution, Undo & Ctrl+C Cancellation

**Goal:** `call` + `undo` with the same guards/escalation semantics as any controller.
**Spec refs:** §§5.3–5.5 (invoke/undo/cancel), §8.3 (FIFO), §11.2 (escalation), §12 (errors). Needs M2.1–2.2.

## Tasks

1. **`abus call <target_uri>`** (`commands/call.rs`)
   - Flags: `--args <json|@file.json|->` (default `{}`), `--visual <fast|telegraph|confirm|step_by_step>`, `--surface <ensure_visible|focus_and_raise|background>`, `--reason <text>`, plus passthrough `--expected-revisions <json>` (optional; enables `-32009` testing from CLI).
   - `--args` loading: inline JSON first; `@path` reads file; `-` reads stdin fully then parses. Parse errors → exit `1` with file/line context (never send malformed params).
   - Build `ToolInvokeParams { target, arguments, expectedStateRevisions?, executionContext? }`, send `a2g.tool.invoke`, await single response (M2.1 `call` primitive).
   - Print `status`, `actionId`, `undoAvailable`, `durationMs`, `data`; when `undoAvailable` add hint: `Run 'abus undo <instance> <actionId>' to revert`.
   - Error passthrough: `-32009`/`-32010`/`-32001`/`-32602` surface verbatim (exit `1`); destructive calls show the *escalated* context note (broker forces `confirm`/`focus_and_raise`).
2. **`abus undo <instance_uri> <action_id>`**
   - Calls `a2g.tool.undo`; prints `reverted` + returned `stateDelta` (pretty in human mode, raw in `--json`). `-32004` surfaces verbatim (exit `1`).
3. **Ctrl+C → cancel**
   - While awaiting invoke (e.g. `confirm` prompt, long tool): `tokio::select!` on `tokio::signal::ctrl_c()`; on SIGINT send `a2g.tool.cancel { requestId: <original id> }` (broker maps to correlation id), then exit `1` with `cancelled` note. No panic, no half-printed JSON.
   - Same pattern reused by `events tail` (M2.4).

## Acceptance criteria

- [ ] `abus call … --args '{"timestampMs":2400}'` succeeds end-to-end against mock app; `--args @file` and `--args -` (stdin) produce identical results (PowerShell-quoting escape hatch proven).
- [ ] Invalid args exit `1` with `-32602`; stale `--expected-revisions` exits `1` with `-32009`, GUI untouched.
- [ ] Destructive call prints/escalates per §11.2 (verified against app-side received params in E2E).
- [ ] Ctrl+C during a hung `call` sends `a2g.tool.cancel` (assert in test with a never-answering mock) and exits without stack trace.
- [ ] `abus undo` reverts top action; second undo of same `actionId` (or non-top) exits `1` with `-32004`.

## Tests to write

- Unit: `--args` loader table (inline/file/stdin/malformed); cancel-payload construction.
- E2E (`cli_e2e.rs`): `call --json` → assert `actionId`/`undoAvailable`; `undo --json` → `reverted:true`; superseded-undo → exit `1` + `-32004`; cancel path with blocking mock app.
