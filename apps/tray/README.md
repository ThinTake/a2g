# AgentBus Tray (`apps/tray`)

Ambient native supervisor for `abusd`: single-instance tray icon with live
broker status, Emergency Stop / Resume, 1-click MCP config copy, login
autostart, Studio launcher, and supervised broker start/restart — plus the
Windows installer that ships all four binaries.

## Layout

Isolated Cargo workspace — the root `Cargo.toml` (`crates/*`) never sees it,
and it never touches the root `Cargo.lock`:

- `tray-core/` — all logic with **no GUI dependency**: path resolution
  (`config_dir`/`state_dir`/`token_path`/IPC endpoint, mirroring `abusd`
  precedence), `desktop.json`, NDJSON IPC client (`apps.list`,
  `emergency_stop`, `resume`), menu-state derivation, MCP config
  generation, autostart (`auto-launch`), Studio resolve/spawn-or-raise,
  broker supervisor (bounded restart policy), single-instance `fs2` lock.
- `tray/` — the thin `tray-icon`/`muda` shell: menu wiring, 3 s poller
  thread, clipboard actions, and the headless CLIs (`--dump-menu`,
  `--check-single-instance`, `--print-mcp-config`).
- `installer/agentbus.iss` — Inno Setup 6 script (see Packaging below).

## Build & test

```powershell
cd apps/tray
cargo test            # tray-core: 25 (config/IPC/menu/MCP/lock/policy)
cargo fmt --check --all
cargo clippy --all-targets -- -D warnings
```

Root gates are unaffected (run from the repo root as usual):
`cargo test --workspace`, `cargo fmt --check`, `cargo clippy -D warnings`.

## Run

```powershell
.\target\debug\agentbus-tray.exe --dump-menu               # offline-safe snapshot
.\target\debug\agentbus-tray.exe --dump-menu --json        # machine-readable
.\target\debug\agentbus-tray.exe --check-single-instance   # lock check
.\target\debug\agentbus-tray.exe --print-mcp-config claude # editor JSON
.\target\debug\agentbus-tray.exe                           # tray (needs a display)
```

The tray attaches as a **controller** (never `a2g.session.register`):
single-instance guard → `desktop.json` load → optional supervised
`abusd` start → optional Studio auto-open → 3 s `apps.list` poll loop.
With no broker it shows the offline card with the exact endpoint —
never a hang.

## Packaging

Release binaries + installer (mirrors `.github/workflows/tray.yml`):

```powershell
# 1. Release builds (from the repo root)
cargo build --release -p abus -p abusd
cargo build --release --manifest-path apps/studio/Cargo.toml -p studio
cargo build --release --manifest-path apps/tray/Cargo.toml -p agentbus-tray

# 2. Stage next to the .iss
New-Item -ItemType Directory -Force -Path apps/tray/installer/staging/bin | Out-Null
Copy-Item target/release/abus.exe, target/release/abusd.exe `
  apps/studio/target/release/studio.exe, `
  apps/tray/target/release/agentbus-tray.exe `
  apps/tray/installer/staging/bin/

# 3. Compile (needs Inno Setup 6: choco install innosetup)
iscc apps/tray/installer/agentbus.iss   # → apps/tray/dist/agentbus-setup-*.exe
```

See `specs/plan/docs/18-tray.md` (Building & packaging) for the full
guide: prerequisites, version-bump checklist, install verification,
and the signing follow-up.

Operator manual: `specs/plan/docs/18-tray.md`.
