//! Broker supervisor: attach-first, start/restart on demand.
//!
//! The tray never embeds the broker. It attaches to a live `abusd` for
//! status; `ensure_running` spawns a supervised child only when no broker
//! is reachable and `broker_autostart` is set. Crash recovery is bounded
//! (`max_restarts` with backoff) so a broken binary cannot hot-loop the
//! machine.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::ipc::{BusClient, IpcError};
use crate::paths::supervised_broker_pid_path;
use crate::platform::process_alive;

/// Resolve the `abusd` binary. Same search order as Studio:
/// `$AGENTBUS_ABUSD_EXE` → alongside current exe → dev target dirs.
pub fn resolve_abusd_exe() -> Option<PathBuf> {
    let custom = std::env::var("AGENTBUS_ABUSD_EXE")
        .ok()
        .filter(|v| !v.trim().is_empty())
        .map(PathBuf::from);
    resolve_abusd_exe_with(custom.as_deref())
}

/// Search order: explicit `custom` path → alongside current exe → dev tree.
fn resolve_abusd_exe_with(custom: Option<&std::path::Path>) -> Option<PathBuf> {
    if let Some(p) = custom {
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(current) = std::env::current_exe() {
        if let Some(dir) = current.parent() {
            for name in exe_names("abusd") {
                let p = dir.join(&name);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    let mut dir = std::env::current_dir().ok()?;
    loop {
        for profile in ["release", "debug"] {
            for name in exe_names("abusd") {
                let p = dir.join("target").join(profile).join(&name);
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

/// Bounded restart policy (pure state machine — unit-tested with a fake
/// clock so tests never sleep or spawn).
#[derive(Debug, Clone)]
pub struct RestartPolicy {
    pub max_restarts: u32,
    pub backoff: Duration,
    pub restarts: u32,
    pub last_attempt: Option<Instant>,
}

impl Default for RestartPolicy {
    fn default() -> Self {
        Self {
            max_restarts: 3,
            backoff: Duration::from_secs(2),
            restarts: 0,
            last_attempt: None,
        }
    }
}

impl RestartPolicy {
    /// True when another restart is allowed right now.
    pub fn allow_restart(&mut self, now: Instant) -> bool {
        if self.restarts >= self.max_restarts {
            return false;
        }
        if let Some(last) = self.last_attempt {
            if now.duration_since(last) < self.backoff {
                return false;
            }
        }
        self.restarts += 1;
        self.last_attempt = Some(now);
        true
    }

    /// Reset after a successful health check.
    pub fn record_healthy(&mut self) {
        self.restarts = 0;
        self.last_attempt = None;
    }
}

/// Supervisor outcome for a poll tick.
#[derive(Debug, Clone, PartialEq)]
pub enum TickOutcome {
    /// Broker reachable; nothing to do.
    Healthy,
    /// No broker and autostart disabled — stay detached.
    Detached,
    /// Spawn attempted (`Ok(pid)`) or failed with a reason.
    SpawnAttempted(Result<u32, String>),
}

/// Fast health probe: connect + `apps.list` with the standard timeout.
/// `Ok(true)` = reachable, `Ok(false)` = offline, `Err` = other failure.
pub async fn broker_healthy(socket_override: Option<&str>) -> Result<bool, IpcError> {
    match BusClient::connect(socket_override).await {
        Ok(mut client) => {
            client.apps_list().await?;
            Ok(true)
        }
        Err(IpcError::Unreachable(_)) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Spawn `abusd` detached and record its pid. Returns the child pid.
/// The child is detached from the tray console (Windows) so closing the
/// tray never kills the broker; release builds also detach stdio.
pub fn spawn_abusd(exe: &PathBuf) -> anyhow::Result<u32> {
    let mut cmd = std::process::Command::new(exe);
    crate::platform::detach_command(&mut cmd);
    let child = cmd.spawn()?;
    let pid = child.id();
    let path = supervised_broker_pid_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, pid.to_string());
    std::mem::forget(child);
    Ok(pid)
}

/// Outcome of a supervised start/restart request.
#[derive(Debug, Clone, PartialEq)]
pub enum BrokerAction {
    /// Broker already reachable — nothing spawned.
    AlreadyRunning,
    /// Spawned a fresh broker (child pid).
    Spawned { pid: u32 },
    /// Broker reachable but not supervised by us — refuse to kill a
    /// process we did not start; stop it manually, then Start.
    NotSupervised,
    /// No broker and no `abusd` binary found.
    BrokerNotFound,
    /// A supervised broker was killed but would not release the endpoint.
    StopTimeout,
}

/// Start: attach-first — probe, spawn only when offline.
pub async fn start_broker(socket: Option<&str>) -> BrokerAction {
    match broker_healthy(socket).await {
        Ok(true) => BrokerAction::AlreadyRunning,
        Ok(false) | Err(_) => match resolve_abusd_exe() {
            Some(exe) => match spawn_abusd(&exe) {
                Ok(pid) => BrokerAction::Spawned { pid },
                Err(_) => BrokerAction::BrokerNotFound,
            },
            None => BrokerAction::BrokerNotFound,
        },
    }
}

/// Restart: kill the *supervised* child, wait for the endpoint to free,
/// then spawn fresh. Never kills a broker we did not start.
pub async fn restart_broker(socket: Option<&str>) -> BrokerAction {
    let healthy = matches!(broker_healthy(socket).await, Ok(true));
    if !healthy {
        return start_broker(socket).await;
    }
    let Some(pid) = supervised_pid_alive() else {
        return BrokerAction::NotSupervised;
    };
    if !crate::platform::process_kill(pid) {
        return BrokerAction::NotSupervised;
    }
    // Wait for the endpoint to free (port release + socket teardown).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        match broker_healthy(socket).await {
            Ok(false) | Err(_) => break,
            Ok(true) => {
                if std::time::Instant::now() >= deadline {
                    return BrokerAction::StopTimeout;
                }
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
            }
        }
    }
    start_broker(socket).await
}

/// True when the supervised pid file names a live process.
pub fn supervised_pid_alive() -> Option<u32> {
    let text = std::fs::read_to_string(supervised_broker_pid_path()).ok()?;
    let pid: u32 = text.trim().parse().ok()?;
    process_alive(pid).then_some(pid)
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn restart_policy_bounds_attempts() {
        let mut p = RestartPolicy {
            max_restarts: 2,
            backoff: Duration::from_secs(0),
            ..Default::default()
        };
        let now = Instant::now();
        assert!(p.allow_restart(now));
        assert!(p.allow_restart(now));
        assert!(!p.allow_restart(now));
        p.record_healthy();
        assert!(p.allow_restart(now));
    }

    #[test]
    fn restart_policy_enforces_backoff() {
        let mut p = RestartPolicy {
            max_restarts: 5,
            backoff: Duration::from_secs(60),
            ..Default::default()
        };
        let now = Instant::now();
        assert!(p.allow_restart(now));
        assert!(!p.allow_restart(now));
        assert!(p.allow_restart(now + Duration::from_secs(61)));
    }

    #[test]
    fn env_override_is_ignored_when_missing() {
        let bogus = PathBuf::from("/nonexistent/abusd-xyz");
        assert_ne!(resolve_abusd_exe_with(Some(&bogus)), Some(bogus));
    }

    #[test]
    fn missing_supervised_pid_file_yields_none() {
        // Only asserts the helper is total; the real file may or may not
        // exist on a dev machine.
        let _ = supervised_pid_alive();
    }
}
