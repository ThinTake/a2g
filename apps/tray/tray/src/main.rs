//! `agentbus-tray`: ambient desktop supervisor for `abusd`.
//!
//! Single-instance tray icon with live broker status, Emergency Stop /
//! Resume, 1-click MCP config copy, autostart toggle, Studio launcher,
//! and supervised broker start/restart.
//!
//! Headless contracts (no display needed, used by CI smoke):
//! - `agentbus-tray --dump-menu [--json]` prints the current menu.
//! - `agentbus-tray --check-single-instance` proves the lock path.
//!
//! Windows notes: `tray-icon` needs a Win32 message loop on the creating
//! thread (`pump_windows` below) or clicks never arrive; the release binary
//! is a GUI-subsystem app so no console window pops up on launch.

// No console window on release builds (logs still reach an inherited
// console, e.g. `--dump-menu` from a terminal or CI).
#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use clap::Parser;
use muda::{CheckMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu};
use tray_core::config::DesktopConfig;
use tray_core::ipc::{BusClient, IpcError};
use tray_core::status::TrayMenuState;
use tray_icon::menu::MenuEvent;
use tray_icon::TrayIconBuilder;
use tray_icon::{MouseButton, TrayIconEvent};

#[derive(Debug, Parser)]
#[command(name = "agentbus-tray", about = "AgentBus tray supervisor")]
struct Args {
    /// Override the IPC endpoint (`--socket` global-flag convention).
    #[arg(long)]
    socket: Option<String>,
    /// Emit machine-readable JSON (with `--dump-menu`).
    #[arg(long)]
    json: bool,
    /// Print the current menu text and exit (no tray icon created).
    #[arg(long)]
    dump_menu: bool,
    /// Print the MCP client config (`claude` or `cursor`) and exit.
    #[arg(long, value_name = "CLIENT")]
    print_mcp_config: Option<String>,
    /// Prove the single-instance lock path and exit.
    #[arg(long)]
    check_single_instance: bool,
    /// Start the supervised broker when offline and exit (attach-first).
    #[arg(long)]
    start_broker: bool,
    /// Restart the supervised broker and exit.
    #[arg(long)]
    restart_broker: bool,
    /// Start without opening Studio even if `autoOpenStudio` is set.
    #[arg(long)]
    minimized: bool,
}

/// Menu item ids (stable strings for the event loop).
mod ids {
    pub const ESTOP: &str = "estop";
    pub const COPY_CLAUDE: &str = "copy-claude";
    pub const COPY_CURSOR: &str = "copy-cursor";
    pub const AUTOSTART: &str = "autostart";
    pub const OPEN_STUDIO: &str = "open-studio";
    pub const START_BROKER: &str = "start-broker";
    pub const RESTART_BROKER: &str = "restart-broker";
    pub const QUIT: &str = "quit";
}

/// 32x32 solid-color icon: green = live, red = frozen, gray = offline.
#[allow(clippy::expect_used)]
fn status_icon(online: bool, frozen: bool) -> tray_icon::Icon {
    let (r, g, b): (u8, u8, u8) = if !online {
        (128, 128, 128)
    } else if frozen {
        (200, 40, 40)
    } else {
        (46, 160, 67)
    };
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32i32 {
        for x in 0..32i32 {
            // Rounded-square mask so the glyph reads as a dot, not a block.
            let dx = (x - 16).abs();
            let dy = (y - 16).abs();
            let a = if dx * dx + dy * dy <= 14 * 14 { 255 } else { 0 };
            rgba.extend_from_slice(&[r, g, b, a]);
        }
    }
    tray_icon::Icon::from_rgba(rgba, 32, 32).expect("static icon dimensions")
}

#[allow(clippy::expect_used)]
fn current_runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("current-thread runtime")
}

/// One status snapshot for `--dump-menu` (and the poller tick).
fn snapshot(socket: Option<&str>) -> Result<TrayMenuState, IpcError> {
    let rt = current_runtime();
    rt.block_on(async {
        match tray_core::ipc::probe_status(socket).await {
            Ok(Some(apps)) => Ok(TrayMenuState {
                online: true,
                frozen: false,
                apps,
                ..Default::default()
            }),
            Ok(None) => Err(IpcError::Unreachable(
                tray_core::paths::default_ipc_endpoint(),
            )),
            Err(e) => Err(e),
        }
    })
}

