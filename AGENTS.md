# AGENTS.md — AgentBus / A2G

## Status
- Phases 1–6 and Phase 7 (Track A: Rust Native SDK, Track B: Tauri v2 Plugin, and Minimal Tauri reference app) are implemented and checked off in `specs/plan/agentbus_build_checklist.md`; Phase 7 Track C (Flutter SDK) and Phase 8 (Tray) are roadmap.
- Two independent Cargo workspaces + one pnpm workspace. Root gates never enter `apps/studio`, and CI (`.github/workflows/ci.yml`) has no Studio job — run Studio gates separately.
- No repo-level `opencode.json`, `CLAUDE.md`, or `.cursor/rules`; the only other AGENTS/CLAUDE files are the vendored Rune copies under `apps/studio/vendor-rune/`.

## Source of truth
- Source of truth: `specs/A2G-Protocol-and-AgentBus-Specification.md` (`0.3.0-draft`). Verify wire naming, nullability, and semantics there before changing fields; its changelog lists v0.1 → v0.2 → v0.3 deltas.
- Section index: §2.2 `a2g://` addressing, §3 transports/framing, §4–5 schemas + JSON-RPC methods, §6 state (RFC 6902), §7 events, §8 visual/HITL/concurrency, §9 MCP, §10 windowing, §11 cursor/locate/recording, §12 security, §13 error codes, §14 React SDK, §15 `abus` CLI (exact commands/flags).
- Wire types live only in `crates/a2g-protocol` (deliberately no tokio/OS deps). `abusd`, the CLI, and `packages/core` reuse them; never redefine them.

## Layout
- `crates/a2g-protocol` — canonical wire types, envelopes, URI parser, error codes.
- `crates/abusd` — broker: IPC/WS transports, router, registry, state cache, events, MCP bridges, security, Win32 windowing.
- `crates/abus` — developer CLI (`--socket`, `--json` are global flags).
- `crates/a2g-sdk-macros` & `crates/a2g-sdk` — native Rust SDK: `#[derive(A2gTool)]`, client, state diffing, undo registry, visual renderer hooks.
- `crates/tauri-plugin-agentbus` — official Tauri v2 plugin: webview DOM bridge, window management adapter, single authoritative connection multiplexing.
- `packages/core` — framework-agnostic client, state sync, visual synchronizer, Tauri DOM bridge; `packages/react` — hooks; `examples/timeline-demo` — Vite reference app; `examples/tauri-demo` — Tauri reference app.
- `apps/studio` — **isolated Cargo workspace** (own `Cargo.lock`, own `[patch.crates-io]` vendor table, `rust-lld` linker on MSVC): `studio-core` (no GPU: framing, store, schema forms, scenes) + `studio` (Rune GUI and headless `--list-scenes`/`--snap`/`--tree`/`--once` CLIs).
- `apps/studio/vendor-rune/` — verbatim copy of Rune's `vendor/*` at the rev in `vendor-rune/PIN`. Never edit; its `AGENTS.md`/`CLAUDE.md` belong to Rune.
- `schemas/` and `packages/core/src/generated/` are generated artifacts (schemars/ts-rs) — never hand-edit.

## Commands
Root gates, in CI order:
```powershell
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p a2g-protocol --bin generate-artifacts
git status --porcelain schemas/ packages/core/src/generated/   # must be empty
pnpm install --frozen-lockfile
pnpm -r typecheck
pnpm -r build
pnpm -r test
```
- CI's drift check uses `git diff --exit-code`, which ignores newly created artifact files; locally use `git status --porcelain` as above. Regenerate artifacts in the SAME commit as any `a2g-protocol` change.
- Focused Rust: `cargo test -p a2g-protocol`, `cargo test -p abusd --test e2e_ipc -- --nocapture` (main broker matrix), `cargo test -p abus --test cli_e2e`, `cargo test -p abusd --test window_engine` (tiling math, runs on every platform).
- Focused TS: `pnpm --filter @agentbus/core test`, or `pnpm --filter @agentbus/core exec vitest run src/client.test.ts`.
- Studio, from `apps/studio`: `cargo test`, `cargo fmt --check --all`, `cargo clippy --all-targets -- -D warnings`. First build fetches the pinned Rune git rev and compiles Rune/wgpu — slow and needs network.

