# 01 — Protocol (`a2g-protocol`): how it works

Source: `crates/a2g-protocol/src/`. Spec: `specs/A2G-Protocol-and-AgentBus-Specification.md` §§2.2, 4–5, 10.2, 12.

## URIs (`uri.rs`)

Format: `a2g://<app_id>/<instance_id>/<namespace>/<identifier>`

- `namespace` ∈ `tools | states | events | window` (anything else is rejected).
- `@focused` is a legal `instance_id` in *targets* (controller → broker) and resolves
  to the app's most-recently-focused instance. It never appears in topics or cache keys.
- `*` is legal in *subscription patterns*: `*` in app/instance/namespace matches any
  segment; in the identifier `*` matches any char sequence (including `.`), so
  `render.*` matches `render.failed`. `**` is accepted as an alias for `*`.

```rust
let uri: A2gUri = "a2g://studio.j2v.editor/win-1/tools/timeline.seek".parse()?;
assert_eq!(uri.canonical_instance_uri(), "a2g://studio.j2v.editor/win-1");
assert!(uri.matches_pattern("a2g://studio.j2v.editor/*/tools/timeline.*"));
```

## Envelopes (`rpc.rs`)

`RpcRequest { jsonrpc: "2.0", id, method, params? }`,
`RpcNotification { jsonrpc, method, params? }` (no `id`),
`RpcResponse { jsonrpc, id, result? / error? }` (exactly one of result/error).
`RpcId` is `String | i64` (untagged). Every NDJSON line parses as `RpcMessage`.

## Errors — all ten (`-32001…-32010`)

| Code | Constructor | When |
|---|---|---|
| -32001 | `ElementNotMounted` | tool/state not mounted in current view |
| -32002 | `UserRejectedAction` | human rejected `confirm` |
| -32003 | `ConfirmationTimeout` | 60 s confirm timeout |
| -32004 | `UndoUnavailable` | not top of LIFO stack or superseded |
| -32005 | `InstanceDisconnected` | app gone / call timeout |
| -32006 | `PermissionDenied` | trust-tier / policy block |
| -32007 | `EmergencyStop` | global hotkey abort |
| -32008 | `WindowOperationFailed` | OS rejected window op |
| -32009 | `StateRevisionConflict` | `expectedStateRevisions` mismatch (GUI untouched) |
| -32010 | `HumanPreempted` | human input during telegraph (relayed, never retried) |

## Schemas + methods

- `manifest.rs`: `TrustTier`, `CapabilityTier`, `VisualMode`, `SurfacePolicy`,
  `ExecutionMode`, `GuiToolSchema`, `StateMountSchema`, `EventTopicSchema`,
  `ExecutionContext`, `AppInstanceManifest`, `Capabilities`.
- `methods.rs`: typed params/results for `session.register`, `capabilities.patch`,
  `tool.invoke` (+`expectedStateRevisions`), sync `completed` / async `accepted`,
  `tool.undo/progress/cancel`, `state.read/delta/snapshot`, `events.subscribe/emit/dispatch`, `session.ping`,
  plus Phase-2 discovery: `apps.list/inspect` (`AppSummary`, `AppsInspectParams/Result`)
  and Phase-5 deferred stubs (`WindowSnapParams`, `WorkspaceTile/RestoreParams`, `DeferredResult`).
- `window.rs`: `LogicalRect`, `DisplayInfo`, `WindowGeometryState`, `SnapZone`,
  `WorkspaceLayoutPreset`, `WindowLifecycleState` (consumed in Phase 5; needed now for manifests).
- `state.rs`: `Rfc6902PatchOperation` (`test`-op failure = resync trigger).

## Codegen (do not hand-edit output)

```powershell
cargo run -p a2g-protocol --bin generate-artifacts
# writes schemas/*.schema.json (schemars, Draft 2020-12 $schema marker)
#   and packages/core/src/generated/*.ts (ts-rs, `unknown` / `Record<string, unknown>` for JSON values)
git status --porcelain schemas/ packages/core/src/generated/  # empty = no drift
```

`serde_json::Value` fields use `#[ts(type = "...")]` because `ts-rs` has no `Value`
impl — the TS output is still correct (`unknown`), only the derive needs the hint.

## How to test

```powershell
cargo test -p a2g-protocol   # 72 tests: uri round-trips, wildcard table, spec fixtures, all 10 errors, NDJSON compactness, discovery/deferred wire types
```
