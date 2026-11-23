# M4.2 — Policy Engine (`policy.toml`, `-32006`, live reload)

## Goal
Declarative per-agent/per-app permission rules evaluated on every
`a2g.tool.invoke` (IPC, WS, and both MCP transports), returning
`-32006 PermissionDenied` when blocked, with denials written to the M4.1 audit
trail. Defaults preserve current spec behavior when no config exists; policy can
only escalate visual friction, never downgrade `destructive`.

## Current state
- `broker/policy.rs` is 59 lines: only `escalate(tier, ctx, agent_default)`.
  No config file, no rule store, no matcher, no `-32006` anywhere in the tree
  (verify with grep before starting — expected zero hits).
- `router.rs::invoke()` validates schema + revision guards, then forwards; MCP
  `tools.rs::call_tool` mirrors validation + escalation in-process.
- `globset` already in `abusd` deps (reuse for `toolGlob`).

## Design
### Config file: `~/.config/agentbus/policy.toml` (NEW, optional)
```toml
# First matching rule wins within [rules]; implicit default at end: allow.
default_action = "allow"   # allow | require_confirm (never "deny" as default)

[[rules]]
id = "block-untrusted-delete"
agents = ["*"]             # list of agent ids or ["*"]
apps = ["studio.j2v.editor"]
tools = ["timeline.delete_*"]   # glob over tool NAME (not full URI); "*" = all
tiers = ["destructive"]    # subset of ["read","mutate","destructive"] or omit = all
action = "deny"            # allow | deny | require_confirm
reason = "untrusted agents may not delete clips"  # surfaced in -32006 data + audit

[[rules]]
id = "junior-confirm-mutate"
agents = ["junior-*"]      # glob over agent id too
apps = ["*"]
tools = ["*"]
tiers = ["mutate", "destructive"]
action = "require_confirm"
```
- Paths: `~/.config/agentbus/policy.toml`, `AGENTBUS_CONFIG_DIR` override for
  tests/CI. Absent file ⇒ built-in default (read allow, mutate telegraph,
  destructive confirm+raise — i.e. today's behavior). Corrupt file ⇒ log
  `tracing::warn!`, keep last-good rules, keep serving.
- Parse with `toml` crate + serde structs (`PolicyConfig`, `Rule` with compiled
  `GlobSet`s built once at load).

### `broker/policy.rs` expansion (EDIT, ~59 lines → ~300 with tests)
- Keep `escalate()` untouched (destructive floor lives there and in one new test).
- Add:
  - `PolicyAction { Allow, Deny{reason}, RequireConfirm }`
  - `Policy::load(path) -> Result<Policy, String>` + `Policy::default_open()`
  - `Policy::evaluate(&self, agent_id, app_id, tool_name, tier) -> PolicyDecision`
    with precedence: **explicit `deny` > `require_confirm` > `allow`**, first-match
    wins in file order; `default_action` when nothing matches.
  - Glob semantics: `agents`/`tools` entries are globs (`*`, `?`, `prefix-*`);
    `apps` exact-or-`*` (app ids are DNS-ish; no glob needed beyond `*`, but
    accept globs for symmetry). `tiers` exact set match.
- `Broker` changes: add `pub policy: Arc<RwLock<Policy>>` (Tokio `RwLock`;
  read-heavy, reload-rare). `with_options` keeps signature; add
  `Broker::set_policy()` / `reload_policy(path)` helper used by startup + reload.

### Enforcement points (both must check — no bypass)
1. `router.rs::invoke()` — after `resolve_target` + tool lookup, before FIFO
   lock / `pending_invokes.insert`: call `policy.evaluate(...)`.
   - `deny` ⇒ immediate error reply `-32006 PermissionDenied` with
     `data: {rule, reason}`, audit `policy.deny`, no FIFO lock taken, no
     `pending_invokes` entry, no app forwarding.
   - `require_confirm` ⇒ force `visual_mode = Confirm` on the escalated ctx
     (same as destructive floor; surface policy unchanged), continue normal path.
   - `allow` ⇒ today's path unchanged.
2. `mcp/tools.rs::call_tool` (`agentbus_call_tool` arm) — same evaluate call;
   `deny` ⇒ MCP error `-32006`; Tier-2 mirrored calls (M4.4) funnel through this
   same arm so they inherit enforcement automatically.

### Live reload (no restart)
- Unix: `SIGHUP` handler (`tokio::signal::unix`) in `main.rs` → `broker.reload_policy()`.
- Windows + Unix manual path: new RPC `a2g.broker.reload_policy` (router arm,
  controller-side only — reject if `conn_to_instance` contains the caller, i.e.
  only non-app controllers may call it) + CLI `abus daemon reload-policy`
  (thin wrapper sending that RPC; add to `cli.rs::DaemonCommand`).
- Reload is atomic (`RwLock` swap); in-flight invokes keep the old decision.

## Tests
- Unit (`policy.rs`): precedence matrix — deny beats require_confirm beats allow
  on overlapping rules; agent glob (`junior-*`) matching; tool glob
  (`timeline.delete_*` matches `timeline.delete_clip`, not `timeline.seek`);
  tier subset filtering; default action when nothing matches; corrupt TOML keeps
  last-good (load fails, old policy retained).
- Unit (destructive floor): `evaluate` returning `allow` + `escalate(Destructive,
  fast)` still yields `confirm` + `focus_and_raise` — policy can never produce
  `fast` for destructive (pin with the existing `destructive_forces_confirm_and_raise`
  test + one new `policy_cannot_downgrade_destructive` test).
- Integration (extend `security_and_mcp.rs` from M4.5 or a focused
  `policy.rs` test): temp `policy.toml` denying `timeline.delete_clip` for
  `agentId=untrusted`; `invoke` returns `-32006` with `data.rule`; allow-listed
  `timeline.seek` succeeds; `audit.jsonl` contains the `policy.deny` record.
- Reload test: write v1 (allow), invoke ok; overwrite v2 (deny), send reload
  RPC, invoke now `-32006` — no restart.

## Acceptance checklist
- [ ] No config file ⇒ behavior identical to Phase 3 (read/telegraph/confirm).
- [ ] `deny` rule ⇒ `-32006` on IPC + WS + MCP stdio with rule id in `data` and
      a `policy.deny` audit line; no app-side forwarding observed (spy on app socket).
- [ ] `require_confirm` ⇒ mutate tool runs with `confirm` UX (timeline-demo shows
      confirm pill for `timeline.seek` when forced).
- [ ] Edit `policy.toml` + `abus daemon reload-policy` (or SIGHUP) applies new
      rules without restart; corrupt file warns and keeps serving.
- [ ] `cargo test`, `fmt`, `clippy -D warnings` clean.

## Risks
- Rule-order confusion → document first-match-wins + implicit default prominently
  in the example file and operator doc; `abus daemon reload-policy --dry-run`?
  (optional stretch: validate + print effective decision for a sample tuple).
- Overly broad `tools = ["*"]` deny locking operators out → always allow
  `a2g.broker.reload_policy` / `resume` RPCs themselves (bypass policy, require
  controller-side only); document the escape hatch.
- Windows SIGHUP absent → RPC/CLI reload is the primary path; SIGHUP Unix-only.

## Dependencies
- Needs M4.1 audit event schema (`policy.deny` fields).
- Needs `toml` crate (`crates/abusd/Cargo.toml` add `toml = "0.8"` with
  `serde` derive — check workspace style first).
- Unblocks M4.4 (MCP Tier-2 inherits enforcement) and M4.5 case 1.
