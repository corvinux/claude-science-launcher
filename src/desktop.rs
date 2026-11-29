//! Desktop integration: start at login, and opening a file with the system's default app.

use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

/// The command that starts this launcher at login, if it has a stable location.
///
/// A Nix build runs from a store path that changes on every update, and its real binary
/// (`.…-wrapped`) needs the wrapper's environment, so under `/nix/store` only an installed
/// `claude-science-launcher` on `PATH` (a profile or system package) qualifies.
pub fn launcher_command() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    if !exe.starts_with("/nix/store") {
        return Some(exe);
    }
    let name = "claude-science-launcher";
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file() && !candidate.starts_with("/nix/store"))
}

/// Opens `path` with the default application (e.g. the config file in a text editor).
pub fn open_path(path: &Path) -> Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = Command::new("open");
    #[cfg(windows)]
    let mut command = Command::new("explorer");
    #[cfg(not(any(target_os = "macos", windows)))]
    let mut command = Command::new("xdg-open");
    command
        .arg(path)
        .spawn()
        .with_context(|| format!("could not open {}", path.display()))?;
    Ok(())
}

pub use platform::{autostart_enabled, set_autostart};

#[cfg(all(unix, not(target_os = "macos")))]
mod platform {
    //! XDG autostart: `~/.config/autostart/<app id>.desktop`.
    use super::launcher_command;
    use anyhow::{Context, Result};
    use std::path::PathBuf;

    fn entry(app_id: &str) -> Option<PathBuf> {
        Some(dirs::config_dir()?.join(format!("autostart/{app_id}.desktop")))
    }

    pub fn autostart_enabled() -> bool {
        entry(crate::APP_ID).is_some_and(|path| path.is_file())
    }

    pub fn set_autostart(enabled: bool) -> Result<()> {
        let path = entry(crate::APP_ID).context("no XDG config directory")?;
        if !enabled {
            return match std::fs::remove_file(&path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                _ => Ok(()),
            };
        }
        let command = launcher_command().context(
            "the launcher is not installed at a stable path (install the package instead of `nix run`)",
        )?;
        let desktop = format!(
            "[Desktop Entry]\nType=Application\nName=Claude Science Launcher\n\
             Exec=\"{}\" gui\nIcon=claude-science-launcher\nX-GNOME-Autostart-enabled=true\n",
            command.display()
        );
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, desktop).with_context(|| format!("cannot write {}", path.display()))
    }
}

#[cfg(target_os = "macos")]
mod platform {
    //! A per-user launch agent: `~/Library/LaunchAgents/<app id>.plist`.
    use super::launcher_command;
    use anyhow::{Context, Result};
    use std::path::PathBuf;

    fn entry(app_id: &str) -> Option<PathBuf> {
        Some(dirs::home_dir()?.join(format!("Library/LaunchAgents/{app_id}.plist")))
    }

    pub fn autostart_enabled() -> bool {
        entry(crate::APP_ID).is_some_and(|path| path.is_file())
    }

    pub fn set_autostart(enabled: bool) -> Result<()> {
        let path = entry(crate::APP_ID).context("no home directory")?;
        if !enabled {
            return match std::fs::remove_file(&path) {
                Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err.into()),
                _ => Ok(()),
            };
        }
        let command = launcher_command().context("cannot locate the launcher executable")?;
        let plist = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>{}</string>
  <key>ProgramArguments</key><array><string>{}</string><string>gui</string></array>
  <key>RunAtLoad</key><true/>
</dict>
</plist>
"#,
            crate::APP_ID,
            command.display()
        );
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, plist).with_context(|| format!("cannot write {}", path.display()))
    }
}

#[cfg(windows)]
mod platform {
    //! The per-user `Run` registry key, changed with `reg.exe`.
    use super::launcher_command;
    use anyhow::{Context, Result, bail};
    use std::process::Command;

    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const VALUE: &str = "ClaudeScienceLauncher";

    fn reg(args: &[&str]) -> Result<bool> {
        let mut command = Command::new("reg");
        command.args(args);
        crate::console::hide_window(&mut command);
        Ok(command
            .output()
            .context("cannot run reg.exe")?
            .status
            .success())
    }

    pub fn autostart_enabled() -> bool {
        reg(&["query", KEY, "/v", VALUE]).unwrap_or(false)
    }

    pub fn set_autostart(enabled: bool) -> Result<()> {
        if !enabled {
            reg(&["delete", KEY, "/v", VALUE, "/f"])?;
            return Ok(());
        }
        let command = launcher_command().context("cannot locate the launcher executable")?;
        let data = format!("\"{}\" gui", command.display());
        if !reg(&["add", KEY, "/v", VALUE, "/t", "REG_SZ", "/d", &data, "/f"])? {
            bail!("reg.exe could not add the Run entry");
        }
        Ok(())
    }
}
