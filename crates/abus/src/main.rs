mod cli;
mod client;
mod commands;
mod output;

use clap::Parser;
use cli::*;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let endpoint = client::resolve_endpoint(cli.socket.as_deref());
    let as_json = cli.json;
    let code = run(cli, &endpoint, as_json).await;
    std::process::exit(code);
}

async fn run(cli: Cli, endpoint: &str, as_json: bool) -> i32 {
    let mut client = match client::BusClient::connect(Some(endpoint)).await {
        Ok(c) => c,
        Err(e) => {
            eprintln!("error: {e}");
            return e.exit_code();
        }
    };
    let out: anyhow::Result<()> = match cli.command {
        Commands::Apps { command } => match command {
            AppsCommand::Ls => commands::apps::apps_ls(&mut client, as_json).await,
        },
        Commands::Inspect {
            instance_uri,
            schema,
        } => commands::apps::inspect(&mut client, &instance_uri, schema, as_json).await,
        Commands::State { command } => match command {
            StateCommand::Read { state_uri } => {
                commands::state::state_read(&mut client, &state_uri, as_json).await
            }
        },
        Commands::Call {
            target_uri,
            args,
            visual,
            cursor,
            surface,
            reason,
            agent_id,
            expected_revisions,
        } => {
            commands::call::call(
                &mut client,
                endpoint,
                &target_uri,
                &args,
                visual.as_ref().map(|v| v.as_str()),
                cursor.as_ref().map(|c| c.as_str()),
                surface.as_ref().map(|s| s.as_str()),
                reason.as_deref(),
                &agent_id,
                expected_revisions.as_deref(),
                as_json,
            )
            .await
        }
        Commands::Undo {
            instance_uri,
            action_id,
        } => commands::call::undo(&mut client, &instance_uri, &action_id, as_json).await,
        Commands::Events { command } => match command {
            EventsCommand::Tail { patterns, debounce } => {
                commands::events::events_tail(&mut client, patterns, debounce, as_json).await
            }
        },
        Commands::Daemon { command } => match command {
            DaemonCommand::Status => {
                commands::daemon::daemon_status(&mut client, endpoint, as_json).await
            }
            DaemonCommand::ReloadPolicy => {
                commands::daemon::daemon_reload_policy(&mut client, as_json).await
            }
        },
        Commands::Audit { command } => match command {
            AuditCommand::Tail { limit, agent } => {
                commands::audit::audit_tail(limit, agent.as_deref(), as_json).await
            }
        },
        Commands::Stop { reason } => {
            commands::emergency::stop(&mut client, reason.as_deref(), as_json).await
        }
        Commands::Resume => commands::emergency::resume(&mut client, as_json).await,
        Commands::Window { command } => match command {
            WindowCommand::ListDisplays => {
                commands::workspace::window_list_displays(&mut client, as_json).await
            }
            WindowCommand::Snap {
                instance,
                zone,
                display,
                gap_px,
                focus,
                animate,
            } => {
                commands::workspace::window_snap(
                    &mut client,
                    &instance,
                    zone.as_str(),
                    display,
                    gap_px,
                    focus,
                    animate,
                    as_json,
                )
                .await
            }
            WindowCommand::Configure {
                instance,
                bounds,
                state,
                focused,
                always_on_top,
                display,
                animate,
            } => {
                commands::workspace::window_configure(
                    &mut client,
                    &instance,
                    bounds,
                    state.as_ref().map(|s| s.as_str()),
                    focused,
                    always_on_top,
                    display,
                    animate,
                    as_json,
                )
                .await
            }
        },
        Commands::Workspace { command } => match command {
            WorkspaceCommand::Tile {
                preset,
                instances,
                display,
                ratios,
                gap_px,
                minimize_others,
                save_snapshot_as,
            } => {
                commands::workspace::workspace_tile(
                    &mut client,
                    preset.as_str(),
                    instances,
                    display,
                    ratios,
                    gap_px,
                    minimize_others,
                    save_snapshot_as,
                    as_json,
                )
                .await
            }
            WorkspaceCommand::Restore { snapshot } => {
                commands::workspace::workspace_restore(&mut client, &snapshot, as_json).await
            }
            WorkspaceCommand::Snapshots => {
                commands::workspace::workspace_snapshots(&mut client, as_json).await
            }
        },
        Commands::Cursor { command } => match command {
            CursorCommand::Gesture {
                target,
                gesture_type,
                target_rect,
                from_rect,
                to_rect,
                loops,
                duration_ms,
                padding_px,
                ink_trail,
                reason,
            } => {
                commands::cursor::gesture(
                    &mut client,
                    target,
                    gesture_type.as_str(),
                    target_rect,
                    from_rect,
                    to_rect,
                    loops,
                    duration_ms,
                    padding_px,
                    ink_trail,
                    reason,
                    as_json,
                )
                .await
            }
        },
        Commands::Record { command } => match command {
            RecordCommand::Start {
                output,
                display,
                cursor_render_mode,
                auto_zoom,
                trim_dead_air,
                prune_undone_actions,
                fps,
            } => {
                commands::recording::start(
                    &mut client,
                    &output,
                    display,
                    cursor_render_mode.as_ref().map(|m| m.as_str()),
                    auto_zoom,
                    trim_dead_air,
                    prune_undone_actions,
                    fps,
                    as_json,
                )
                .await
            }
            RecordCommand::Chapter { title, offset_ms } => {
                commands::recording::chapter(&mut client, &title, offset_ms, as_json).await
            }
            RecordCommand::Stop { recording_id } => {
                commands::recording::stop(&mut client, recording_id, as_json).await
            }
            RecordCommand::Status => commands::recording::status(&mut client, as_json).await,
        },
    };
    match out {
        Ok(()) => 0,
        Err(e) => {
            // Surface broker RPC codes verbatim (E<code> <message>).
            eprintln!("error: {e:#}");
            1
        }
    }
}
