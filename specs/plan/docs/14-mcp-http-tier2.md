# 14 — MCP Streamable HTTP & Tier-2 focused-app tools

Code: `crates/abusd/src/mcp/{mod,http,focused_tools,tools}.rs`. Spec §9.

## Transports (one shared dispatcher)

`dispatch_mcp()` is the single implementation behind both transports —
stdio framing and HTTP are thin adapters, so `tools/list` payloads are
identical. MCP `tools/call` is **deferred** on both (validates + enforces
policy, returns `{deferred: true, …}` — live execution still goes over
`a2g.tool.invoke` on IPC/WS).

| Transport | Endpoint | Auth |
|---|---|---|
| stdio | `abusd --mcp-stdio` (stdout = JSON-RPC, logs → stderr) | none (local pipe) |
| Streamable HTTP | `POST http://127.0.0.1:4121/mcp`, `GET http://127.0.0.1:4121/mcp` (SSE) | `Authorization: Bearer <token>` (same session token as WS) + WS Origin allowlist; `401`/`403` on failure; missing `Origin` allowed |

- Flags: `--mcp-http-port <default 4121>` (`AGENTBUS_MCP_PORT` wins),
  `--expose-focused-tools` (opt-in Tier-2, default off).
- `POST` accepts one JSON-RPC object (batches → `-32600`); notifications
  (no `id`) return `202 Accepted` with no body.
- `GET` is an SSE stream of `notifications/tools/list_changed`
  (`data: {"jsonrpc":"2.0","method":"notifications/tools/list_changed",…}`),
  keep-alive comments every 15 s. No `Mcp-Session-Id` bookkeeping in Phase 4
  (stateless; a client-sent id is echoed back, never required).

```powershell
# tools/list over HTTP (same 6 meta-tools as stdio when Tier-2 is off)
$tok = (Get-Content $env:USERPROFILE\.config\agentbus\session.token).Trim()
Invoke-RestMethod -Uri http://127.0.0.1:4121/mcp -Method Post `
  -Headers @{Authorization="Bearer $tok"} -ContentType 'application/json' `
  -Body '{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}'
```

## Tier-2: dynamic focused-app tools (`--expose-focused-tools`)

When on, the `@focused` instance of **every** app gets its mounted tools
mirrored as native top-level MCP tools:

- Name: `app_<slug>__<tool_name>`, `slug` = lowercased app id,
  non-alphanumerics → `_`, max 32 chars, `__<n>` suffix on collision
  (e.g. `app_studio_j2v_editor__timeline.seek`).
- Description: `[appId/instanceId] <original description>`; `inputSchema`
  passed through untouched.
- `tools/list` = 6 meta-tools first, then projections sorted by name.
- `tools/call app_<slug>__<tool>` re-resolves focus **at call time** and runs
  the same validation + policy + escalation as `agentbus_call_tool`:
  unknown/stale slug → `-32005` (with `data.slug`); denied → `-32006`;
  flag off + Tier-2 name → `-32601` hint to restart with the flag.
- Only the current focused instance per app id is projected; unfocused apps
  never leak. Names are dynamic — clients must handle `list_changed`, never
  hardcode.
- `notifications/tools/list_changed` is fanned out to SSE clients on:
  focused registration, `window.focus_changed`, and capability patches that
  change the tool set. (Stdio has no server→client channel: stdio clients
  must re-`tools/list`.)

## How to test

```powershell
cargo test -p abusd --test security_and_mcp mcp_http     # 401/403 matrix + stdio parity
cargo test -p abusd --test security_and_mcp tier2        # mirroring, calls, deny, SSE
```
