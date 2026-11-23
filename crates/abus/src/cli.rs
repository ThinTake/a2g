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
    /// Single-window snap (Phase 5 deferred — surfaces the broker stub).
    Window {
        #[command(subcommand)]
        command: WindowCommand,
    },
    /// Multi-app workspace commands (Phase 5 deferred — surfaces the broker stub).
    Workspace {
        #[command(subcommand)]
        command: WorkspaceCommand,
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
    /// Snap a window to a zone (Phase 5 deferred).
    Snap {
        /// Instance URI.
        instance: String,
        /// Snap zone.
        #[arg(value_enum)]
        zone: SnapZoneArg,
    },
}

#[derive(Subcommand, Debug)]
pub enum WorkspaceCommand {
    /// Tile instances with a preset (Phase 5 deferred).
    Tile {
        /// Layout preset.
        #[arg(value_enum)]
        preset: TilePresetArg,
        /// Instance URIs to tile.
        instances: Vec<String>,
    },
    /// Restore a workspace snapshot (Phase 5 deferred).
    Restore {
        /// Snapshot name.
        snapshot: String,
    },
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
