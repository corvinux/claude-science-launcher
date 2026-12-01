# Design: Claude Science Launcher

## Goal

One Rust executable with a native desktop UI for Linux, macOS and Windows, while keeping the transport layer reusable from the existing CLI.

## GUI architecture

```text
native GUI (eframe/egui)
        |
        +-- current executable: `url --target ...`
        |       |
        |       +-- SSH direct/jump/auto
        |       +-- local app port = remote app port
        |       +-- local sandbox port = remote sandbox port
        |       +-- one-time URL
        |
        +-- BrowserSession
                +-- managed browser (dedicated profile, owned process)
                +-- default browser (non-owned)
```

The GUI does not implement a second SSH stack. It launches the same binary in headless mode, preserving one transport implementation and one distribution artifact.

## Wayland / Niri

The native window uses eframe/winit. A stable Wayland application ID is set to `io.github.corvinux.claude-science-launcher`, allowing a compositor such as Niri to group and identify the launcher consistently. Light and dark visual themes are applied at runtime inside egui.

## Privacy boundary

Target configuration is per user. The GUI does not expose the concrete jump-host name in the normal user-facing Overview or log view; indirect routes are displayed generically. Detailed routing internals remain available through the CLI diagnostics and the local configuration file.

## Network routing

`auto` is used only where needed: direct when a local address is inside one of the route's `direct_cidrs` (e.g. the institute LAN), otherwise the configured jump route. Users whose VPN already provides the route can use an explicit `direct` target.

## Claude Science forwarding

Claude Science currently requires app and sandbox local ports to match the remote service ports. The launcher therefore treats a zero local port as "use the corresponding remote port" rather than an ephemeral allocation.

## Browser lifecycle

The launcher owns a `BrowserSession` separate from the SSH worker. Managed mode uses a dedicated per-connection profile and a child process tree so the launcher can close the browser it started. Default mode uses `webbrowser` and intentionally does not claim lifecycle ownership. The managed browser is opened after the one-time Claude Science URL is obtained, but subsequent reopen operations use only the localhost app origin, never the one-time nonce URL. The session profile remains available while the SSH connection is active and is destroyed on disconnect/quit. After a successful browser launch the launcher moves itself to the system tray; `Show Launcher` restores it without touching browser state.

The managed browser executable is discovered from common platform locations or the `CLAUDE_SCIENCE_LAUNCHER_BROWSER` environment variable. The launcher does not bundle a browser binary.


## Visual refinement

The Overview favors one wide Connection card followed by paired Target and Claude Science cards, with a full-width Status summary. The layout keeps the selected target and primary connection action visually dominant while leaving diagnostic detail in dedicated tabs. Cards request the available width so the final status block does not collapse to its content width.

## Window sizing

The root launcher viewport uses 1180×760 as its initial/default size and 960×640 as its minimum. `eframe::NativeOptions::persist_window` is enabled so native window geometry survives restarts. The app does not force an absolute position; compositors such as Niri own placement.

## Managed browser selection

The browser session accepts an optional configured executable. Discovery then honors `CLAUDE_SCIENCE_LAUNCHER_BROWSER`; on Linux it consults the XDG default browser hint and prioritizes the matching browser family, including Firefox Developer Edition executable names, before generic fallback candidates.


## Launcher visual language

The GUI uses a compact desktop-utility composition: dark neutral surfaces, restrained blue selection accents, compact icon controls in the top bar, a lightweight target sidebar, understated content cards, and visible Quit actions. The top-bar Quit control is intentionally available without opening Settings or the tray menu. The visual hierarchy favors the selected target and current connection action over decorative dashboard elements.


## Visual baseline

- Logs use a dedicated workspace with Launcher/SSH/Browser/Claude Science selectors.
- Launcher log supports auto-scroll, clear, copy and export.
- A bottom status bar summarizes connection, target, local endpoint and browser state.
- The header carries app identity, connection state and compact global actions.

## Tray window lifecycle on Niri

The desktop window lifecycle is independent from the Claude Science SSH lifecycle.

Hide-to-tray leaves the launcher process, tray icon, and SSH tunnel alive. Quit disconnects and terminates the application.

On Linux/Niri, the generic Wayland viewport visibility operation is not sufficient for this UX. The launcher therefore uses the Niri IPC socket to find its stable app-id `io.github.corvinux.claude-science-launcher`, moves that window to an out-of-range workspace index (Niri resolves this to the bottommost empty workspace), and uses `focus=false` so the user's current workspace remains visible. Restore moves the launcher to the currently focused workspace and explicitly focuses the window.

The Niri backend is Linux-only. Windows and macOS binaries do not link the Niri IPC crate and retain their native viewport-visibility fallback.
