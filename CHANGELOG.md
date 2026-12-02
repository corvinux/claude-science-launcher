# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0.0, a
minor version (0.x.0) may change the configuration or the command line; patch versions only fix
bugs.

## [Unreleased]

## [0.6.1] - 2026-12-02

### Fixed

- The Linux release did not start on Debian 12, Ubuntu 22.04 or other systems older than the
  build machine (`GLIBC_2.43 not found`). It is now built on Debian 12 and runs on Debian 12
  and 13, Ubuntu 22.04 and later. It also comes as a Debian/Ubuntu package,
  `claude-science-launcher_<version>_amd64.deb`, which installs the libraries it needs, a menu
  entry and the icon: `sudo apt install ./claude-science-launcher_0.6.1_amd64.deb`.

## [0.6.0] - 2026-12-02

### Added

- **Install Claude Science for new users.** With *Install Claude Science on the server if it is
  missing* ticked in the first-run setup (an organisation presets it with
  `install_claude_science = true` in `setup-defaults.toml`), the setup installs Claude Science in
  the user's own account with Anthropic's official installer, creates the user service
  `~/.config/systemd/user/claude-science.service`, keeps it running after logout
  (`loginctl enable-linger`, when the server allows it) and connects. No administrator rights
  are used; a server without bash, curl or systemd gets a list for its administrator. An
  existing installation that is not running is only started.
- Each account gets its own port pair from its UID: `20000 + 2 × (UID mod 20000)` for the app
  and the next port for previews, so users never collide, even while one has the service
  stopped.

### Changed

- Connecting waits up to 20 seconds for a Claude Science that starts with the sign-in (a user
  service on a server without lingering) instead of failing at once.

## [0.5.0] - 2026-12-02

### Added

- **Sign in with a password.** The first-run setup asks how to sign in: *Password, once* (the
  launcher creates its own key `~/.ssh/id_ed25519_claude_science`, adds it to
  `~/.ssh/authorized_keys` on the server, verifies it and uses only the key afterwards),
  *My SSH key*, or *Password, every time* (`auth = "password"` in `config.toml`, kept in memory
  only while connected). A password is sent only after the server's host key was verified.
- The setup finds `claude-science` and its data folder on the server and takes the app port from
  `claude-science status`.
- `setup-defaults.toml` next to `config.toml` presets the setup form for an organisation
  (server, sign-in method, paths with `{user}`); the Windows installer installs it with
  `-DSETUP_DEFAULTS=…`.
- **Themes:** System (follows the operating system), Dark, Light, Ocean, Sand and High contrast
  in Settings › Appearance.

### Changed

- **One launcher at a time.** Starting the launcher again while it runs (also hidden in the
  tray) brings the running window to the front instead of opening a second launcher that
  competes for the same ports. Command-line use is not affected.
- Every coloured button and banner has a matching text colour, checked against WCAG AA contrast
  in the tests. New installs follow the system theme.
- Version numbers follow plain SemVer (0.5.0, 0.5.1, …) instead of `0.4.0-alpha.N`; a single
  changelog replaces the per-version files.

### Fixed

- Light theme: dark text on dark buttons.
- Remote commands report their exit status (it arrives after the end of their output).
- Small screens: Overview, Configuration, Diagnostics and the setup page scroll, so their lower
  part is reachable; the window can be made as low as 480 points.

## [0.4.0-alpha.50] - 2026-11-29

First public release.

### Added

- Native desktop GUI (eframe/egui) for Linux (Wayland, including Niri, and X11), macOS and
  Windows 11, and the same executable as a command-line tool (`run`, `url`, `list`, `config`,
  `diagnose`, `usage`).
- SSH tunnel to a Claude Science server with mirrored app and preview ports, direct, jump-server
  and automatic (by local network) routes, and the one-time login URL opened in a managed
  browser profile or the default browser.
- ssh-agent support, passphrase prompts for encrypted keys, and first-use host-key trust after
  showing the fingerprint; a changed host key is always refused.
- Automatic reconnect after a lost connection; desktop notifications; system tray.
- Plan usage (5-hour and weekly limits) on the Overview and with `usage`.
- First-run setup that writes `config.toml`; Settings with saved preferences, start at login and
  close-to-tray.
- Update check against GitHub releases (installs on Windows and macOS).
- Packages: per-user Windows installer, macOS universal `.dmg`, Linux tarball, Nix flake.

[Unreleased]: https://github.com/corvinux/claude-science-launcher/compare/v0.6.1...HEAD
[0.6.1]: https://github.com/corvinux/claude-science-launcher/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/corvinux/claude-science-launcher/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/corvinux/claude-science-launcher/compare/v0.4.0-alpha.50...v0.5.0
[0.4.0-alpha.50]: https://github.com/corvinux/claude-science-launcher/releases/tag/v0.4.0-alpha.50