## Gotchas
- `ws_auth` mutates `AGENTBUS_STATE_DIR` process-wide; if it flakes run `cargo test -p abusd --test ws_auth -- --test-threads=1`.
- `cli_e2e` drives the real `abus` binary while hosting the broker in-process; child commands must stay on `spawn_blocking` or the broker starves (existing pattern — keep it).
- Window RPCs are live only on Windows; elsewhere the stub returns `-32008` with an exact message. `real_ipc` uses a named pipe on Windows and a Unix socket elsewhere. Live window moves are operator smoke, never CI.
- `abusd` must never log to stdout — MCP stdio reserves stdout for JSON-RPC; tracing goes to stderr.
- MCP always mounts eight meta-tools (v0.3.0: 6 base + `agentbus_cursor_gesture` + `agentbus_recording`); Tier-2 `app_<slug>__<tool>` mirroring requires `--expose-focused-tools`.
- `cargo test` makes ts-rs write ignored `**/bindings/` files; the committed TS comes only from `generate-artifacts`.

## Runtime defaults / env
- IPC: `\\.\pipe\agentbus-<USERNAME>-v1` on Windows; otherwise `$XDG_RUNTIME_DIR/agentbus/abusd.sock` or `/tmp/agentbus-<uid>/abusd.sock`.
- WS `ws://127.0.0.1:4120/v1/a2g`; MCP HTTP `http://127.0.0.1:4121/mcp`. Loopback requires the bearer token AND an Origin allowlist.
- Token file: `$AGENTBUS_STATE_DIR/session.token`, else `$XDG_CONFIG_HOME/agentbus/session.token` or `~/.config/agentbus/session.token`.
- Env overrides used by tests/ops: `AGENTBUS_STATE_DIR` (audit/token/snapshots), `AGENTBUS_CONFIG_DIR` (`policy.toml`), `AGENTBUS_WS_PORT`, `AGENTBUS_MCP_PORT`, `AGENTBUS_NO_HOTKEY=1`.
- Demo: start `abusd`, then `pnpm --filter timeline-demo dev` with `VITE_A2G_TOKEN` from the token file.

## Invariants (non-negotiable)
- Framing (§3.3): IPC = compact UTF-8 NDJSON, one `0x0A`-terminated object; WS = one discrete UTF-8 text frame per object. IPC frames are capped at 16 MB (`MAX_LINE_LEN`); oversized frames disconnect.
- Serialization (§8.3): FIFO per `canonicalInstanceUri` for `mutate`/`destructive`; `read` calls run concurrently. Human input during telegraph preempts with `-32010 HumanPreempted`.
- `tier: "destructive"` is always forced to `visualMode: "confirm"` + `surfacePolicy: "focus_and_raise"`, regardless of caller args (§11.2).
- Error codes are `-32001`…`-32011` (§13); v0.2 added `-32009 StateRevisionConflict` and `-32010 HumanPreempted`; v0.3 added `-32011 RecordingFailed`.
- Emergency stop freezes the broker and cancels in-flight calls with `-32007`; CLI `abus stop`/`resume` share that path.
- Every new RPC method or lifecycle event needs a unit test in `crates/a2g-protocol` and an NDJSON-framing integration test in `crates/abusd/tests/`.

## Where to read more
- `specs/plan/docs/testing-guide.md` — per-test expectations, layer-by-layer commands, failure decoding.
- `specs/plan/docs/17-studio.md` — Studio operator manual; docs `15`/`16` cover window/workspace runbooks.
