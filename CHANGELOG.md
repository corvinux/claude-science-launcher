# Changelog

All notable changes to this project are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html). Before 1.0.0, a
minor version (0.x.0) may change the configuration or the command line; patch versions only fix
bugs.

## [Unreleased]

## [0.6.2] - 2026-12-03

### Fixed

- On a server where the home folder is reached through a symbolic link (for example `/users`
  pointing to `/DATA/users`), the Claude Science that the first-run setup installed could not
  build its Python and R environments or start its tools: the sandbox cannot follow the link.
  The setup now uses the real path of the home folder and sets `HOME` to it in the
  `claude-science.service` it creates. A service created by an older launcher is used as it
  is; add `Environment=HOME=<real home path>` to it, or delete it and run the setup again.

[Unreleased]: https://github.com/corvinux/claude-science-launcher/compare/v0.6.2...HEAD
[0.6.2]: https://github.com/corvinux/claude-science-launcher/releases/tag/v0.6.2
