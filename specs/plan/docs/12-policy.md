# 12 — Policy engine (`policy.toml`, `-32006`, live reload)

Code: `crates/abusd/src/broker/policy.rs`, router `invoke()` + MCP `call_tool_full`.
Spec §5 (broker validates policy) + §12 (`-32006 PermissionDenied`).

## Config file

- Default: `~/.config/agentbus/policy.toml`
  (Windows: `%APPDATA%\agentbus\agentbus\config\policy.toml`;
  override everywhere: `AGENTBUS_CONFIG_DIR=<dir>`).
  **Absent file = default-open**
  (Phase 3 behavior: read→`fast`, mutate→`telegraph`, destructive→`confirm`).
- Corrupt file: warning in the daemon log, **last-good rules keep serving** —
  never crash on a typo.

```toml
# First matching rule wins. Implicit default at the end: allow.
default_action = "allow"   # allow | require_confirm (never "deny")

[[rules]]
id = "block-untrusted-delete"
agents = ["untrusted"]     # agent-id globs ("*", "junior-*", …)
apps = ["*"]               # app-id globs, "*" = all apps
tools = ["timeline.delete_*"]  # tool-NAME globs (not full URIs), "*" = all
tiers = ["destructive"]    # subset of read/mutate/destructive; omit = all tiers
action = "deny"            # allow | deny | require_confirm
reason = "untrusted agents may not delete clips"  # in -32006 data + audit

[[rules]]
id = "junior-confirm-mutate"
agents = ["junior-*"]
apps = ["*"]
tools = ["*"]
tiers = ["mutate", "destructive"]
action = "require_confirm"
```

Matcher rules: empty list = match-all; `agents`/`apps`/`tools` are globs
(`globset` syntax: `*`, `?`, `prefix-*`); `tiers` is an exact set.
Precedence is **file order, first match wins** — put narrow `deny` rules first.
`default_action` applies when nothing matches.

## Enforcement

- Checked on **every** `a2g.tool.invoke` (IPC + WS) and every MCP `tools/call`
  (stdio + HTTP, Tier-1 and Tier-2) — no bypass path.
  - `deny` → immediate `-32006 PermissionDenied` with
    `data: {rule, reason}`; the app is never contacted; a `policy.deny`
    audit record is written.
  - `require_confirm` → the call proceeds but `visualMode` is forced to
    `confirm` (same UX as destructive).
  - `allow` → today's path unchanged.
- **Destructive floor (§11.2) always applies after policy**: `destructive`
  tools run as `confirm` + `focus_and_raise` even when policy says `allow`.
  Policy can only escalate friction, never downgrade to `fast`
  (pinned by `policy_cannot_downgrade_destructive`).
- The broker's own control RPCs (`a2g.broker.emergency_stop`,
  `a2g.broker.resume`, `a2g.broker.reload_policy`) bypass policy but require a
  controller-side connection — apps (`conn_to_instance` members) get `-32006`
  if they try.

## Live reload (no restart)

```powershell
# edit ~/.config/agentbus/policy.toml, then either:
abus daemon reload-policy        # Windows + Unix, primary path
# or Unix-only:
kill -HUP <abusd-pid>            # SIGHUP handler
```

Reload is atomic (`RwLock` swap); in-flight invokes keep their old decision.
The reply prints what happened (`reloaded from …` / `no … — default-open` /
`reload failed (keeping last-good): …`).

## How to test

```powershell
cargo test -p abusd --lib broker::policy   # precedence, globs, floor, corrupt TOML
cargo test -p abusd --test security_and_mcp policy_deny   # -32006 + no app traffic + audit
```
