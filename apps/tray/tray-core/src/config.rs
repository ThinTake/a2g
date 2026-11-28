//! `desktop.json`: tray-local operator preferences.
//!
//! Lives beside `policy.toml` in the config dir. Schema:
//! `{ "autostart": bool, "autoOpenStudio": bool, "brokerAutostart": bool }`
//! All fields default when the file is missing or partially specified.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::paths::default_desktop_config_path;

/// Tray-local preferences persisted to `desktop.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConfig {
    /// Launch the tray at OS login.
    #[serde(default)]
    pub autostart: bool,
    /// Open Studio automatically when the tray starts.
    #[serde(default = "default_true")]
    pub auto_open_studio: bool,
    /// Supervise (start on demand) a local `abusd` when none is reachable.
    #[serde(default = "default_true")]
    pub broker_autostart: bool,
}

fn default_true() -> bool {
    true
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            autostart: false,
            auto_open_studio: true,
            broker_autostart: true,
        }
    }
}

impl DesktopConfig {
    /// Load from `path`; missing or corrupt files fall back to defaults.
    /// A corrupt file is preserved (renamed to `desktop.json.bad`) so the
    /// operator can recover hand edits.
    pub fn load_from(path: &Path) -> Self {
        let text = match std::fs::read_to_string(path) {
            Ok(t) => t,
            Err(_) => return Self::default(),
        };
        match serde_json::from_str(&text) {
            Ok(cfg) => cfg,
            Err(_) => {
                let bad = path.with_extension("json.bad");
                let _ = std::fs::rename(path, bad);
                Self::default()
            }
        }
    }

    /// Load from the default config-dir location.
    pub fn load() -> (Self, PathBuf) {
        let path = default_desktop_config_path();
        (Self::load_from(&path), path)
    }

    /// Persist to `path`, creating parent dirs.
    pub fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = serde_json::to_string_pretty(self)?;
        std::fs::write(path, format!("{text}\n"))?;
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::expect_used, clippy::unwrap_used)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!(
            "agentbus-tray-test-{}-{}",
            std::process::id(),
            name
        ));
        p
    }

    #[test]
    fn missing_file_gives_defaults() {
        let cfg = DesktopConfig::load_from(&temp_path("missing.json"));
        assert_eq!(cfg, DesktopConfig::default());
        assert!(!cfg.autostart);
        assert!(cfg.auto_open_studio);
        assert!(cfg.broker_autostart);
    }

    #[test]
    fn round_trip_preserves_values() {
        let dir = temp_path("roundtrip");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("desktop.json");
        let cfg = DesktopConfig {
            autostart: true,
            auto_open_studio: false,
            broker_autostart: false,
        };
        cfg.save_to(&path).expect("save");
        assert_eq!(DesktopConfig::load_from(&path), cfg);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn partial_file_fills_defaults() {
        let dir = temp_path("partial");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("desktop.json");
        std::fs::write(&path, r#"{"autostart": true}"#).expect("write");
        let cfg = DesktopConfig::load_from(&path);
        assert!(cfg.autostart);
        assert!(cfg.auto_open_studio);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn corrupt_file_falls_back_and_is_preserved() {
        let dir = temp_path("corrupt");
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("desktop.json");
        std::fs::write(&path, r#"{"autostart": "#).expect("write");
        let cfg = DesktopConfig::load_from(&path);
        assert_eq!(cfg, DesktopConfig::default());
        assert!(path.with_extension("json.bad").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
