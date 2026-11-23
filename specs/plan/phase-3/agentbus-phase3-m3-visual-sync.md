# Phase 3 M3.3 — Visual Synchronizer Overlay & Human Takeover

## Objective
Implement spec §8 visual modes (`fast`/`telegraph`/`confirm`/`step_by_step`) + human-takeover yielding + inline Undo, isolated from host CSS via Shadow DOM.

## Pre-checks
- M3.2 `A2GClient.invoke` + `AbortSignal` plumbing exists; `overlay.ts`/`synchronizer.ts`/`takeover.ts` absent.
- Read spec §8 (esp. §8.3 FIFO/preempt `-32010`, §11.2 destructive→confirm) before coding.

## Tasks
### 1. `src/visual/overlay.ts` (Shadow DOM)
- Single root: `document.createElement("div")#agentbus-visual-root` → `attachShadow({mode:"closed"})`, `pointer-events:none` on host; buttons/popovers get `pointer-events:auto`.
- Primitives (all inline `<style>` in shadow root, prefix `--a2g-`):
  - `highlight(el, color:#0075ff)`: absolutely-positioned ring via `getBoundingClientRect()` + `position:fixed`, 2px border, 8px radius, 250ms ease-in animation; auto-reposition on scroll/resize (rAF listener, removed on dismiss).
  - `reasonPill(el, text)`: floating pill above target, max-width 280px, truncates; shows `params.reason`.
  - `toastUndo(onUndo)`: bottom-center toast 4s with Undo button → calls `undo.ts` closure + emits `a2g.tool.undone`.
  - `confirmPopover(el, preview)`: Approve/Reject buttons; focus-traps Reject on Esc.
  - `stepPopover(el, steps, onNext, onCancel)`: Next Step/Cancel.
  - `activityBadge()`: corner dot for `fast` mode.
- Never touch host DOM except measuring; no Tailwind/MUI class names; z-index `2147483647` inside shadow stacking context.
- Tests (jsdom + mocked `getBoundingClientRect`): root singleton, highlight positions correctly, toast auto-dismisses (fake timers), Approve/Reject resolve values.

### 2. `src/visual/synchronizer.ts` (state machine)
- Signature:
  ```ts
  executeWithVisual<T>(opts:{ target?:HTMLElement|null; visualMode:"fast"|"telegraph"|"confirm"|"step_by_step"; surfacePolicy?; reason?; tier:"read"|"mutate"|"destructive"; handler:(signal:AbortSignal)=>Promise<T>; undo?:()=>Promise<void> }): Promise<T>
  ```
- Flows:
  - `fast`: run handler immediately + badge (no scroll/highlight).
  - `telegraph`: if target <80% visible → `scrollIntoView({behavior:"smooth",block:"center"})`; await 250ms window (takeover armed); draw ring + reason pill; run handler; show 4s Undo toast if `undo` present.
  - `confirm`: scroll + lock bbox; show Approve/Reject; on Approve → run as telegraph-tail; on Reject/Esc → throw `{code:-32002,message:"UserRejectedAction"}`.
  - `step_by_step`: preview popover with params JSON; Next Step runs one handler chunk (handler must support `stepIndex` — document contract); Cancel → `-32002`.
- Enforcement: if `tier==="destructive"` force `visualMode="confirm"` + `surfacePolicy="focus_and_raise"` regardless of input (§11.2) — unit-test this.
- Concurrency: FIFO per instance (core serializes `mutate`/`destructive`; synchronizer must not run two visuals on same target concurrently — queue).
- Tests: mode matrix (4 modes × approve/reject/timeout), destructive-forcing, scroll-called-only-when-needed, Undo toast appears only when undoable.

### 3. `src/visual/takeover.ts`
- During 250ms telegraph window: capture-phase `pointerdown`/`keydown` on `target` (or `document` if target null) → `AbortController.abort()` → synchronizer rejects with `{code:-32010,message:"HumanPreempted"}` before any state mutation.
- Must remove listeners on window end (no leaks — assert via `getEventListeners` count in test or spy on removeEventListener).
- Clicking overlay Undo/Approve buttons must NOT count as takeover (stopPropagation in shadow root).
- Tests: simulated pointerdown aborts; keydown aborts; post-window interaction does not abort; no listener leak.

### 4. Wiring into `client.ts`
- `a2g.tool.invoke { toolCallId, toolUri, args, visualMode, reason, tier }` → resolve `target` from tool registration (`targetRef` passed by React layer; core stores `WeakRef<HTMLElement>` if provided) → `executeWithVisual` → return result or JSON-RPC error (`-32002`/`-32010` preserved).
- `a2g.tool.cancel { toolCallId }` → abort matching controller.
- Success path emits `a2g.tool.executed` event (check spec §7 name) with durationMs.

## Acceptance
- `pnpm --filter @agentbus/core test` visual suite ≥15 cases green (jsdom).
- Manual in demo (M3.5): `timeline.seek` shows scroll+ring+pill+Undo toast; `delete_clip` shows Approve/Reject; human click during telegraph aborts with `-32010` visible in `abus call` output.
- No host CSS regression: demo with Tailwind enabled shows identical ring/pill (screenshot check).
- A11y: popover buttons focusable, Esc rejects, `aria-live` on toast.

## Risks
- `scrollIntoView smooth` + jsdom incompat → mock in unit tests, verify in real browser only.
- Closed Shadow DOM complicates E2E selectors → expose `data-a2g-overlay` hooks + `window.__A2G_DEBUG__` flag (dev only) for Playwright/MCP inspection.
- 250ms timing flaky on slow CI → make window configurable (`telegraphMs`, default 250) and use fake timers in tests.
