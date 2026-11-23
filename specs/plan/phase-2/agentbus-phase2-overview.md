# AgentBus Phase 2: Developer CLI (`abus`) — Overview Plan

**Scope:** `Phase 2` from `specs/plan/agentbus_build_checklist.md` (Developer CLI).
**Spec source of truth:** `specs/A2G-Protocol-and-AgentBus-Specification.md` (`0.2.0-draft`), §14 + §§2–3 (transports/framing), §§5–7 (methods), §12 (errors).
**Repo state at plan time:** Phase 1 committed (`2b41bff`). `crates/abus` is a `--help`-only stub. `crates/abusd` serves IPC (Unix socket + Windows Named Pipe), NDJSON framing, registry/routing/state/events, `--mcp-stdio` bridge. `schemas/` + `packages/core/src/generated/` codegen pipeline exists.
**Detail files:** `agentbus-phase2-m1-*.md` through `m5-*.md` in this same directory (`C:\Users\hardik\.opencode\plan`).

## 1. Goal and non-goal

Build `abus` as the primary terminal harness for `abusd` — inspect, invoke, undo, and tail live sessions **without an LLM in the loop** — and as the debugging/smoke-test tool that Phase 3 (TypeScript SDK) will be tested against.

Non-goals (stay in their phases): GUI SDK / visual synchronizer (Phase 3), WS token + attestation hardening (Phase 4), real tiling/geometry (Phase 5).

## 2. Critical protocol finding (shapes all of Phase 2)

**`abusd` today has NO controller-facing IPC `a2g.apps.list` / `a2g.apps.inspect`.** Discovery only exists as in-process MCP handlers (`agentbus_list_apps`, `agentbus_inspect_app` in `crates/abusd/src/mcp/tools.rs`). The router (`crates/abusd/src/broker/router.rs`) handles `session.register`, `tool.invoke/undo`, `state.read`, `events.subscribe`, `session.ping` — no `apps.*`.

So Milestone 2.1 starts with a **small broker+protocol gap closure** (2.1.0 below): add typed `a2g.apps.list` / `a2g.apps.inspect` request handlers to `abusd` plus wire types in `a2g-protocol`, with codegen regen + tests per `AGENTS.md` workflow. `abus` then speaks the exact same NDJSON IPC as any northbound controller — it never imports MCP handler code.

Similarly, spec §14 shows `abus window snap` / `workspace tile|restore` CLI examples but §§5–10 define **no wire methods** for them. Phase 2 adds thin `a2g.window.*` / `a2g.workspace.*` IPC stubs returning the Phase-1-established deferred shape (`{deferred:true, phase:"Phase 5"}`), so the CLI surface matches §14 from day one without faking window moves.

## 3. Spec §14 conformance vs intentional superset

§14 examples that must work verbatim: `abus apps ls`, `abus inspect <uri>`, `abus call <target> --args … --visual … --reason …`, `abus window snap …`, `abus workspace tile|restore …`, `abus events tail "…"`.

Intentional superset (debugging needs, not spec drift — document in `--help` + docs):
- `abus state read <uri>` (no §14 example, but `a2g.state.read` exists; needed before SDK lands).
- `abus undo <instance> <actionId>` (§14 shows no undo example, but `a2g.tool.undo` exists).
- `abus daemon status` (connectivity/version/count check; backs the "daemon unreachable" UX).

## 4. Milestone map

| Milestone | File | Delivers | Checklist items closed |
|---|---|---|---|
| 2.0+2.1 IPC client + broker gap + ergonomics | `agentbus-phase2-m1-ipc-client.md` | `a2g.apps.list/inspect` + window/workspace stub RPCs in `abusd`/`a2g-protocol`; `BusClient` (request/response + streaming); exit codes 0/1/2; `daemon status` | (enabler — no box alone) |
| 2.2 Discovery & state | `agentbus-phase2-m2-discovery-state.md` | `apps ls`, `inspect [--schema]`, `state read` (table + `--json`) | List instances; Inspect tools/states/events |
| 2.3 Execution + undo + cancel | `agentbus-phase2-m3-call-undo-cancel.md` | `call` (`--args` json/`@file`/`-`, `--visual/--surface/--reason`), `undo`, Ctrl+C → `a2g.tool.cancel` | Invoke tools; Trigger undo |
| 2.4 Event tailing | `agentbus-phase2-m4-events-tail.md` | `events tail [patterns] [--debounce] [--json]`, clean Ctrl+C | Tail live events/state updates |
| 2.5 Stubs + CLI E2E | `agentbus-phase2-m5-stubs-e2e.md` | `window snap`, `workspace tile/restore` surfacing deferred RPC; `cli_e2e.rs` via `assert_cmd` | (proves all four boxes E2E) |

Strict order: 2.1 → 2.2 → 2.3 → 2.4 → 2.5. 2.4 can start once 2.1 streaming exists; 2.5 needs everything.

## 5. Global CLI contract (all milestones)

- `abus [--socket <path>] [--json] <subcommand>` — `--socket` overrides default endpoint (isolated test runs); `--json` prints raw JSON (scripting/tests), otherwise human tables/lines.
- Defaults resolve exactly like `abusd`: Linux `$XDG_RUNTIME_DIR/agentbus/abusd.sock` → `/tmp/agentbus-<uid>/…`, macOS `~/Library/…`, Windows `\\.\pipe\agentbus-<USERNAME>-v1` (username-scoped Phase-1 deviation carries over; SID-scoping is Phase 4 for both sides together).
- Exit codes: `0` ok · `1` runtime/RPC error (print `code + message`, e.g. `-32004 UndoUnavailable`) · `2` daemon unreachable (`abusd is not running at <path>. Start it with 'abusd'.`).
- `--args` accepts inline JSON, `@file.json`, or `-` (stdin) so complex payloads survive PowerShell quoting.
- Every new RPC method gets: `a2g-protocol` type + unit test, `abusd` NDJSON framing test, regen (`generate-artifacts` + same-commit `schemas/` + `generated/`), CLI E2E assertion.

## 6. Crate decisions (delimited from request)

Adopt the request's table as-is: `a2g-protocol`, `clap` (derive), `tokio` + `tokio-util`, `serde` + `serde_json`, `directories`, `anyhow` + `assert_cmd`/`predicates` (dev). Add `comfy-table` (tables) + `owo-colors` (respects `NO_COLOR`/non-TTY) to `[workspace.dependencies]` and reuse in `crates/abus` only — keep `a2g-protocol` dependency-light (no new deps there).

## 7. Risks

- Duplicated endpoint-resolution logic (`abusd` vs `abus`) drifting — mitigate with a parity unit test or a shared helper both crates import (decision in M2.1).
- PowerShell quoting for `--args` — mitigated by `@file`/`-` from day one (M2.3) and covered in E2E.
- `events tail` Ctrl+C semantics on Windows vs Unix — use `tokio::signal::ctrl_c()`, test clean shutdown (no panic/broken-pipe) in M2.4/M2.5.
- Scope creep into real windowing — M2.5 stubs must return deferred shapes; any test asserting a window *moved* is out of scope.
