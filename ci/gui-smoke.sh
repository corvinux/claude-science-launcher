#!/usr/bin/env bash
# Runs inside the csl-ci-gui image: starts the launcher on a virtual X display, takes a screenshot
# of the Overview, clicks the Logs tab and takes a second one, then opens Settings (gear) and
# takes a third. Output goes to /out.
set -euo pipefail

export DISPLAY=:99 XDG_RUNTIME_DIR=/tmp/xdg
mkdir -p -m 700 "$XDG_RUNTIME_DIR"
Xvfb "$DISPLAY" -screen 0 1280x820x24 -nolisten tcp &
xvfb=$!
trap 'kill "${app:-}" "$xvfb" 2>/dev/null || true' EXIT

for _ in $(seq 1 40); do xdpyinfo >/dev/null 2>&1 && break; sleep 0.25; done

"${BIN:-/target/release/claude-science-launcher}" gui --config "${CONFIG:-/src/config.example.toml}" \
    >/out/gui.log 2>&1 &
app=$!

for _ in $(seq 1 60); do
    xdotool search --name "Claude Science Launcher" >/dev/null 2>&1 && break
    kill -0 "$app" 2>/dev/null || { echo "launcher exited early:"; cat /out/gui.log; exit 1; }
    sleep 0.5
done
sleep 4
import -window root /out/gui-overview.png

# Sidebar "Logs" entry in the default 1180x760 layout.
xdotool mousemove 118 354 click 1
sleep 2
import -window root /out/gui-logs.png

# Sidebar "Settings" entry, then the dialog's ✕ must close it again. (Esc cannot be tested
# here: without a window manager on Xvfb the window does not get keyboard focus.)
xdotool mousemove 118 696 click 1
sleep 2
import -window root /out/gui-settings.png
xdotool mousemove 804 283 click 1
sleep 1
import -window root /out/gui-settings-closed.png

kill -0 "$app" || { echo "launcher crashed during interaction:"; cat /out/gui.log; exit 1; }
echo "screenshots: gui-overview.png gui-logs.png gui-settings.png gui-settings-closed.png"
