# M4.5 — Integration Tests & Verification (`security_and_mcp.rs` + live smoke)

## Goal
Prove the four Phase 4 systems work together and lock them with a single
integration suite plus the operator live-smoke script, then close out Phase 4
(checklist + docs + counts). This milestone writes no new product code except
test-only helpers — any bug found here sends the fix back into M4.1–M4.4 with a
regression test.

## Test file: `crates/abusd/tests/security_and_mcp.rs` (NEW)
Follow existing integration patterns: `e2e_ipc.rs` (full matrix over real IPC),
`ws_auth.rs` (auth/origin matrix, ephemeral ports), `liveness.rs` (sweep with
`Broker::with_options`), `real_ipc.rs` (isolated endpoint). Rules:
- Ephemeral ports / temp dirs only (`tempfile`, `AGENTBUS_STATE_DIR`,
  `AGENTBUS_CONFIG_DIR`, `AGENTBUS_WS_PORT=0`/`AGENTBUS_MCP_PORT=0` style envs or
  direct `serve_*` calls) — never hardcode 4120/4121 in tests.
- Hotkey thread NEVER started in tests (RPC path only; `--no-hotkey` equivalent).
- Background `vite` pattern from Phase 3 does not apply here — all fixtures are
  mock sockets (register + tool handlers in-test), no browser needed.

### Case 1 — Policy deny + audit (M4.2 × M4.1)
1. Temp config dir with `policy.toml` denying `(agent=untrusted, app=*, tool=timeline.delete_*)`
   + temp state dir for audit; build `Broker` with both wired.
2. Register mock app with `timeline.seek` (mutate) + `timeline.delete_clip`
   (destructive); controller `a2g.tool.invoke delete` as `untrusted` ⇒ assert
   `-32006` with `data.rule == "<rule id>"`, and the app socket received NOTHING
   (no forwarding — assert via timeout read).
3. Same tool as `trusted` ⇒ admitted (confirm UX path, mock app answers).
4. Assert `audit.jsonl` contains `tool.invoke` + `policy.deny{rule}` with
   RFC 3339 timestamps and matching `agentId`/`targetUri`.
5. Destructive-floor sub-assert: allowed destructive invoke still escalates to
   `confirm`+`focus_and_raise` even when policy says allow/fast.

### Case 2 — Emergency stop mid-flight + resume (M4.3 × M4.1)
1. Mock app with a slow tool (blocks until test releases it); controller invokes.
2. While in-flight: send `a2g.broker.emergency_stop` (controller conn) ⇒ assert
   caller future resolves `-32007` within 5 s, mock app receives `a2g.tool.cancel`
   for the correlation id, `pending_invokes` is empty.
3. New invoke while frozen ⇒ immediate `-32007` (no app traffic).
4. Assert `abus events tail`-equivalent: subscribed test conn receives NOTHING
   while frozen (dispatch paused) after a manual `a2g.events.emit`.
5. Send `a2g.broker.resume` ⇒ assert `{frozen:false}`, next invoke succeeds,
   audit file has `emergency_stop{cancelled:1}` + `resume` + frozen `tool.result`s.
6. Negative: app-side conn sending `a2g.broker.emergency_stop` ⇒ `-32006` rejected.

### Case 3 — MCP HTTP auth + parity (M4.4)
1. Spawn `serve_mcp_http` on ephemeral port with known token; `POST /mcp`
   `tools/list` matrix: missing token 401, wrong token 401, forbidden Origin 403,
   missing Origin 200, valid 200 with exactly the 6 Tier-1 names (flag off).
2. Diff HTTP `tools/list` result vs in-process `meta_tools()` — identical sets.

### Case 4 — Tier-2 focused tools + `list_changed` (M4.4 × M4.2)
1. Flag ON: register app A focused (2 tools) + app B unfocused (1 tool) ⇒
   `tools/list` has `app_<slug-a>__*` (2) and none from B.
2. Open SSE `GET /mcp`; refocus B (update `focus` map via mock register with
   `focused:true`) ⇒ SSE receives `notifications/tools/list_changed` ≤5 s;
   re-`tools/list` now projects B, not A.
