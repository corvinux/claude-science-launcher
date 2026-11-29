# 0.4.0-alpha.36

- Use arboard native Wayland data-control support for clipboard operations.
- Keep the clipboard handle alive for the lifetime of the launcher session so copied logs remain available to other applications.
- Use rfd default Linux backend (XDG Desktop Portal/Wayland) instead of forcing the GTK3 file-dialog backend.
- Keep Niri behavior unchanged; no Niri-specific launcher workaround is introduced.
