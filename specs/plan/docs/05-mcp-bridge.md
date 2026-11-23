# 05 — MCP bridge (`abusd --mcp-stdio`, `abusd mcp`)

Code: `crates/abusd/src/mcp/{mod,tools}.rs`. Spec §9.1.

## Running it

```powershell
# Build once
cargo build -p abusd

# MCP stdio mode (stdin/stdout = MCP JSON-RPC; ALL logs go to stderr)
./target/debug/abusd --mcp-stdio
# or equivalently
./target/debug/abusd mcp
```

Both entrypoints start the same embedded bridge in Phase 1 (it shares the
registry/state cache with the broker process). The multi-agent shared-daemon mode
(bridge dials an already-running `abusd` over IPC, auto-spawning it) is the
Phase 2/4 hardening item — the protocol surface is already stable so agents won't
need to change.

## Handshake (minimal, stdio-friendly)

- `initialize` → `{protocolVersion: "2024-11-05", capabilities: {tools: {listChanged: true}}, serverInfo: {name: "agentbus", version: "0.2.0"}}`
- `notifications/initialized` → no reply (correct MCP notification behavior).
- Unknown methods → JSON-RPC `-32601`. Malformed lines → `-32700` (never crashes).

## The 6 Tier-1 tools (exact names)

| Tool | What it does in Phase 1 |
|---|---|
| `agentbus_list_apps` | live registry: `instanceUri`, `trustTier`, pid, title, focus, tool/state/event counts |
| `agentbus_inspect_app` | full schemas for one view (`instanceUri` or `appId`); unknown → `-32005` |
| `agentbus_call_tool` | **validates, does not execute**: same `resolve → -32001/-32005`, `expectedStateRevisions → -32009`, `inputSchema → -32602`, destructive escalation as IPC; returns `{deferred: true, resolvedInstance, tool, executionContext}` |
| `agentbus_undo_action` | LIFO check against the live stack; top → `{deferred: true}`, else `-32004` |
| `agentbus_read_state` | live cache read `{uri, revision, snapshot}`; unknown → `-32001` |
| `agentbus_arrange_workspace` | **stub**: `{deferred: true, phase: "Phase 5"}` — never moves a window |

`--expose-focused-tools` Tier-2 mirroring (`app_<slug>__<tool>`) and
`notifications/tools/list_changed` emission are Phase 4 — see `14-mcp-http-tier2.md`
(HTTP endpoint `http://127.0.0.1:4121/mcp`, `--mcp-http-port`).

## Manual smoke test (PowerShell)

```powershell
# tools/list must show exactly the 6 tools, and nothing may leak to stdout except JSON-RPC
'{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' | ./target/debug/abusd --mcp-stdio 2>$null
'{"jsonrpc":"2.0","id":2,"method":"tools/list","params":{}}' | ./target/debug/abusd --mcp-stdio 2>$null
# read an unknown state -> MCP error -32001 (proves error surfacing, not fake success)
'{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"agentbus_read_state","arguments":{"uri":"a2g://x/y/states/z"}}}' | ./target/debug/abusd --mcp-stdio 2>$null
```

The critical invariant: **stdout is pure JSON-RPC**. If you ever see log lines on
stdout, the bridge is broken (all `tracing` output is configured to stderr — see
`main.rs`). There is a dedicated test asserting the tool list; add a stdout-purity
check to CI if you wrap the binary.

## How to test

```powershell
cargo test -p abusd --test mcp_smoke   # 6 names, empty list, deferred stub, read round-trip + -32001
```
