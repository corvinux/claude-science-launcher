---
name: rust
description: Rules for writing, changing and reviewing Rust code in claude-science-launcher. Use for ANY edit to src/*.rs, Cargo.toml or the build, for refactors, dependency upgrades (eframe/egui, russh, tray-icon, rfd), new features, tests and code review. All code must be idiomatic Rust.
---

# Rust in claude-science-launcher

Every line written here must be **idiomatic Rust** (edition 2024, MSRV `rust-version = "1.95"`).
"It compiles" is not the bar; "a seasoned Rust reviewer would not ask for changes" is.

## Project invariants (never break these)

- **One binary.** The GUI spawns the same executable as a headless worker (`url --target …`).
  Never add a second SSH implementation or a helper binary.
- **Ports are mirrored.** Local app/sandbox ports equal the remote ones (8100→8100, 8101→8101).
  A local port of `0` means "use the remote port", never an ephemeral port.
- **Host keys are always verified** against `known_hosts` (`ssh.rs::check_server_key`). Never add an
  accept-any-key path, not even behind a flag. An *unknown* host may be trusted only after the user
  saw its fingerprint and explicitly agreed (`prompt::Prompter::trust_host`); a *changed* key is
  always refused and never offered for trust.
- **Prompts happen before connecting** (passphrase in `ssh::prepare_identity`), except host-key
  trust and the account password: a password (`Identity::Password`, `config::Auth::Password`,
  setup `SignIn::Password*`) is asked for only after the host key was verified and must never
  reach an unverified server. Passwords are never stored on disk; the setup's
  "password once" creates its own key (`~/.ssh/id_ed25519_claude_science`) and never touches
  existing `id_*` files. The worker's stdin has one reader (`main.rs::worker_stdin`, a plain thread); answers
  (`CSL-ANSWER`) are never logged, and passphrases live in `Zeroizing` buffers.
- **Privacy boundary.** The GUI Overview and log view must not show the jump-host name or other
  routing internals; those stay in the CLI `diagnose` output and the config file.
- **Managed browser lifecycle.** Reopen uses only the localhost origin, never the one-time nonce URL.
  Disconnect/quit closes the managed browser and deletes its per-session profile.
- **Three platforms.** Linux (Wayland incl. Niri, and X11), macOS, Windows 11. Platform code goes
  behind `#[cfg(target_os = "…")]` in small, clearly separated functions/modules, never as
  scattered `if cfg!(…)` branches in shared logic.
- **One GUI per user** (`instance.rs`): a second `gui` start signals the running one and exits.
  Workers (`url`, `setup`) and CLI commands are never gated.
- **Colours come from the theme palette** (`gui::theme::palette`): never hard-code a fill
  without its text colour; the contrast test in `theme.rs` must keep passing.
- The application ID is `crate::APP_ID` (`io.github.corvinux.claude-science-launcher`): Wayland app ID,
  tray ID, autostart entries; `packaging/macos/build-app.sh` repeats it for the bundle.

## Idiomatic Rust: required style

### Errors
- Library-like modules return **typed errors** deriving `thiserror::Error`: `ConfigError`,
  `SshError`, `RoutingError`, `url::EndpointError`. `anyhow` is for `main`, CLI glue and top-level
  GUI actions, with `.context("…")` on each `?`. `browser`, `niri` and `tray` still use `anyhow`
  (their errors are only logged, and much of `browser` is macOS/Windows code that cannot be
  compiled locally); convert them once CI builds all platforms.
- Every typed error has `fn kind(&self) -> ErrorKind`; add new error types to `ErrorKind::of`.
  Exception: `usage::UsageError` is best-effort (it only hides the usage card), never reaches the
  worker's exit code, and is deliberately not mapped.
- `src/usage.rs` uses Claude Science's **undocumented** web-UI endpoints. Keep all knowledge of
  them in that one module, never log the nonce or the `operon_auth` cookie, and switch to a
  supported interface as soon as Anthropic offers one (see `docs/anthropic-usage-request.md`).
  The worker reports failures by **exit code** (`ErrorKind::exit_code`, block 70–77) plus one
  `Error: …` stderr line; the GUI maps the code back. Never classify errors by searching
  message text.
- Error messages that can reach the GUI must not name the jump host (privacy boundary); the jump
  hop is logged as "the jump server".
- No `unwrap()`/`expect()` outside tests and provably infallible cases; an `expect` must state the
  invariant: `.expect("app port validated in Config::load")`.
- No `panic!` for recoverable conditions; no `Box<dyn Error>` in public signatures.

### Types and ownership
- Make invalid states unrepresentable: enums over boolean flags and stringly-typed fields
  (`RouteKind::{Direct, Jump, Auto}`, `BrowserMode::{Managed, Default}`), newtypes for ports and
  target names where they prevent mix-ups (`struct AppPort(u16)`).
- Borrow by default: take `&str`, `&Path`, `&[T]`, `impl AsRef<Path>`; return owned values.
  No needless `.clone()` / `.to_string()`; clone only to satisfy a real ownership boundary
  (threads, `'static` tasks) and say why if it is not obvious.
- Prefer `Option`/`Result` combinators and `let … else` over nested `match`/`if let` towers.
- Iterators over index loops; `collect::<Result<Vec<_>, _>>()` to fail fast.
- Derive what is cheap and meaningful: `Debug` on every type, `Clone, PartialEq, Eq` where
  semantic, `Default` instead of `new()` with no args. Implement `From`/`TryFrom`/`FromStr`/
  `Display` instead of ad-hoc conversion functions.
- Keep visibility minimal: private by default, `pub(crate)` before `pub`.

### Async and threads
- tokio for SSH/network; never block inside async (`std::thread::sleep`, blocking file or
  process I/O → `tokio::task::spawn_blocking` or tokio equivalents).
- The egui UI thread never awaits or blocks: talk to workers through channels
  (`std::sync::mpsc`/`tokio::sync::mpsc`) and call `ctx.request_repaint()` when state changes.
- Cancellation with `tokio::select!` / `CancellationToken`; every spawned child process and task
  has an owner that terminates it on Disconnect/Quit (RAII: implement `Drop` for guards).

### unsafe
- Only where no safe API exists (current: `libc` process-group handling in `browser.rs`).
  Every `unsafe` block gets a `// SAFETY:` comment naming the upheld invariant, is as small as
  possible and is wrapped in a safe function. Prefer a safe crate (`nix`, `rustix`) when it covers it.

### GUI (eframe/egui)
- Separate state from drawing: connection state lives in `gui::session::Session` (no egui, unit-tested;
  events return an `Effect` the GUI performs). Keep new state there or in similar plain structs, and draw with `fn …(&mut self, ui)`
  per panel/card.
- GUI code lives in `src/gui.rs` (app state, `App` impl) and
  `src/gui/{session,theme,worker,layout,overview,logs,widgets,usage,settings,prompt,setup,…}.rs`. Add a new panel as its own submodule
  with an `impl GuiApp` block (methods used by the parent are `pub(super)`); do not grow `gui.rs`
  back into a monolith.
- No business logic (SSH, config parsing, routing) in draw code.

### Modules, docs, naming
- Standard naming (RFC 430): `snake_case` items, `CamelCase` types, `SCREAMING_SNAKE` consts;
  no Hungarian prefixes, no `get_` on simple getters.
- `///` doc comment on every `pub(crate)`/`pub` item that is not self-evident; `//!` at module top.
- Comments explain *why*, not *what*.

### Tests
- Unit tests in `#[cfg(test)] mod tests` beside the code; pure logic (config parsing, routing CIDR
  decisions, URL extraction, error mapping) must be tested. Only `url.rs` and `error.rs` have
  tests now; add tests for any logic you change in other modules.
- Tests need no network, no SSH server and no display.

## Dependencies
- Add a crate only when it removes real complexity; prefer well-maintained, widely used crates.
  Keep `default-features = false` where the project already does (russh with `ring`, tray-icon with `ksni`).
- GUI-stack upgrades (eframe/egui minor versions change APIs) go in a dedicated change: bump,
  fix compile errors, check Wayland + X11 behaviour, note it in the changelog.

## Before finishing any change (mandatory)

```bash
cargo fmt --all
cargo clippy --all-targets -- -D warnings   # must pass; includes clippy::pedantic via [lints] in Cargo.toml
cargo test
cargo build --release
```

Before pushing, or after touching `#[cfg(windows)]`/`#[cfg(not(target_os = "linux"))]` code, also run
`ci/local-ci.sh` (rootless podman: Linux job + Windows MinGW cross build with clippy). macOS can
only be checked by GitHub CI.

Then record the change with **jj** (never raw git):

```bash
jj describe -m "<area>: <imperative summary>"   # e.g. "ssh: return typed errors"
jj new
```

Versions follow plain SemVer (`0.5.0`, `0.5.1`, …; no `-alpha.N`). Add user-visible changes
under `## [Unreleased]` in `CHANGELOG.md` (Keep a Changelog: Added / Changed / Fixed / Removed);
on release, move them to `## [x.y.z] - date`, bump `version` in `Cargo.toml` and update the
compare links. Commit messages carry no `Co-Authored-By` or `Claude-Session` trailer.

## Debian 12 build deps
`libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev libxkbcommon-dev libssl-dev` (+ GTK3 dev for `rfd`).
