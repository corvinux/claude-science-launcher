# 0.4.0-alpha.51

- **One launcher at a time.** Starting the launcher again while it runs (also hidden in the tray) brings the running window to the front instead of opening a second launcher that competes for the same ports. Command-line use is not affected.
- **Themes.** Settings › Appearance offers System (follows the OS), Dark, Light, Ocean, Sand and High contrast. Every coloured button and banner now has matching text colours, so the light themes no longer show dark text on dark buttons (all pairs checked against WCAG AA contrast in the tests). New installs follow the system theme.
- **Sign in with a password.** The first-run setup asks how to sign in: *Password, once* (the launcher creates its own key `~/.ssh/id_ed25519_claude_science`, adds it to `authorized_keys` on the server, verifies it and uses only the key afterwards), *My SSH key*, or *Password, every time* (`auth = "password"` in `config.toml`; kept in memory only while connected). The password is only sent after the server's host key was verified.
- The setup finds `claude-science` and its data folder on the server and takes the app port from `claude-science status`.
- Organisations can preset the setup form with `setup-defaults.toml` (server, sign-in method, paths with `{user}`); the Windows installer installs it with `-DSETUP_DEFAULTS=…`.
- Fix: remote commands now report their exit status (it arrives after end-of-output).
