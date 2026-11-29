# 0.4.0-alpha.44

- **Automatic reconnect.** When an established connection is lost (laptop sleep, Wi-Fi change, server or sshd restart), the launcher reconnects by itself after 2, 5, 10, 20, 30 s and then once a minute, until it succeeds or the user cancels. A banner on the Overview shows the countdown with **Reconnect now** and **Cancel**. The managed browser and its tab stay open. Errors that retrying cannot fix (wrong key, untrusted or changed host key, configuration) stop reconnecting and show the error as before.
- A passphrase given for this connection is reused for reconnects (memory only, zeroized; forgotten on Disconnect, Quit or a final error), so reconnecting does not ask again.
- SSH keepalive every 15 s (was 30 s): a dead link is noticed after about 45 s.
- Verified end to end: GUI connected to a podman OpenSSH server, server restarted, banner shown, reconnected without a passphrase prompt.
