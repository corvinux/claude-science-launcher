# 0.4.0-alpha.35

- Improve GUI error handling with concise error titles, actionable guidance, and direct access to the Logs workspace.
- Treat a non-zero connection-worker exit during connection setup as an error instead of a generic disconnect.
- Preserve the full diagnostic in logs while keeping the overview error card compact.
- Surface useful remote `claude-science url` diagnostics instead of reporting only a generic endpoint failure.
- Propagate managed-browser process inspection errors instead of silently treating them as a closed browser.
- Keep Niri behavior unchanged; no new Niri-specific launcher workaround is introduced.
