# 08 — `@agentbus/core`: protocol client, state sync, visual synchronizer

Source: `packages/core/src/`. Spec: §§3, 5–8, 11–12.

Status: **implemented (Phase 3 M3.2+M3.3)**. `pnpm --filter @agentbus/core test` green (28 vitest), `typecheck` + `build` green.

## What was built

| Piece | File | Contents |
|---|---|---|
| Wire client | `client.ts` | `A2GClient`: WS connect (`a2g.v1`, `token.<hex>` subprotocols), `register`, `invoke`/`notify`, request map + 30s timeout, `ping` auto-reply, reconnect backoff, dial-generation guard (stale `onopen` closes itself, no ghost sockets), tool/cancel/snapshot routing, handler-returned `{data, undo}` + `makeUndo` fallback, auto `resyncSession` on redial (re-register + full capability/state snapshot so discovery never stays empty while emits flow) |
| Capability batching | `capabilities.ts` | `CapabilityBatcher`: queue + `queueMicrotask` flush → 1 `a2g.capabilities.patch` per tick; register+unregister coalesces to no-op |
| RFC 6902 sync | `state.ts` | `StateSync`: `{revision, lastSnapshot}` per URI, `fast-json-patch.compare`, `debounceMs`, `flush`, `applySnapshot`; only runtime dep is `fast-json-patch` |
| Undo | `undo.ts` | `UndoRegistry`: LIFO-50, strict top-only `popAndUndo(expectedId)` |
| Overlay | `visual/overlay.ts` | Closed Shadow DOM `#agentbus-visual-root`, ring `#0075ff` + reason pill + 4s Undo toast + Approve/Reject + Next/Cancel + badge; `data-a2g-overlay` hooks for E2E |
| Synchronizer | `visual/synchronizer.ts` | `executeWithVisual`: `fast`/`telegraph`/`confirm`/`step_by_step`; destructive forces `confirm`+`focus_and_raise`; 250ms takeover window; `-32002`/`-32010` errors |
| Takeover | `visual/takeover.ts` | Capture-phase `pointerdown`/`keydown` → abort before mutation |
| Reconnect resync | `client.ts` `resyncSession`/`publishSnapshot` | Every redial re-registers the same instance and re-publishes the full tool/state/event set + live snapshots, so a dropped socket never leaves emits flowing while discovery is empty; `register()` also publishes the snapshot for tools mounted before connect |
| Origin attribution | `client.ts` `insideToolHandler` | True while a tool handler runs; `useA2GState` marks handler-driven mutations `origin:"agent"` (no LIFO supersede) and direct UI edits `origin:"human"` (supersede, per §6.2) |

## API (frozen for React/demo)

```ts
import { A2GClient } from "@agentbus/core";
const client = new A2GClient({ url: "ws://127.0.0.1:4120/v1/a2g", token, appId: "studio.j2v.editor", instanceId: "win-1" });
await client.connect();
await client.register();
client.registerTool("timeline.seek", async (args, { signal }) => ({ data: {...}, undo: async () => {...} }), { tier: "mutate" });
const uri = client.registerState("timeline.state", { timestampMs: 0 });
client.setStateByName("timeline.state", { timestampMs: 2400 });
const emit = client.registerEvent("render.completed");
emit({ outputFile: "promo.mp4" });
await client.close();
```

## Visual modes (§8)

- `fast`: immediate handler + corner badge.
- `telegraph`: scroll-if-<80%-visible → 250ms ring+pill (takeover armed) → handler → 4s Undo toast when undoable.
- `confirm`: Approve/Reject popover; Reject/Esc/60s-timeout → `-32002`.
- `step_by_step`: Next Step/Cancel popover → `-32002` on cancel.
- Destructive always upgrades to `confirm`/`focus_and_raise` even if caller asked `fast`.
- **One socket per client**: `connect()`/`close()` carry a dial-generation guard, so a
  slow `onopen` that loses a StrictMode remount / close-then-connect race closes
  itself (`-32005 superseded`) instead of lingering as a ghost connection.

## Test map (25)

| File | Count | Proves |
|---|---|---|
| `capabilities.test.ts` | 5 | 10-tools→1-patch, same-tick no-op, flush counts, removal, states+events batch |
| `state.test.ts` | 5 | replace diff + rev bump, empty-diff silence, add/remove, snapshot/resync, debounce coalesce (fake timers) |
| `undo.test.ts` | 3 | LIFO, wrong-id miss, cap eviction |
| `client.test.ts` | 5 | subprotocol token, register+invoke round-trip (FakeWS), ping reply, `-32601`, invoke+cancel abort |
| `visual/overlay.test.ts` | 2 | singleton root, confirm approve/reject, toast click |
| `visual/synchronizer.test.ts` | 5 | destructive forcing, fast path, confirm reject `-32002`, telegraph preempt `-32010`, step cancel `-32002` |

## Deviations

1. `packages/core/src/generated/` excluded from `tsconfig` (ts-rs emits imports for dependent types without writing those files — pre-existing gap; core never imports generated, so no wire drift).
2. `exactOptionalPropertyTypes` kept on; `origin`/`emit` params use explicit `| undefined` to satisfy it.
