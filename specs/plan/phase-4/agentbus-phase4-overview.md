# Phase 4 Overview — Hardening `abusd` for Daily Use (Security, E-Stop, Audit, MCP HTTP)

## Goal
Harden the Phase 3 broker for real-world daily use before Phase 5 OS window management.
Deliver: declarative policy enforcement (`-32006`), a global Emergency Stop
(`-32007`) with freeze/resume, an append-only structured audit trail with CLI
inspection, and a complete Northbound MCP surface (Streamable HTTP on
`:4121/mcp` + Tier-2 dynamic focused-app tools behind `--expose-focused-tools`).

Out of scope: Phase 5 tiling/snapping/topology, remote (non-loopback) exposure,
multi-user ACLs, encrypted audit, MCP auth beyond the existing session token +
Origin allowlist.

## Prerequisites (verify before M4.1)
- Phase 3 done and green: WS transport (`crates/abusd/src/transport/ws.rs`),
  `@agentbus/core` + `@agentbus/react`, timeline-demo, 107 Rust + 28 core + 7
  react tests, `fmt` + `clippy -D warnings` clean.
- Spec source of truth: `specs/A2G-Protocol-and-AgentBus-Specification.md`
  v0.2.0-draft — §3 transports, §5 invoke/undo/cancel, §7 events, §8.3 FIFO,
  §9 MCP (6 meta-tools, Tier-2 opt-in), §11 security, §12 errors
  (`-32006 PermissionDenied`, `-32007 EmergencyStop` — confirm numbers against
  §12 before coding), §14 `abus` CLI.
- Existing code to reuse (do not reinvent):
  - `crates/abusd/src/broker/mod.rs`: `Broker` (`registry`, `senders`,
    `pending_invokes`, `instance_locks`, `audit_path: Option<PathBuf>`,
    sync `Broker::audit()`), `resolve_target`, `validate_arguments`.
  - `crates/abusd/src/broker/router.rs`: `invoke()` (~line 709),
    `a2g.tool.cancel` (~line 520), `on_disconnect` owner-checked purge,
    `pending_invokes.remove` response path.
  - `crates/abusd/src/broker/policy.rs`: `escalate()` (destructive ⇒
    `confirm` + `focus_and_raise`, never downgradable).
  - `crates/abusd/src/mcp/mod.rs` + `tools.rs`: stdio bridge
    (`run_stdio`, `handle_mcp_line`, `meta_tools()`, `call_tool` with
    in-process validation + escalation mirror).
  - `crates/abusd/src/server.rs`: `heartbeat_line`, `sweep_once`,
    `spawn_liveness_sweep`; `crates/abusd/src/transport/ws.rs`: token +
    Origin auth (`ensure_token`, `is_origin_allowed`).
  - `crates/abusd/src/main.rs`: clap `Args` (`--mcp-stdio`, `--ws-port`,
    `--ws-token`, `--socket-path`); `crates/abus/src/cli.rs` + `commands/`
    (`apps`, `call`, `undo`, `events`, `daemon status`, Phase 5 stubs).
  - Workspace root `Cargo.toml`: `axum 0.7`, `tokio full`, `dashmap`,
    `directories`, `globset` (reuse for tool globs), `tracing`.

## Scope (5 milestones, in build order)
1. **M4.1 — Structured Audit Trail** (`agentbus-phase4-m1-audit-trail.md`)
   Async `AuditLogger` → `~/.local/state/agentbus/audit.jsonl`, 20 MB rotation,
   `abus audit tail`.
2. **M4.2 — Policy Engine** (`agentbus-phase4-m2-policy-engine.md`)
   `~/.config/agentbus/policy.toml`, `(agentId, appId, toolGlob, tier)` matcher,
   `allow | deny (-32006) | require_confirm`, live reload, destructive floor.
3. **M4.3 — Global Emergency Stop & Broker Freeze**
   (`agentbus-phase4-m3-emergency-stop.md`) `global-hotkey` thread,
   `EMERGENCY_FROZEN`, cancel in-flight with `-32007`, pause EventBus,
   `abus stop` / `abus resume`.
4. **M4.4 — MCP Streamable HTTP + Tier-2 Focused Tools**
   (`agentbus-phase4-m4-mcp-http-focused-tools.md`) shared dispatcher,
   `POST/GET /mcp` on `127.0.0.1:4121`, `--expose-focused-tools`,
   `app_<slug>__<tool>` + `list_changed`.
5. **M4.5 — Integration Tests & Verification**
   (`agentbus-phase4-m5-security-mcp-integration.md`)
   `security_and_mcp.rs`, full gates, live smoke, checklist + docs updates.

## Dependency DAG
```
M4.1 (audit writer + tail; nothing depends on it yet)
  → M4.2 (policy denials emit audit records; needs M4.1 event schema)
  → M4.3 (freeze/cancel/resume emit audit records; needs M4.1; checks policy bypass rules)
  → M4.4 (HTTP + Tier-2 calls pass through policy + audit; needs M4.1+M4.2)
    → M4.5 (integration over all of the above)
```
- M4.1 and M4.2-skeleton (TOML schema + matcher, no router wiring) can start in
  parallel; router wiring waits for the audit event schema to freeze.
- Do NOT start M4.4 HTTP work before the shared MCP dispatcher refactor lands —
  otherwise stdio and HTTP drift.
- E-stop hotkey thread (M4.3) is isolatable behind `--no-hotkey` and can be
  stubbed early so CI never blocks on OS hooks.

