# Milestone 1.2 — Cross-Platform NDJSON IPC Transport

**Goal:** Unified async stream of `RpcMessage`s over local IPC with liveness.
**Spec refs:** §§3.1, 3.3, 3.4, 11.1. Defer §3.2 WS to Phase 4.

## Tasks

1. **`transport/mod.rs` — `Connection` trait**
   - Abstract over `SplitSink<String> + Stream<Item=String>` so a future loopback-WS transport (§3.2) plugs in without router changes.
   - Message type: raw `String` line in, `String` line out; JSON parsing happens one layer up (keeps framing errors distinct from RPC errors).

2. **`transport/ipc_unix.rs` + `ipc_win.rs`**
   - Linux: `$XDG_RUNTIME_DIR/agentbus/abusd.sock`, fallback `/tmp/agentbus-<uid>/abusd.sock`, dir `0700` / socket `0600` (via `directories` + `std::os::unix`).
   - macOS: `~/Library/Application Support/agentbus/abusd.sock`, `0600`.
   - Windows: `\\.\pipe\agentbus-<SID>-v1` via `tokio::net::windows::named_pipe::ServerOptions`, user-SID ACL; loop recreating next pipe instance immediately after each client connects.
   - `#[cfg(unix)]` / `#[cfg(windows)]` gating; peer attestation hooks stubbed here, enforced in M3 (`SO_PEERCRED`/`LOCAL_PEERCRED` via `nix`, `GetNamedPipeClientProcessId` via `windows`).

3. **NDJSON framing**
   - `tokio_util::codec::Framed` + `LinesCodec::new_with_max_length(16*1024*1024)` per stream.
   - Compact UTF-8 JSON, single `0x0A` terminator, no embedded unescaped newlines. Oversized frame → disconnect + log (never silent truncation; add explicit test).

4. **Heartbeat / liveness**
   - `a2g.session.ping` every `10_000ms`; `5_000ms` response timeout.
   - On timeout or socket EOF: mark instance disconnected, purge tools from discovery, fail pending calls with `-32005 InstanceDisconnected`, broadcast `a2g://<app>/<instance>/events/session.disconnected` (payload for M3/M4 to consume).

5. **`main.rs` lifecycle**
   - Flags: `--socket-path`, `--ws-port` (parsed but WS listener deferred with a `tracing::warn!` stub — prevents flag drift with spec §14), `--mcp-stdio` (wired in M5).
   - Graceful shutdown on `tokio::signal` (Ctrl-C); `tracing_subscriber` logging to stderr.

## Acceptance criteria

- [ ] Two mock clients can connect over IPC simultaneously, exchange NDJSON RPC, and survive ping/pong for 60s.
- [ ] Killing one client EOF triggers `-32005` failure of its pending calls + `session.disconnected` broadcast within ~5s.
- [ ] 16 MB+ single line does not OOM the daemon (disconnects cleanly).
- [ ] Compiles on Windows + Unix (conditional modules); Windows pipe name exactly `\\.\pipe\agentbus-<SID>-v1`.

## Tests to write

- `abusd/tests/ipc_framing.rs`: two clients, split/join lines, max-length rejection, ping-timeout eviction with shortened timers (feature-gated test timeouts, not the production 10s/5s).
