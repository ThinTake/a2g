# 04 — State cache & event bus

Code: `crates/abusd/src/broker/{state_cache,events}.rs` (+ `router.rs` wiring).
Spec §§6–7, 10.5.

## State cache (`state_cache.rs`)

- Key: full state URI (`a2g://<app>/<inst>/states/<name>`). Value: `(revision, value, dirty)`.
- Seeded from `StateMountSchema` at register/patch time.
- `a2g.state.read`: resolves `@focused`, serves **from cache** — the GUI app sees
  no traffic (the E2E asserts this by checking `app_rx` stays silent).
- `a2g.state.delta {uri, baseRevision, revision, origin?, patch}`:
  - `baseRevision == cached` → apply RFC 6902 via the `json-patch` crate
    (`test`-op failure counts as mismatch), bump revision. `origin: "human"`
    additionally supersedes the instance LIFO undo stack.
  - mismatch → mark dirty, send `a2g.state.snapshot {uri, reason: "revision_mismatch"}`
    to the app, replace cache when it answers. The E2E asserts **exactly one**
    snapshot request per mismatch (step 13).
- Invoke responses carrying `stateDelta` currently *record undo* but do not guess a
  cache URI (Phase 1 convention: the SDK-driven `a2g.state.delta` is authoritative).
  This is intentional and documented, not a gap in the delta path.

## Event bus (`events.rs` + `router::dispatch_emit`)

- `a2g.events.subscribe {patterns, debounceMs?, deliveryMode?}` → `sub-<8hex>`,
  patterns stored raw, matched with the same `A2gUri::matches_pattern` semantics as
  the protocol crate (`*` spans dots, so `render.*` matches `render.failed`).
- `a2g.events.emit {topic, timestamp, payload}` → fan out to every matching
  subscriber as `a2g.events.dispatch {subscriptionId, events[]}`:
  - `debounceMs == 0` (or absent): immediate dispatch, one event per message.
  - `debounceMs > 0`: per-subscription coalescing window — bursts collapse into a
    single dispatch carrying all buffered events (E2E step 12: 3 rapid emits →
    1 dispatch with 3 events, `debounceMs: 80`).
- Backpressure: bounded per-connection channels; a slow subscriber never blocks
  the emitter (its sender `send().await` only blocks the dispatch task).
- `window.focus_changed` emissions with `{"focused": true}` update the `focus`
  map, so `@focused` follows the user's actual window. `window.state_changed` /
  `window.bounds_changed` flow through the same bus (`bounds_changed` debounced at
  250 ms per §10.5 once SDKs emit them in Phase 3).

## Progress relay

`a2g.tool.progress` from an app carries the *correlation* id; the broker rewrites it
to the controller's *original* id and forwards. Full async-job lifecycle
(`accepted` + completion topics) hardens in Phase 4.

## How to test

```powershell
cargo test -p abusd --lib state_cache        # replace / mismatch / failing test-op
cargo test -p abusd --lib events             # glob examples
cargo test -p abusd --test e2e_ipc           # steps 3-4 (cache/delta), 11 (filtering), 12 (coalescing), 13 (resync)
```