## Crates & Libraries (frozen for Phase 4 — additions only)
| Crate | Use | Notes |
|---|---|---|
| `global-hotkey` | OS hotkey (`Ctrl+Alt+Shift+Escape` Win/Linux, `Cmd+Opt+Backspace` macOS) | Dedicated OS thread + `tokio::sync::mpsc` into broker; `--no-hotkey` for headless CI |
| `toml` | Parse `policy.toml` | Serde-derived config structs |
| `chrono` (preferred over `time`) | RFC 3339 timestamps in audit records | `Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)` |
| `axum` (already present) | Serve `:4121/mcp` | Reuse WS token + Origin helpers; new port flag |
| `tokio-stream` | SSE response streaming for `GET /mcp` | Bounded; only for `list_changed` + progress |
| `globset` (already present) | `toolGlob` matching in policy rules | No new glob crate |

## Target Tree (new / changed files)
```
crates/abusd/src/
├── security/
│   ├── mod.rs               # NEW: re-exports policy/audit/emergency_stop
│   ├── policy.rs            # EXPAND: policy.toml loader, matcher, -32006
│   ├── audit.rs             # NEW: async AuditLogger, rotation, event schema
│   └── emergency_stop.rs    # NEW: hotkey thread + freeze/abort/resume
├── mcp/
│   ├── mod.rs               # REFACTOR: shared dispatcher for stdio + HTTP
│   ├── http.rs              # NEW: Streamable HTTP on 127.0.0.1:4121/mcp
│   └── focused_tools.rs     # NEW: Tier-2 mirroring + list_changed
└── broker/
    ├── mod.rs               # ADD: frozen flag, policy/audit handles
    └── router.rs            # HOOK: policy check, frozen check, audit emits
crates/abus/src/
├── cli.rs                   # ADD: Audit + Stop/Resume + reload-policy arms
└── commands/
    ├── audit.rs             # NEW: `abus audit tail [--limit N] [--agent id] [--json]`
    └── emergency.rs         # NEW: `abus stop` / `abus resume`
crates/abusd/tests/
└── security_and_mcp.rs      # NEW: M4.5 integration (policy/e-stop/HTTP/Tier-2)
```

## Invariants (carry over + new)
- Wire types live only in `a2g-protocol`; never redefine in `abusd`/`abus`.
- `destructive` always forces `confirm` + `focus_and_raise` (§11.2) — policy can
  only escalate, never downgrade to `fast` (M4.2 test pins this).
- IPC stays NDJSON `0x0A`; WS stays one text frame per object; MCP HTTP is
  JSON-RPC over `POST /mcp` (+ SSE on `GET /mcp`), never multiplexed with WS.
- Loopback-only: WS `:4120` and MCP `:4121` bind `127.0.0.1`; same bearer token
  + Origin allowlist on both; missing Origin allowed (native clients).
- `abusd --mcp-stdio`: stdin/stdout reserved for MCP; all logs to stderr.
- Errors stay in `-32001…-32010` (§12); verify `-32006`/`-32007` codes before use.
- FIFO per `canonicalInstanceUri` for `mutate`/`destructive`; `read` concurrent.
- While frozen, new `a2g.tool.invoke` returns `-32007` immediately — no queueing.

## Test Gates (must all stay green after every milestone)
- `cargo test --workspace` (incl. new `security_and_mcp.rs`; hotkey disabled in
  CI via `--no-hotkey` / env).
- `cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- Live smoke (M4.5): `abusd --expose-focused-tools` + timeline-demo →
  `abus call` → hotkey → `-32007` + `abus audit tail` trace → `abus resume` →
  calls work → `tools/list` on `:4121/mcp` shows `app_*__timeline.seek`.
- Codegen drift: `git diff --exit-code schemas/ packages/core/src/generated/`
  after any protocol change (no protocol change expected in Phase 4).

## Risks & Mitigations
- `global-hotkey` needs an OS event loop (Win/macOS) → dedicated thread, never
  block Tokio; `--no-hotkey` fallback; integration test drives the RPC path,
  not the physical key.
- Sync `Broker::audit()` currently does blocking `std::fs` appends on the
  routing path → M4.1 replaces with bounded `mpsc` + background writer; router
  only `try_send`s (drop-with-counter on full, never stall).
- Audit disk growth → 20 MB size rotation (`audit.jsonl` → `audit.jsonl.1`);
  document retention (single backup) explicitly.
- Policy file absent/corrupt → default to current spec behavior (read allow,
  mutate telegraph, destructive confirm+raise); corrupt file logs warning and
  keeps last-good rules, never crashes the broker.
- HTTP + stdio dispatcher drift → single `dispatch_mcp()` function; both
  transports are thin framing adapters (M4.4 refactor first, features second).
- Focused-tool name collisions across apps (`timeline.seek` in two apps) →
  namespaced `app_<slug>__<tool>` + slug collision suffix; Tier-2 is opt-in.

## Done Definition
- All M4.1–M4.5 acceptance checklists pass.
- `specs/plan/agentbus_build_checklist.md` Phase 4 boxes checked (build agent
  updates that file — out of scope for this plan).
- Operator docs added/updated (`audit`, `policy`, `emergency-stop`, MCP HTTP —
  exact doc paths chosen by build agent under `specs/plan/docs/`) + testing-guide
  counts updated.
- Commit when green; working tree clean.
