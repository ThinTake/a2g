# 07 — Loopback WebSocket Transport: how it works and how to test it

Source: `crates/abusd/src/transport/ws.rs`, `crates/abusd/src/main.rs`. Spec: §3.2, §3.3, §11.

Status: **implemented (Phase 3 M3.1)**. `cargo test -p abusd --test ws_auth` green (8 tests).

## What was built

| Piece | File | Contents |
|---|---|---|
| WS server | `transport/ws.rs` | `axum` 0.7 WS on `127.0.0.1:<port>/v1/a2g`, Bearer OR `Sec-WebSocket-Protocol: a2g.v1, token.<hex>` auth, Origin allowlist, per-frame bridge into `broker::router::handle_line` |
| Token lifecycle | `transport/ws.rs` `token_path/ensure_token/write_token_file` | 32 random bytes → 64 hex chars; `~/.config/agentbus/session.token` (`AGENTBUS_STATE_DIR`, `XDG_CONFIG_HOME` overrides); Unix `0600`, atomic tmp+rename |
| CLI wiring | `src/main.rs` | `--ws-port` (default 4120, `AGENTBUS_WS_PORT` wins, `0` = ephemeral), `--ws-token` dev override (warns); WS spawns alongside IPC; token path + `ws://…/v1/a2g` printed to stderr |
| Auth helpers | `ws.rs` | `is_origin_allowed`, `parse_subprotocol_token`, `bearer_matches` (all unit-tested) |
| Tests | `tests/ws_auth.rs` | 401/403/register matrix over real TCP + `tokio-tungstenite` |

## Contract

```
ws://127.0.0.1:4120/v1/a2g
Authorization: Bearer <64-hex>            # OR
Sec-WebSocket-Protocol: a2g.v1, token.<64-hex>   # browser path (server echoes a2g.v1)
Origin: http://localhost:5173 | tauri://localhost | app://- | (missing)
```

- Missing/empty `Origin` allowed (native WS clients send none). Otherwise host must be `localhost`, `127.0.0.1`, `[::1]`, or scheme `app://`. Anything else → `403`. Missing/invalid token → `401` + `WWW-Authenticate: Bearer`.
- Framing: one JSON-RPC object per UTF-8 text frame (`opcode 0x1`). Binary frames close. Same `handle_line` as IPC, tagged `WebSocket` in audit logs.
- Heartbeat: `a2g.session.ping` is sent as a REQUEST with an incrementing `hb-N` id (same as IPC — see `server::heartbeat_line`). The SDK answers `{ok:true}`; that answer is the inbound traffic that refreshes liveness. Notification-shaped pings were dropped by routers, letting quiet tabs look dead ~15s after their last message (`liveness.rs` pins this).
- Trust tier: WS registers as `unattested_ws` path (Phase 4 hardens `appId` claim checks; Phase 3 already routes identically).

## Origin allowlist (exact)

Allow: none, `""`, `http://localhost:*`, `http://127.0.0.1:*`, `http://[::1]:*`, `tauri://localhost`, `app://-` (any `app://…`).
Deny: `https://evil.example`, `https://localhost.evil.com`, any non-loopback host.

## Manual smoke (PowerShell, isolated token dir)

```powershell
$env:AGENTBUS_STATE_DIR="$env:TEMP\agentbus-manual-ws"
cargo run -p abusd -- --ws-port 4121
# stderr prints: agentbus session token: ...\session.token (port 4121)
#                agentbus WS: ws://127.0.0.1:4121/v1/a2g
$tok = (Get-Content "$env:AGENTBUS_STATE_DIR\session.token").Trim()
# 401 without token (expect HTTP 401):
# use a WS client; curl cannot do WS upgrade cleanly — use the ws_auth test as reference.
# Valid path is exercised by the TS SDK (M3.2) and timeline-demo (M3.5).
```

## Test map

| Test | Proves |
|---|---|
| `origin_allowlist_matrix` | allow/deny table incl. `tauri://`, `app://`, IPv6 |
| `subprotocol_and_bearer_helpers` | `token.<hex>` parse, Bearer exact match |
| `ws_no_token_rejected_401` / `ws_wrong_token_rejected_401` | both auth paths reject |
| `ws_disallowed_origin_rejected_403` | evil origin rejected even with valid token |
| `ws_valid_bearer_plus_origin_registers` | `register` + `apps.list` over WS identical to IPC |
| `ws_subprotocol_auth_without_origin_succeeds` | native-client path + `a2g.v1` echo + ping round-trip |
| `ws_tauri_and_app_origins_succeed` | webview schemes pass |

## Deviations

1. Windows token ACL is best-effort (file created without world-readable sharing; explicit user-only ACL defers to Phase 4). Unix `0600` + `0700` parent enforced and tested via temp dirs.
2. `--ws-bind` not exposed (hard-coded `127.0.0.1`); binding to any other interface is rejected by design.
