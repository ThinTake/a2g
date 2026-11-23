# 03 — Registry, routing, policy, undo

Code: `crates/abusd/src/broker/{registry,router,policy,undo}.rs`. Spec §§5.1–5.5, 8.3, 11–12.

## Registration (`a2g.session.register`)

1. App sends `{manifest}`. The broker takes the manifest `pid` as `verifiedPid`
   (kernel attestation is Phase 4 — see overview for the stub note) and records
   `trustTier: "attested_local"`.
2. Seeds `StateCache` from every `StateMountSchema` (`uri → (revision, initialSnapshot)`).
3. Stores tools/states/events maps, the connection sender, and — if
   `manifest.focused` — the `focus[app_id] = canonical` entry for `@focused`.
4. Replies `{registered: true, canonicalInstanceUri, trustTier, verifiedPid, brokerVersion: "0.2.0"}`.

`@focused` resolution: any target/state URI with instance `@focused` resolves via
`focus[app_id]`; missing entry or unknown instance → `-32001` / `-32005`.

## Capability patching (`a2g.capabilities.patch`, notification)

Applies `toolsAdded/toolsRemoved/statesAdded/statesRemoved/eventsAdded/eventsRemoved`
to the live maps. Added states seed the cache (existing entries win); removed states
drop matching cache keys. Removing a tool only affects *future* invokes.

## Invoke routing (`a2g.tool.invoke`) — the 6-step path

1. **Resolve** `@focused` → concrete `canonicalInstanceUri`; unknown tool → `-32001`.
2. **Optimistic guard**: every `expectedStateRevisions[name]` is compared to the
   cached revision (`<canonical>/states/<name>`); mismatch → `-32009`, GUI untouched.
3. **Schema validation**: `arguments` checked against the tool's `inputSchema` with
   the `jsonschema` crate; failure → JSON-RPC `-32602` (uncompilable schemas log a
   warning and are skipped, never crash routing).
4. **Tier escalation** (`policy.rs`): `destructive` *always* becomes
   `visualMode: "confirm"` + `surfacePolicy: "focus_and_raise"`, even if the caller
   asked for `fast`/`background`. `read → fast`, `mutate → telegraph` defaults.
   Every invocation is appended to the audit log (`audit.jsonl` when configured).
5. **Per-instance FIFO** (§8.3): `mutate`/`destructive` calls for the same canonical
   instance serialize on a per-instance `Mutex`; `read` calls run concurrently.
6. **Correlation**: the broker rewrites the JSON-RPC `id` to `corr-<8hex>`, stores a
   pending entry `{controller_conn, original_id, instance_uri, is_mutating}`, forwards
   to the app, and awaits the app response (30 s cap → `-32005`). The awaiting task
   owns the *single* reply to the controller; `handle_response` only wakes it
   (no double-reply). `-32010 HumanPreempted` from the app is relayed verbatim.

`executionContext` forwarded to the app is the *escalated* one — verify with the E2E
escalation assertion (step 8).

## Undo (`a2g.tool.undo`) — strict LIFO

- Each instance has a stack. **Any completed mutating invoke supersedes all prior
  entries**; undoable ones (`undoAvailable: true` + `actionId`) then become the new top.
- Human-origin state deltas (`origin: "human"`) supersede the whole stack.
- `undo` of a non-top or superseded `actionId` → `-32004` **without app traffic**.
  Valid undo forwards like invoke; on `{"reverted": true}` the top is popped.

## Cancel (`a2g.tool.cancel`)

Controller sends the *original* `requestId`; the broker maps it to the internal
correlation id and forwards `{requestId: correlation, jobId?, reason?}` to the app
(wired to the SDK `AbortSignal` in Phase 3). Emergency-stop broadcast (`-32007`)
is Phase 5; the forwarding path already exists.

## Audit

`Broker::with_options(Some(path), …)` appends one JSON line per invoke/response
(`event`, `instance`, `tool`, `agent`) with a millisecond timestamp. Default
`Broker::new()` disables it (used by all tests).

## How to test

```powershell
cargo test -p abusd --lib broker            # policy table, LIFO transitions, patch apply
cargo test -p abusd --test e2e_ipc -- --nocapture   # steps 1-2, 5-10: the full matrix
```

Key E2E assertions to watch: `-32009` on stale guards, `-32602` on bad args,
`confirm`/`focus_and_raise` on the destructive forward, `-32004` on superseded undo.
