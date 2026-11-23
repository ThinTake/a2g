# AgentBus Phase 1: Protocol & Core Broker — Overview Plan

**Scope:** `Phase 1` from `specs/plan/agentbus_build_checklist.md` (Protocol & Core Broker / `abusd`)
**Spec source of truth:** `specs/A2G-Protocol-and-AgentBus-Specification.md` (`0.2.0-draft`), §§2–6, 8–9, 11–12
**Repo state:** Spec-only. No `crates/`, `packages/`, `schemas/`, `Cargo.toml`, CI. All Phase 1–5 boxes unchecked.
**Detail files:** `agentbus-phase1-m1-*.md` through `m5-*.md` in this same directory.

## 1. Repository strategy: single monorepo (adopted)

Use one Git monorepo holding Rust Cargo workspace + TS pnpm workspace + spec + generated schemas.

Why (from request, confirmed):
- Atomic protocol changes (spec + `a2g-protocol` + `abusd` + SDK in one commit/CI run).
- Zero-drift codegen (`schemars` → `schemas/`, `ts-rs` → `packages/core/src/generated/`, one drift check).
- Simpler local dev (spawn `abusd` + mock app + mock controller without cross-repo linking).

Rules:
- `crates/a2g-protocol` stays dependency-light: `serde`, `serde_json`, `thiserror`, `json-patch`, `schemars`, `ts-rs` only. No `tokio`, no OS APIs.
- Version Rust crates together via root `Cargo.toml` `[workspace.package]`. Add `changesets` for `packages/` only when publishing starts (Phase 3).
- CI path filters: `crates/**` → `cargo test`, `packages/**` → `pnpm test`, `crates/a2g-protocol/**` → both + `git diff --exit-code schemas/ packages/core/src/generated/`.

Correction to request: do NOT create a new `agentbus/spec/` duplicate. Existing `specs/A2G-Protocol-and-AgentBus-Specification.md` is the contract. If a rename is wanted, do it as a pure `git mv` in M1, not a copy.

## 2. Target directory structure (end of Phase 1)

```text
./
├── Cargo.toml                     # [workspace] + [workspace.package] + [workspace.dependencies]
├── pnpm-workspace.yaml            # stub only (real content in Phase 3)
├── specs/                         # KEEP AS-IS — source of truth, no duplicate spec/ dir
├── schemas/                       # GENERATED ONLY — schemars output, never hand-edit
│
├── crates/
│   ├── a2g-protocol/              # pure wire types (M1)
│   │   ├── Cargo.toml
│   │   ├── src/{lib.rs,uri.rs,rpc.rs,manifest.rs,methods.rs,window.rs,error.rs,state.rs}
│   │   └── tests/{uri_tests.rs,schema_tests.rs}
│   ├── abusd/                     # broker daemon (M2–M5)
│   │   ├── Cargo.toml
│   │   ├── src/{main.rs,transport/,broker/{registry.rs,router.rs,state_cache.rs,events.rs,policy.rs,undo.rs},mcp/}
│   │   └── tests/e2e_ipc.rs
│   └── abus/                      # STUB in Phase 1: Cargo.toml + --help only (real CLI = Phase 2)
└── packages/core/src/generated/   # GENERATED ONLY — ts-rs output, never hand-edit
```

`crates/abus` exists in Phase 1 solely so workspace resolution, CI filters, and later Phase 2 work don't require restructuring.

## 3. Crate decisions (locked for Phase 1)

### `a2g-protocol`
`serde` + `serde_json`, `thiserror`, `json-patch` (re-export patch types), `schemars`, `ts-rs`.

### `abusd`
`tokio` (rt-multi-thread, net, io-util, sync, time, signal), `tokio-util` (Framed + LinesCodec), `dashmap`, `jsonschema`, `globset`, `uuid`, `clap` (derive), `tracing` + `tracing-subscriber`, `directories`, `anyhow`, `windows` (Win only), `nix` (Unix only).

MCP: hand-roll the `stdio` JSON-RPC adapter (~200 lines: `initialize`, `tools/list`, `tools/call`, `notifications/tools/list_changed`) with `serde_json`. Defer `rmcp` to Phase 4 if needed. Reason: avoids SDK churn while Tier-2 dynamic tool injection is still stubbed.

## 4. Milestone map (5 vertical slices)

