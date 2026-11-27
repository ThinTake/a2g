//! OS autostart manager (login-item toggle).
//!
//! Backed by the `auto-launch` crate (Windows HKCU Run, macOS LaunchAgents,
//! Linux `.desktop` autostart). The `desktop.json` preference is the source
//! of truth for the checkbox; this module applies it to the OS.

use std::path::{Path, PathBuf};

/// Build an `auto-launch` handle for `exe`.
pub fn handle_for(exe: &Path) -> anyhow::Result<auto_launch::AutoLaunch> {
    let mut builder = auto_launch::AutoLaunchBuilder::new();
    builder
        .set_app_name("AgentBusTray")
        .set_app_path(exe.to_str().unwrap_or_default());
    Ok(builder.build()?)
}

/// Current executable path for autostart registration.
pub fn current_exe() -> anyhow::Result<PathBuf> {
    Ok(std::env::current_exe()?)
}

/// Query whether autostart is enabled for `exe`.
pub fn is_enabled(exe: &Path) -> anyhow::Result<bool> {
    Ok(handle_for(exe)?.is_enabled()?)
}

/// Apply the desired state for `exe`.
pub fn set_enabled(exe: &Path, enabled: bool) -> anyhow::Result<()> {
    let handle = handle_for(exe)?;
    if enabled {
        handle.enable()?;
    } else {
        handle.disable()?;
    }
    Ok(())
}