fn cmd_dump_menu(args: &Args) -> i32 {
    let (config, _) = DesktopConfig::load();
    match snapshot(args.socket.as_deref()) {
        Ok(mut st) => {
            st.autostart_enabled = config.autostart;
            if args.json {
                let v = serde_json::json!({
                    "online": st.online,
                    "frozen": st.frozen,
                    "appCount": st.app_count(),
                    "apps": st.apps.iter().map(|a| serde_json::json!({
                        "instanceUri": a.instance_uri,
                        "pid": a.pid,
                        "windowTitle": a.window_title,
                        "focused": a.focused,
                        "toolCount": a.tool_count,
                    })).collect::<Vec<_>>(),
                });
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                println!("{}", st.render_menu_text());
            }
            0
        }
        Err(e) => {
            let st = TrayMenuState::offline(&e);
            if args.json {
                let v = serde_json::json!({
                    "online": false,
                    "frozen": false,
                    "appCount": 0,
                    "error": e.to_string(),
                });
                println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            } else {
                println!("{}", st.render_menu_text());
            }
            0
        }
    }
}

fn cmd_print_mcp_config(kind: &str) -> i32 {
    let token = match tray_core::mcp_config::read_token() {
        Ok(t) => t,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let value = if kind.eq_ignore_ascii_case("cursor") {
        tray_core::mcp_config::cursor_json(&token)
    } else {
        tray_core::mcp_config::claude_desktop_json(&token)
    };
    println!("{}", tray_core::mcp_config::pretty(&value));
    0
}

fn report_broker_action(action: tray_core::supervisor::BrokerAction) -> i32 {
    use tray_core::supervisor::BrokerAction as A;
    match action {
        A::AlreadyRunning => {
            println!("broker already running — nothing to start");
            0
        }
        A::Spawned { pid } => {
            println!("tray: abusd started (pid {pid})");
            0
        }
        A::NotSupervised => {
            eprintln!(
                "broker is running but was not started by the tray — \
                 stop it manually, then use --start-broker"
            );
            1
        }
        A::StopTimeout => {
            eprintln!("tray: old broker would not release the endpoint");
            1
        }
        A::BrokerNotFound => {
            eprintln!("tray: abusd binary not found");
            1
        }
    }
}

fn cmd_check_single_instance() -> i32 {
    match tray_core::platform::SingleInstance::acquire() {
        Ok(guard) => {
            println!("ok: single-instance lock at {}", guard.path().display());
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Updates the poller thread pushes to the UI thread.
struct PollUpdate {
    online: bool,
    apps: Vec<a2g_protocol::AppSummary>,
}

fn spawn_poller(
    socket: Option<String>,
    tx: mpsc::Sender<PollUpdate>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
) {
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("tray-ipc")
            .worker_threads(2)
            .build();
        let rt = match rt {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("tray: ipc runtime failed: {e}");
                return;
            }
        };
        rt.block_on(async {
            let mut interval = tokio::time::interval(Duration::from_secs(3));
            // First tick immediately so the menu populates without waiting.
            loop {
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                interval.tick().await;
                let update = match tray_core::ipc::probe_status(socket.as_deref()).await {
                    Ok(Some(apps)) => PollUpdate { online: true, apps },
                    _ => PollUpdate {
                        online: false,
                        apps: Vec::new(),
                    },
                };
                if tx.send(update).is_err() {
                    break;
                }
                if stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
            }
        });
    });
}

fn copy_mcp(kind: &str) -> Result<(), String> {
    let token = tray_core::mcp_config::read_token().map_err(|e| e.to_string())?;
    let value = if kind == "cursor" {
        tray_core::mcp_config::cursor_json(&token)
    } else {
        tray_core::mcp_config::claude_desktop_json(&token)
    };
    let text = tray_core::mcp_config::pretty(&value);
    let mut clipboard = arboard::Clipboard::new().map_err(|e| e.to_string())?;
    clipboard.set_text(text).map_err(|e| e.to_string())?;
    Ok(())
}

fn do_estop(socket: Option<&str>, stop: bool) -> Result<Option<u64>, IpcError> {
    let rt = current_runtime();
    rt.block_on(async {
        let mut client = BusClient::connect(socket).await?;
        if stop {
            Ok(Some(client.emergency_stop().await?))
        } else {
            client.resume().await?;
            Ok(None)
        }
    })
}

fn run_tray(args: Args) -> i32 {
    // Single-instance guard FIRST (plan invariant), before any IPC work.
    let _guard = match tray_core::platform::SingleInstance::acquire() {
        Ok(g) => g,
        Err(e) => {
            eprintln!("agentbus-tray: {e}");
            return 0;
        }
    };

    let (mut config, config_path) = DesktopConfig::load();

    // Refresh the autostart checkbox from the OS truth, then persist so
    // `desktop.json` never drifts from reality.
    if let Ok(exe) = tray_core::autostart::current_exe() {
        if let Ok(os_state) = tray_core::autostart::is_enabled(&exe) {
            if os_state != config.autostart {
                config.autostart = os_state;
                let _ = config.save_to(&config_path);
            }
        }
    }

    let menu = Menu::new();
    let header = MenuItem::new("AgentBus: starting…", false, None);
    let estop = MenuItem::with_id(ids::ESTOP, "Emergency Stop", true, None);
    let copy_menu = Submenu::new("Copy MCP Config", true);
    let copy_claude = MenuItem::with_id(ids::COPY_CLAUDE, "Claude Desktop config", true, None);
    let copy_cursor = MenuItem::with_id(ids::COPY_CURSOR, "Cursor config", true, None);
    let autostart_item = CheckMenuItem::with_id(
        ids::AUTOSTART,
        "Launch at login",
        true,
        config.autostart,
        None,
    );
    let open_studio = MenuItem::with_id(ids::OPEN_STUDIO, "Open Studio", true, None);
    let start_broker = MenuItem::with_id(ids::START_BROKER, "Start broker", true, None);
    let restart_broker = MenuItem::with_id(ids::RESTART_BROKER, "Restart broker", true, None);
    let quit = MenuItem::with_id(ids::QUIT, "Quit", true, None);

    let append = |m: &Menu, item: &dyn muda::IsMenuItem| {
        if let Err(e) = m.append(item) {
            eprintln!("tray: menu append failed: {e}");
        }
    };
    append(&menu, &header);
    append(&menu, &PredefinedMenuItem::separator());
    append(&menu, &estop);
    append(&menu, &PredefinedMenuItem::separator());
    if copy_menu
        .append_items(&[&copy_claude, &copy_cursor])
        .is_err()
    {
        eprintln!("tray: copy submenu failed");
    }
    append(&menu, &copy_menu);
    append(&menu, &autostart_item);
    append(&menu, &open_studio);
    append(&menu, &PredefinedMenuItem::separator());
    append(&menu, &start_broker);
    append(&menu, &restart_broker);
    append(&menu, &PredefinedMenuItem::separator());
    append(&menu, &quit);

    let mut state = TrayMenuState {
        online: false,
        autostart_enabled: config.autostart,
        ..Default::default()
    };

    let tray_icon = match TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        .with_tooltip("AgentBus")
        .with_icon(status_icon(false, false))
        .build()
    {
        Ok(t) => t,
        Err(e) => {
            eprintln!("agentbus-tray: cannot create tray icon: {e}");
            return 1;
        }
    };

    // Attach-first: one supervised start at boot when configured.
    if !args.minimized {
        // `--minimized` only suppresses the Studio auto-open below; the
        // broker autostart below still applies (headless supervisors want it).
    }
    let initial_online = snapshot(args.socket.as_deref())
        .map(|s| {
            state.apps = s.apps;
            state.online = true;
            true
        })
        .unwrap_or(false);
    if !initial_online && config.broker_autostart {
        if let Some(exe) = tray_core::supervisor::resolve_abusd_exe() {
            match tray_core::supervisor::spawn_abusd(&exe) {
                Ok(pid) => eprintln!("tray: started supervised abusd (pid {pid})"),
                Err(e) => eprintln!("tray: supervised start failed: {e}"),
            }
        }
    }
    if config.auto_open_studio
        && !args.minimized
        && tray_core::studio::open_studio() == tray_core::studio::OpenOutcome::NotFound
    {
        eprintln!("tray: Studio binary not found; use Open Studio after installing it");
    }

    let (tx, rx) = mpsc::channel::<PollUpdate>();
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    spawn_poller(args.socket.clone(), tx.clone(), stop.clone());

    let mut ctx = LoopCtx {
        socket: args.socket.clone(),
        config,
        config_path,
        tray_icon,
        header,
        estop,
        autostart_item,
        state,
        frozen: false,
        running: true,
        rx,
        tx,
    };

    #[cfg(windows)]
    pump_windows(&mut ctx);
    #[cfg(not(windows))]
    pump_generic(&mut ctx);

    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    0
}

/// Mutable state owned by the message pump.
struct LoopCtx {
    socket: Option<String>,
    config: DesktopConfig,
    config_path: PathBuf,
    tray_icon: tray_icon::TrayIcon,
    header: MenuItem,
    estop: MenuItem,
    autostart_item: CheckMenuItem,
    state: TrayMenuState,
    frozen: bool,
    running: bool,
    rx: mpsc::Receiver<PollUpdate>,
    tx: mpsc::Sender<PollUpdate>,
}

/// Drain one batch: poller updates, icon clicks, menu selections.
fn on_tick(ctx: &mut LoopCtx) {
    while let Ok(update) = ctx.rx.try_recv() {
        ctx.state.online = update.online;
        ctx.state.apps = update.apps;
        refresh_chrome(
            &ctx.tray_icon,
            &ctx.header,
            &ctx.estop,
            &ctx.state,
            ctx.frozen,
        );
    }
    while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
        let left = matches!(
            ev,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
        );
        if left {
            // The context menu opens on right-click (crate-handled);
            // left-click gives instant feedback via a status refresh.
            request_refresh(ctx);
        }
    }
    while let Ok(ev) = MenuEvent::receiver().try_recv() {
        on_menu(ctx, ev.id.0.as_str());
    }
}

