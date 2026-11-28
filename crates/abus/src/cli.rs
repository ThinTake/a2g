use clap::{Parser, Subcommand, ValueEnum};

/// AgentBus CLI — inspect, invoke, undo, and tail live `abusd` sessions.
#[derive(Parser, Debug)]
#[command(
    name = "abus",
    version,
    about = "AgentBus CLI — terminal harness for abusd"
)]
pub struct Cli {
    /// Override the abusd IPC endpoint (Unix socket path or Windows pipe name).
    /// Used for isolated test runs; defaults match `abusd` exactly.
    #[arg(long, global = true)]
    pub socket: Option<String>,

    /// Print raw JSON results (scripting/tests) instead of human tables.
    #[arg(long, global = true)]
    pub json: bool,

    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    /// List connected application instances and status (`a2g.apps.list`).
    Apps {
        #[command(subcommand)]
        command: AppsCommand,
    },
    /// Inspect mounted tools, states, and events for an app (`a2g.apps.inspect`).
    Inspect {
        /// Instance URI or `@focused` alias (e.g. `a2g://studio.j2v.editor/@focused`).
        instance_uri: String,
        /// Print full JSON Schemas (inputSchema/schema/payloadSchema).
        #[arg(long)]
        schema: bool,
    },
    /// State cache commands.
    State {
        #[command(subcommand)]
        command: StateCommand,
    },
    /// Invoke a tool on an app (`a2g.tool.invoke`).
    Call {
        /// Full tool target URI (e.g. `a2g://app/instance/tools/timeline.seek`).
        target_uri: String,
        /// Arguments: inline JSON, `@file.json`, or `-` (stdin). Default `{}`.
        #[arg(long, default_value = "{}")]
        args: String,
        /// Requested visual mode.
        #[arg(long, value_enum)]
        visual: Option<VisualArg>,
        /// Synthetic cursor gesture for 2-phase invoke (`click`, `hover`, `none`, ...).
        #[arg(long, value_enum)]
        cursor: Option<CursorGestureArg>,
        /// Requested surface policy.
        #[arg(long, value_enum)]
        surface: Option<SurfaceArg>,
        /// Human-readable reason for the call.
        #[arg(long)]
        reason: Option<String>,
        /// Override the agent id in `executionContext` (default `abus`).
        #[arg(long, default_value = "abus")]
        agent_id: String,
        /// Optimistic concurrency guards as JSON (`{"stateName": revision}`).
        #[arg(long)]
        expected_revisions: Option<String>,
    },
    /// Revert an action (`a2g.tool.undo`).
    Undo {
        /// Instance URI (e.g. `a2g://studio.j2v.editor/win-1`).
        instance_uri: String,
        /// Action id returned by `call`.
        action_id: String,
    },
    /// Event commands.
    Events {
        #[command(subcommand)]
        command: EventsCommand,
    },
    /// Daemon connectivity commands.
    Daemon {
        #[command(subcommand)]
        command: DaemonCommand,
    },
    /// Audit trail commands (Phase 4: `~/.local/state/agentbus/audit.jsonl`).
    Audit {
        #[command(subcommand)]
        command: AuditCommand,
    },
    /// Freeze the broker NOW: cancel in-flight calls with -32007 (Phase 4).
    /// Same effect as the global Emergency Stop hotkey.
    Stop {
        /// Human-readable reason recorded in the audit trail.
        #[arg(long)]
        reason: Option<String>,
    },
    /// Resume normal operation after `abus stop` / Emergency Stop (Phase 4).
    Resume,
    /// Single-window control (`a2g.window.*`, Phase 5 live on Windows).
    Window {
        #[command(subcommand)]
        command: WindowCommand,
    },
    /// Multi-app workspace commands (`a2g.workspace.*`, Phase 5 live on Windows).
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
    },
    /// Synthetic cursor choreography (`a2g.cursor.*`, v0.3.0).
    Cursor {
        #[command(subcommand)]
        command: CursorCommand,
    },
    /// Hybrid screen recording & timeline sidecar (`a2g.recording.*`, v0.3.0).
    Record {
        #[command(subcommand)]
        command: RecordCommand,
    },
}

#[derive(Subcommand, Debug)]
pub enum AppsCommand {
    /// List all registered apps.
    Ls,
}

#[derive(Subcommand, Debug)]
pub enum StateCommand {
    /// Read the live snapshot + revision of a state URI (`a2g.state.read`).
    Read {
        /// State URI (accepts `@focused`, e.g. `a2g://app/@focused/states/name`).
        state_uri: String,
    },
}

#[derive(Subcommand, Debug)]
pub enum EventsCommand {
    /// Tail live events (`a2g.events.subscribe` + dispatch stream).
    Tail {
        /// Subscription patterns (default `a2g://*/*/events/**`).
        patterns: Vec<String>,
        /// Debounce window in ms (default `0` = immediate, best for debugging).
        #[arg(long, default_value_t = 0)]
        debounce: u64,
    },
}

