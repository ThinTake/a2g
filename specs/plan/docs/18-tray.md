# 18 — Desktop Tray Supervisor (`agentbus-tray`)

Operator manual for the Phase 8 ambient companion. The tray keeps `abusd`
visible without a terminal: live app count, Emergency Stop / Resume,
1-click MCP config copy, login autostart, Studio launcher, and supervised
broker start/restart — plus the Windows installer.

Code: `apps/tray/{tray-core,tray}` + `installer/agentbus.iss`.
Build/test/run cheat sheet: `apps/tray/README.md`.

## Building

Prerequisites: stable Rust toolchain (`dtolnay/rust-toolchain@stable` in
CI), Windows MSVC for the live tray + installer. Linux/macOS build and
test `tray-core` only (the `tray` shell compiles there; live verification
is Windows-only).

```powershell
cd apps/tray
cargo test                       # tray-core: 25 (config/IPC/menu/MCP/lock/policy)
cargo fmt --check --all
cargo clippy --all-targets -- -D warnings
```

Isolation rules (same as Studio): these gates run **from `apps/tray`**,
never from the repo root — the root workspace (`crates/*`) does not
contain `apps/tray`, and each workspace owns its `Cargo.lock`. Root gates
(`cargo test --workspace`, `cargo fmt --check`,
`cargo clippy --workspace --all-targets -- -D warnings`) must show zero
tray-related diffs.

Headless smoke (no display, no daemon — the same commands CI runs):

```powershell
cargo run -q -p agentbus-tray -- --dump-menu
cargo run -q -p agentbus-tray -- --check-single-instance
```

## Packaging (Windows installer)

The installer ships four binaries — `abus.exe`, `abusd.exe`,
`studio.exe`, `agentbus-tray.exe` — to `%LOCALAPPDATA%\AgentBus`, adds
that dir to the **user** PATH (HKCU, no elevation), and offers autostart
+ Studio desktop-icon tasks. Script: `apps/tray/installer/agentbus.iss`
(Inno Setup 6).

Release build, exactly as `.github/workflows/tray.yml` does it
(from the repo root):

```powershell
# 1. Release binaries
cargo build --release -p abus -p abusd
cargo build --release --manifest-path apps/studio/Cargo.toml -p studio
cargo build --release --manifest-path apps/tray/Cargo.toml -p agentbus-tray

# 2. Stage into installer/staging/bin/
New-Item -ItemType Directory -Force -Path apps/tray/installer/staging/bin | Out-Null
Copy-Item target/release/abus.exe, target/release/abusd.exe `
  apps/studio/target/release/studio.exe, `
  apps/tray/target/release/agentbus-tray.exe `
  apps/tray/installer/staging/bin/

# 3. Compile the installer (needs `iscc` on PATH: choco install innosetup)
iscc apps/tray/installer/agentbus.iss
# → apps/tray/dist/agentbus-setup-<version>.exe

