# AgentBus Studio (`apps/studio`)

Standalone native controller for `abusd`, built with
[Rune](https://github.com/anomalyco/rune) (`dev` rev pinned in
`../Cargo.lock`; see `vendor-rune/PIN`). Icons:
[Lucide](https://lucide.dev) (ISC, © Lucide contributors) — see
`studio/src/icons.rs`.

## Layout

Isolated Cargo workspace — the root `Cargo.toml` (`crates/*`) never sees it,
and it never touches the root `Cargo.lock`:

- `studio-core/` — presentation logic with **no GPU dependency**: NDJSON
  framing, IPC worker (background thread + own tokio runtime), central
  `StudioState` store, JSON-Schema form engine, wire payload builders,
  audit tail, headless tree renderer, scene fixtures.
- `studio/` — the Rune GUI shell (`SplitView`/`Sidebar`/`Toolbar`,
  four main views, worker wiring) plus headless CLIs
  (`--list-scenes`, `--snap`, `--tree`, `--once`).
- `vendor-rune/` — verbatim copies of Rune's `vendor/*` patch sources at the
  pinned rev, referenced by `[patch.crates-io]`. A dependency's `[patch]`
  never propagates to dependents, so without this table Studio would
  silently build against unpatched crates.io sources (and at this rev,
  resolution even fails: `parley_engine` needs the patched
  `line-dictionaries` feature). Verify with
  `cargo tree -p winit | findstr path`.

## Build & test

```powershell
cd apps/studio
cargo test            # studio-core (24) + shell headless (8) + form matrix (4)
cargo fmt --check --all
cargo clippy --all-targets -- -D warnings
```

Root gates are unaffected (run from the repo root as usual):
`cargo test --workspace`, `cargo fmt --check`, `cargo clippy -D warnings`.

## Run

```powershell
.\target\debug\studio.exe --list-scenes             # 14 scenes
.\target\debug\studio.exe --snap out.png --scene offline
.\target\debug\studio.exe --tree --scene runner-result
.\target\debug\studio.exe --once                     # live apps.list, no window
.\target\debug\studio.exe --socket <endpoint>        # GUI (needs a display)
```

The GUI connects as a **controller** (never `a2g.session.register`):
connect → `apps.list` → `inspect` each → `events.subscribe(*)` →
`list_displays`/`list_snapshots` + local audit tail. Drops reconnect with
backoff; malformed lines are skipped, never fatal.

Operator manual: `specs/plan/docs/17-studio.md`.