#[derive(Subcommand, Debug)]
pub enum DaemonCommand {
    /// Ping the broker and print version, socket path, and app count.
    Status,
    /// Reload `~/.config/agentbus/policy.toml` without restarting (Phase 4).
    ReloadPolicy,
}

#[derive(Subcommand, Debug)]
pub enum AuditCommand {
    /// Print the last N audit records (`audit.jsonl`).
    Tail {
        /// How many records to show (default 20).
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Only records whose agent id contains this substring.
        #[arg(long)]
        agent: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum WindowCommand {
    /// Query connected monitors, scale factors, and usable work areas
    /// (`a2g.window.list_displays`).
    ListDisplays,
    /// Snap a window to a semantic zone (`a2g.window.snap`).
    Snap {
        /// Instance URI (accepts `@focused`, e.g. `a2g://studio.j2v.editor/@focused`).
        instance: String,
        /// Snap zone.
        #[arg(value_enum)]
        zone: SnapZoneArg,
        /// Display id (default: the window's current display, else primary).
        #[arg(long)]
        display: Option<String>,
        /// Gap in device-independent pixels.
        #[arg(long, default_value_t = 8.0)]
        gap_px: f64,
        /// Focus the window after snapping.
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        focus: bool,
        /// Request animated move (best-effort on Win32).
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        animate: bool,
    },
    /// Set exact bounds / lifecycle / always-on-top (`a2g.window.configure`).
    Configure {
        /// Instance URI (accepts `@focused`).
        instance: String,
        /// Exact bounds as `x,y,WxH` in DIPs (e.g. `12,36,1260,1368`).
        #[arg(long)]
        bounds: Option<String>,
        /// Lifecycle state.
        #[arg(long, value_enum)]
        state: Option<WindowStateArg>,
        /// Focus (`--focused`) or unfocus (`--focused=false`) the window.
        #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
        focused: Option<bool>,
        /// Toggle always-on-top.
        #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true")]
        always_on_top: Option<bool>,
        /// Display id hint.
        #[arg(long)]
        display: Option<String>,
        /// Request animated move (best-effort on Win32).
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        animate: bool,
    },
}

#[derive(Subcommand, Debug)]
pub enum WorkspaceCommand {
    /// Tile instances with a preset (`a2g.workspace.tile`).
    Tile {
        /// Layout preset.
        #[arg(value_enum)]
        preset: TilePresetArg,
        /// Instance URIs to tile (accept `@focused` entries).
        instances: Vec<String>,
        /// Display id (default: primary).
        #[arg(long)]
        display: Option<String>,
        /// Width ratios as `a,b` (e.g. `0.65,0.35`); default is even split
        /// (65/35 for main-and-stack).
        #[arg(long)]
        ratios: Option<String>,
        /// Gap in device-independent pixels.
        #[arg(long, default_value_t = 8.0)]
        gap_px: f64,
        /// Minimize every window not in the layout (default off — it can
        /// hide the terminal you are typing in).
        #[arg(long)]
        minimize_others: bool,
        /// Snapshot name for later `workspace restore` (default `auto-<epoch>`).
        #[arg(long)]
        save_snapshot_as: Option<String>,
    },
    /// Restore a workspace snapshot (`a2g.workspace.restore`).
    Restore {
        /// Snapshot name (or `auto-<epoch>` id from a previous tile).
        snapshot: String,
    },
    /// List stored workspace snapshot ids (`a2g.workspace.list_snapshots`).
    Snapshots,
}

#[derive(Subcommand, Debug)]
pub enum CursorCommand {
    /// Perform a standalone synthetic cursor gesture (`a2g.cursor.gesture`).
    Gesture {
        /// Canonical target URI (tool or state slice, supports `@focused`). Optional if `--target-rect` or `--from-rect` is given.
        target: Option<String>,
        /// Gesture type.
        #[arg(long = "type", value_enum)]
        gesture_type: CursorGestureArg,
        /// Explicit target rect as `x,y,w,h` in DIPs.
        #[arg(long)]
        target_rect: Option<String>,
        /// Drag source rect as `x,y,w,h` in DIPs.
        #[arg(long)]
        from_rect: Option<String>,
        /// Drag destination rect as `x,y,w,h` in DIPs.
        #[arg(long)]
        to_rect: Option<String>,
        /// Number of elliptical loops (for `circle`).
        #[arg(long)]
        loops: Option<u32>,
        /// Duration override in milliseconds.
        #[arg(long)]
        duration_ms: Option<u64>,
        /// Padding around target rect in DIPs.
        #[arg(long)]
        padding_px: Option<f64>,
        /// Render temporary fading ink/highlighter trail (`circle`/`underline`).
        #[arg(long)]
        ink_trail: bool,
        /// Optional walkthrough reason pill text.
        #[arg(long)]
        reason: Option<String>,
    },
}

#[derive(Subcommand, Debug)]
pub enum RecordCommand {
    /// Start hybrid screen capture + timeline sidecar (`a2g.recording.start`).
    Start {
        /// Output video file path (e.g. `./demo.mp4`).
        #[arg(long)]
        output: String,
        /// Target display id (default: primary).
        #[arg(long)]
        display: Option<String>,
        /// Cursor render mode (`post-composite` or `live-overlay`).
        #[arg(long, value_enum)]
        cursor_render_mode: Option<CursorRenderModeArg>,
        /// Smooth Screen Studio–style auto-zoom onto action targets.
        #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value_t = true)]
        auto_zoom: bool,
        /// Automatically strip multi-second LLM thinking dead air on stop.
        #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value_t = true)]
        trim_dead_air: bool,
        /// Automatically prune undone or failed action segments on stop.
        #[arg(long, action = clap::ArgAction::Set, num_args = 0..=1, default_missing_value = "true", default_value_t = true)]
        prune_undone_actions: bool,
        /// Capture framerate (default: 60).
        #[arg(long)]
        fps: Option<u32>,
    },
    /// Insert a named chapter marker into the active recording (`a2g.recording.mark_chapter`).
    Chapter {
        /// Chapter title.
        title: String,
        /// Explicit timestamp offset in ms (default: current elapsed recording time).
        #[arg(long)]
        offset_ms: Option<u64>,
    },
    /// Stop and assemble the final video + sidecar (`a2g.recording.stop`).
    Stop {
        /// Optional recording id check.
        #[arg(long)]
        recording_id: Option<String>,
    },
    /// Query current recording status (`a2g.recording.status`).
    Status,
}

#[derive(ValueEnum, Clone, Debug)]
pub enum CursorGestureArg {
    #[value(name = "none")]
    None,
    #[value(name = "hover")]
    Hover,
    #[value(name = "click")]
    Click,
    #[value(name = "circle")]
    Circle,
    #[value(name = "underline")]
    Underline,
    #[value(name = "drag")]
    Drag,
}

impl CursorGestureArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Hover => "hover",
            Self::Click => "click",
            Self::Circle => "circle",
            Self::Underline => "underline",
            Self::Drag => "drag",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum CursorRenderModeArg {
    #[value(name = "post-composite", alias = "post_composite")]
    PostComposite,
    #[value(name = "live-overlay", alias = "live_overlay")]
    LiveOverlay,
}

impl CursorRenderModeArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::PostComposite => "post_composite",
            Self::LiveOverlay => "live_overlay",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum VisualArg {
    #[value(name = "fast")]
    Fast,
    #[value(name = "telegraph")]
    Telegraph,
    #[value(name = "confirm")]
    Confirm,
    #[value(name = "step-by-step")]
    StepByStep,
}

impl VisualArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Fast => "fast",
            Self::Telegraph => "telegraph",
            Self::Confirm => "confirm",
            Self::StepByStep => "step_by_step",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum SurfaceArg {
    #[value(name = "ensure-visible")]
    EnsureVisible,
    #[value(name = "focus-and-raise")]
    FocusAndRaise,
    #[value(name = "background")]
    Background,
}

impl SurfaceArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::EnsureVisible => "ensure_visible",
            Self::FocusAndRaise => "focus_and_raise",
            Self::Background => "background",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum SnapZoneArg {
    #[value(name = "left-half")]
    LeftHalf,
    #[value(name = "right-half")]
    RightHalf,
    #[value(name = "top-half")]
    TopHalf,
    #[value(name = "bottom-half")]
    BottomHalf,
    #[value(name = "top-left")]
    TopLeft,
    #[value(name = "top-right")]
    TopRight,
    #[value(name = "bottom-left")]
    BottomLeft,
    #[value(name = "bottom-right")]
    BottomRight,
    #[value(name = "center-80")]
    Center80,
    #[value(name = "center-60")]
    Center60,
}

impl SnapZoneArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::LeftHalf => "left-half",
            Self::RightHalf => "right-half",
            Self::TopHalf => "top-half",
            Self::BottomHalf => "bottom-half",
            Self::TopLeft => "top-left",
            Self::TopRight => "top-right",
            Self::BottomLeft => "bottom-left",
            Self::BottomRight => "bottom-right",
            Self::Center80 => "center-80",
            Self::Center60 => "center-60",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum TilePresetArg {
    #[value(name = "split-horizontal")]
    SplitHorizontal,
    #[value(name = "split-vertical")]
    SplitVertical,
    #[value(name = "main-and-stack")]
    MainAndStack,
    #[value(name = "grid-2x2")]
    Grid2x2,
    #[value(name = "pip-companion")]
    PipCompanion,
}

impl TilePresetArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::SplitHorizontal => "split-horizontal",
            Self::SplitVertical => "split-vertical",
            Self::MainAndStack => "main-and-stack",
            Self::Grid2x2 => "grid-2x2",
            Self::PipCompanion => "pip-companion",
        }
    }
}

#[derive(ValueEnum, Clone, Debug)]
pub enum WindowStateArg {
    #[value(name = "normal")]
    Normal,
    #[value(name = "minimized")]
    Minimized,
    #[value(name = "maximized")]
    Maximized,
}

impl WindowStateArg {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Minimized => "minimized",
            Self::Maximized => "maximized",
        }
    }
}