| Milestone | File | Delivers | Checklist items closed |
|---|---|---|---|
| 1.1 Protocol foundation | `agentbus-phase1-m1-protocol-foundation.md` | `A2gUri`, JSON-RPC envelopes, all §4 schemas, typed §5 payloads, error codes `-32001…-32010`, codegen pipeline | Shared protocol + schemas |
| 1.2 NDJSON IPC transport | `agentbus-phase1-m2-ipc-transport.md` | Unix socket + Windows Named Pipe, NDJSON framing, heartbeat/liveness, `Connection` trait ready for WS | IPC server + registration lifecycle (transport half) |
| 1.3 Registry, capabilities, routing | `agentbus-phase1-m3-registry-routing.md` | `AppRegistry`, `@focused`, `capabilities.patch`, `tool.invoke/undo/cancel` routing, FIFO serialization, policy escalation, LIFO undo | Registry, focused, patching, routing, serialization, LIFO undo |
| 1.4 State cache + events | `agentbus-phase1-m4-state-events.md` | `StateCache` + `delta`/`read`/`snapshot` resync, `EventBus` glob + debounce + dispatch | State cache/resync, events (broker half; full hardening in Phase 4) |
| 1.5 MCP bridge + E2E | `agentbus-phase1-m5-mcp-e2e.md` | `abusd --mcp-stdio` (stdin/stdout reserved, logs → stderr), 6 Tier-1 meta-tools, `e2e_ipc.rs` suite | MCP bridge 6 tools |

Each milestone is independently testable; M1 has no `tokio` dependency so it can land first.

## 5. Non-negotiable invariants (enforced in review + tests)

1. Wire types live ONLY in `a2g-protocol`; `abusd` never redefines them (§4–5).
2. Framing (§3.3): IPC = compact UTF-8 NDJSON, one `0x0A`-terminated object per message; WS (Phase 4) = one UTF-8 text frame per object.
3. Serialization (§8.3): FIFO per `canonicalInstanceUri` for `mutate`/`destructive`; `read` runs concurrently. Human preemption surfaces as `-32010`.
4. `tier: "destructive"` forces `visualMode: "confirm"` + `surfacePolicy: "focus_and_raise"` regardless of caller args (§11.2). Test this explicitly.
5. `--mcp-stdio`: stdin/stdout reserved for MCP JSON-RPC; all logs → stderr/files (§9, AGENTS.md).
6. Security: IPC uses kernel peer creds; loopback WS (Phase 4) requires 256-bit token AND `Origin` allowlist (403 otherwise); e-stop is `Ctrl+Alt+Shift+Escape` / `Cmd+Opt+Backspace` (§3.2, §11).
7. Errors `-32001…-32010` exactly per §12 (request draft omitted `-32009`/`-32010` — they are REQUIRED in M1).
8. After any `a2g-protocol` change: regenerate + commit `schemas/` + `packages/core/src/generated/` together; CI drift check.
9. Every new RPC method / lifecycle event needs a unit test in `a2g-protocol` + NDJSON framing integration test in `abusd/tests/`.

## 6. Recommended dual-mode decision (adopt the tip, with a correction)

Request tip proposes: (a) standalone `abusd` daemon + (b) `abusd mcp` lightweight stdio bridge that connects AS A CLIENT to the running daemon (auto-spawning it if absent).

Adopt this — it lets Claude/Cursor/OpenCode + `abus` CLI share one live broker without daemon-ownership fights.

Correction: spec §14 documents the flag form `abusd --mcp-stdio --ws-port 4120`. Support BOTH in Phase 1 to avoid spec drift:
- `abusd --mcp-stdio` = in-process bridge (simplest E2E for M5 tests).
- `abusd mcp` = out-of-process client-bridge (the tip's multi-agent mode; may thinly wrap the same code path).

Both MUST obey stdin/stdout reservation. Full Streamable HTTP (`:4121/mcp`) and `--expose-focused-tools` Tier-2 injection defer to Phase 5.

## 7. Build order + parallelism

1. M1 (protocol) → M2 (transport) → M3 (registry/routing) → M4 (state/events) → M5 (MCP/E2E). Strict order; each is a vertical slice with tests.
2. Parallelizable once M1 lands: `StateCache` logic vs `EventBus` logic (both pure, mockable) can be built concurrently before wiring into router.
3. `crates/abus` stub and CI scaffolding can be done in parallel with M1 (no dependency).

## 8. Risks / open questions

- `jsonschema` crate version churn vs Draft 2020-12 features used in `inputSchema` — pin version in workspace deps, add a compile-test with `$ref`/`enum`.
- Windows Named Pipe `tokio` API differences + SID-scoped pipe name `\\\\.\\pipe\\agentbus-<SID>-v1` — needs a Windows CI runner or at least a Windows dev check before M2 sign-off.
- `LinesCodec` 16 MB cap: verify oversized-frame behavior (disconnect + error, not silent truncation).
- `expectedStateRevisions` + LIFO-undo-superseded-on-human-edit interaction needs a dedicated M3+M4 joint test (human `origin: "human"` delta invalidates prior `actionId`s).
