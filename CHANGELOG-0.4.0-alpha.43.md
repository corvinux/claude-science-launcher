# 0.4.0-alpha.43

- **ssh-agent:** when the agent holds the configured key (Unix `SSH_AUTH_SOCK`, Windows OpenSSH agent pipe or Pageant), authenticate with it and skip the passphrase.
- **Passphrase in the GUI:** an encrypted key asks for its passphrase in a dialog (previously the GUI could not connect at all, because the prompt went to a terminal it does not have). Asked before connecting; three attempts; the passphrase is kept in zeroized buffers and never logged.
- **First connection to a server:** the GUI (and the CLI on a terminal) shows the host key type and fingerprint and asks whether to trust it; on "yes" the key is saved to `known_hosts`, which no longer has to exist beforehand. A changed host key is refused with a man-in-the-middle warning and never offered for trust.
- Fix: the connection worker now exits after an error instead of hanging on its stdin reader (the GUI could stay in "Connecting…").
- Verified end to end against a throwaway OpenSSH server in podman: agent, passphrase (right, wrong ×3, cancelled), unknown host trusted/declined, tampered `known_hosts`.
