# 0.4.0-alpha.40

- Show plan usage in the GUI: a **Plan usage** card on the Overview lists the 5-hour and weekly limits (percent, reset time) and the usage-credit state, refreshed every 5 minutes and on **↻ Refresh**. It disappears when usage cannot be read; the connection is never affected.
- Add the `usage [--json]` CLI command.
- Usage is read over its own SSH channels through Claude Science's **undocumented** web-UI endpoints (`POST /api/auth/nonce`, `GET /api/usage`) with a separate one-time nonce; the session cookie stays in memory and is never logged. A Claude Science update may break this; see `docs/anthropic-usage-request.md`.
- New dependencies: `hyper` (HTTP/1 client only), `hyper-util`, `http-body-util`, `serde_json`, `chrono`.
