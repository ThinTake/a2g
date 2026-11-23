# Milestone 1.4 — State Cache & Event Pub/Sub

**Goal:** Serve reads from cache; keep cache consistent; fan out events.
**Spec refs:** §§6.1–6.3, 7.1–7.3, 10.5 (window lifecycle events as first-class topics).

## Tasks

1. **`broker/state_cache.rs` — `StateCache`**
   - Store per state URI: `(revision: u64, value: serde_json::Value)`. Seed from `StateMountSchema { revision, initialSnapshot }` at register/patch time.
   - `a2g.state.read`: resolve `@focused`, serve directly from cache (never block the GUI app). Return `{ uri, revision, snapshot }`.
   - `a2g.state.delta { uri, baseRevision, revision, origin?, patch }`: if `baseRevision == cached revision`, apply `json_patch::patch` (RFC 6902), bump to `revision`, then if `origin == "human"` notify undo stack to supersede prior agent `actionId`s (M3 hook). On `test`-op failure → treat as mismatch.
   - Mismatch path: mark slice dirty, send `a2g.state.snapshot { uri, reason: "revision_mismatch" }` to host app, replace cache with response. Queue (don't drop) deltas arriving during resync; apply if they rebase cleanly else re-request snapshot (bounded retries).
   - `a2g.tool.invoke` responses carrying `stateDelta` also feed the cache through the same apply path.

2. **`broker/events.rs` — `EventBus`**
   - `a2g.events.subscribe { patterns, debounceMs, deliveryMode: "push" }` → store per-subscription compiled `globset::GlobSet` + `subscriptionId` (`uuid`).
   - `a2g.events.emit { topic, timestamp, payload }` → match against all subscriber glob sets (`*` matches any segment; support spec examples like `a2g://studio.j2v.editor/*/events/render.*`).
   - Debounce: per-subscription `tokio::time::sleep(debounceMs)` coalescing window; burst emits collapse into one `a2g.events.dispatch { subscriptionId, events: [...] }`. `window.focus_changed` / `window.state_changed` are immediate (`0ms`); `window.bounds_changed` debounced at `250ms` (§10.5).
   - Backpressure: bounded per-subscriber channel; slow subscriber drops oldest batch + logs (never blocks the emitter).

3. **Wiring**
   - `window.focus_changed` events update registry focus state (M3 `@focused`).
   - `a2g.tool.progress` notifications relay app → subscribed controller by `requestId`/`jobId` (passthrough in Phase 1; full async-job lifecycle hardens in Phase 4).

## Acceptance criteria

- [ ] `state.read` returns cached snapshot without any app traffic (assert via mock app message log).
- [ ] Valid `delta` applies and bumps revision; `read` reflects it.
- [ ] Mismatched `baseRevision` triggers exactly one `snapshot` request and converges.
- [ ] Human-origin delta supersedes LIFO undo top (joint M3/M4 test).
- [ ] Subscriber with `render.*` pattern receives matching emits, not others; burst of 10 emits within `debounceMs` arrives as one `dispatch`.

## Tests to write

- Unit: patch apply (add/remove/replace/move/copy/test), revision-mismatch resync state machine, glob matching table from §7.1 examples.
- Integration: debounce timing test (short `debounceMs` in test), `bounds_changed` 250ms coalescing, progress relay passthrough.
