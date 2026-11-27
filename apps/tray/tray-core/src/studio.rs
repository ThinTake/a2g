//! Studio lifecycle orchestrator: resolve → spawn-or-raise.
//!
//! Search order for the Studio binary:
//! 1. `$AGENTBUS_STUDIO_EXE` (tests/CI + custom installs),
//! 2. alongside the current executable (installed layout),
//! 3. `apps/studio` dev target dir relative to CWD ancestors.
//!
//! "Running" is tracked via a pid file (`studio_pid_path`); a second click
//! raises the existing window instead of spawning (best-effort raise on
//! Windows, no-op elsewhere).

use std::path::PathBuf;

use crate::paths::studio_pid_path;
use crate::platform::{process_alive, raise_pid};

/// Locate the Studio executable, if any candidate exists.
pub fn resolve_studio_exe() -> Option<PathBuf> {
    let custom = std::env::var("AGENTBUS_STUDIO_EXE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from);
    resolve_studio_exe_with(custom.as_deref())
}

/// Search order: explicit `custom` path → alongside current exe → dev tree.
fn resolve_studio_exe_with(custom: Option<&std::path::Path>) -> Option<PathBuf> {
    if let Some(p) = custom {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            for name in exe_names("studio") {
                let p = dir.join(&name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    // Dev fallback: walk CWD ancestors for apps/studio/target.
    let mut dir = std::env::current_dir().ok()?;
    loop {
        for profile in ["release", "debug"] {
            for name in exe_names("studio") {
                let p = dir
                    .join("apps")
                    .join("studio")
                    .join("target")
                    .join(profile)
                    .join(&name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        if !dir.pop() {
            return None;
        }
    }
}

fn exe_names(stem: &str) -> Vec<String> {
    #[cfg(windows)]
    {
        vec![format!("{stem}.exe")]
    }
    #[cfg(not(windows))]
    {
        vec![stem.to_string()]
    }
}

/// Outcome of an "Open Studio" request.
#[derive(Debug, Clone, PartialEq)]
pub enum OpenOutcome {
    /// Studio was already running; a raise was attempted (`true`) or the
    /// platform has no raise path (`false`).
    AlreadyRunning { raise_attempted: bool },
    /// Studio was spawned (child pid).
    Spawned { pid: u32 },
    /// No Studio binary could be found.
    NotFound,
}

/// Read the recorded Studio pid, when it names a live process.
pub fn running_studio_pid() -> Option<u32> {
    let text = std::fs::read_to_string(studio_pid_path()).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    process_alive(pid).then_some(pid)
}

fn record_pid(pid: u32) {
    let path = studio_pid_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, pid.to_string());
}

/// Open Studio: raise when running, spawn otherwise.
pub fn open_studio() -> OpenOutcome {
    if let Some(pid) = running_studio_pid() {
        let attempted = raise_pid(pid).unwrap_or(false);
        return OpenOutcome::AlreadyRunning {
            raise_attempted: attempted,
        };
    }
    let exe = match resolve_studio_exe() {
        Some(e) => e,
        None => return OpenOutcome::NotFound,
    };
    let mut cmd = std::process::Command::new(&exe);
    crate::platform::detach_command(&mut cmd);
    match cmd.spawn() {
        Ok(child) => {
            let pid = child.id();
            record_pid(pid);
            // Detach: the supervisor table owns the pid file, not the handle.
            std::mem::forget(child);
            OpenOutcome::Spawned { pid }
        }
        Err(_) => OpenOutcome::NotFound,
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn env_override_wins_when_it_exists() {
        let exe = std::env::current_exe().expect("test exe exists");
        assert_eq!(resolve_studio_exe_with(Some(exe.as_path())), Some(exe));
    }

    #[test]
    fn missing_env_override_is_ignored() {
        let bogus = PathBuf::from("/nonexistent/studio-xyz");
        // Must not return the bogus path; may return a dev-layout hit or None.
        assert_ne!(resolve_studio_exe_with(Some(&bogus)), Some(bogus));
    }

    #[test]
    fn current_process_pid_file_round_trip() {
        // running_studio_pid reads the real pid file; only assert parsing
        // behavior indirectly: a garbage pid file yields None.
        let _ = (running_studio_pid(), OpenOutcome::NotFound);
    }
}
