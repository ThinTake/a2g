# Phase 3 Overview — Real GUI Apps via Loopback WS + `@agentbus/core` + `@agentbus/react` + Demo

## Goal
Connect real browser/webview GUI apps to `abusd` so `abus call` → `abusd` → WebSocket → React UI highlight + state mutation → `abus undo` works live, drivable by both `abus` and MCP.

## Prerequisites (verify before M3.1)
- Phase 1 done: Unix Socket / Windows Named Pipe IPC transport, `a2g-protocol` wire types, router, state cache, MCP bridge. HEAD `29e89c8` clean.
- Phase 2 done: `abus` CLI (`apps ls`, `inspect`, `state read`, `call`, `undo`, `events tail`, `daemon status`, `window`/`workspace` stubs) with 96-test gate.
- Spec source of truth: `specs/A2G-Protocol-and-AgentBus-Specification.md` v0.2.0-draft — §2.2 addressing, §3 transports/framing, §4–5 schemas/methods, §6 RFC 6902, §7 events, §8 visual/HITL/concurrency, §9 MCP, §10 windowing (deferred), §11 security, §12 errors (-32001…-32010), §13 React SDK, §14 `abus` CLI.
- No `crates/abusd/src/transport/ws.rs`, no `packages/core`, `packages/react`, `examples/timeline-demo`, `pnpm-workspace.yaml` yet — confirm absent.

## Scope (5 milestones)
1. **M3.1 — `abusd` Loopback WebSocket Transport** (`agentbus-phase3-m1-ws-transport.md`)
   `ws://127.0.0.1:4120/v1/a2g`, 256-bit bearer token, strict Origin validation (§3.2, §11).
2. **M3.2 — `@agentbus/core` Protocol Client & State Engine** (`agentbus-phase3-m2-core-client-state.md`)
   Framework-agnostic WS client, JSON-RPC 2.0 router, batched capability patches, RFC 6902 differ, undo registry.
3. **M3.3 — Visual Synchronizer Overlay & Human Takeover** (`agentbus-phase3-m3-visual-sync.md`)
   Shadow DOM overlay, 4 modes (`fast`/`telegraph`/`confirm`/`step_by_step`), preempt + inline Undo (§8).
4. **M3.4 — `@agentbus/react` Hooks** (`agentbus-phase3-m4-react-hooks.md`)
   `AgentBusProvider`, `useA2GTool`, `useA2GState`, `useA2GEvent` with ref-stabilized handlers (§13).
5. **M3.5 — Demo App, CI & E2E Verification** (`agentbus-phase3-m5-demo-ci-e2e.md`)
   `examples/timeline-demo` (Vite+React, J2V-style), Node/pnpm CI job, live `abus` + MCP smoke test.

## Dependency DAG
```
M3.1 (ws.rs + auth + bridge + tests)
  → M3.2 (core client connects via WS, needs live abusd to test)
    → M3.3 (visual sync plugs into core invoke path)
    → M3.4 (react hooks wrap core; needs M3.2+M3.3 APIs stable)
      → M3.5 (demo imports react+core; needs all above + abus harness)
```
- M3.3 and M3.4-skeleton can start in parallel once `core/src/client.ts` + `capabilities.ts` signatures are frozen, but final tests need sequence.
- Do NOT start TS work before M3.1 integration test passes (no transport = no harness).

## Packages & Tooling (frozen for Phase 3)
### Rust (`crates/abusd/Cargo.toml` adds only)
- `axum` with `ws` feature — loopback WS server on `127.0.0.1:4120`, path `/v1/a2g` (keeps door open for Streamable HTTP MCP later).
- `rand` + `hex` — 32-byte token generation on startup.
- Existing `tokio`, `serde_json`, `jsonrpsee`/`serde` stay; no new async runtime.

