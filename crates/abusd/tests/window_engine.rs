//! Phase 5 engine contract (M5.3/M5.6): OS-independent tiling math.
//! Runs on every platform (Windows + Linux CI). Hand-computed fixtures;
//! the split-horizontal 2-window case reproduces the spec §10.4 worked
//! example (`Aw = Ww − 3G`, `round(Aw·ri)`, last window absorbs remainder).

use a2g_protocol::window::{LogicalRect, MinMaxSize, SnapZone, WorkspaceLayoutPreset};
use abusd::window::engine::{
    calculate_snap_rect, calculate_tiling_layout, clamp_to_min, parse_preset, parse_zone,
    EngineError, TilingSlot,
};

fn work() -> LogicalRect {
    LogicalRect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    }
}

fn close(a: &LogicalRect, b: &LogicalRect) -> bool {
    (a.x - b.x).abs() < 0.5
        && (a.y - b.y).abs() < 0.5
        && (a.width - b.width).abs() < 0.5
        && (a.height - b.height).abs() < 0.5
}

fn rect(x: f64, y: f64, w: f64, h: f64) -> LogicalRect {
    LogicalRect {
        x,
        y,
        width: w,
        height: h,
    }
}

fn slot(uri: &str) -> TilingSlot {
    TilingSlot::new(uri, "", false)
}

#[test]
fn all_ten_snap_zones_pinned() {
    let w = work();
    let cases = [
        (SnapZone::LeftHalf, rect(8.0, 8.0, 948.0, 1064.0)),
        (SnapZone::RightHalf, rect(964.0, 8.0, 948.0, 1064.0)),
        (SnapZone::TopHalf, rect(8.0, 8.0, 1904.0, 528.0)),
        (SnapZone::BottomHalf, rect(8.0, 544.0, 1904.0, 528.0)),
        (SnapZone::TopLeft, rect(8.0, 8.0, 948.0, 528.0)),
        (SnapZone::TopRight, rect(964.0, 8.0, 948.0, 528.0)),
        (SnapZone::BottomLeft, rect(8.0, 544.0, 948.0, 528.0)),
        (SnapZone::BottomRight, rect(964.0, 544.0, 948.0, 528.0)),
        (SnapZone::Center80, rect(192.0, 108.0, 1536.0, 864.0)),
        (SnapZone::Center60, rect(384.0, 216.0, 1152.0, 648.0)),
    ];
    for (zone, expected) in cases {
        let got = calculate_snap_rect(&w, zone, 8.0);
        assert!(
            close(&got, &expected),
            "{zone:?}: got {got:?}, want {expected:?}"
        );
    }
}

#[test]
fn snap_zero_gap_degenerates_to_exact_halves() {
    let w = work();
    let left = calculate_snap_rect(&w, SnapZone::LeftHalf, 0.0);
    assert!(close(&left, &rect(0.0, 0.0, 960.0, 1080.0)), "{left:?}");
    let right = calculate_snap_rect(&w, SnapZone::RightHalf, 0.0);
    assert!(close(&right, &rect(960.0, 0.0, 960.0, 1080.0)), "{right:?}");
}

#[test]
fn snap_zone_name_parsing() {
    assert_eq!(parse_zone("left-half").unwrap(), SnapZone::LeftHalf);
    assert_eq!(parse_zone("center-60").unwrap(), SnapZone::Center60);
    assert!(matches!(
        parse_zone("diagonal"),
        Err(EngineError::UnknownZone(_))
    ));
    assert_eq!(
        parse_preset("split-horizontal").unwrap(),
        WorkspaceLayoutPreset::SplitHorizontal
    );
    assert!(matches!(
        parse_preset("spiral"),
        Err(EngineError::UnknownPreset(_))
    ));
}

