# 11 — Structured audit trail (`audit.jsonl` + `abus audit tail`)

Code: `crates/abusd/src/security/{mod,audit}.rs`, `crates/abus/src/commands/audit.rs`.
Spec §11 (local logging of every invocation with timestamps, `trustTier`, `agentId`).

## File location

- Default: `~/.local/state/agentbus/audit.jsonl`
  (Windows: `%LOCALAPPDATA%\agentbus\agentbus\data\audit.jsonl`;
  macOS: `~/Library/Application Support/agentbus/audit.jsonl` —
  wherever `directories::ProjectDirs::state_dir()` points).
- Override for tests/CI: `AGENTBUS_STATE_DIR=<dir>` (both `abusd` and `abus`
  honor it; `abus audit tail` reads from the same override).
- One JSON object per line (NDJSON). No file is created until the first record.

## Record schema

| Field | Always? | Meaning |
|---|---|---|
| `timestamp` | yes | RFC 3339 millis UTC, e.g. `2026-11-23T12:00:00.123Z` |
| `eventType` | yes | `tool.invoke` \| `tool.result` \| `tool.undo` \| `tool.cancel` \| `policy.deny` \| `state.revision_conflict` \| `session.register` \| `emergency_stop` \| `resume` |
| `agentId` | yes | `executionContext.agent_id` (`unknown` when absent; `broker`/`controller` for daemon-side records) |
| `trustLevel` | yes | `ipc` \| `websocket` \| `mcp-stdio` \| `mcp-http` \| `controller` \| `broker` |
| `targetUri` | yes | Canonical tool/state/instance URI (empty for broker-wide records) |
| `actionId` | sometimes | The tool's `actionId` (result/undo records) |
| `visualMode` | sometimes | Escalated visual mode at admission (`telegraph`, `confirm`, …) |
| `status` | often | `started` \| `completed` \| `deferred` \| `denied` \| `error` \| `cancelled` \| `frozen` \| `resumed` \| `connected` |
| `durationMs` | sometimes | Invoke admission → app response (result records) |
| `stateDelta` | sometimes | The tool result's `stateDelta`/`state_delta` when present |
| `detail` | sometimes | JSON string: `{"code":-32006}`, `{"rule":"…","reason":"…"}`, `{"inflight_cancelled":N,…}` |

Heartbeat pings and liveness sweeps are **never** audited.

## Pipeline guarantees

- The routing path never blocks on disk: `log()` uses `try_send` into a
  bounded (1024) channel owned by a background writer task. A full channel
  drops the record, bumps a counter, and logs a `tracing::warn` — routing
  always wins over observability.
- Rotation: when the next line would push the file past **20 MB**, the writer
  renames `audit.jsonl` → `audit.jsonl.1` (single backup, overwritten) and
  keeps writing. No compression in Phase 4.

## Inspecting it

```powershell
abus audit tail                        # last 20 records, human table
abus audit tail --limit 50 --agent junior-amy
abus audit tail --json | jq .          # scripting
AGENTBUS_STATE_DIR=<dir> abus audit tail --limit 5   # isolated daemon
```

Exit code is 1 with a hint when the log is missing (daemon never ran Phase 4).

## How to test

```powershell
cargo test -p abusd --lib security::audit   # rotation + tail filter + RFC 3339
cargo test -p abusd --test security_and_mcp policy_deny   # deny record lands in the file
```
