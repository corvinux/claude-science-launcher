# 0.4.0-alpha.50

- **Updates.** Once a day (and with **Settings › Check for updates**) the launcher looks for a newer release on GitHub. Windows: **Install** downloads the installer, verifies it against the release's `SHA256SUMS`, starts it and quits. macOS: **Install** downloads and opens the `.dmg`. Linux: a notice with a link; update the way you installed it. Pre-releases are offered only to pre-release installs. Can be turned off in Settings.
- Windows installer: closes a running launcher by force after a short wait (a polite close only hid it in the tray and the file stayed locked).
- Neutral application ID `io.github.corvinux.claude-science-launcher` (Wayland app ID, tray, autostart, macOS bundle) and installer publisher. Niri window rules that match the old app ID need the new one.
- Example configuration and tests use documentation addresses (RFC 5737); the example is commented and uses `~/` paths, which now also work for local key and `known_hosts` paths.
- License files (MIT or Apache-2.0) and `repository` in `Cargo.toml`.
