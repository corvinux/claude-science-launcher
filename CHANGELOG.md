# 0.4.0-alpha.51

- **One launcher at a time.** Starting the launcher again while it runs (also hidden in the tray) brings the running window to the front instead of opening a second launcher that competes for the same ports. Command-line use is not affected.
- **Themes.** Settings › Appearance offers System (follows the OS), Dark, Light, Ocean, Sand and High contrast. Every coloured button and banner now has matching text colours, so the light themes no longer show dark text on dark buttons (all pairs checked against WCAG AA contrast in the tests). New installs follow the system theme.
- **Sign in with a password.** The first-run setup asks how to sign in: *Password, once* (the launcher creates its own key `~/.ssh/id_ed25519_claude_science`, adds it to `authorized_keys` on the server, verifies it and uses only the key afterwards), *My SSH key*, or *Password, every time* (`auth = "password"` in `config.toml`; kept in memory only while connected). The password is only sent after the server's host key was verified.
- The setup finds `claude-science` and its data folder on the server and takes the app port from `claude-science status`.
- Organisations can preset the setup form with `setup-defaults.toml` (server, sign-in method, paths with `{user}`); the Windows installer installs it with `-DSETUP_DEFAULTS=…`.
- Fix: remote commands now report their exit status (it arrives after end-of-output).

# 0.4.0-alpha.50

- **Updates.** Once a day (and with **Settings › Check for updates**) the launcher looks for a newer release on GitHub. Windows: **Install** downloads the installer, verifies it against the release's `SHA256SUMS`, starts it and quits. macOS: **Install** downloads and opens the `.dmg`. Linux: a notice with a link; update the way you installed it. Pre-releases are offered only to pre-release installs. Can be turned off in Settings.
- Windows installer: closes a running launcher by force after a short wait (a polite close only hid it in the tray and the file stayed locked).
- Neutral application ID `io.github.corvinux.claude-science-launcher` (Wayland app ID, tray, autostart, macOS bundle) and installer publisher. Niri window rules that match the old app ID need the new one.
- Example configuration and tests use documentation addresses (RFC 5737); the example is commented and uses `~/` paths, which now also work for local key and `known_hosts` paths.
- License files (MIT or Apache-2.0) and `repository` in `Cargo.toml`.

# 0.4.0-alpha.49

- Release workflow: the Windows installer step passes absolute Windows paths to `makensis` (the native Windows NSIS could not find the binary from a relative Unix path); GitHub actions updated to their Node 24 versions.
- CI: clippy (pedantic) and the tests now pass on macOS and Windows as well, so they no longer run with `continue-on-error`; one doc-comment lint on macOS fixed.

# 0.4.0-alpha.48

- **Packages (unsigned for now):** a per-user Windows installer (NSIS: Start menu entry, uninstaller, no administrator rights; built in `ci/local-ci.sh windows`), a macOS `.app` in a `.dmg` (universal, ad-hoc signed), and a Linux tarball. `.github/workflows/release.yml` builds all three and publishes a GitHub Release when a `v*` tag is pushed.
- The Nix flake also builds on Apple silicon macOS (`aarch64-darwin`), where a Nix-installed launcher is not blocked by Gatekeeper.
- CI: the retired Intel macOS runner is replaced by cross-building `x86_64-apple-darwin` on Apple silicon.
- App icons for Windows (`.ico`) and macOS (`.icns`); `docs/distribution.md` explains first start without signatures.

# 0.4.0-alpha.47

- Log lines stay inside their card: a long line ends in "…" and shows in full on hover (Copy and Export keep the full text).
- The quit button's power symbol is drawn instead of taken from a font, so it no longer shows as an empty box where the ⏻ glyph is missing.
- "Connected for" reads naturally ("6 min 49 s" instead of "409s").

# 0.4.0-alpha.46

