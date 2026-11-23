# M5.1 — Trait Abstraction & Non-Windows Stub

## Goal
Create `crates/abusd/src/window/` with the `OsWindowAdapter` trait and error
mapping, plus a `#[cfg(not(windows))]` stub so Linux/macOS compile warning-free
and every window RPC returns `-32008 WindowOperationFailed` with the exact
human-readable message `"OS window management is not yet supported on this platform"`.
No live behavior yet — this milestone is the seam every later milestone builds on.

## Current state
- No `crates/abusd/src/window/` exists; `lib.rs` has
  `broker, mcp, security, server, transport` only.
- `RpcError::window_operation_failed(detail)` (`-32008`) already exists in
  `crates/a2g-protocol/src/rpc.rs:175` — reuse it, do not invent a new code.
- Router stubs (`router.rs` ~374, ~451) return `DeferredResult::phase5`; M5.4/M5.5
  replace them, not this milestone.

## Design
### `crates/abusd/src/window/adapter.rs` (NEW)
- Copy the contract from the brief verbatim:
  `list_displays`, `resolve_window(pid) -> usize`, `get_window_state`,
  `apply_geometry(handle, bounds, state, always_on_top, animate)`,
  `raise_window(handle, focus)` — all `Send + Sync`, all returning
  `Result<_, WindowError>`.
- `WindowError`: `NotFound(u32)`, `DisplayNotFound(String)`,
  `PlatformError(String)`, `UnsupportedPlatform` (thiserror, messages per brief).
- `impl WindowError { pub fn to_rpc(&self) -> RpcError }`:
  - `UnsupportedPlatform` → `window_operation_failed("OS window management is not yet supported on this platform")`.
  - `NotFound(pid)` → `window_operation_failed("Target window HWND/handle not found for pid {pid}")`.
  - `DisplayNotFound(d)` / `PlatformError(s)` → `window_operation_failed(s)`.
  - Helper `pub fn is_unsupported(&self) -> bool` for tests.

### `crates/abusd/src/window/stub.rs` (NEW, `#[cfg(not(windows))]`)
- `pub struct StubWindowAdapter;` with all five methods returning
  `Err(WindowError::UnsupportedPlatform)` — exact body from the brief.
- Zero Win32 imports; `#[allow(dead_code)]` is forbidden — the trait use must
  keep everything live on all targets.

### `crates/abusd/src/window/mod.rs` (NEW)
- `pub mod adapter; pub mod engine; pub mod snapshots;` (engine/snapshots land
  as empty-signature stubs here if M5.3/M5.5 run in parallel — see Dependencies).
- `#[cfg(windows)] pub mod win32; #[cfg(not(windows))] pub mod stub;`
- `pub fn adapter() -> ...` factory returning `Arc<dyn OsWindowAdapter>`:
  `Win32Adapter` on Windows, `StubWindowAdapter` elsewhere. Broker holds one
  instance (field added in M5.4; this milestone only proves the factory compiles
  on both targets).
- Re-export `OsWindowAdapter, WindowError`.

### `crates/abusd/src/lib.rs` (EDIT)
- Add `pub mod window;`.

## Tests
- Unit: each `WindowError` variant maps to `-32008` with the right message
  (pin the `UnsupportedPlatform` string exactly — operators grep for it).
- Cross-compile gate (the real test of this milestone):
  `cargo check --target x86_64-unknown-linux-gnu` (needs the target installed;
  CI installs it once) — zero errors, zero warnings.
- Existing suites untouched and green: `cargo test --workspace`.

## Acceptance checklist
- [ ] `cargo check` (host) and `cargo check --target x86_64-unknown-linux-gnu`
  both clean; `clippy -D warnings` clean on host.
- [ ] `WindowError::UnsupportedPlatform.to_rpc().code == -32008` and message matches
  the brief byte-for-byte.
- [ ] No router behavior change yet (stubs still return `DeferredResult::phase5`).

## Risks
- `#[cfg]` drift (Windows-only code leaking into shared files) → keep ALL Win32
  imports inside `win32/`; `adapter.rs`/`mod.rs` import only `a2g-protocol` types.
- Someone "fixes" the stub to return success → the M5.6 stub test pins `-32008`
  for all five methods so this can never regress silently.

## Dependencies
- Blocks M5.2–M5.6 (everything names the trait).
- `engine.rs`/`snapshots.rs` function signatures should be frozen alongside this
  milestone (even as `todo!()` stubs) so M5.3 and M5.5 can proceed in parallel
  without merge conflicts.
