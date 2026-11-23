# M5.3 — Pure Rust Geometry & Tiling Engine (`window/engine.rs`)

## Goal
100% unit-tested, OS-agnostic tiling math: all 10 `SnapZone` rects, all 5
`WorkspaceLayoutPreset` layouts, ratio splits, gap handling, and min-size
clamping — pure functions over `a2g-protocol` types, runnable on Linux/macOS/Windows.

## Current state
- `SnapZone` (10 variants) and `WorkspaceLayoutPreset` (5 variants) exist in
  `crates/a2g-protocol/src/window.rs` as pure data — no math anywhere.
- Spec §10.4 gives exact formulas for `split-horizontal` and `main-and-stack`
  (reproduced below); remaining presets follow the same gap-convention by analogy.

## Design (`crates/abusd/src/window/engine.rs`, NEW — no `cfg`, no OS imports)
```rust
pub fn calculate_snap_rect(work_area: &LogicalRect, zone: SnapZone, gap_px: f64) -> LogicalRect;
pub struct TilingSlot { pub target_instance: String, pub role: String, pub focus: bool }
pub fn calculate_tiling_layout(work_area: &LogicalRect, preset: WorkspaceLayoutPreset,
    slots: &[TilingSlot], ratios: Option<&[f64]>, gap_px: f64) -> Vec<(String, LogicalRect)>;
pub fn clamp_to_min(rect: LogicalRect, min: Option<&MinMaxSize>) -> LogicalRect;
```
- **Snap zones** (all relative to `workArea`, gap `G`):
  halves split the indicated axis with `G` on outer edges and `G/2`-style
  centering kept simple: each half = `(W∓G)/2` inset by `G` from the workArea
  origin; quadrants compose both axes; `center-80`/`center-60` center 80%/60% of
  `workArea` (gap ignored when it would invert the rect — clamp to ≥1px).
- **Tiling** (spec §10.4 formulas, generalized):
  - `split-horizontal` (2–3 windows): `Aw = Ww − (n+1)G`, `Ah = Wh − 2G`;
    widths `round(Aw·ri)` (default ratios equal; normalize when `Σr ≠ 1`);
    last window absorbs rounding remainder so slots exactly fill `Aw`.
  - `split-vertical`: transpose of horizontal.
  - `main-and-stack`: main = left column `round(Aw·r_main)` × full `Ah`;
    each of N stack windows = `round(Aw·r_stack)` × `floor((Ah − (N−1)G)/N)`.
  - `grid-2x2`: 2×2 quadrants with `G` gutters (extra slots beyond 4 → error).
  - `pip-companion`: slot[0] = full `workArea`; slot[1] = bottom-right PiP
    `max(320×180, 25% of workArea)` inset by `G` (extra slots → error).
  - Arity errors → `EngineError::Arity { preset, got }` (router maps to `-32602`,
    NOT `-32008` — it is a caller bug, not an OS failure).
- **Clamping**: if `minSize` exceeds the slot, expand to `minSize` anchored at
  the slot origin (spec: "shifts adjacent slots or overlaps gracefully rather
  than failing") — never error, never shrink below 1px.
- All outputs rounded to whole DIPs (`f64.round()`) — sub-pixel rects cause
  blurry windows and flaky tests.

## Tests (`crates/abusd/tests/window_engine.rs`, NEW — runs everywhere)
- Snap: all 10 zones on a `1920×1080 @ (0,0), G=8` workArea pinned to exact
  expected rects (hand-computed in the test); `G=0` degenerates to exact halves.
- Layouts: `split-horizontal` 2-window with `[0.5, 0.5]` and `[0.65, 0.35]`
  reproduces the spec §10.4 worked example; `main-and-stack` 1+2 heights sum to
  `Ah` minus gutters; `grid-2x2` quadrants tile without overlap; `pip-companion`
  PiP sits inside workArea bottom-right.
- Edge cases: 3-window horizontal, ratio normalization (`[2, 1]` == `[2/3, 1/3]`),
  rounding-remainder absorption, min-size clamp expansion, arity errors.
- Target: every public function covered; `cargo test -p abusd --test window_engine`
  green on Windows AND Linux CI.

## Acceptance checklist
- [ ] All 10 zones + 5 presets produce sane, non-overlapping rects on a
  multi-DPI workArea (test with a `150%-scaled 2560×1440` fixture too).
- [ ] No OS imports in `engine.rs` (`grep windows:: window/engine.rs` empty);
  file compiles under `x86_64-unknown-linux-gnu`.
- [ ] Spec-formula conformance test cites §10.4 values explicitly.

## Risks
- Ambiguous spec corners (grid gutters, PiP size) → choices above are documented
  in the test names so a future spec clarification only changes numbers, not shape.
- Float rounding drift across platforms → round once at the end; never compare
  `f64` with `==` in tests (use exact integers after rounding).

## Dependencies
- Needs M5.1 signatures only; parallelizable with M5.2.
- Unblocks M5.4 (snap) and M5.5 (tile) — they call these functions, never
  reimplement rect math.
