# Phase 3 M3.5 — Demo App, CI & End-to-End Verification

## Objective
Prove the full loop with a minimal Vite+React app drivable by `abus` and MCP, plus CI coverage for both Rust and Node.

## Pre-checks
- M3.1–M3.4 built; `abus` binary builds; `abusd` serves IPC+WS.
- `examples/timeline-demo` absent; `.github/workflows/ci.yml` has Rust-only jobs (confirm).

## Tasks
### 1. `examples/timeline-demo` (Vite + React + TS)
- Scaffold: `vite@^5 react-ts`, deps `@agentbus/core:workspace:*`, `@agentbus/react:workspace:*`. Dev port `5173` (in Origin allowlist).
- UI (J2V §13 style, minimal, no UI framework):
  - Playhead slider `<input type=range min=0 max=10000>` bound via `useA2GState("a2g://studio.j2v.editor/@focused/state/timeline.state", {timestampMs:0, clips:[{id:"c1",startMs:0,endMs:4000}]}, {debounceMs:100})`.
  - Clip list with delete buttons (each row `ref` for telegraph target).
  - "Simulate render done" button via `useA2GEvent("a2g://…/events/render.completed")`.
  - Connection badge from `useAgentBus().status` + token input (reads `VITE_A2G_TOKEN` or localStorage; never commit token).
- Tools:
  - `timeline.seek` (`tier:"mutate"`, `visualMode:"telegraph"`, undoable): `useA2GTool("…/tools/timeline.seek", async ({timestampMs})=>{ setState(s=>({...s,timestampMs})); return {ok:true}; }, {targetRef:timelineRef, makeUndo: prev=>async()=>setState(prev)})`.
  - `timeline.delete_clip` (`tier:"destructive"` → forced `confirm`): Approve deletes, Reject → `-32002`.
- Config: `.env.example` (`VITE_A2G_URL=ws://127.0.0.1:4120/v1/a2g`), `README.md` with run steps. Token via env/localStorage only.

### 2. CI (`.github/workflows/ci.yml`)
- Add `node` job: setup `pnpm@9` + `node@20`, `pnpm install --frozen-lockfile`, `pnpm -r typecheck`, `pnpm -r build`, `pnpm -r test`. Cache `pnpm-store`. Keep Rust job (`cargo test --workspace`, `fmt --check`, `clippy -D warnings`, codegen drift check).
- Optional `e2e` job (headless): start `abusd` (ephemeral WS port), `vite preview`, run Playwright-lite script driving `abus call` matrix (or document manual gate if headless WS flaky — decide in PR).

### 3. Verification matrix (live smoke, must be scripted in `examples/timeline-demo/README.md`)
1. `cargo run -p abusd -- --ws-port 4120` (IPC + WS). Note `session.token` path printed.
2. `pnpm --filter timeline-demo dev` → open `http://localhost:5173`.
3. `cargo run -p abus -- apps ls` → demo `studio.j2v.editor` appears (via WS `trust:WebSocket`).
4. `abus call a2g://studio.j2v.editor/@focused/tools/timeline.seek --args '{"timestampMs":2400}' --reason "Jumping to 2.4s"` → browser scrolls, `#0075ff` ring + reason pill, playhead moves, 4s Undo toast appears.
5. `abus undo --tool-call <id>` (or click Undo toast) → playhead reverts + `a2g.tool.undone` in `abus events tail`.
6. `abus call …/timeline.delete_clip --args '{"clipId":"c1"}'` → Approve/Reject popover; Reject → `abus` exits 1 with `-32002 UserRejectedAction`; Approve → clip removed.
7. `abus events tail` shows `render.completed` after clicking demo button.
8. MCP drive: `abusd --mcp-stdio` lists demo tools via meta-tools (spot-check `tools/list`).

### 4. Docs + checklist
- New/updated: `specs/plan/docs/07-ws-transport.md` (token path, flags, Origin rules), `08-core-sdk.md`, `09-react-sdk.md`, `10-demo.md` (or single `07-phase3.md` — match existing `06-cli.md` style), update `testing-guide.md` counts (Rust N + vitest N), `01-protocol.md` WS framing note.
- Check off Phase 3 boxes in `specs/plan/agentbus_build_checklist.md` (WS endpoint, core client, visual modes, hooks, demo+E2E).

## Acceptance
- `cargo test --workspace` + `pnpm -r test/typecheck/build` all green.
- Live smoke steps 1–8 pass on Windows + Unix (token perms differ — record both).
- `git diff --exit-code schemas/ packages/core/src/generated/` clean (no silent wire change).
- Demo README reproducible by fresh operator in <10 min (timeboxed trial).

## Risks
- Browser Origin `http://localhost:5173` must be allowlisted — covered by M3.1 but re-verify here.
- Token handling in demo (XSS-adjacent) → dev-only localStorage, big warning banner, never log token.
- Headless E2E flake (scroll/animation) → keep CI E2E to API-level (register/invoke/delta over WS via Node script); leave visual assertions manual with screenshots.