### TypeScript (new workspaces)
- Runtime (core only): `fast-json-patch` — RFC 6902 `a2g.state.delta` computation. Nothing else.
- Build: `tsup` (dual ESM/CJS + `.d.ts`), `typescript` strict (extends `tsconfig.base.json`, checks against `packages/core/src/generated/` from ts-rs — never hand-edit generated).
- Test: `vitest` + `jsdom` + `@testing-library/react`.
- Overlay isolation: single Shadow DOM root `#agentbus-visual-root`, `pointer-events:none` except buttons — no Tailwind/MUI dependency, no global CSS leaks.

## Target Tree (new files only; generated/ never hand-edited)
```
├── pnpm-workspace.yaml            # packages: ["packages/*", "examples/*"]
├── package.json                   # root scripts: build, test, typecheck, lint
├── tsconfig.base.json
├── crates/abusd/src/transport/ws.rs   # NEW
├── packages/core/                 # @agentbus/core
│   ├── package.json / tsup.config.ts
│   └── src/index.ts / client.ts / capabilities.ts / state.ts / undo.ts
│       ├── generated/             # ts-rs output, read-only
│       └── visual/synchronizer.ts / overlay.ts / takeover.ts
├── packages/react/                # @agentbus/react
│   ├── package.json / tsup.config.ts
│   └── src/index.ts / provider.tsx / useA2GTool.ts / useA2GState.ts / useA2GEvent.ts
└── examples/timeline-demo/       # Vite + React
```

## Invariants (carry over from AGENTS.md)
- Wire types live only in `a2g-protocol`; project via `ts-rs`/`schemars`. No redefinition in `abusd` or TS.
- WS framing: one discrete UTF-8 text frame per JSON-RPC object (§3.3). IPC stays NDJSON `0x0A`-terminated.
- FIFO per `canonicalInstanceUri` for `mutate`/`destructive`; `read` concurrent; human preempt → `-32010`.
- `tier:"destructive"` always forces `visualMode:"confirm"` + `surfacePolicy:"focus_and_raise` (§11.2), even if caller passes `fast`.
- `abusd --mcp-stdio`: stdout reserved; logs to stderr. Token file `0600` Unix / user-only ACL Windows.
- Errors `-32001…-32010`; v0.2 adds `-32009 StateRevisionConflict`, `-32010 HumanPreempted`.

## Test Gates (must all stay green)
- `cargo test --workspace` (incl. new WS auth/origin/register tests).
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`.
- `pnpm --recursive typecheck`, `pnpm --recursive build`, `pnpm --recursive test` (vitest, zero errors).
- Codegen drift: `git diff --exit-code schemas/ packages/core/src/generated/` after any protocol change.
- Live smoke (M3.5): `abusd` → demo in browser → `abus apps ls` → `abus call … timeline.seek` (telegraph+Undo toast) → `timeline.delete_clip` (confirm Reject → `-32002`).

## Risks & Mitigations
- Token file perms differ Unix/Windows → abstract `token_store` helper, test on both, document `AGENTBUS_STATE_DIR` override for CI.
- Missing `Origin` (native WS clients) must be allowed; browser disallowed origins → `403` — test both matrices.
- `spawn_blocking` lesson from Phase 2 E2E: never `Command::assert()` on single-threaded runtime; reuse pattern.
- Shadow DOM + `scrollIntoView` flaky in jsdom → unit-test state machine with mocked overlay, E2E-test visuals in real browser only.
- Stale closures in hooks → enforce `useRef` pattern + lint rule; test rapid re-renders.
- pnpm + cargo CI time → separate jobs, cache `~/.cargo` + `pnpm-store`.

## Done Definition
- All M3.1–M3.5 acceptance checklists pass.
- `specs/plan/agentbus_build_checklist.md` Phase 3 boxes checked.
- Operator docs updated (`specs/plan/docs/07-ws-transport.md`, `08-core-sdk.md`, `09-react-sdk.md`, `10-demo.md` or consolidated) + testing-guide counts.
- Commit when green; working tree clean.
