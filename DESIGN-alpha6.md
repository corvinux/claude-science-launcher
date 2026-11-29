# Alpha 6: Niri system-tray window lifecycle

The desktop window lifecycle is independent from the Claude Science SSH lifecycle.

Hide-to-tray leaves the launcher process, tray icon, and SSH tunnel alive. Quit disconnects and terminates the application.

On Linux/Niri, the generic Wayland viewport visibility operation is not sufficient for this UX. The launcher therefore uses the Niri IPC socket to find its stable app-id `io.github.corvinux.claude-science-launcher`, moves that window to an out-of-range workspace index (Niri resolves this to the bottommost empty workspace), and uses `focus=false` so the user's current workspace remains visible. Restore moves the launcher to the currently focused workspace and explicitly focuses the window.

The Niri backend is Linux-only. Windows and macOS binaries do not link the Niri IPC crate and retain their native viewport-visibility fallback.
