# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0.0, a
minor version (0.x.0) may change the configuration or the command line; patch versions only fix
bugs.

## [Unreleased]

## [0.7.0] - 2026-12-04

### Added

- **Jump server in the first-run setup.** *Advanced › Jump server* takes `user@host` or
  `user@host:port`. The setup connects through it, and with *Password, once* adds the
  launcher key there as well; the configuration it writes routes the target through that
  jump server. (Before, a jump server needed a hand-edited `config.toml`.)
- **Add a server** on the Config page: the setup form for another server, which joins the
  configured ones (shared servers and routes are reused, clashing names get a suffix).
- **Set up again** on the Config page: the setup form, filled in from the current target, to
  change the connection (for example another jump server) without editing `config.toml`.
- Android preview build (`android/build.sh`, arm64, portrait): the same launcher as an APK.
  `CSL_SETUP_DEFAULTS=file.toml` builds setup defaults into it (Android has no folder for
  `setup-defaults.toml`), which may now also preset the user name (`user`). While connected, a
  foreground service (with a notification) keeps the tunnel open when the browser is in front.

### Changed

- A narrow window (below 680 points, such as a phone held upright) gets a compact layout: a
  row of tabs instead of the sidebar, and the Overview cards stacked.
- A connection that stops answering is logged as "SSH connection lost (closed by the server,
  or no answer for 45 s)" instead of "closed by remote side", which it often was not.

## [0.6.2] - 2026-12-03

### Fixed

- On a server where the home folder is reached through a symbolic link (for example `/users`
  pointing to `/DATA/users`), the Claude Science that the first-run setup installed could not
  build its Python and R environments or start its tools: the sandbox cannot follow the link.
  The setup now uses the real path of the home folder and sets `HOME` to it in the
  `claude-science.service` it creates. A service created by an older launcher is used as it
  is; add `Environment=HOME=<real home path>` to it, or delete it and run the setup again.

[Unreleased]: https://github.com/corvinux/claude-science-launcher/compare/v0.7.0...HEAD
[0.7.0]: https://github.com/corvinux/claude-science-launcher/compare/v0.6.2...v0.7.0
[0.6.2]: https://github.com/corvinux/claude-science-launcher/releases/tag/v0.6.2
