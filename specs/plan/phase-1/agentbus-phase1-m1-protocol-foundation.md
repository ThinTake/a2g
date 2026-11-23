# Milestone 1.1 — `a2g-protocol` Foundation

**Goal:** Pure, dependency-light wire crate. No `tokio`, no OS APIs.
**Spec refs:** §§2.2, 4, 5.1–5.5, 6, 8.3, 10.2, 12.

## Tasks

1. **Workspace scaffold**
   - Root `Cargo.toml`: `[workspace]` members `crates/*`, `[workspace.package]` version/edition/license, `[workspace.dependencies]` pins (`serde`, `serde_json`, `thiserror`, `json-patch`, `schemars`, `ts-rs`).
   - `crates/a2g-protocol/Cargo.toml` using `workspace = true` inheritance.
   - `crates/abus` stub crate (`--help` only) so workspace glob doesn't break; full CLI is Phase 2.
   - `pnpm-workspace.yaml` stub + empty `packages/core/src/generated/.gitkeep`.

2. **`uri.rs` — `A2gUri` parser/formatter**
   - Parse/format `a2g://<app_id>/<instance_id>/<namespace>/<identifier>`.
   - `namespace ∈ {tools, states, events, window}`; `identifier` dot-separated hierarchical path.
   - Support `@focused` alias + `*` wildcard segments; provide `matches_pattern(&self, pattern)` for glob use by M4 (keep `globset` itself in `abusd`, but matching semantics defined here).
   - Errors via `thiserror` (e.g., `UriParseError::BadScheme|BadNamespace|EmptySegment`).
   - Canonical helpers: `canonical_instance_uri() -> "a2g://<app>/<instance>"`.

3. **`rpc.rs` — JSON-RPC 2.0 envelopes**
   - `RpcRequest { jsonrpc: "2.0", id, method, params }`, `RpcResponse { jsonrpc, id, result|error }`, `RpcNotification { jsonrpc, method, params }`, `RpcError { code, message, data? }`.
   - `id`: `String | Number` untagged enum.
   - Standard error constructors for ALL TEN codes (request draft listed only 8 — add the missing two):
     `-32001 ElementNotMounted`, `-32002 UserRejectedAction`, `-32003 ConfirmationTimeout`, `-32004 UndoUnavailable`, `-32005 InstanceDisconnected`, `-32006 PermissionDenied`, `-32007 EmergencyStop`, `-32008 WindowOperationFailed`, `-32009 StateRevisionConflict`, `-32010 HumanPreempted`.

4. **`manifest.rs` + `methods.rs` — schemas + typed payloads**
   - Structs: `AppInstanceManifest`, `GuiToolSchema`, `StateMountSchema`, `EventTopicSchema`, `ExecutionContext`, `Rfc6902PatchOperation`, enums `TrustTier`, `CapabilityTier`, `VisualMode`, `SurfacePolicy`, `ExecutionMode` — exactly per §4.
   - Typed params/results for: `a2g.session.register`, `a2g.capabilities.patch`, `a2g.tool.invoke` (incl. `expectedStateRevisions`, `executionContext`), sync `completed` + `async_job` `accepted` responses, `a2g.tool.undo`, `a2g.tool.progress`, `a2g.tool.cancel`, `a2g.state.read/delta/snapshot`, `a2g.events.subscribe/emit/dispatch`, `a2g.session.ping`.
   - `window.rs`: `LogicalRect`, `DisplayInfo`, `WindowGeometryState`, `SnapZone`, `WorkspaceLayoutPreset`, `WindowLifecycleState` (needed by registry/M5 even though full tiling is Phase 5).
   - Derive `Serialize/Deserialize/JsonSchema/TsRs` on every wire type.

5. **Codegen pipeline**
   - `schemars` → `schemas/*.schema.json` (Draft 2020-12); `ts-rs` → `packages/core/src/generated/*.ts`.
   - Provide `cargo run -p a2g-protocol --bin generate-artifacts` (or `xtask`) + document it. CI check: `git diff --exit-code schemas/ packages/core/src/generated/`.
   - Rule: generated dirs never hand-edited.

## Acceptance criteria

- [ ] `cargo test -p a2g-protocol` passes: URI round-trips, `@focused`/`*` matching, JSON fixtures from spec §§5–6 serialize byte-identically (compact form), all 10 error codes constructible.
- [ ] `schemars` + `ts-rs` exports generate without warnings; drift check passes on clean tree.
- [ ] No `tokio`/`nix`/`windows` in `a2g-protocol` dependency closure (`cargo tree` review).

## Tests to write

- `uri_tests.rs`: valid parse/format, reject bad scheme/namespace, `@focused` resolution helper, wildcard matching table.
- `schema_tests.rs`: round-trip each spec JSON example (§§5.1–5.5, 6.1–6.3, 7.1–7.3); snapshot-test one generated `.schema.json` + one `.ts` file.
