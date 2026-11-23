# 09 — `@agentbus/react`: provider + hooks

Source: `packages/react/src/`. Spec: §13.

Status: **implemented (Phase 3 M3.4)**. `pnpm --filter @agentbus/react test` green (7 RTL), `typecheck` + `build` green.

## What was built

| Piece | File | Contents |
|---|---|---|
| Provider | `provider.tsx` | Creates `A2GClient` once (`useMemo`), `connect()+register()` on mount, `close()` on unmount, `AgentBusContext` + `status` (`connecting/ready/reconnecting/error`) |
| Tool | `useA2GTool.ts` | Mount register / unmount unregister; `handlerRef` updated every render so fresh state is read without re-patching; `targetRef` forwarded for telegraph; `makeUndo` supported (demo uses handler-returned `undo` instead) |
| State | `useA2GState.ts` | Mount `registerState`, change → `a2g.state.delta`, `debounceMs` trailing-edge, `flush` on unmount, `a2g.state.snapshot` resync answer. Origin is captured at `setState` call time: handler-driven changes echo as `agent` (call's LIFO entry survives), direct UI edits echo as `human` (supersede, per §6.2) |
| Event | `useA2GEvent.ts` | Mount registers topic, returns memoized `emit(payload)` (`useCallback`); identity stable across re-renders |

## Usage (§13 shape)

```tsx
<AgentBusProvider appId="studio.j2v.editor" instanceId="win-1" token={token}>
  <TimelineWorkspace />
</AgentBusProvider>

function TimelineWorkspace() {
  const ref = useRef<HTMLDivElement>(null);
  const [state, setState] = useA2GState("timeline.state", { timestampMs: 0 });
  useA2GTool("timeline.seek", async ({ timestampMs }) => {
    const prev = state.timestampMs; // WRONG (stale) — use a ref like the demo does
  }, { tier: "mutate", targetRef: ref });
  const emit = useA2GEvent("render.completed");
}
```

Stale-closure rule: always read state inside the handler via a `useRef` mirror (see `examples/timeline-demo/src/App.tsx` `prevRef`), never via the render-scope `state` variable. The hook guarantees the *handler identity* is fresh; your closure must still be ref-backed for values read at invoke time.

## Test map (5, RTL + jsdom)

| Test | Proves |
|---|---|
| provider connect+register once, close on unmount | no StrictMode double-register, `canonicalInstanceUri` exposed |
| tool mount/re-render/unmount | 1 register on mount, 0 extra patches after 3 re-renders with new closures, clean unregister |
| handler reads fresh state | `setN(7)` then invoke returns `{n:7}` (canonical stale-closure regression) |
| state registers + debounces | 5 rapid sets → 1–2 deltas (trailing-edge 20ms) |
| state origin attribution | set inside a tool handler → delta `origin:"agent"` even after the flag resets (call-time capture, LIFO survives) |
| event emit identity | `emit` referentially stable across 2 re-renders |

## Deviations

1. No `windowAdapter` prop (`electron`/`tauri`/`browser` from the §13 sketch) — geometry surfacing is Phase 5; the provider only needs `url/token/appId/instanceId`.
2. `useA2GState` returns `[value, setValue]` (idiomatic `useState` tuple), not the object form in the §13 sketch; the wire behavior (snapshot → delta → resync) matches.
