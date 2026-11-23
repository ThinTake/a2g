# Phase 3 M3.1 — `abusd` Loopback WebSocket Transport

## Objective
Add `ws://127.0.0.1:4120/v1/a2g` to `abusd` so browser/webview apps behave identically to IPC apps, with per-session bearer token + Origin allowlist (§3.2, §11).

## Pre-checks
- Confirm `crates/abusd/src/transport/` exists (ipc.rs expected); `ws.rs` absent.
- Confirm no WS listener already bound; `--help` shows no `--ws-port`.
- Read spec §3.2 + §11 for auth semantics before coding.

## Tasks
### 1. Deps (`crates/abusd/Cargo.toml`)
- Add `axum = { version = "0.7", features = ["ws"] }`, `rand = "0.8"`, `hex = "0.4"`.
- `cargo fetch` to pin; update `Cargo.lock` in same change.

### 2. Token lifecycle (`transport/ws.rs` + `token_store` helper)
- On startup: `rand::thread_rng().fill_bytes(&mut [u8;32])` → hex-encode.
- Write to `~/.config/agentbus/session.token` (respect `XDG_CONFIG_HOME` / `AGENTBUS_STATE_DIR` override for tests):
  - Unix: `0600` (`std::os::unix::fs::OpenOptionsExt::mode(0o600)`).
  - Windows: user-only ACL (document `icacls` equivalent; minimal: create with no inherited perms — note deviation if stubbed).
- Overwrite atomically (write tmp + rename). Print path on startup (stderr, never stdout when `--mcp-stdio`).
- CLI: `--ws-port <u16>` (default `4120`), `--ws-token <hex>` (dev override, warns), env `AGENTBUS_WS_PORT` overrides default. `--ws-bind` NOT exposed (hard-code `127.0.0.1`).

### 3. Server + auth
- Bind `127.0.0.1:{port}`, route `GET /v1/a2g` → WS upgrade only.
- Upgrade guards (reject before upgrade):
  - Auth: `Authorization: Bearer <token>` **OR** `Sec-WebSocket-Protocol: a2g.v1, token.<token>` (parse subprotocol list; echo `a2g.v1` on accept). Missing/invalid → `401` with `WWW-Authenticate: Bearer`.
  - Origin: allow if missing (native clients) OR host in `{localhost, 127.0.0.1, [::1], tauri://localhost, app://-}` (spec §11 allowlist). Parse via `Origin` header URL host; disallowed → `403`. Log attempted origin (audit).
- Each accepted socket: `opcode 0x1` UTF-8 text frame → existing broker connection loop (`broker::handle_connection`), tagged `trust: WebSocket` for audit logs. Binary frames → protocol error close. One JSON-RPC object per message (same framing as IPC NDJSON but per-frame).
- Heartbeat: respond to `a2g.session.ping`; idle timeout 60s → close with `1001`.
- Shutdown: `tokio::select!` on Ctrl+C; drain sockets 5s.

### 4. Wiring (`main.rs` / `lib.rs` / `broker/router.rs`)
- Spawn WS server as `tokio::spawn` alongside IPC listener; share `Router`/`AppRegistry` via `Arc`.
- No new wire methods; `a2g.session.register` over WS must hit same handler as IPC.
- Audit log includes `transport: "ws"`, peer `127.0.0.1:port`, `origin`.

### 5. Tests (`crates/abusd/tests/ws_auth.rs` — NEW)
- Harness: ephemeral port (`0` → discovered), temp state dir (`tempfile`), isolated `abusd` process or in-process server.
- Matrix:
  1. No token → `401`.
  2. Wrong token (both header + subprotocol variants) → `401`.
  3. Valid token + disallowed `Origin: https://evil.example` → `403`.
  4. Valid token + allowed `Origin: http://localhost:5173` → upgrade OK → `a2g.session.register` succeeds → `a2g.apps.list` works.
  5. Valid token + missing Origin + `Sec-WebSocket-Protocol` auth → succeeds (native-client path).
  6. `tauri://localhost` and `app://-` origins succeed.
- Use `tokio-tungstenite` client in tests; never block runtime (Phase-2 `spawn_blocking` lesson for child procs).
- Also unit-test `parse_subprotocol_token()` and `is_origin_allowed()` pure fns.

## Acceptance
- `cargo test -p abusd --test ws_auth` 7/7 green.
- Manual: `abusd --ws-port 4120 &`, `curl -i -H "Connection: Upgrade" …` without token → 401; with token file contents → 101.
- `abus --socket ws://…` NOT required yet (abus stays IPC in Phase 3); WS verified via TS client in M3.2.
- `fmt` + `clippy -D warnings` clean.

## Risks
- Windows ACL API complexity → timebox; if full ACL too costly, document stub + file hidden attribute, file follow-up issue.
- Port clash in CI (`4120` busy) → tests must use ephemeral ports; `--ws-port 0` means "pick free and print".

## Handoff to M3.2
- Expose test helper: `start_ws_test_server() -> (url, token)` for TS integration / Rust E2E reuse.
- Document token path + subprotocol string in `specs/plan/docs/07-ws-transport.md` (M3.5 writes it, but capture notes now).
