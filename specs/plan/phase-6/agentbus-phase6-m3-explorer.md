# M6.3 — Connected Apps Explorer & Capability Inspector

## Goal
Sidebar tree of every connected app + detail inspector: reverse-DNS appId,
verified PID, window title, `@focused` marker, live tool/state/event count
badges; tool list by tier with visual-mode/undoability, state registry with
revision counters, event topics with debounce hints.

## Current state
- M6.2 hydrates the store; shell has a placeholder main pane.

## Design
- `views/explorer.rs`: `Sidebar` sections (focused first, then alphabetical);
  `SidebarRow` per instance (`.key(instanceUri)`), avatar/title/subtitle =
  `appId` + `PID · title`, `RowStatus`/badge = counts, selected row drives
  the inspector. Virtualize past ~hundreds of rows (`Sidebar::virtual_rows`
  pattern). Type-to-jump + arrow keys come from the kit's focus group.
- Inspector (`views/explorer.rs` or `views/inspector.rs`): three kit
  `Accordion`/`List` sections —
  - Tools: `tier` chip (read/mutate/destructive), `defaultVisualMode`,
    `undoable` dot, `targetElementHint`; tap selects into M6.4's form.
  - States: `uri` + `revision` (monotonic; bumps animate in M6.5).
  - Events: `topic` + `defaultDebounceMs`.
- Reads `a2g-protocol` types directly (`AppSummary`, `GuiToolSchema`,
  `StateMountSchema`, `EventTopicSchema`); capability patches update in
  place (add/remove by name, never full-reset flicker).
- A11y: rows report `treeitem` (level/open/selected), controls named
  (`IconButton` always labelled), matching `rune-kit/tests/a11y` spirit.

## Target tree
`src/views/explorer.rs` (+ split `inspector.rs` if >800 lines), fixture
builders in `src/scenes.rs`.

## Tests
- Unit: patch application (add/remove idempotent), focused-resolution
  (`@focused` alias → canonical), badge counts.
- Headless scenes: `explorer-populated` (3 fixture apps incl. one focused,
  mixed tiers), `explorer-empty` (zero-state copy), `inspector-tool`
  (destructive tool shows confirm chip + undo dot). `--tree` asserts rows by
  `key`/`text` and selected state.

## Acceptance
- [ ] Two live apps → both rows with PID/title/counts; focusing a window in
      the OS flips the `@focused` marker live.
- [ ] Capability patch (app navigates views) adds/removes tools without list
      flicker or selection loss.
- [ ] Selecting a tool opens M6.4's form with its schema (deep link works
      headlessly via scene).

## Risks
- Large registries (hundreds of tools) → virtual rows + `memo` for stable
  subtrees; measure with a 1k-tool fixture scene.
- Stale `@focused` during races → last-writer-wins with broker timestamp;
  never invent focus locally.