#[test]
fn split_horizontal_matches_spec_section_10_4() {
    // Spec §10.4: Aw = Ww − 3G, Ah = Wh − 2G, width = round(Aw·ri).
    let w = work();
    let slots = vec![slot("a2g://a/1"), slot("a2g://a/2")];
    let out = calculate_tiling_layout(
        &w,
        WorkspaceLayoutPreset::SplitHorizontal,
        &slots,
        Some(&[0.65, 0.35]),
        8.0,
    )
    .unwrap();
    assert_eq!(out.len(), 2);
    // Aw = 1920 − 24 = 1896; 1896·0.65 = 1232.4 → 1232; 1896·0.35 = 663.6 → 664.
    assert!(
        close(&out[0].1, &rect(8.0, 8.0, 1232.0, 1064.0)),
        "{:?}",
        out[0].1
    );
    assert!(
        close(&out[1].1, &rect(1248.0, 8.0, 664.0, 1064.0)),
        "{:?}",
        out[1].1
    );
}

#[test]
fn split_horizontal_three_windows_absorbs_remainder() {
    let w = work();
    let slots = vec![slot("a"), slot("b"), slot("c")];
    let out = calculate_tiling_layout(
        &w,
        WorkspaceLayoutPreset::SplitHorizontal,
        &slots,
        None,
        8.0,
    )
    .unwrap();
    // Aw = 1920 − 32 = 1888; 1888/3 = 629.33 → 629,629,630 (remainder in last).
    let total: f64 = out.iter().map(|(_, r)| r.width).sum();
    assert_eq!(total, 1888.0);
    assert_eq!(out[2].1.width, 630.0);
    // Exact fill: last right edge == work right edge − G.
    let last_right = out[2].1.x + out[2].1.width;
    assert_eq!(last_right, 1920.0 - 8.0);
}

#[test]
fn split_vertical_is_transposed() {
    let w = work();
    let slots = vec![slot("a"), slot("b")];
    let out = calculate_tiling_layout(
        &w,
        WorkspaceLayoutPreset::SplitVertical,
        &slots,
        Some(&[0.5, 0.5]),
        8.0,
    )
    .unwrap();
    // Ah = 1080 − 24 = 1056; each 528; Aw = 1904.
    assert!(
        close(&out[0].1, &rect(8.0, 8.0, 1904.0, 528.0)),
        "{:?}",
        out[0].1
    );
    assert!(
        close(&out[1].1, &rect(8.0, 544.0, 1904.0, 528.0)),
        "{:?}",
        out[1].1
    );
}

#[test]
fn main_and_stack_fills_column_exactly() {
    let w = work();
    let slots = vec![slot("main"), slot("s1"), slot("s2")];
    let out = calculate_tiling_layout(
        &w,
        WorkspaceLayoutPreset::MainAndStack,
        &slots,
        Some(&[0.65, 0.35]),
        8.0,
    )
    .unwrap();
    assert_eq!(out.len(), 3);
    // Main: 1232 × 1064 at (8,8); stack: 664 wide, 528 tall each.
    assert!(
        close(&out[0].1, &rect(8.0, 8.0, 1232.0, 1064.0)),
        "{:?}",
        out[0].1
    );
    assert!(
        close(&out[1].1, &rect(1248.0, 8.0, 664.0, 528.0)),
        "{:?}",
        out[1].1
    );
    assert!(
        close(&out[2].1, &rect(1248.0, 544.0, 664.0, 528.0)),
        "{:?}",
        out[2].1
    );
}

#[test]
fn grid_2x2_quadrants_do_not_overlap() {
    let w = work();
    let slots = vec![slot("a"), slot("b"), slot("c"), slot("d")];
    let out =
        calculate_tiling_layout(&w, WorkspaceLayoutPreset::Grid2x2, &slots, None, 8.0).unwrap();
    assert_eq!(out.len(), 4);
    for i in 0..4 {
        for j in (i + 1)..4 {
            let (a, b) = (&out[i].1, &out[j].1);
            let disjoint = a.x + a.width <= b.x
                || b.x + b.width <= a.x
                || a.y + a.height <= b.y
                || b.y + b.height <= a.y;
            assert!(disjoint, "overlap: {a:?} vs {b:?}");
        }
    }
}

