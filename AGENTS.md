# AGENTS.md — AgentBus / A2G

## Repo state (read first)
- Spec-only repo. Tracked files are `AGENTS.md`, `specs/A2G-Protocol-and-AgentBus-Specification.md` (`0.2.0-draft`), and `specs/plan/agentbus_build_checklist.md`. No README, manifests, lockfiles, CI, or `opencode.json`.
- No implementation exists yet: no `crates/`, `packages/`, `schemas/`, `tests/`, Cargo workspace, or generated code. `cargo`/`npm` commands (e.g. `cargo test --workspace`, `cargo run -p abusd ...`) are aspirational and will fail until code lands.
- All five phases of the build checklist are unchecked — it is a roadmap, not progress.

## Source of truth
- The spec is the contract; prefer it over prose here. Its changelog lists the v0.1 → v0.2 changes. Before changing any wire field, verify naming, nullability, and semantics against §4–5.
- Section index: §2.2 `a2g://` addressing, §3 transports/framing, §4–5 schemas + JSON-RPC methods, §6 state (RFC 6902), §7 events, §8 visual/HITL/concurrency, §9 MCP, §10 windowing, §11 security, §12 error codes, §13 React SDK, §14 `abus` CLI (exact CLI commands and flags live there).

## Planned boundaries (target layout, not present yet)
- `crates/a2g-protocol`: canonical wire types, JSON-RPC envelopes, URI parser, error codes.
- `crates/abusd`: broker — IPC, router, app/instance registry, state cache, event bus, MCP bridge, security gatekeeper.
- `crates/abus`: developer CLI. `packages/core`: SDK + visual synchronizer. `packages/react`: `@agentbus/react` hooks.
- `schemas/` and `packages/core/src/generated/` are generated artifacts — never hand-edit.

## Non-negotiable invariants when implementing
- Wire types live only in `a2g-protocol`; project to TS/schema with `ts-rs`/`schemars`. Never redefine them in `abusd` or `packages/core`.
- Framing (§3.3): IPC/Named Pipes = compact UTF-8 NDJSON, one `0x0A`-terminated JSON-RPC object per message; WebSocket = one discrete UTF-8 text frame per object.
- Serialization (§8.3): FIFO per `canonicalInstanceUri` for `mutate`/`destructive` calls; `read` calls run concurrently. Human input during telegraph preempts with `-32010 HumanPreempted`.
- `tier: "destructive"` is always forced to `visualMode: "confirm"` + `surfacePolicy: "focus_and_raise"`, regardless of caller args (§11.2).
- `abusd --mcp-stdio`: stdin/stdout reserved for MCP JSON-RPC; all logs to stderr or files. Six core meta-tools are always mounted; `--expose-focused-tools` is opt-in (§9).
- Security (§3.2, §11): IPC uses kernel peer credentials; loopback WS requires the 256-bit session token AND an `Origin` allowlist (403 otherwise); emergency stop is `Ctrl+Alt+Shift+Escape` / `Cmd+Opt+Backspace`.
- Error codes are `-32001`…`-32010` (§12); v0.2 adds `-32009 StateRevisionConflict` and `-32010 HumanPreempted`.

## Workflow once code exists
- After any `a2g-protocol` change, regenerate artifacts (planned: `cargo run -p a2g-protocol --bin generate-artifacts`) and commit generated schemas/types in the same change; check drift with `git diff --exit-code schemas/ packages/core/src/generated/`.
- Every new RPC method or lifecycle event needs a unit test in `crates/a2g-protocol` and an NDJSON-framing integration test in `crates/abusd/tests/`.
