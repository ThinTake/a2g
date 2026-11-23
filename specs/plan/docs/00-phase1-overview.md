# Phase 1 Operator Overview — Protocol & Core Broker

**Status: implemented.** Workspace builds, `cargo test --workspace` green (77 tests),
`cargo clippy --all-targets -- -D warnings` clean, `cargo fmt --check` clean.

## What was built

| Crate | Contents |
|---|---|
| `crates/a2g-protocol` | Pure wire types: `A2gUri` + wildcard matching, JSON-RPC 2.0 envelopes, all §4 schemas, typed §5–7 payloads, window schemas, error codes `-32001…-32010`, `generate-artifacts` bin |
| `crates/abusd` | Broker daemon: IPC transport (Unix socket + Windows Named Pipe), NDJSON framing (16 MB cap), heartbeat/liveness, `AppRegistry` + `@focused`, `capabilities.patch`, `tool.invoke/undo/cancel` routing with per-instance FIFO + `inputSchema` validation + destructive escalation, LIFO undo, `StateCache` + `snapshot` resync, `EventBus` glob + debounce + dispatch, `--mcp-stdio` / `mcp` bridge with the 6 Tier-1 meta-tools |
| `crates/abus` | Full CLI (`apps ls`, `inspect [--schema]`, `state read`, `call [--args,@file,-]`, `undo`, `events tail`, `daemon status`, `window snap`, `workspace tile/restore`). Cross-platform NDJSON client, `--json`/`--socket` globals, exit codes 0/1/2. |
| `schemas/` + `packages/core/src/generated/` | GENERATED — `schemars` JSON Schema (Draft 2020-12) + `ts-rs` TypeScript. Never hand-edit; regenerate via `cargo run -p a2g-protocol --bin generate-artifacts`. |

## Milestone → code map

- M1 protocol → `crates/a2g-protocol/src/{uri,rpc,manifest,methods,window,state,error}.rs`, tests `uri_tests.rs` / `schema_tests.rs`
- M2 transport → `crates/abusd/src/{transport/,server.rs}`, tests `ipc_framing.rs` / `real_ipc.rs`
- M3 registry/routing → `broker/{registry,router,policy,undo}.rs`, covered by `e2e_ipc.rs` steps 1–2, 5–10
- M4 state/events → `broker/{state_cache,events}.rs`, covered by `e2e_ipc.rs` steps 3–4, 11–13
- M5 MCP/E2E → `mcp/{mod,tools}.rs`, tests `e2e_ipc.rs` / `mcp_smoke.rs` / `real_ipc.rs`, CI `.github/workflows/ci.yml`

## Known Phase 1 deviations (all deferred with tests/docs, none silent)

1. **Peer attestation is stubbed.** IPC connections are labeled `attested_local` and the
   manifest `pid` is accepted as `verifiedPid`. Kernel checks (`SO_PEERCRED` /
   `GetNamedPipeClientProcessId`) land in Phase 4. The registry already stores
   `verifiedPid`/`trustTier` and rejects `unattested_ws` claims, so the hook is ready.
2. **Windows pipe is username-scoped, not SID-scoped.** Default is
   `\\.\pipe\agentbus-<USERNAME>-v1` instead of the spec's `agentbus-<SID>-v1`.
   Same isolation intent on a single-user dev machine; SID lookup is a Phase 4 task.
   Pass `--socket-path` to override per test run.
3. **Loopback WebSocket deferred.** `--ws-port` is parsed but only warns; the WS
   listener (token + `Origin` allowlist) is Phase 4. The `Connection` abstraction in
   `server.rs` is transport-generic so WS plugs in without router changes.
4. **`agentbus_call_tool` / `agentbus_undo_action` over MCP are validating,
   not executing.** The embedded MCP bridge shares the registry/state cache and
   returns identical validation errors (`-32001/-32005/-32009`), but the live GUI
   round-trip only happens over `a2g.tool.invoke` IPC. The deferred shape is
   `{"deferred": true, "reason": ...}` — agents never see a fake success.
   Full executing MCP calls + `--expose-focused-tools` are Phase 5.
5. **`agentbus_arrange_workspace` is a stub** returning
   `{"deferred": true, "phase": "Phase 5"}`. Tiling math is Phase 5.

## Quick verify (PowerShell)

```powershell
cargo test --workspace          # 77 tests, all green
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --check
cargo run -p a2g-protocol --bin generate-artifacts
git status --porcelain schemas/ packages/core/src/generated/   # must be empty after regen (no drift)
```

See `testing-guide.md` for the full manual test cookbook.
