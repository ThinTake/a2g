# A2G / AgentBus — Feasibility Experiment

> **⚠️ This is only an experiment. It is not a serious project.**
>
> This repository exists solely to check and test the feasibility of
> **AI-assisted, computer-based teaching / tutorial / guide recording**:
> can an AI agent drive a real desktop app through its own semantic
> tools (not screenshots and blind mouse coordinates), show a human
> what it is doing, move a tutorial-style cursor to the right widget,
> and produce a recording that is usable as a step-by-step guide?
>
> Expect breakage, rough edges, and changing APIs. There is no
> production support, no stability promise, and no release process.
> Do not build anything important on it. The interesting output of
> this repo is the answer to that feasibility question, not a product.

## Authorship & review status

> **This code was written by AI agents.** The implementation in this
> repository was produced by AI coding agents, not hand-written line
> by line by a human developer, and **not all of it has been reviewed
> by a human developer**. Treat it as unreviewed: expect bugs,
> security weaknesses, and incorrect assumptions. Review anything
> you rely on yourself — there is no warranty (see [License](#license)).

## The idea being tested

Classic computer-use automation has two bad options:

1. **Screenshot + `(x, y)` clicks** — slow, token-expensive, fragile
   when layouts change, and blind to the app's real internal state.
2. **Headless backend APIs** — the agent changes files/data behind
   the scenes while the human stares at a stale, out-of-sync GUI.

A2G (Agent-to-GUI Protocol, spec `0.3.0-draft` in
[`specs/A2G-Protocol-and-AgentBus-Specification.md`](specs/A2G-Protocol-and-AgentBus-Specification.md))
tests a third path, aimed squarely at tutorials and guided demos:

```
AI agent / human operator              Host GUI app (with A2G SDK)
        │                                        ▲
        │  MCP / abus CLI / JSON-RPC             │ tools, states, events
        ▼                                        │ a2g.ui.locate
┌──────────────────── abusd (broker) ────────────────────┐
│  registry · router · state cache (RFC 6902 patches)    │
│  visual telegraphing · HITL confirm · emergency stop   │
│  window/workspace control · synthetic cursor gestures  │
│  hybrid recording + recording.timeline.json sidecar    │
└────────────────────────────────────────────────────────┘
```

The tutorial-recording hypothesis (spec §11, implemented in `abusd`):

1. The app mounts semantic capabilities:
   `a2g://<app_id>/<instance_id>/tools|states|events/<name>`
   (with `@focused` resolving to the currently focused window).
2. The agent calls a tool. Before executing, the broker can
   **locate** the target widget (`a2g.ui.locate`, screen-space
   `LogicalRect`, 500 ms timeout), **surface** its window, and
   animate a human-like synthetic cursor (hover / click / circle /
   underline / drag, optional ink trail) to it.
3. The host app renders synchronized visual feedback — scroll into
   view, highlight ring, reason pill, undo affordance — and human
   input always preempts an in-flight call (`-32010 HumanPreempted`).
   Destructive tools are forced to `confirm` + `focus_and_raise`.
4. Optionally, `abusd` records the screen while writing a
   `recording.timeline.json` sidecar timestamping every tool call,
   locate, gesture, undo, and chapter marker — so dead air (LLM
   thinking time) and undone/failed steps can be trimmed automatically
   instead of shipping a confusing video.

Whether that actually produces good teaching material, reliably
enough to be worth using, is exactly what this experiment is for.

## What is actually in the repo

A working prototype, built phase by phase
(see [`specs/plan/agentbus_build_checklist.md`](specs/plan/agentbus_build_checklist.md)):

| Path | What it is |
|---|---|
| `crates/a2g-protocol` | Canonical wire types, envelopes, `a2g://` URI parser, error codes (`-32001`…`-32011`). No tokio/OS deps. Single source of truth for every other crate. |
| `crates/abusd` | The broker: IPC (NDJSON) + loopback WebSocket (`ws://127.0.0.1:4120/v1/a2g`) transports, registry/router, state cache, event pub/sub, policy engine, audit trail, emergency stop (`Ctrl+Alt+Shift+Escape`), MCP bridges (stdio + HTTP `127.0.0.1:4121/mcp`, 8 meta-tools), Win32 windowing, cursor engine, recording (`ffmpeg`/mock backends). |
| `crates/abus` | Developer CLI: `apps ls`, `inspect`, `state read`, `call`, `undo`, `events tail`, `cursor gesture`, `record start\|chapter\|status\|stop`, `window`/`workspace`, `stop`/`resume`. Global `--socket`, `--json`. |
| `crates/a2g-sdk`, `crates/a2g-sdk-macros` | Native Rust SDK: `#[derive(A2gTool)]`, client, RFC 6902 state diffing, undo registry, visual-renderer hooks, `a2g.ui.locate` delegate. |
| `crates/tauri-plugin-agentbus` | Tauri v2 plugin: Rust↔webview DOM bridge over one authoritative A2G connection, Tauri window adapter. |
| `packages/core`, `packages/react` | TypeScript client (`@agentbus/core`: state sync, visual synchronizer, DOM locate bridge) and React hooks (`@agentbus/react`, incl. `locateTarget` / `defaultCursorHint`). |
| `packages/vscode` | VS Code extension for the A2G protocol. |
| `examples/timeline-demo` | Vite + React reference app (playhead / seek / delete-clip) used to smoke-test the whole loop by hand. |
| `examples/tauri-demo` | Minimal Tauri reference app (Rust backend tools + webview highlights). |
| `apps/studio` | Optional native (Rune) desktop controller app — **isolated Cargo workspace**, not part of root gates or CI. See [`specs/plan/docs/17-studio.md`](specs/plan/docs/17-studio.md). First build downloads/compiles wgpu+Rune; slow. |
| `apps/tray` | Tray supervisor (single-instance, e-stop/resume, MCP config copy, autostart). |
| `schemas/`, `packages/core/src/generated/` | Generated JSON Schemas / TS types (schemars/ts-rs). Never hand-edit; regenerate with `a2g-protocol` changes. |
| `specs/` | The A2G spec (`0.3.0-draft`, source of truth), phase plans, and operator docs `01`–`18` plus a testing guide. |

Transport/security basics: IPC is compact NDJSON over a Windows
named pipe / Unix socket (`attested_local`); WebSocket/MCP-on-TCP are
loopback-only and require the per-session bearer token
(`session.token`) plus an `Origin` allowlist (`unattested_ws`).
This is a local-machine experiment boundary, not a networked service.

## Honest limitations (read before trying it)

- **Not production, not supported, not stable.** Spec is still
  `0.3.0-draft`; wire types and behavior will change without notice.
- **Windows-first where it matters.** Live window management is
  Win32-only; elsewhere it returns `-32008`. Live window moves and
  the visual/cursor/recording smoke tests are manual operator
  checks, never CI.
- **Recording/cursor is the research question, not a solved feature.**
  The Locate → Animate → Execute handshake, gestures, and timeline
  sidecar exist and have integration tests
  (`crates/abusd/tests/v03_cursor_recording.rs`), but output quality
  for real tutorials is unproven and backend-dependent (`ffmpeg`).
- **Flutter SDK (`packages/agentbus_flutter`) is not implemented** —
  it remains a checklist TODO. Rust and TypeScript/React are the
  implemented SDK tracks.
- **Studio is separate**: own lockfile, vendored Rune under
  `apps/studio/vendor-rune/` (do not edit), excluded from root CI.
- **AI-written and not fully human-reviewed** (see
  [Authorship & review status](#authorship--review-status)). Versions
  are pre-1.0 workspace numbers (`0.2.0` crates / `0.3.0-alpha` TS
  packages); nothing here should be assumed published or maintained.

## Try the experiment yourself

Prerequisites: stable Rust, Node 20, pnpm 10.

```powershell
# 1. Build & test the root workspace (Studio excluded by design)
cargo test --workspace
pnpm install --frozen-lockfile
pnpm -r typecheck; pnpm -r build; pnpm -r test

# 2. Start the broker (stderr prints the session-token path + WS URL)
cargo run -p abusd

# 3. In a second shell, run the timeline demo
$tok = (Get-Content "$env:USERPROFILE\.config\agentbus\session.token").Trim()
$env:VITE_A2G_TOKEN = $tok
pnpm --filter timeline-demo dev        # http://localhost:5173

# 4. In a third shell, drive it like an agent would
cargo build -p abus
.\target\debug\abus.exe apps ls
.\target\debug\abus.exe call a2g://studio.j2v.editor/@focused/tools/timeline.seek --args '{"timestampMs":2400}' --reason "Jumping to 2.4s"
.\target\debug\abus.exe call a2g://studio.j2v.editor/@focused/tools/timeline.delete_clip --args '{"clipId":"c1"}'   # destructive → Approve/Reject popover
.\target\debug\abus.exe cursor gesture <target-uri> circle
.\target\debug\abus.exe record start; .\target\debug\abus.exe record stop
```

Focused checks: `cargo test -p a2g-protocol`,
`cargo test -p abusd --test e2e_ipc -- --nocapture`,
`cargo test -p abus --test cli_e2e`,
`pnpm --filter @agentbus/core test`.
Full gate order and failure decoding:
[`specs/plan/docs/testing-guide.md`](specs/plan/docs/testing-guide.md).

## Where to read more

- Spec (source of truth): [`specs/A2G-Protocol-and-AgentBus-Specification.md`](specs/A2G-Protocol-and-AgentBus-Specification.md) — §2 addressing, §3 transports, §5 methods, §6 state, §8 visual/HITL, §9 MCP, §10 windows, §11 cursor/locate/recording, §13 errors, §15 CLI.
- Operator docs: [`specs/plan/docs/`](specs/plan/docs/) (`01` protocol … `06` CLI, `10` demo, `15`/`16` windows, `17` Studio, `18` Rust/Tauri).
- Build status: [`specs/plan/agentbus_build_checklist.md`](specs/plan/agentbus_build_checklist.md).
- Agent/contributor notes: [`AGENTS.md`](AGENTS.md).

## License

Copyright (C) 2026 Hardik Choudhary and contributors.

This project's own code is licensed under the
**GNU Affero General Public License v3.0 only** (`AGPL-3.0-only`;
full text in [`LICENSE`](LICENSE), which controls over this summary).
This is the strongest copyleft license, chosen deliberately so the
creator's rights stay protected while the code stays free for everyone:

- **The creator keeps copyright.** The license grants permission to
  use, study, modify, and share the code — it does not transfer
  ownership, and it grants no trademark rights in the AgentBus/A2G names.
- **Derivatives must stay public and free.** Anyone who conveys a
  modified version must license the entire work under AGPL-3.0-only,
  publish its complete corresponding source code publicly at no
  charge, mark the changes, and include the license. Because this
  broker exposes network interfaces (WebSocket/MCP), modified network
  deployments must also offer their source to remote users (AGPL §13).
  Nobody can take this code private, relicense it under proprietary
  terms, or charge for exercising rights granted by the license.
- **No warranty.** The code — AI-written and not fully human-reviewed,
  as noted above — is provided "as is" (AGPL §§15–16). Review it
  before relying on it.

Third-party components keep their own licenses and are **not**
relicensed by this file: dependencies retain theirs (MIT, Apache-2.0,
BSD, etc.), as does the vendored Rune copy under
`apps/studio/vendor-rune/`. This summary is not legal advice; the
[`LICENSE`](LICENSE) text governs.

Again: an experiment to see whether AI-driven, visually-telegraphed,
cursor-choreographed, auto-trimmed tutorial recording is feasible —
nothing more, and nothing in this repo should be treated as a
serious, maintained project.
