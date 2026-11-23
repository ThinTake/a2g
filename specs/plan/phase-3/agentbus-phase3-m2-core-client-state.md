# Phase 3 M3.2 — `@agentbus/core` Protocol Client & State Engine

## Objective
Framework-agnostic TS client that connects over loopback WS, speaks JSON-RPC 2.0, batches capability patches, diffs RFC 6902 state, and routes invokes through the visual synchronizer (M3.3 hooks in).

## Pre-checks
- M3.1 WS server green; `ws.rs` test helper available.
- `pnpm --version` ≥ 9, Node ≥ 20. Confirm no `pnpm-workspace.yaml` / `packages/core` yet.
- Generated types present: `packages/core/src/generated/` (ts-rs output) — read-only.

## Tasks
### 1. Workspace bootstrap
- `pnpm-workspace.yaml`: `packages: ["packages/*", "examples/*"]`.
- Root `package.json`: scripts `build` (`turbo` NOT needed — use `pnpm -r build`), `test` (`pnpm -r test`), `typecheck` (`pnpm -r typecheck`), `lint` (eslint flat, strict).
- `tsconfig.base.json`: `strict:true`, `target:ES2022`, `moduleResolution:Bundler`, `exactOptionalPropertyTypes:true`, `noUncheckedIndexedAccess:true`.
- `packages/core/package.json`: name `@agentbus/core`, version `0.3.0-alpha.1`, exports `./dist/index.{js,mjs,d.ts}`, peer `typescript>=5.4`, runtime dep `fast-json-patch@^3.1.1` only, devDeps `tsup`, `vitest`, `jsdom`, `typescript`.
- `tsup.config.ts`: `format:[esm,cjs]`, `dts:true`, `sourcemap:true`, `treeshake:true`.

### 2. `src/client.ts` — `A2GClient`
- API:
  ```ts
  new A2GClient({ url:"ws://127.0.0.1:4120/v1/a2g", token, appId:"studio.j2v.editor", instanceId?, origin?:string })
  await client.connect()   // WS + Sec-WebSocket-Protocol: ["a2g.v1", `token.${token}`]
  await client.register()  // a2g.session.register { appId, instanceId, capabilities }
  client.onNotification(method, handler)
  client.invoke<T>(method, params): Promise<T>  // JSON-RPC 2.0 with id map, timeout 30s
  client.notify(method, params)
  await client.close()
  ```
- Behaviors: exponential backoff reconnect (500ms→10s, jitter, max 10 tries then `error` event); heartbeat answers `a2g.session.ping` with `pong`; incoming `a2g.tool.invoke` routed to registered tool handlers; `a2g.tool.cancel` aborts via `AbortController`; `a2g.state.snapshot` triggers resync (see state.ts).
- Request map: `Map<string, {resolve,reject,timeout}>`; malformed JSON → `-32700` response; unknown method → `-32601`.
- Unit tests (`vitest`, mocked `WebSocket` via `vitest-websocket-mock` or undici): connect+register handshake, ping/pong, reconnect backoff (fake timers), invoke timeout, cancel abort signal.

### 3. `src/capabilities.ts` — batched patcher
- Queue `registerTool(desc)`, `unregisterTool(uri)`, `registerState(uri,snapshot)`, `unregisterState(uri)`; flush one `a2g.capabilities.patch` per microtask/animationFrame (`queueMicrotask` + `requestAnimationFrame` fallback).
- Coalesce: register+unregister same tick → no-op; 10 tools mounting → exactly 1 patch (assert in test).
- Emits `addedTools`, `removedTools`, `addedState`, `removedState` arrays per spec §5.

### 4. `src/state.ts` — RFC 6902 sync
- Per-URI `{ revision:number, lastSnapshot:unknown }`.
- `setState(uri, next)`: `compare(lastSnapshot, next)` via `fast-json-patch` → if non-empty, `revision++`, emit `a2g.state.delta { uri, baseRevision, revision, patch }`, update snapshot (deep clone via `structuredClone`).
- `applySnapshotRequest(uri)` (on `a2g.state.snapshot` from broker): return `{ uri, revision, snapshot }`.
- `handleConflict(-32009)`: refetch snapshot, rebase, retry once.
- Optional `debounceMs` per registration (used by `useA2GState` for sliders).
- Tests: diff correctness (add/remove/replace/move), revision increments, empty-diff sends nothing, debounce coalesces, conflict retry.

### 5. `src/undo.ts` — local LIFO registry
- `pushUndo(toolCallId, undo: () => Promise<void> | void)`; `popAndUndo()`; `clearOnDisconnect()`.
- Mirrors broker semantics: only `tier:mutate|destructive` + `undoable:true` entries stored; cap 50.
- Clicking overlay Undo (M3.3) calls here then emits `a2g.tool.undone { toolCallId }`.
- Tests: LIFO order, cap eviction, double-undo no-op.

### 6. `src/index.ts` exports
- Export `A2GClient`, capability/state/undo helpers, generated types (`export * from "./generated/..."`), visual synchronizer façade (implemented M3.3, typed here).

## Acceptance
- `pnpm --filter @agentbus/core typecheck && build && test` green: ≥25 vitest cases, coverage ≥80% on client/state/capabilities.
- Against live M3.1 server: `vitest run --config vitest.integration.ts` (gated by `AGENTBUS_WS_URL`+token) registers, patches 10 tools in 1 frame, sends delta, handles cancel.
- No runtime deps besides `fast-json-patch` (`pnpm why` check). Bundle size <30KB gzip (tsup stats).
- `tsc --noEmit` zero errors under `exactOptionalPropertyTypes`.

## Risks
- `Sec-WebSocket-Protocol` token in browser DevTools visible → acceptable loopback-only; document.
- `fast-json-patch.compare` deep-clone cost on large timeline state → add `debounceMs` + snapshot cap note.
- Reconnect storm on `abusd` restart → jitter + `a2g.session.register` idempotent instanceId reuse.

## Handoff
- Freeze `A2GClient` + `capabilities.ts` public signatures before M3.3/M3.4 start (publish `API.md` snippet in PR).
