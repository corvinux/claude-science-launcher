# Distribution

Releases are built by `.github/workflows/release.yml` when a version tag is pushed:

```bash
jj tag set v0.4.0 -r main
jj git push --tag v0.4.0
```

| Platform | Package | Signed? | First start |
|---|---|---|---|
| Debian 12+, Ubuntu 22.04+ | `claude-science-launcher_…_amd64.deb` | – | – |
| Linux (other) | `…-linux-x86_64.tar.gz` (binary, `.desktop`, icon; glibc 2.35+) | – | – |
| NixOS / Nix | `nix run github:<owner>/claude-science-launcher` or a flake input | – | – |
| macOS (Apple silicon) | `…-macos-universal.dmg` | ad-hoc only | Gatekeeper blocks it (see below) |
| macOS with Nix | flake (`aarch64-darwin`) | – | no quarantine, starts normally |
| Windows | `…-windows-x86_64-setup.exe` (per user, no admin) | no | SmartScreen warns (see below) |

## An organisation's configuration (Windows)

`makensis … -DCONFIG=path/to/config.toml installer.nsi` bundles a configuration with the
installer. It becomes the user's `%APPDATA%\claude-science-launcher\config.toml` only if they have
none yet, so later updates (which use the public installer) keep it.

For new users, `-DSETUP_DEFAULTS=path/to/setup-defaults.toml` presets the first-run setup form
instead (it is installed next to `config.toml` and replaced on every install). Every key is
optional; `{user}` in a path is the user name typed in the form:

```toml
host = "server.example.org"
ssh_port = 22
# A jump server the setup connects through (user@host or user@host:port)
# jump_server = "admin@gateway.example.org"
# The user name on the server; only for a personal build (the form otherwise starts with the local one)
# user = "alice"
# "password-then-key" (password once; the launcher installs its own key), "key" or "password"
sign_in = "password-then-key"
claude_science = "/srv/users/{user}/.local/bin/claude-science"
data_dir = "/srv/users/{user}/.claude-science"
remote_app_port = 8100
remote_sandbox_port = 8101
# Tick "Install Claude Science on the server if it is missing" (users can still untick it)
install_claude_science = true
```

The setup still checks these paths on the server (falling back to `~/.local/bin/claude-science`
and `~/.claude-science`) and takes the port from `claude-science status` when Claude Science is
running, so per-user ports need no preset. When it installs Claude Science, the port pair comes
from the account's UID (see the README), not from `remote_app_port`.

The Android preview has no folder the user could put this file in, so the defaults are built into
the APK: `CSL_SETUP_DEFAULTS=path/to/org.toml android/build.sh` produces
`…-android-arm64-org.apk`, which writes them next to its `config.toml` on every start.

For the server: the installation runs entirely in the user's account. Install `bubblewrap`
(0.8 or newer) and `socat` once for the Claude Science sandbox; on Debian 12 these are
`apt-get install bubblewrap socat curl`. If polkit forbids users to enable lingering for
themselves, run `loginctl enable-linger <user>` for each user, or Claude Science runs only while
the user is signed in (the launcher's own connection counts, so it still works, with a short
wait when connecting).

## Without an Apple Developer ID (macOS)

A downloaded, unnotarized app is quarantined. Users open it once with **right-click → Open →
Open** (on macOS 15 and later: try to open it, then **System Settings → Privacy & Security →
Open Anyway**), or remove the flag in Terminal:

```bash
xattr -dr com.apple.quarantine "/Applications/Claude Science Launcher.app"
```

Ways around it: install with Nix (no quarantine), or join the Apple Developer Program
(99 USD/year, also open to organisations) and add `codesign` with the Developer ID plus
`notarytool` to `packaging/macos/build-app.sh`.

## Without a code-signing certificate (Windows)

SmartScreen shows "Windows protected your PC": **More info → Run anyway**. The warning fades as
a signed file gains reputation, but unsigned files never do. Options: an OV/EV certificate from a
CA, Azure Trusted Signing (monthly fee, identity validation), or SignPath Foundation (free for
open-source projects with a public repository).
