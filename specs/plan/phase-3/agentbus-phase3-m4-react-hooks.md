# Phase 3 M3.4 — `@agentbus/react` Hooks

## Objective
Declarative React bindings over `@agentbus/core` per spec §13: provider lifecycle + three hooks with ref-stabilized handlers and auto mount/unmount patching.

## Pre-checks
- M3.2 core API frozen; M3.3 `executeWithVisual` signature stable.
- `packages/react` absent. React ≥18, `vitest` + `jsdom` + `@testing-library/react` planned.

## Tasks
### 1. Package bootstrap
- `packages/react/package.json`: name `@agentbus/react`, version `0.3.0-alpha.1`, peerDeps `react>=18`, `react-dom>=18`, `@agentbus/core:workspace:*`, devDeps `tsup`, `typescript`, `vitest`, `jsdom`, `@testing-library/react`, `@types/react`.
- `tsup.config.ts`: ESM+CJS+DTS (same as core). `tsconfig.json` extends base with `jsx:react-jsx`, `lib:[DOM,ES2022]`.

### 2. `src/provider.tsx` — `AgentBusProvider`
- Props: `{ url?, token, appId, instanceId?, children, onError?, reconnect?:boolean }`.
- Creates `A2GClient` once (`useMemo`/`useRef`), `connect()+register()` in `useEffect`, `close()` on unmount. Exposes via `AgentBusContext` (`useAgentBus()` accessor; throws if missing).
- Connection state exposed: `status:"connecting"|"ready"|"reconnecting"|"error"` via `useState` + client events (for demo badge).
- Tests: mounts → `register` called once; unmount → `close` + `unregister`; StrictMode double-mount safe (no duplicate register — use ref guard).

### 3. `src/useA2GTool.ts`
- Signature:
  ```ts
  useA2GTool<TArgs,TResult>(toolUri:string, handler:(args:TArgs, signal:AbortSignal)=>Promise<TResult>, opts:{ tier?; visualMode?; targetRef?:RefObject<HTMLElement|null>; reason?:string; undoable?:boolean; makeUndo?:(args:TArgs)=>()=>Promise<void> })
  ```
- Mount: `registerTool({uri,tier,visualMode})` via batched capabilities; unmount: `unregisterTool`.
- Ref-stabilization: `handlerRef.current = handler` every render; registered dispatcher calls `handlerRef.current` — capabilities patched only when `toolUri/tier/visualMode` change (prove with spy: re-render with new closure → 0 extra patches).
- `targetRef` passed as `WeakRef` target for synchronizer; `makeUndo` closure captured per-call and pushed to `undo.ts`.
- Tests: mount/unmount patch counts, fresh-state closure (counter increments correctly), cancel abort mid-flight, destructive forces confirm (integration with synchronizer mock).

### 4. `src/useA2GState.ts`
- Signature:
  ```ts
  useA2GState<T>(stateUri:string, initial:T, opts:{ debounceMs?:number }): [T, React.Dispatch<React.SetStateAction<T>>]
  ```
- Mount: `registerState(uri, snapshot)`; on `value` change: diff via core `state.ts` → `a2g.state.delta`; unmount: `unregisterState`.
- `debounceMs` for sliders (playhead): trailing-edge debounce, flush on unmount.
- Handles `a2g.state.snapshot` resync: replace local value (test).
- Tests: initial register, delta emitted on set, debounce coalesces 10 rapid sets → 1 delta, resync replaces, unmount unregisters.

### 5. `src/useA2GEvent.ts`
- Signature: `useA2GEvent<T>(topic:string): (payload:T)=>void` (memoized `emit` via `useCallback`).
- Registers topic on mount (via capabilities `addedEvents` or `a2g.event.subscribe` — confirm against spec §7; document choice).
- Tests: emit sends notification; re-renders keep `emit` identity stable; unmount unregisters.

### 6. `src/index.ts`
- Export `AgentBusProvider`, `useAgentBus`, `useA2GTool`, `useA2GState`, `useA2GEvent` + re-export core types needed for J2V example.

## Acceptance
- `pnpm --filter @agentbus/react typecheck && build && test` green: ≥18 RTL cases, StrictMode-safe, zero `any`.
- 10-tool mount tree sends exactly 1 `capabilities.patch` (spy on client).
- No stale-closure bug: handler reading `useState` counter returns fresh value after 3 re-renders (canonical regression test).
- Docs example in file headers matches §13 J2V timeline snippet shape.

## Risks
- StrictMode double-effects → guard with `mountedRef` + idempotent register.
- `WeakRef` GC in tests → allow fallback strong-ref in dev flag.
- Version skew core/react → pin `workspace:*` + CI typecheck both together.
