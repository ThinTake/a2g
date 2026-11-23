# M6.4 — Interactive Tool Runner & Human-in-the-Loop Controls

## Goal
Zero-JSON tool execution: the selected tool's Draft 2020-12 `inputSchema`
becomes a live form; the execution bar (reason + visualMode + surfacePolicy +
Execute) runs it; the result drawer shows latency, payload, state deltas,
and one-click Undo when `actionId` allows.

## Current state
- M6.3 selects a tool; no form, no invoke path UI.

## Design
### `schema_form.rs`: recursive interpreter (local form model, not wire types)
- `object` → collapsible section (required marked); `array` → dynamic list
  (add/remove rows); `string` → `TextInput` (or `Select` when `enum`);
  `number/integer` with `minimum/maximum` → stepper or bounded slider;
  `boolean` → `Switch`; `null`/unions → best-effort with a raw-JSON escape
  hatch per field (the ONLY place raw JSON is acceptable, and always
  optional). `default` values prefill; `$ref`/`allOf/oneOf` → support the
  subset `abus` payloads actually use, document the rest as "paste JSON".
- Validation: type/required/`minimum/maximum`/`enum`/`minLength` etc.
  checked continuously; Execute disabled until valid, errors inline per
  field. Assemble the final `arguments` object with JSON-Pointer-ish paths.
- Keep the interpreter pure + unit-testable (no Rune imports in the core
  mapping; thin `views/runner.rs` binding layer).

### Execution bar + drawer (`views/runner.rs`)
- Bar: `reason` (`TextInput`, → `ExecutionContext.reason`), `visualMode`
  segmented (`fast/telegraph/confirm/step-by-step`, default = tool's
  `defaultVisualMode`), `surfacePolicy` picker
  (`ensure_visible/focus_and_raise/background`, destructive forced to
  `confirm` + `focus_and_raise` per §11.2 — show the escalation, don't hide
  it), prominent Execute (`Button` contrast variant).
- Invoke: `a2g.tool.invoke { target, arguments, executionContext:
  { agentId: "studio", visualMode, surfacePolicy, reason } }` via
  `StudioCmd`; progress state → `durationMs` badge on completion.
- Drawer: formatted payload viewer (`Markdown`/rich text for JSON),
  `stateDelta` list (JSON-Pointer paths + before/after), Undo button →
  `a2g.tool.undo { targetInstance, actionId }` when `undoable &&
  actionId.is_some()`; undo result appends its own delta. Errors render
  code + message honestly (`-32006/-32007/-32009/-32010` each get a
  distinct, non-technical explanation line).
- HITL: `confirm`/`step-by-step` broker prompts render inline (Approve/
  Reject), NOT as detached dialogs; human-takeover preemption (`-32010`)
  is a first-class result state.

## Target tree
`src/schema_form.rs` (pure), `src/views/runner.rs`, form fixtures in
`src/scenes.rs`.

## Tests
- `tests/form_matrix.rs`: schema→controls matrix (nested object, array of
  objects, enum, bounded number, bool, required-missing) — asserts control
  kinds via `--tree` without a window.
- Unit: validation table, argument assembly (pointer paths), escalation
  rule (destructive ⇒ confirm+focus_and_raise even if the picker says
  otherwise).
- Headless scenes: `runner-complex` (kitchen-sink schema renders without
  overlap at 1280×800 + narrow 900×600), `runner-result` (payload + delta +
  enabled Undo), `runner-error` (`-32006` denial copy).

## Acceptance
- [ ] A tool with nested objects + enum + bounded numbers renders usable
      controls; no JSON typed at any point.
- [ ] Execute → latency badge + deltas visible; Undo reverts and shows its
      own delta. Destructive tool shows forced confirm escalation.
- [ ] Invalid input disables Execute with per-field messages (no
      send-then-error round trips for local rules).

## Risks
- Exotic schemas (`oneOf` caption contests) → graceful raw-JSON fallback per
  field + logged gap list for later milestones; never block the common path.
- Long-running/async jobs (`Accepted`/`jobId`) → drawer shows progress state
  with cancel affordance (exact cancel method verified against `methods.rs`
  `ToolCancelParams` at build time).
