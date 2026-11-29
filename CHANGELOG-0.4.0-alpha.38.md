# 0.4.0-alpha.38

- Upgrade the GUI stack: `eframe`/`egui` 0.36.2 → 0.37.0, `tray-icon` 0.25.1 → 0.27.0, `rfd` 0.17.2 → 0.18.0.
- Adapt the tray menu handler to muda 0.22 (shared `Arc` handler) and dispatch menu IDs with a `match`.
- Use `TrayIconBuilder::with_icon_templated` on macOS instead of the deprecated `with_icon_as_template`.
- Split `src/gui.rs` into focused modules (`theme`, `worker`, `layout`, `overview`, `logs`, `widgets`) without behavior changes.
- Move the connection lifecycle into an egui-free `gui::session::Session`; worker events return effects (open/close browser) that the GUI carries out.
- Pass SSH hops as `ssh::SshEndpoint` values instead of ten positional arguments; log messages are unchanged.
- Make `cargo clippy -D warnings` pass, apply `cargo fmt`, and add unit tests for log redaction, URL detection and session transitions (9 → 21 tests).
- Windows: the binary is a GUI-subsystem program, so starting the launcher opens no console window; CLI commands attach to the terminal they were started from. `taskkill` runs without a console window.
- macOS and Windows builds were not compiled locally for this release; verify them in CI.
- Classify errors by type instead of message text: `ConfigError`, `SshError`, `RoutingError`, `EndpointError`; the worker exits with a per-category code (70–77) that the GUI turns into the error card.
- The jump host is no longer named in host-key log lines or jump-connection errors.
- Enable `clippy::pedantic` in `Cargo.toml` (with three GUI-related exceptions) and fix all findings; CI now runs rustfmt, clippy and tests.
