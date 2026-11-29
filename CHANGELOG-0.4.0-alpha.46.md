# 0.4.0-alpha.46

- **First-run setup.** Without a configuration, the launcher shows a setup form instead of "create config.toml and restart": server address, SSH port, user name, SSH key (with **Browse…**), and under *Advanced* the ports and remote paths. **Save and connect** writes a one-server `config.toml` (an existing file is kept as `config.toml.bak`) and connects, which then asks to trust the server and for the key passphrase. A broken configuration shows its error with **Open in editor** and **Reload**, and the setup form to replace it.
- Remote paths may start with `~/` (the remote user's home): the setup defaults are `~/.local/bin/claude-science` and `~/.claude-science`.
- Route labels no longer name a specific network ("Direct", "Auto", "Auto · direct (local network)").
- Verified end to end in the GUI against a podman OpenSSH server: empty setup → saved config → passphrase → trust host → connected.
