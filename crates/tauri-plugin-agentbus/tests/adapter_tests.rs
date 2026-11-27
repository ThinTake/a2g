use a2g_protocol::window::{LogicalRect, SnapZone};
use tauri_plugin_agentbus::window_adapter::compute_snap_rect;
use tauri_plugin_agentbus::Builder;

#[test]
fn test_compute_snap_rect_all_zones() {
    let work_area = LogicalRect {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    };
    let gap = 10.0;

    // 1. Left half
    let left = compute_snap_rect(SnapZone::LeftHalf, &work_area, gap);
    assert_eq!(left.x, 10.0);
    assert_eq!(left.y, 10.0);
    assert_eq!(left.width, (1920.0 / 2.0) - 15.0);
    assert_eq!(left.height, 1080.0 - 20.0);

    // 2. Right half
    let right = compute_snap_rect(SnapZone::RightHalf, &work_area, gap);
    assert_eq!(right.x, (1920.0 / 2.0) + 5.0);
    assert_eq!(right.y, 10.0);
    assert_eq!(right.width, (1920.0 / 2.0) - 15.0);
    assert_eq!(right.height, 1080.0 - 20.0);

    // 3. Top half
    let top = compute_snap_rect(SnapZone::TopHalf, &work_area, gap);
    assert_eq!(top.x, 10.0);
    assert_eq!(top.y, 10.0);
    assert_eq!(top.width, 1920.0 - 20.0);
    assert_eq!(top.height, (1080.0 / 2.0) - 15.0);

    // 4. Center 80
    let c80 = compute_snap_rect(SnapZone::Center80, &work_area, gap);
    assert_eq!(c80.width, 1920.0 * 0.8);
    assert_eq!(c80.height, 1080.0 * 0.8);
    assert_eq!(c80.x, (1920.0 - c80.width) / 2.0);
    assert_eq!(c80.y, (1080.0 - c80.height) / 2.0);

    // 5. Center 60
    let c60 = compute_snap_rect(SnapZone::Center60, &work_area, gap);
    assert_eq!(c60.width, 1920.0 * 0.6);
    assert_eq!(c60.height, 1080.0 * 0.6);
    assert_eq!(c60.x, (1920.0 - c60.width) / 2.0);
    assert_eq!(c60.y, (1080.0 - c60.height) / 2.0);
}

#[test]
fn test_plugin_builder_configuration() {
    let builder = Builder::new("com.agentbus.tauri-app", "window-main")
        .app_name("AgentBus Demo")
        .endpoint(r"\\.\pipe\agentbus-test-v1")
        .window_label("custom-win");

    assert_eq!(builder.app_id, "com.agentbus.tauri-app");
    assert_eq!(builder.instance_id, "window-main");
    assert_eq!(builder.window_label, "custom-win");
    assert_eq!(builder.app_name.as_deref(), Some("AgentBus Demo"));
    assert_eq!(
        builder.endpoint.as_deref(),
        Some(r"\\.\pipe\agentbus-test-v1")
    );
}
