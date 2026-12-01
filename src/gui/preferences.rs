//! Per-user GUI preferences, kept by eframe between runs (connection settings stay in
//! `config.toml`).

use super::theme::ThemeMode;
use crate::config::BrowserMode;
use serde::{Deserialize, Serialize};

/// eframe storage key.
pub(super) const STORAGE_KEY: &str = "preferences";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Preferences {
    pub(super) theme: ThemeMode,
    /// Connect to the selected target as soon as the launcher starts.
    pub(super) connect_on_start: bool,
    /// Start hidden in the system tray (only when a tray is available).
    pub(super) start_in_tray: bool,
    /// The window's close button hides to the tray instead of quitting.
    pub(super) close_to_tray: bool,
    /// Overrides `[browser] mode` from `config.toml`; `None` follows the file.
    pub(super) browser_mode: Option<BrowserMode>,
    /// Desktop notifications when plan usage passes 80 % and 95 %, and on connection loss.
    pub(super) notifications: bool,
    /// Look for a new release once a day.
    pub(super) check_for_updates: bool,
    /// When the last update check finished (Unix seconds).
    pub(super) last_update_check: Option<u64>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            theme: ThemeMode::System,
            connect_on_start: false,
            start_in_tray: false,
            close_to_tray: true,
            browser_mode: None,
            notifications: true,
            check_for_updates: true,
            last_update_check: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_fields_take_defaults() {
        // Preferences saved by an older version lack newer fields.
        let prefs: Preferences = serde_json::from_str(r#"{"theme":"Light"}"#).unwrap();
        assert_eq!(prefs.theme, ThemeMode::Light);
        assert!(prefs.close_to_tray);
        assert_eq!(prefs.browser_mode, None);
    }
}
