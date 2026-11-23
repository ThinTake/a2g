# 02 — IPC transport: endpoints, framing, liveness

Code: `crates/abusd/src/transport/`, `crates/abusd/src/server.rs`. Spec §§3.1, 3.3, 3.4.

## Endpoints

| Platform | Default | Override |
|---|---|---|
| Linux | `$XDG_RUNTIME_DIR/agentbus/abusd.sock`, fallback `/tmp/agentbus-<uid>/abusd.sock` (dir `0700`, sock `0600`) | `--socket-path <path>` |
| macOS | `~/Library/Application Support/agentbus/abusd.sock` (`0600`) | `--socket-path <path>` |
| Windows | `\\.\pipe\agentbus-<USERNAME>-v1` (username-scoped; SID-scoping is Phase 4) | `--socket-path <pipe-name>` (tests use `\\.\pipe\agentbus-test-<pid>-v1`) |

Loopback WebSocket (`ws://127.0.0.1:4120`) is **parsed but not served** in Phase 1
(`--ws-port` warns and continues). Token + `Origin` allowlist is Phase 4 work.

## Framing (§3.3)

- IPC = **NDJSON**: one compact UTF-8 JSON-RPC object per line, terminated by `0x0A`.
  No embedded unescaped newlines (`serde_json::to_string` guarantees this).
- `LinesCodec::new_with_max_length(16 * 1024 * 1024)` — a >16 MB frame is a framing
  error: the connection is dropped with a warning, never truncated, never OOMs.
  See `ipc_framing.rs::lines_codec_rejects_oversize_frame`.
- WebSocket (Phase 4) = one UTF-8 text frame per object; the `server::handle_stream`
  function is generic over `AsyncRead + AsyncWrite` so WS plugs in without changes.

## Liveness (§3.4)

- The broker sends `a2g.session.ping` (notification) every `ping_interval` (default 10 s).
- Any inbound line refreshes `last_seen[conn]`; a background sweep every 5 s drops
  connections silent for more than `3 × ping_timeout` (default 15 s) and runs the
  full disconnect path: purge registry, fail pending calls with `-32005`, broadcast
  `a2g://<app>/<instance>/events/session.disconnected` to matching subscribers.
- A direct `a2g.session.ping` *request* gets `{"ok": true}` (used by the real-socket test).

## Connection lifecycle (`server.rs`)

Accept → assign `conn-<8hex>` → register sender + `last_seen` → split framed
transport into reader/writer tasks → reader feeds `broker::router::handle_line` →
on EOF/framing-error/timeout run `on_disconnect`.

`handle_line` classifies by shape: `{method,id}` = request (spawned per-request so a
slow invoke never blocks its connection), `{method}` only = notification (handled
inline), `{id}` only = response (correlation lookup).

## How to test

```powershell
cargo test -p abusd --test ipc_framing   # 16 MB cap, compactness, ping shape
cargo test -p abusd --test real_ipc      # real socket/pipe: register + ping round-trip
# Manual: start daemon, then send one NDJSON line over the pipe (PowerShell + python):
cargo run -p abusd -- --socket-path '\\.\pipe\agentbus-manual-v1'
# In another shell, use the python probe in testing-guide.md
```
