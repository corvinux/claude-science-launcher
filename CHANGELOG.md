# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0.0, a
minor version (0.x.0) may change the configuration or the command line; patch versions only fix
bugs.

## [Unreleased]

### Fixed

- On a server where the home folder is reached through a symbolic link (for example `/users`
  pointing to `/DATA/users`), the Claude Science that the first-run setup installed could not
  build its Python and R environments or start its tools: the sandbox cannot follow the link.
  The setup now uses the real path of the home folder and sets `HOME` to it in the
  `claude-science.service` it creates. A service created by an older launcher is used as it
  is; add `Environment=HOME=<real home path>` to it, or delete it and run the setup again.

## [0.6.1] - 2026-12-02

### Fixed

- The Linux release did not start on Debian 12, Ubuntu 22.04 or other systems older than the
  build machine (`GLIBC_2.43 not found`). It is now built on Debian 12 and runs on Debian 12
  and 13, Ubuntu 22.04 and later. It also comes as a Debian/Ubuntu package,
  `claude-science-launcher_<version>_amd64.deb`, which installs the libraries it needs, a menu
  entry and the icon: `sudo apt install ./claude-science-launcher_0.6.1_amd64.deb`.

[Unreleased]: https://github.com/corvinux/claude-science-launcher/compare/v0.6.1...HEAD
[0.6.1]: https://github.com/corvinux/claude-science-launcher/releases/tag/v0.6.1