3. `tools/call` on a projected tool with policy-deny ⇒ `-32006`; unknown slug ⇒
   `-32005`; valid ⇒ same deferred shape as `agentbus_call_tool`.
4. Flag OFF control: same setup ⇒ exactly 6 tools.

## Full gates (run in this order; all green = done)
```powershell
cargo test --workspace
# expected: Phase 3 baseline (107) + M4.1 audit tests + M4.2 policy tests
#           + M4.3 e-stop tests + M4.4 HTTP/Tier-2 tests + security_and_mcp (4 cases)

cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
```

## Live smoke script (operator, mirrors §5 of the brief)
Prereqs: fresh `cargo build -p abusd -p abus`, `pnpm -r build` for the demo,
one timeline-demo tab, token pasted, `status: ready`.
1. `abusd --expose-focused-tools` (leave `--no-hotkey` OFF to test the real key).
2. `abus call a2g://studio.j2v.editor/@focused/tools/timeline.seek --args '{"timestampMs":2400}' --reason 'smoke' --json`
   ⇒ slow/confirm path in-flight → press `Ctrl+Alt+Shift+Escape` (or `abus stop`)
   ⇒ caller aborts `-32007`; `abus audit tail --limit 5` shows `emergency_stop`.
3. `abus resume` ⇒ call again ⇒ `completed`.
4. `POST http://127.0.0.1:4121/mcp` `tools/list` ⇒ includes
   `app_*__timeline_seek`; focus another app or close the tab ⇒ re-list reflects it.
Record the actual command outputs in the PR/commit message.

## Close-out tasks (build agent, not this plan)
- Check off Phase 4 boxes in `specs/plan/agentbus_build_checklist.md`. NOTE: the
  current checklist's Phase 4 section lists OLD items (event pub/sub, attestation,
  WS token — all already done in Phases 1–3); rewrite that section to the four
  real deliverables (audit / policy / e-stop / MCP HTTP+Tier-2) + this integration
  suite before checking boxes.
- Operator docs under `specs/plan/docs/`: add `11-audit.md` (schema, rotation,
  tail examples), `12-policy.md` (TOML reference, precedence, reload), update
  `07-ws-transport.md`-adjacent security doc or new `13-emergency-stop.md`
  (hotkey per OS, freeze semantics, resume), extend the MCP doc with HTTP +
  Tier-2 (`list_changed`, slug rules, opt-in flag). Exact filenames at build
  agent's discretion — keep the `NN-topic.md` numbering contiguous.
- Update `specs/plan/docs/testing-guide.md` counts (Rust total, new test files).
- Commit when green; tree clean. Suggested message:
  `Phase 4: audit trail, policy engine, emergency stop, MCP HTTP + Tier-2 focused tools`.

## Acceptance checklist (whole of Phase 4)
- [ ] `security_and_mcp.rs` 4 cases green + all pre-existing suites green.
- [ ] `fmt` + `clippy -D warnings` clean.
- [ ] Live smoke 1–4 performed against real `abusd` + timeline-demo with outputs recorded.
- [ ] Checklist Phase 4 rewritten + checked; docs + testing-guide updated.
- [ ] No hardcoded ports/tokens in tests; `--no-hotkey` path verified in CI-like
      headless run (`AGENTBUS_NO_HOTKEY=1 cargo test -p abusd --test security_and_mcp`).

## Risks
- Flaky timing in Case 2 (slow-tool rendezvous) → use oneshot gates, never fixed
  sleeps over 100 ms except the `-32007`-within-5 s bound; `try_recv` + timeout.
- SSE test flakiness on Windows CI → bind `127.0.0.1:0`, generous 5 s window,
  close SSE sender explicitly; skip SSE sub-case (not whole file) on
  `AGENTBUS_NO_SSE` if the sandbox blocks streaming — document the skip.
- Checklist rewrite scope creep → keep it to the Phase 4 section only; do not
  renumber Phases 1–3.