#[test]
fn pip_companion_pins_to_bottom_right() {
    let w = work();
    let slots = vec![slot("main"), slot("pip")];
    let out = calculate_tiling_layout(&w, WorkspaceLayoutPreset::PipCompanion, &slots, None, 8.0)
        .unwrap();
    assert!(
        close(&out[0].1, &rect(8.0, 8.0, 1904.0, 1064.0)),
        "{:?}",
        out[0].1
    );
    // PiP = max(320×180, 25% of work area) inset by G from bottom-right.
    let pip = &out[1].1;
    assert_eq!((pip.width, pip.height), (480.0, 270.0));
    assert_eq!((pip.x + pip.width, pip.y + pip.height), (1912.0, 1072.0));
}

#[test]
fn arity_and_ratio_errors_are_caller_bugs() {
    let w = work();
    let one = vec![slot("a")];
    let five = vec![slot("a"), slot("b"), slot("c"), slot("d"), slot("e")];
    assert!(matches!(
        calculate_tiling_layout(&w, WorkspaceLayoutPreset::SplitHorizontal, &one, None, 8.0),
        Err(EngineError::Arity { .. })
    ));
    assert!(matches!(
        calculate_tiling_layout(&w, WorkspaceLayoutPreset::Grid2x2, &five, None, 8.0),
        Err(EngineError::Arity { .. })
    ));
    assert!(matches!(
        calculate_tiling_layout(&w, WorkspaceLayoutPreset::PipCompanion, &one, None, 8.0),
        Err(EngineError::Arity { .. })
    ));
    let two = vec![slot("a"), slot("b")];
    assert!(matches!(
        calculate_tiling_layout(
            &w,
            WorkspaceLayoutPreset::SplitHorizontal,
            &two,
            Some(&[0.5]),
            8.0
        ),
        Err(EngineError::InvalidRatios(_))
    ));
}

#[test]
fn ratio_normalization_two_to_one() {
    let w = work();
    let slots = vec![slot("a"), slot("b")];
    let explicit = calculate_tiling_layout(
        &w,
        WorkspaceLayoutPreset::SplitHorizontal,
        &slots,
        Some(&[2.0, 1.0]),
        0.0,
    )
    .unwrap();
    let normalized = calculate_tiling_layout(
        &w,
        WorkspaceLayoutPreset::SplitHorizontal,
        &slots,
        Some(&[2.0 / 3.0, 1.0 / 3.0]),
        0.0,
    )
    .unwrap();
    assert_eq!(explicit, normalized);
    // Aw = 1920; 1280 + 640.
    assert_eq!(explicit[0].1.width, 1280.0);
    assert_eq!(explicit[1].1.width, 640.0);
}

#[test]
fn clamp_to_min_expands_from_slot_origin() {
    let small = rect(8.0, 8.0, 100.0, 100.0);
    let min = MinMaxSize {
        width: 200.0,
        height: 50.0,
    };
    let got = clamp_to_min(small, Some(&min));
    assert_eq!(
        (got.x, got.y, got.width, got.height),
        (8.0, 8.0, 200.0, 100.0)
    );
    let same = rect(8.0, 8.0, 300.0, 300.0);
    assert_eq!(clamp_to_min(same.clone(), Some(&min)).width, 300.0);
    assert_eq!(clamp_to_min(same, None).width, 300.0);
}

#[test]
fn hidpi_fixture_stays_sane() {
    // 150%-scaled 2560×1440 work area: halves must tile exactly.
    let w = LogicalRect {
        x: 0.0,
        y: 0.0,
        width: 2560.0,
        height: 1440.0,
    };
    let left = calculate_snap_rect(&w, SnapZone::LeftHalf, 10.0);
    let right = calculate_snap_rect(&w, SnapZone::RightHalf, 10.0);
    assert_eq!(left.x, 10.0);
    assert_eq!(left.x + left.width + 10.0 + right.width, 2560.0 - 10.0);
    assert!(left.width > 0.0 && right.width > 0.0);
}
