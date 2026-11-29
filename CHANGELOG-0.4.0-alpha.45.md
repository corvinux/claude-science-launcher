# 0.4.0-alpha.45

- **Settings that do something.** Preferences are now saved between runs (eframe storage; `config.toml` keeps the connection settings):
  - Appearance (the theme is remembered now);
  - Startup: connect automatically; start hidden in the tray; start at login (XDG autostart on Linux, a LaunchAgent on macOS, the `Run` key on Windows; under Nix only for an installed package, not `nix run`);
  - Closing the window: hide to the tray or quit;
  - Browser: as in `config.toml`, managed, or the default browser;
  - Notifications on/off;
  - `config.toml`: **Open in editor** and **Reload**;
  - About: version and **Copy diagnostics** (version, system, target, redacted recent log).
- **Desktop notifications** when a plan limit passes 80 % and 95 % (once per window) and when the connection drops and comes back (`notify-rust` 4.17, which shares zbus 5 with the tray).
- Fix: without a system tray, closing the window hid it with no way back; it now quits.