- **First-run setup.** Without a configuration, the launcher shows a setup form instead of "create config.toml and restart": server address, SSH port, user name, SSH key (with **Browse…**), and under *Advanced* the ports and remote paths. **Save and connect** writes a one-server `config.toml` (an existing file is kept as `config.toml.bak`) and connects, which then asks to trust the server and for the key passphrase. A broken configuration shows its error with **Open in editor** and **Reload**, and the setup form to replace it.
- Remote paths may start with `~/` (the remote user's home): the setup defaults are `~/.local/bin/claude-science` and `~/.claude-science`.
- Route labels no longer name a specific network ("Direct", "Auto", "Auto · direct (local network)").
- Verified end to end in the GUI against a podman OpenSSH server: empty setup → saved config → passphrase → trust host → connected.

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

# 0.4.0-alpha.44

- **Automatic reconnect.** When an established connection is lost (laptop sleep, Wi-Fi change, server or sshd restart), the launcher reconnects by itself after 2, 5, 10, 20, 30 s and then once a minute, until it succeeds or the user cancels. A banner on the Overview shows the countdown with **Reconnect now** and **Cancel**. The managed browser and its tab stay open. Errors that retrying cannot fix (wrong key, untrusted or changed host key, configuration) stop reconnecting and show the error as before.
- A passphrase given for this connection is reused for reconnects (memory only, zeroized; forgotten on Disconnect, Quit or a final error), so reconnecting does not ask again.
- SSH keepalive every 15 s (was 30 s): a dead link is noticed after about 45 s.
- Verified end to end: GUI connected to a podman OpenSSH server, server restarted, banner shown, reconnected without a passphrase prompt.

# 0.4.0-alpha.43

- **ssh-agent:** when the agent holds the configured key (Unix `SSH_AUTH_SOCK`, Windows OpenSSH agent pipe or Pageant), authenticate with it and skip the passphrase.
- **Passphrase in the GUI:** an encrypted key asks for its passphrase in a dialog (previously the GUI could not connect at all, because the prompt went to a terminal it does not have). Asked before connecting; three attempts; the passphrase is kept in zeroized buffers and never logged.
- **First connection to a server:** the GUI (and the CLI on a terminal) shows the host key type and fingerprint and asks whether to trust it; on "yes" the key is saved to `known_hosts`, which no longer has to exist beforehand. A changed host key is refused with a man-in-the-middle warning and never offered for trust.
- Fix: the connection worker now exits after an error instead of hanging on its stdin reader (the GUI could stay in "Connecting…").
- Verified end to end against a throwaway OpenSSH server in podman: agent, passphrase (right, wrong ×3, cancelled), unknown host trusted/declined, tampered `known_hosts`.

# 0.4.0-alpha.42

- Settings is a centred modal dialog (new `gui/settings.rs`) instead of a floating window that covered the log toolbar: closes with ✕, Esc or a click outside; paths stay on one line (full path on hover).
- The "Claude Science log" view no longer lists the launcher's own lines (its name and config path contain "Claude Science").
- GUI smoke test also opens and closes Settings.

# 0.4.0-alpha.41

- **Usage** button: on Niri, bring the default browser's window to the front after it opens the usage page (found over Niri IPC by its app ID from `xdg-settings` and the page title; the managed browser is left alone). Other platforms already raise the browser.
- Nix package: `xdg-utils` is on the wrapper's `PATH` as a fallback.

# 0.4.0-alpha.40

- Show plan usage in the GUI: a **Plan usage** card on the Overview lists the 5-hour and weekly limits (percent, reset time) and the usage-credit state, refreshed every 5 minutes and on **↻ Refresh**. It disappears when usage cannot be read; the connection is never affected.
- Add the `usage [--json]` CLI command.
- Usage is read over its own SSH channels through Claude Science's **undocumented** web-UI endpoints (`POST /api/auth/nonce`, `GET /api/usage`) with a separate one-time nonce; the session cookie stays in memory and is never logged. A Claude Science update may break this; see `docs/anthropic-usage-request.md`.
- New dependencies: `hyper` (HTTP/1 client only), `hyper-util`, `http-body-util`, `serde_json`, `chrono`.

# 0.4.0-alpha.39

- While Claude Science is unreachable on the server (for example while it restarts after a self-update), log one "not reachable" line instead of one error per browser request, and one "reachable again" line with the number of failed attempts once it answers again.
- Add a top-bar **Usage** button that opens the plan usage limits on claude.ai in the default browser (Claude Science links there as well; its own usage panel has no URL of its own).

# 0.4.0-alpha.38

- Upgrade the GUI stack: `eframe`/`egui` 0.36.2 → 0.37.0, `tray-icon` 0.25.1 → 0.27.0, `rfd` 0.17.2 → 0.18.0.
- Adapt the tray menu handler to muda 0.22 (shared `Arc` handler) and dispatch menu IDs with a `match`.
- Use `TrayIconBuilder::with_icon_templated` on macOS instead of the deprecated `with_icon_as_template`.
- Split `src/gui.rs` into focused modules (`theme`, `worker`, `layout`, `overview`, `logs`, `widgets`) without behavior changes.
- Move the connection lifecycle into an egui-free `gui::session::Session`; worker events return effects (open/close browser) that the GUI carries out.
- Pass SSH hops as `ssh::SshEndpoint` values instead of ten positional arguments; log messages are unchanged.
- Make `cargo clippy -D warnings` pass, apply `cargo fmt`, and add unit tests for log redaction, URL detection and session transitions (9 → 21 tests).
- Classify errors by type instead of message text: `ConfigError`, `SshError`, `RoutingError`, `EndpointError`; the worker exits with a per-category code (70–77) that the GUI turns into the error card.
- The jump host is no longer named in host-key log lines or jump-connection errors.
- Enable `clippy::pedantic` in `Cargo.toml` (with three GUI-related exceptions) and fix all findings; CI now runs rustfmt, clippy and tests.
- Windows: the binary is a GUI-subsystem program, so starting the launcher opens no console window; CLI commands attach to the terminal they were started from. `taskkill` runs without a console window.
- macOS and Windows builds were not compiled locally for this release; verify them in CI.

# 0.4.0-alpha.37

- Add an explicit top-bar `Tray` action to hide the launcher without opening Settings.
- Use the GTK3 rfd backend on Linux for the log export save dialog instead of the XDG portal backend.
- Only set the initial export directory when it actually exists.
- Keep clipboard, tray, Niri, SSH, and managed-browser behavior otherwise unchanged.

# Claude Science Launcher 0.4.x Changelog

## 0.4.0-alpha.35

- Improve GUI error handling with concise error titles, actionable guidance, and direct access to the Logs workspace.
- Treat a non-zero connection-worker exit during connection setup as an error instead of a generic disconnect.
- Preserve the full diagnostic in logs while keeping the overview error card compact.
- Surface useful remote `claude-science url` diagnostics instead of reporting only a generic endpoint failure.
- Propagate managed-browser process inspection errors instead of silently treating them as a closed browser.
- Keep Niri behavior unchanged; no new Niri-specific launcher workaround is introduced.

## 0.4.0-alpha.33

- Upgraded `dirs` from 6.x to 7.0.0.
- Upgraded `toml` from 0.9.x to 1.1.6.
- Fixed missing `anyhow::Context` import required by validated log export error context.
- No behavioral changes to connection, tray, Niri, or managed-browser lifecycle.

## 0.4.0-alpha.32

- Export now opens a native save-file dialog so the destination is explicit.
- Export verifies the written byte count before reporting success.
- Removed stale dead-code helpers and unused Managed Browser locals.

## 0.4.0-alpha.31

- Polish the Logs workspace with search, per-view counts, current-view copy/export, and clearer empty states.
- Keep the established alpha.26+ layout and connection/browser lifecycle unchanged.


## 0.4.0-alpha.30

- Managed Browser `Focus Claude Science` focuses the existing Niri window instead of launching a second browser window.
- Reuses the active managed browser process/window while connected.
- `Open Claude Science` only starts a new browser when the existing managed browser has actually exited.
## 0.4.0-alpha.27

- Added explicit connection-error banner with Retry action in Overview.
- Header action now shows Connecting… and Retry states.
- Close managed browser when the connection worker exits unexpectedly or reports an error.
- Improved Claude Science action label when the managed browser is already open.
- Added an empty-state message for Recent activity.

## 0.4.0-alpha.26

- Fixed `egui 0.36.2` borrow conflict in Overview status metrics.

## 0.4.0-alpha.25

- Visual baseline refresh toward the original desktop utility design.
- Reworked header, sidebar navigation, overview card hierarchy, status layout, and recent activity.
- Preserved the validated SSH, tray, Niri, and managed browser lifecycle.


## 0.4.0-alpha.24

- Refined the compact desktop-utility visual layout.
- Reduced header utility and connected Disconnect visual weight.
- Kept Quit prominent while making sidebar Settings more subtle.
- Added breathing room to the Status panel and refined action sizing.
- No connection, tray, Niri, or managed-browser lifecycle changes.

## 0.4.0-alpha.23

- Finalized small visual polish pass for the compact desktop-utility layout.
- Reduced the visual weight of the header Disconnect action and sidebar Settings action.
- Kept Quit clearly available in the header and sidebar.
- Improved Overview spacing and status metric typography without changing behavior.
- No connection, tray, Niri, or managed-browser lifecycle changes.

## 0.4.0-alpha.22

- Polished the Overview toward the original compact desktop-utility layout.
- Made Overview cards consistently use the available content width.
- Expanded the Status section into a full-width four-metric session summary.
- Tightened sidebar, header, tab, and card spacing without changing connection/browser lifecycle behavior.

## 0.4.0-alpha.21

- Refined Overview and shell UI toward the compact desktop-utility design.
- Distinguish connection state from browser state in the primary status view.
- Reduced card, tab, and sidebar visual density.
- Kept the alpha.19 lifecycle behavior unchanged.

## 0.4.0-alpha.19

- Fixed egui 0.36 `WidgetVisuals` field name: `rounding` → `corner_radius`.
- No behavioral changes to connection, tray, or managed-browser lifecycle.


## 0.4.0-alpha.17

- Fixed alpha.16 compile error caused by matching the wrong result variable.
- Enabled Tokio `io-std` for the connection worker control pipe.
- Imported `std::io::Write` for worker refresh commands.
- No behavioral changes beyond making the alpha.16 refresh implementation buildable.

## 0.4.0-alpha.16

- Refresh the single-use Claude Science login URL through the active SSH connection when reopening a closed managed browser.
- Keep the launcher hidden after a successful browser reopen.


## 0.4.0-alpha.15

- Keep the managed browser profile alive for the active connection so Claude Science can be reopened after the browser is closed.
- Never reuse the one-time login URL for a reopened managed browser.
- Keep the connection active when the user closes the managed browser.
- Automatically hide the launcher to the system tray after Claude Science opens successfully.
- Apply the same hide behavior when `Open Claude Science` is invoked from the tray.

## 0.4.0-alpha.14

- Fixed managed-browser lifecycle after the browser is closed.
- Disposable per-session managed browser profiles.
- Managed Firefox isolation with `-no-remote`.
- `Show Launcher` does not touch browser state.

## 0.4.0-alpha.12

- Fixed GUI initialization ownership error when constructing `BrowserSession`.


## 0.4.0-alpha.11

- Set a compact default launcher window size of 1180×760 with a 960×640 minimum.
- Enabled eframe native window persistence so size/position survive restarts.
- Added optional managed-browser executable configuration.
- Improved Linux managed-browser discovery to honor the XDG default browser family, including Firefox Developer Edition candidates before Chromium fallback.


## 0.4.0-alpha.10

- Fixed managed browser close helper by removing an invalid `self.url` access from the free process-tree termination function.


## 0.4.0-alpha.9

- Added managed browser lifecycle with dedicated per-target profiles.
- Added configurable default-browser fallback.
- Added state-aware tray `Connect` / `Disconnect` actions plus `Settings` and `About`.

## 0.4.0-alpha.8

- Fixed Niri IPC `window_id` type for `niri-ipc 26.4.0`.

## 0.4.0-alpha.4

- Add cross-platform system-tray integration via `tray-icon` with the Linux KSNI backend.
- Hide the launcher window to the tray instead of exiting when the window close button is used.
- Add tray actions for showing the launcher, opening the current Claude Science session, disconnecting, and quitting.
- Add explicit “Hide to tray” and “Quit” actions in Settings.

## 0.4.0-alpha.2

- Adapted GUI panel layout to egui 0.36's `egui::Panel` API.
- Updated top-level panel rendering to use the `Ui` passed to `eframe::App::ui`.
- Fixed GUI worker URL-port detection to use the selected target's local app port.
- Kept Claude Science app/sandbox local ports aligned with their remote ports.

# Changelog

## 0.4.0-alpha.13

- Added visible Quit controls to the main launcher UI.
- Refined launcher spacing, surfaces, controls and dark-theme styling.


## 0.4.0-alpha.1

- Added native eframe/egui desktop GUI.
- GUI is the default mode when no subcommand is supplied.
- Added light/dark theme switching.
- Added target sidebar, Overview, Configuration, Diagnostics and Logs views.
- Added GUI-managed connect/disconnect using the existing `url` worker path.
- Added user-facing route/log redaction for indirect SSH routes.
- Added stable Wayland application ID for Niri and other Wayland compositors.
- Made zero local Claude Science ports resolve to the corresponding remote ports.
- Preserved the single-binary distribution model.
- Updated the project MSRV to Rust 1.95 for current egui/eframe support.
