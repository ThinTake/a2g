//! Platform shims: single-instance lock, process aliveness, window raise.
//!
//! Implemented with `std` + `fs2` only (no `windows`/`libc` deps) so the
//! logic stays testable everywhere. OS-specific behavior goes through small
//! shell-outs (`tasklist` / `reg` / PowerShell on Windows, POSIX tools
//! elsewhere) with best-effort semantics — failures are `Ok(false)`, never
//! fatal to the tray.

use std::fs::OpenOptions;
use std::path::{Path, PathBuf};

use fs2::FileExt;

use crate::paths::tray_lock_path;

/// Held for the process lifetime; dropping releases the lock.
#[derive(Debug)]
pub struct SingleInstance {
    _file: std::fs::File,
    path: PathBuf,
}

/// Failure acquiring the tray lock — another instance is running.
#[derive(Debug)]
pub struct AlreadyRunning {
    pub path: PathBuf,
}

impl std::fmt::Display for AlreadyRunning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "another tray instance is running (lock {})",
            self.path.display()
        )
    }
}

impl SingleInstance {
    /// Acquire the lock at the default path.
    pub fn acquire() -> Result<Self, AlreadyRunning> {
        Self::acquire_at(&tray_lock_path())
    }

    /// Acquire the lock at `path` (tests use temp dirs).
    pub fn acquire_at(path: &Path) -> Result<Self, AlreadyRunning> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|_| AlreadyRunning {
                path: path.to_path_buf(),
            })?;
        file.try_lock_exclusive().map_err(|_| AlreadyRunning {
            path: path.to_path_buf(),
        })?;
        Ok(Self {
            _file: file,
            path: path.to_path_buf(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

/// True when `pid` names a live process. Best-effort: errors → false.
pub fn process_alive(pid: u32) -> bool {
    #[cfg(windows)]
    {
        // `tasklist` prints the pid in CSV output when it exists.
        let out = std::process::Command::new("tasklist")
            .args(["/FI", &format!("PID eq {pid}"), "/FO", "CSV", "/NH"])
            .output();
        match out {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout);
                text.contains(&format!("\"{pid}\"")) || text.contains(&format!(":{pid},"))
            }
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        // `kill -0` probes existence without signalling.
        std::process::Command::new("kill")
            .args(["-0", &pid.to_string()])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// Best-effort foreground raise for `pid`'s main window.
/// Returns `Ok(true)` when a raise was attempted, `Ok(false)` when the
/// platform has no raise path. Never fails the caller.
pub fn raise_pid(pid: u32) -> anyhow::Result<bool> {
    #[cfg(windows)]
    {
        // PowerShell P/Invoke SetForegroundWindow on the main window handle.
        let script = format!(
            "$p = Get-Process -Id {pid} -ErrorAction SilentlyContinue; \
             if ($p -and $p.MainWindowHandle -ne 0) {{ \
               Add-Type -Namespace T -Name W -MemberDefinition \
                 '[DllImport(\"user32.dll\")] public static extern bool SetForegroundWindow(IntPtr h);'; \
               [T.W]::SetForegroundWindow($p.MainWindowHandle) | Out-Null; \
               exit 0 }}; exit 1"
        );
        let status = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .status()?;
        Ok(status.success())
    }
    #[cfg(not(windows))]
    {
        let _ = pid;
        Ok(false)
    }
}

/// Best-effort kill for `pid`. Returns true when the OS accepted the
/// request (not a guarantee the process is gone — poll `process_alive`).
pub fn process_kill(pid: u32) -> bool {
    #[cfg(windows)]
    {
        std::process::Command::new("taskkill")
            .args(["/F", "/PID", &pid.to_string()])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        std::process::Command::new("kill")
            .args(["-9", &pid.to_string()])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

/// Prepare `cmd` for daemon spawn: on Windows detach from the tray console
/// (closing it must not kill the child); in release builds also detach
/// stdio so headless daemons never block on inherited handles. Debug builds
/// inherit stdio so `abusd` logs stay visible during development.
pub fn detach_command(cmd: &mut std::process::Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const DETACHED_PROCESS: u32 = 0x08000000;
        cmd.creation_flags(DETACHED_PROCESS);
    }
    if cfg!(not(debug_assertions)) {
        cmd.stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
    }
}

/// Build the OS autostart entry for `exe` (pure; applied by `autostart`).
/// Returns `(description, command_line)` for tests and dry-run display.
pub fn autostart_command(exe: &Path) -> (String, Vec<String>) {
    #[cfg(windows)]
    {
        (
            "HKCU Run value AgentBusTray".to_string(),
            vec![
                "reg".to_string(),
                "add".to_string(),
                r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run".to_string(),
                "/v".to_string(),
                "AgentBusTray".to_string(),
                "/t".to_string(),
                "REG_SZ".to_string(),
                "/d".to_string(),
                exe.display().to_string(),
                "/f".to_string(),
            ],
        )
    }
    #[cfg(not(windows))]
    {
        (
            "desktop autostart entry".to_string(),
            vec![exe.display().to_string()],
        )
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn temp_lock(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("agentbus-tray-lock-{}-{name}", std::process::id()));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn second_lock_on_same_path_fails() {
        let path = temp_lock("exclusive");
        let _first = SingleInstance::acquire_at(&path).expect("first lock");
        let err = SingleInstance::acquire_at(&path).expect_err("second lock must fail");
        assert!(err.to_string().contains("another tray instance"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn locks_on_different_paths_coexist() {
        let a = temp_lock("a");
        let b = temp_lock("b");
        let _fa = SingleInstance::acquire_at(&a).expect("lock a");
        let _fb = SingleInstance::acquire_at(&b).expect("lock b");
        let _ = std::fs::remove_file(&a);
        let _ = std::fs::remove_file(&b);
    }

    #[test]
    fn current_process_is_alive() {
        assert!(process_alive(std::process::id()));
    }

    #[test]
    fn kill_absent_pid_fails() {
        assert!(!super::process_kill(999_999));
    }

    #[test]
    fn autostart_command_names_the_exe() {
        let (desc, cmd) = autostart_command(Path::new("/tmp/agentbus-tray"));
        assert!(!desc.is_empty());
        assert!(cmd.iter().any(|c| c.contains("agentbus-tray")));
    }
}
