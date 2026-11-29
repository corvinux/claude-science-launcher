# Claude Science Launcher 0.4.0-alpha.14

- Fixed managed-browser lifecycle after the browser is closed.
- Managed browser profiles are disposable per browser session, preventing stale one-time login URLs from being restored by browser session recovery.
- Managed Firefox starts with `-no-remote` to keep the launcher-owned session isolated.
- `Show Launcher` remains strictly GUI-only and does not touch browser state.
- A detected browser exit clears the cached one-time URL.