# 4. Hash + publish (CI uploads both as `agentbus-setup-windows`)
(Get-FileHash apps/tray/dist/*.exe -Algorithm SHA256).Hash
```

Checklist when cutting a release:

1. Bump `MyAppVersion` in `agentbus.iss` **and** the three workspace
   versions (root `Cargo.toml`, `apps/studio`, `apps/tray`) together —
   the installer filename embeds the version.
2. Run the full gates (tray + studio + root + `pnpm`) before staging.
3. Verify the install on a clean VM snapshot: install →
   `abus --version` on a fresh user PATH → tray live → MCP paste
   connects → autostart entry present → uninstall → PATH/Registry clean.
4. Publish `SHA256SUMS.txt` next to the `.exe` (CI does this).
5. First releases are **unsigned** — signing via `signtool` / Azure
   Trusted Signing is a follow-up, not a blocker.

## Install

- **Release (Windows):** run `agentbus-setup-<version>.exe` from the
  `tray` workflow artifacts (unsigned first release — verify
  `SHA256SUMS.txt`).
- **From source:** `cargo build --release -p agentbus-tray` inside
  `apps/tray/`; the binary is `target/release/agentbus-tray.exe`.
- **Uninstall:** standard Add/Remove Programs entry; the installer removes
  its user-PATH entry and the autostart value.

## Daily use

**Right-click** the tray icon opens the menu (standard Windows behavior;
the menu is crate-rendered). **Left-click** triggers an instant status
refresh — the tooltip updates within a second. The release binary is a
GUI-subsystem app, so launching it opens no console window (debug builds
keep the console; all flags work from a terminal in both).

| Menu row | Action |
|---|---|
| `AgentBus: N apps connected` / `broker offline` / `FROZEN` | Status header (updates every ~3 s). Frozen banner mirrors the Studio e-stop banner. |
| Emergency Stop / Resume | `a2g.broker.emergency_stop` / `a2g.broker.resume` — same path as `abus stop` / `abus resume`. Fails closed with `-32007` semantics while frozen. |
| Copy MCP Config → Claude Desktop / Cursor | Copies the editor JSON (Streamable HTTP `http://127.0.0.1:4121/mcp` + bearer `session.token`) to the clipboard. Paste into `claude_desktop_config.json` / Cursor MCP settings. |
| Launch at login (checked) | OS autostart toggle, persisted to `desktop.json`. Reads OS truth at boot so manual Registry edits don't desync the checkbox. |
| Open Studio | Raises the running Studio window, or spawns it (install dir → dev `apps/studio/target/...` fallback). |
| Start broker | Attach-first: spawns a supervised `abusd` only when none is reachable; otherwise reports "already running". |
| Restart broker | Restarts the **tray-supervised** child (kill → wait for endpoint release → spawn). Refuses a manually started broker — stop it yourself first. |
| Quit | Exits the tray (supervised children keep running). |

## Files

- Config: `<config-dir>/desktop.json` beside `policy.toml`
  (`AGENTBUS_CONFIG_DIR` overrides; `%APPDATA%\agentbus\agentbus\config`
  on Windows). Schema: `{ autostart, autoOpenStudio, brokerAutostart }`.
- State: lock `agentbus-tray.lock`, pids `agentbus-tray-abusd.pid` /
  `agentbus-tray-studio.pid` in the state dir (`AGENTBUS_STATE_DIR`
  overrides; `%LOCALAPPDATA%\agentbus\agentbus\data` on Windows).
- Token: `session.token` resolution is shared with `abusd`
  (`$AGENTBUS_STATE_DIR` → `$XDG_CONFIG_HOME` → home `.config`).

## Headless / scripting

No display needed (used by CI smoke):

```powershell
agentbus-tray --dump-menu            # human-readable menu snapshot
agentbus-tray --dump-menu --json     # {"online","frozen","appCount","apps"}
agentbus-tray --check-single-instance  # proves the lock path, exits 0/1
agentbus-tray --print-mcp-config claude  # Claude Desktop JSON to stdout
agentbus-tray --print-mcp-config cursor  # Cursor JSON to stdout
agentbus-tray --start-broker           # spawn supervised abusd when offline
agentbus-tray --restart-broker         # restart the supervised child
agentbus-tray --minimized            # skip Studio auto-open at boot
```

## Troubleshooting

- **Menu says broker offline:** start `abusd` (or menu → Start broker).
  The hint names the exact pipe/socket tried
  (`\\.\pipe\agentbus-<user>-v1` on Windows).
- **Second launch exits silently:** by design — single-instance
  (`agentbus-tray.lock`); the first instance owns the icon.
- **Copy MCP fails:** broker offline (no `session.token` yet), or clipboard
  busy — retry; the error names the checked token paths, never the secret.
- **Autostart toggle fails:** needs write access to HKCU Run (Windows) /
  LaunchAgents (macOS) / `~/.config/autostart` (Linux); the menu logs the
  OS error to stderr.
- **Clicks do nothing:** the icon needs the Win32 message pump — make
  sure you run a build containing the `pump_windows` loop (all builds
  after 2026-11-23). Open the menu with **right-click**; left-click only
  refreshes the tooltip.
- **A console window pops up:** expected for debug builds only; release
  builds (`--release`, CI artifacts, installer) are GUI-subsystem.
- **"Only one usage of each socket address" (10048) on start/restart:**
  fixed — Start is attach-first (no-op when a broker answers), Restart
  only touches the tray-supervised child and waits for the endpoint to
  free. A manually started broker is never killed: stop it yourself.
  If you still see 10048, a stale `abusd` holds 4120/4121 — check
  `tasklist` / the tray pid file in the state dir.
- **Studio not found:** install it next to the tray, set
  `AGENTBUS_STUDIO_EXE`, or build `apps/studio` (dev-layout fallback).
