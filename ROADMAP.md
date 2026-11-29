# Roadmap

## 0.4.x

- native GUI for Linux/macOS/Windows
- light/dark themes
- per-user target visibility
- GUI-managed connect/disconnect lifecycle
- transport logs with user-facing redaction
- direct/jump/auto routing from the existing Rust core

## 0.5

- SSH agent support
- richer reconnect/error UX
- configuration editor
- tray/background mode
- platform packaging

## Later

- signed release binaries
- automatic update channel
- centrally managed profile distribution if an organisation-wide deployment requires it


## 0.4.0-alpha.12

- Stabilize managed browser and launcher window persistence.

## 0.4.0-alpha.11

- [x] Compact launcher default size (1180×760) with 960×640 minimum.
- [x] Persist native launcher window geometry.
- [x] Configurable managed browser executable.
- [x] Prefer Linux XDG default browser family during managed-browser discovery.
- [ ] Validate managed Firefox Developer Edition lifecycle on NixOS/Wayland.
- [ ] Validate managed browser close behavior for Quit/Disconnect on Linux, macOS, and Windows.
