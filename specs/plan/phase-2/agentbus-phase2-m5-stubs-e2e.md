# Milestone 2.5 — Window/Workspace Stubs & E2E CLI Tests

**Goal:** CLI surface matches §14 on day one; full `abus`-against-`abusd` proof.
**Spec refs:** §14 (window/workspace examples), §10 (windowing; real tiling is Phase 5). Needs M2.1–2.4.

## Tasks

1. **`commands/workspace.rs` stubs**
   - `abus window snap <instance> <zone>` → `a2g.window.snap` (zones: `left-half|right-half|top-half|bottom-half|top-left|top-right|bottom-left|bottom-right|center-80|center-60` — validate client-side with a clap `ValueEnum`, pass through).
   - `abus workspace tile <preset> <instances...>` → `a2g.workspace.tile` (presets: `split-horizontal|split-vertical|main-and-stack|grid-2x2|pip-companion`).
   - `abus workspace restore <snapshot>` → `a2g.workspace.restore`.
   - All three print the broker's deferred response (`{deferred:true, phase:"Phase 5", …}`) in human and `--json` modes and exit `0` — cleanly surfacing "not yet tiling", never a fake success.
2. **`main.rs`/`cli.rs` wiring + shell completions**
   - Subcommand tree: `apps ls`, `inspect`, `state read`, `call`, `undo`, `events tail`, `daemon status`, `window snap`, `workspace tile|restore`. Global `--socket`, `--json`. Exit-code mapping centralized (0/1/2).
   - `clap` completion generation (optional `--generate-completion <shell>`) — cheap, keeps future SDK work unblocked.
3. **`crates/abus/tests/cli_e2e.rs` (the gate, `assert_cmd` + `predicates`)**
   1. Spawn `abusd` on an isolated endpoint (temp-dir socket / `agentbus-test-<pid>-v1` pipe — never the real path).
   2. Connect mock GUI app: `register` (tool + state slice), `capabilities.patch`.
   3. `abus --socket <test> apps ls --json` → mock app present, exit `0`.
   4. `abus inspect --json`, `abus state read --json` → revisions/snapshots match.
   5. `abus call --args … --json` → `actionId`; `abus undo --json` → `reverted:true`; superseded undo → exit `1` + `-32004`.
   6. Spawn `abus events tail --json`, emit from mock app, assert line on stdout, terminate cleanly (exit `0`, no panic).
   7. `abus window snap` / `workspace tile` → deferred shape, exit `0`.
   8. Offline case: `abus --socket <bogus> apps ls` → exit `2` + offline hint.
4. **Checklist + docs:** check the four Phase-2 boxes in `specs/plan/agentbus_build_checklist.md`; add `specs/plan/docs/10-cli.md`-style operator page (or Phase-2 section) with the manual smoke script.

## Acceptance criteria

- [ ] All §14 example commands parse and run (window/workspace return deferred, everything else live).
- [ ] `cli_e2e.rs` green on Windows, Linux, macOS (CI matrix already runs all three).
- [ ] `cargo test --workspace`, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings` clean; codegen drift check clean.

## Exit criteria for ALL of Phase 2

- All four Phase-2 checklist boxes checkable: list instances, inspect tools/states/events, invoke + undo from terminal, tail live events.
- Manual smoke (separate terminal, per user request): start `abusd`, connect mock app, run `apps ls` → `inspect` → `state read` → `call` → `undo` → `events tail` — all against the same live daemon.
- Hand off to Phase 3 (SDK/visual) with `abus` as its conformance harness.
