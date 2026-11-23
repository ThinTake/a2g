use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

// ---------- window.rs: §10.2 schemas ----------

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct LogicalRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum WindowLifecycleState {
    Normal,
    Minimized,
    Maximized,
    Fullscreen,
    Pip,
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum SnapZone {
    #[serde(rename = "left-half")]
    LeftHalf,
    #[serde(rename = "right-half")]
    RightHalf,
    #[serde(rename = "top-half")]
    TopHalf,
    #[serde(rename = "bottom-half")]
    BottomHalf,
    #[serde(rename = "top-left")]
    TopLeft,
    #[serde(rename = "top-right")]
    TopRight,
    #[serde(rename = "bottom-left")]
    BottomLeft,
    #[serde(rename = "bottom-right")]
    BottomRight,
    #[serde(rename = "center-80")]
    Center80,
    #[serde(rename = "center-60")]
    Center60,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema, TS)]
#[serde(rename_all = "kebab-case")]
#[ts(export)]
pub enum WorkspaceLayoutPreset {
    #[serde(rename = "split-horizontal")]
    SplitHorizontal,
    #[serde(rename = "split-vertical")]
    SplitVertical,
    #[serde(rename = "main-and-stack")]
    MainAndStack,
    #[serde(rename = "grid-2x2")]
    Grid2x2,
    #[serde(rename = "pip-companion")]
    PipCompanion,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct DisplayInfo {
    #[serde(rename = "displayId")]
    pub display_id: String,
    pub name: String,
    #[serde(rename = "isPrimary")]
    pub is_primary: bool,
    #[serde(rename = "scaleFactor")]
    pub scale_factor: f64,
    pub bounds: LogicalRect,
    #[serde(rename = "workArea")]
    pub work_area: LogicalRect,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct WindowGeometryState {
    #[serde(rename = "instanceUri")]
    pub instance_uri: String,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        rename = "osWindowHandle"
    )]
    pub os_window_handle: Option<String>,
    #[serde(rename = "displayId")]
    pub display_id: String,
    pub state: WindowLifecycleState,
    pub focused: bool,
    pub visible: bool,
    #[serde(rename = "alwaysOnTop")]
    pub always_on_top: bool,
    pub bounds: LogicalRect,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_size: Option<MinMaxSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_size: Option<MinMaxSize>,
    #[serde(default, skip_serializing_if = "Option::is_none", rename = "snapZone")]
    pub snap_zone: Option<SnapZone>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema, TS)]
#[ts(export)]
pub struct MinMaxSize {
    pub width: f64,
    pub height: f64,
}
