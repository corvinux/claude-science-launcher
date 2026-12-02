# Claude Science Launcher

Cross-platform Rust launcher for remote Claude Science instances over SSH.

One executable with a native desktop GUI and a command-line interface. See
[CHANGELOG.md](CHANGELOG.md) for what changed in each version.

Supported platforms:
- Linux (including Wayland desktops such as Niri, and X11)
- macOS
- Windows 11+

The GUI is built with `eframe`/`egui` 0.37 (wgpu renderer, Wayland and X11). The launcher uses
the stable application ID `io.github.corvinux.claude-science-launcher` for compositor grouping
and desktop integration. Managed browser mode is the default; the normal system browser remains
available as a configuration option.

### User experience

Start the binary with no arguments:

```bash
./claude-science-launcher
```

The GUI opens using the default target from `config.toml`, or the first-run setup without one.

The GUI launches the same executable as a small headless worker for the SSH tunnel (`url` subcommand), so the distribution remains a single binary and the tested transport code is reused. Native eframe window persistence is enabled for the launcher viewport.

### Browser lifecycle

Managed browser mode is the default. The launcher creates a dedicated per-target browser profile for each active connection in the platform local-data directory and owns the browser process tree. Closing the managed browser does not disconnect the SSH tunnel; `Open Claude Science` can reopen the app in the same profile without reusing the one-time login URL. `Disconnect` closes the managed browser and destroys the active session profile together with the SSH tunnel. After Claude Science opens successfully, the launcher automatically moves itself to the system tray; `Show Launcher` restores it.

Use this configuration when the normal system browser should remain completely outside the launcher's lifecycle:

```toml
[browser]
mode = "default"
```

In `default` mode the launcher delegates to `webbrowser` and deliberately does not close the user's browser. For a managed browser executable that is not on `PATH`, set `CLAUDE_SCIENCE_LAUNCHER_BROWSER` to its executable path.

### Claude Science port rule

Claude Science currently expects the local app and sandbox ports to match the remote daemon ports:

```text
8100 -> 8100   app
8101 -> 8101   sandbox
```

Do not use ephemeral local ports for Claude Science.

### Install on Debian and Ubuntu

Each release has a package for Debian 12 and later and Ubuntu 22.04 and later (x86_64). `apt`
installs the libraries it needs; the launcher then appears in the applications menu:

```bash
sudo apt install ./claude-science-launcher_<version>_amd64.deb
sudo apt remove claude-science-launcher        # to remove it
```

The launcher tells you when a new version is out; install the new package the same way. The
`.tar.gz` holds the same binary for other distributions. On GNOME the tray icon needs the
AppIndicator extension (`gnome-shell-extension-appindicator`; Ubuntu has it built in).

### Build on Debian 12

The native eframe stack has Linux development dependencies. Current eframe documentation lists:

```bash
sudo apt-get install \
  libxcb-render0-dev \
  libxcb-shape0-dev \
  libxcb-xfixes0-dev \
  libxkbcommon-dev \
  libssl-dev \
  libgtk-3-dev
```

Then:

```bash
cargo fmt
cargo check
cargo test
cargo build --release
```

### NixOS

The repository is a flake (`x86_64-linux`, `aarch64-linux`, `aarch64-darwin`). It builds the launcher and wraps it
with the libraries winit/wgpu load at runtime (Wayland, xkbcommon, Vulkan, GL, X11) and with the
GTK environment for the export dialog.

```bash
nix run github:corvinux/claude-science-launcher             # GUI, without cloning
git clone https://github.com/corvinux/claude-science-launcher
cd claude-science-launcher
nix run .                 # GUI
nix run . -- list         # CLI
nix develop               # cargo, clippy, rust-analyzer and the runtime libraries
```

To install it system-wide, add the flake as an input and put
`inputs.claude-science-launcher.packages.${pkgs.system}.default` in `environment.systemPackages`.
GPU rendering uses the system drivers from `hardware.graphics.enable = true` (on by default with
any desktop). On Niri the tray icon needs a StatusNotifier host, e.g. the Waybar `tray` module.

### Windows console behaviour

The Windows binary is a GUI-subsystem program: double-clicking it opens only the launcher window.
CLI commands (`list`, `diagnose`, `run`, `url`, …) attach to the console of the terminal they are
started from and print there. Because Windows shells do not wait for GUI-subsystem programs,
`cmd.exe` shows its prompt again immediately and the output follows it; to wait for completion
and get the exit code, use `start /wait claude-science-launcher.exe list` in `cmd.exe` or
`claude-science-launcher.exe list | Out-Default` in PowerShell.

### Local CI with podman

`ci/local-ci.sh` runs the CI checks in rootless podman containers without touching the host's
`target/`:

```bash
ci/local-ci.sh            # Linux (fmt, clippy, test, release) + Windows cross build
ci/local-ci.sh windows    # only x86_64-pc-windows-gnu: clippy, test build, release build
ci/local-ci.sh gui        # GUI smoke test on Xvfb: screenshots of Overview and Logs
ci/local-ci.sh deb        # .deb: install, start and remove on Debian 12/13, Ubuntu 22.04/24.04
```