/// Non-blocking status refresh: probe on a throwaway thread, deliver via
/// the poller channel so the pump never blocks on IPC.
fn request_refresh(ctx: &LoopCtx) {
    let tx = ctx.tx.clone();
    let socket = ctx.socket.clone();
    std::thread::spawn(move || {
        let rt = current_runtime();
        let update = rt.block_on(async {
            match tray_core::ipc::probe_status(socket.as_deref()).await {
                Ok(Some(apps)) => PollUpdate { online: true, apps },
                _ => PollUpdate {
                    online: false,
                    apps: Vec::new(),
                },
            }
        });
        let _ = tx.send(update);
    });
}

fn on_menu(ctx: &mut LoopCtx, id: &str) {
    match id {
        ids::ESTOP => {
            match do_estop(ctx.socket.as_deref(), !ctx.frozen) {
                Ok(cancelled) => {
                    ctx.frozen = !ctx.frozen;
                    if let Some(n) = cancelled {
                        eprintln!("tray: broker frozen (cancelled {n})");
                    } else {
                        eprintln!("tray: broker resumed");
                    }
                }
                Err(e) => {
                    if e.is_emergency_stop() {
                        ctx.frozen = true;
                    }
                    eprintln!("tray: stop/resume failed: {e}");
                }
            }
            refresh_chrome(
                &ctx.tray_icon,
                &ctx.header,
                &ctx.estop,
                &ctx.state,
                ctx.frozen,
            );
        }
        ids::COPY_CLAUDE => {
            if let Err(e) = copy_mcp("claude") {
                eprintln!("tray: copy failed: {e}");
            }
        }
        ids::COPY_CURSOR => {
            if let Err(e) = copy_mcp("cursor") {
                eprintln!("tray: copy failed: {e}");
            }
        }
        ids::AUTOSTART => {
            let want = !ctx.autostart_item.is_checked();
            match tray_core::autostart::current_exe() {
                Ok(exe) => match tray_core::autostart::set_enabled(&exe, want) {
                    Ok(()) => {
                        ctx.autostart_item.set_checked(want);
                        ctx.state.autostart_enabled = want;
                        ctx.config.autostart = want;
                        let _ = ctx.config.save_to(&ctx.config_path);
                    }
                    Err(e) => eprintln!("tray: autostart failed: {e}"),
                },
                Err(e) => eprintln!("tray: autostart failed: {e}"),
            }
        }
        ids::OPEN_STUDIO => match tray_core::studio::open_studio() {
            tray_core::studio::OpenOutcome::NotFound => {
                eprintln!("tray: Studio binary not found")
            }
            tray_core::studio::OpenOutcome::Spawned { pid } => {
                eprintln!("tray: Studio spawned (pid {pid})")
            }
            tray_core::studio::OpenOutcome::AlreadyRunning { .. } => {}
        },
        ids::START_BROKER => {
            let rt = current_runtime();
            match rt.block_on(tray_core::supervisor::start_broker(ctx.socket.as_deref())) {
                tray_core::supervisor::BrokerAction::AlreadyRunning => {
                    eprintln!("tray: broker already running — nothing to start")
                }
                tray_core::supervisor::BrokerAction::Spawned { pid } => {
                    eprintln!("tray: abusd started (pid {pid})")
                }
                _ => eprintln!("tray: abusd binary not found"),
            }
            request_refresh(ctx);
        }
        ids::RESTART_BROKER => {
            let rt = current_runtime();
            match rt.block_on(tray_core::supervisor::restart_broker(ctx.socket.as_deref())) {
                tray_core::supervisor::BrokerAction::Spawned { pid } => {
                    eprintln!("tray: abusd restarted (pid {pid})")
                }
                tray_core::supervisor::BrokerAction::AlreadyRunning => {
                    eprintln!("tray: broker already running — nothing to start")
                }
                tray_core::supervisor::BrokerAction::NotSupervised => {
                    eprintln!(
                        "tray: broker is running but was not started by the tray — \
                         stop it manually, then use Start broker"
                    )
                }
                tray_core::supervisor::BrokerAction::StopTimeout => {
                    eprintln!("tray: old broker would not release the endpoint")
                }
                tray_core::supervisor::BrokerAction::BrokerNotFound => {
                    eprintln!("tray: abusd binary not found")
                }
            }
            request_refresh(ctx);
        }
        ids::QUIT => {
            ctx.running = false;
            #[cfg(windows)]
            quit_message_loop();
        }
        _ => {}
    }
}

