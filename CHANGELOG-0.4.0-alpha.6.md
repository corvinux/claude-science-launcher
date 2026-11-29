# Claude Science Launcher 0.4.0-alpha.6

- Added native Niri IPC integration on Linux for real Hide-to-Tray behavior.
- Hiding on Niri moves the launcher window to a bottommost workspace without disconnecting the SSH tunnel.
- Restoring from the tray moves the launcher to the currently focused workspace and focuses it.
- Tray left-click now routes through the same GUI lifecycle as the menu Show command.
- The Niri integration talks directly to the compositor IPC socket through an exact `niri-ipc = "=26.4.0"` dependency; it does not spawn an external `niri` process.
- Windows and macOS builds contain only the no-op fallback for the Niri backend.