The Windows job uses MinGW (`x86_64-pc-windows-gnu`); GitHub CI ships the MSVC build, and tests
are compiled but not run. macOS can only be checked in GitHub CI. The Windows binary is copied to
`target/local-ci/claude-science-launcher.exe`.

### CLI remains available

```bash
./claude-science-launcher list
./claude-science-launcher diagnose --target lab/alice
./claude-science-launcher run --target lab/alice
./claude-science-launcher url --target lab/alice
```

### First-run setup

Without a configuration the launcher shows a setup form: server, user, and how to sign in:

- **Password, once** (recommended for new users): the launcher signs in with the password,
  creates its own key `~/.ssh/id_ed25519_claude_science` (an existing key is never touched),
  adds it to `~/.ssh/authorized_keys` on the server, checks that it works, and uses only the key
  from then on. The password is never stored.
- **My SSH key**: a key the server already accepts.
- **Password, every time** (`auth = "password"` in `config.toml`): asked on each connection and
  kept in memory only while connected, for reconnecting.

The setup also finds `claude-science` and its data folder on the server and takes the port from
`claude-science status`. An organisation can preset the form with `setup-defaults.toml` next to
`config.toml` (see [docs/distribution.md](docs/distribution.md)).

With **Install Claude Science on the server if it is missing** ticked, a new user needs nothing
on the server beyond an account. If `claude-science` is not there, the setup runs Anthropic's
installer (`claude.ai/install-claude-science.sh`) in the user's own account, which puts it in
`~/.local/bin`. Then, unless a `claude-science.service` exists already, it writes
`~/.config/systemd/user/claude-science.service` and starts it. The service runs on the ports
reserved for the account: `20000 + 2 × (UID mod 20000)` and the next one (UID 2005 gets
24010/24011). It also runs `loginctl enable-linger` so Claude Science keeps running after logout.
Nothing needs root. If bash, curl (or wget) or systemd is missing, the setup lists it for the
administrator. The installer itself reports on bubblewrap and socat, which the Claude Science
sandbox needs (`claude-science sandbox status`).

### One window

Starting the launcher again while it runs (or hides in the tray) shows the running window
instead of a second launcher fighting over the same ports.

### Themes

**Settings › Appearance**: System (follows the OS), Dark, Light, Ocean, Sand and High contrast;
the sun/moon button switches between light and dark.

### SSH keys and first connection

- **ssh-agent first.** If the running ssh-agent holds the configured key (`SSH_AUTH_SOCK` on
  macOS/Linux, the OpenSSH agent pipe or Pageant on Windows), the launcher uses it and never asks
  for a passphrase.
- **Passphrase.** Otherwise an encrypted key asks for its passphrase in a dialog (GUI) or on the
  terminal (CLI), before connecting; three wrong attempts end the attempt.
- **Unknown server.** On the first connection to a server the launcher shows its key type and
  fingerprint and asks whether to trust it; only then is the key added to `known_hosts` (which is
  created if missing). A *changed* host key is always refused as a possible man-in-the-middle.

### Plan usage

While connected, the Overview shows a **Plan usage** card: the 5-hour and weekly limits with
reset times, and the usage-credit state, refreshed every 5 minutes (**↻ Refresh** reads it now).
From the command line:

```bash
./claude-science-launcher usage --target lab/alice          # summary
./claude-science-launcher usage --target lab/alice --json   # JSON
```

> **Undocumented interface.** Claude Science has no supported API for usage yet. The launcher
> uses the endpoints of its web UI: a separate one-time nonce from `claude-science url` is
> exchanged at `POST /api/auth/nonce` for a session cookie (kept in memory only), which reads
> `GET /api/usage`. A Claude Science update may change this; the card then disappears and the
> log says "Plan usage unavailable". The tunnel itself is not affected. See
> [docs/anthropic-usage-request.md](docs/anthropic-usage-request.md) for the request to Anthropic.

The top-bar **Usage** button opens the same data on claude.ai in the default browser.

### Targets

A configuration can hold any number of servers, routes and targets; the GUI connects to the
selected one (`default_target` initially). See `config.example.toml`.

## Desktop window behavior

The launcher starts with a compact 1180×760 window and enforces a 960×640 minimum. Native eframe window persistence is enabled, so the window size and position are restored across restarts when supported by the platform. On Wayland/Niri, the compositor remains responsible for window placement.

## Managed browser selection

Managed mode uses an isolated per-target browser profile. A specific executable can be configured with `browser.executable`; otherwise the launcher first honors `CLAUDE_SCIENCE_LAUNCHER_BROWSER` and on Linux prefers the XDG default browser family before falling back to other supported browsers. Firefox Developer Edition executable variants are recognized.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT license](LICENSE-MIT),
at your option.