/// Windows pump: `tray-icon` delivers clicks/menu through the thread's
/// Win32 message queue, so this thread must run Get/DispatchMessage.
/// A 250 ms timer drains poller updates and the muda/crossbeam channels.
#[cfg(windows)]
#[allow(unsafe_code)]
fn pump_windows(ctx: &mut LoopCtx) {
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, GetMessageW, KillTimer, PostQuitMessage, SetTimer, TranslateMessage, MSG,
        WM_TIMER,
    };
    const TIMER_ID: usize = 1;
    const TICK_MS: u32 = 250;
    // SAFETY: contained FFI pump — thread queue exists (tray-icon created
    // its hidden window on this thread), timer id is ours alone.
    // `None` hwnd = thread queue (all messages for this thread).
    unsafe {
        SetTimer(None, TIMER_ID, TICK_MS, None);
    }
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
        if msg.message == WM_TIMER {
            on_tick(ctx);
            if !ctx.running {
                unsafe {
                    PostQuitMessage(0);
                }
            }
        }
        unsafe {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
    unsafe {
        let _ = KillTimer(None, TIMER_ID);
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn quit_message_loop() {
    use windows::Win32::UI::WindowsAndMessaging::PostQuitMessage;
    // SAFETY: posts WM_QUIT to our own pump thread's queue.
    unsafe {
        PostQuitMessage(0);
    }
}

/// Fallback pump for platforms without a Win32 queue (live tray is
/// Windows-only; this keeps the binary functional elsewhere).
#[cfg(not(windows))]
fn pump_generic(ctx: &mut LoopCtx) {
    loop {
        on_tick(ctx);
        if !ctx.running {
            break;
        }
        // Block briefly so menu selections stay responsive without spinning.
        match MenuEvent::receiver().recv_timeout(Duration::from_millis(250)) {
            Ok(event) => on_menu(ctx, event.id.0.as_str()),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                eprintln!("tray: menu events disconnected");
                break;
            }
        }
    }
}

fn refresh_chrome(
    tray: &tray_icon::TrayIcon,
    header: &MenuItem,
    estop: &MenuItem,
    state: &TrayMenuState,
    frozen: bool,
) {
    let mut view = state.clone();
    view.frozen = frozen;
    header.set_text(view.header());
    estop.set_text(if frozen { "Resume" } else { "Emergency Stop" });
    tray.set_icon(Some(status_icon(state.online, frozen)))
        .unwrap_or(());
    tray.set_tooltip(Some(view.header())).unwrap_or(());
}

fn main() {
    let args = Args::parse();
    if args.dump_menu {
        std::process::exit(cmd_dump_menu(&args));
    }
    if let Some(kind) = args.print_mcp_config.as_deref() {
        std::process::exit(cmd_print_mcp_config(kind));
    }
    if args.check_single_instance {
        std::process::exit(cmd_check_single_instance());
    }
    if args.start_broker {
        let rt = current_runtime();
        let action = rt.block_on(tray_core::supervisor::start_broker(args.socket.as_deref()));
        std::process::exit(report_broker_action(action));
    }
    if args.restart_broker {
        let rt = current_runtime();
        let action = rt.block_on(tray_core::supervisor::restart_broker(
            args.socket.as_deref(),
        ));
        std::process::exit(report_broker_action(action));
    }
    std::process::exit(run_tray(args));
}
