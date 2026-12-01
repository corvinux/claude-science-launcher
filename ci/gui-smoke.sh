#!/usr/bin/env bash
# Runs inside the csl-ci-gui image: starts the launcher on a virtual X display, takes a screenshot
# of the Overview, clicks the Logs tab and takes a second one, then opens Settings (gear) and
# takes a third, switches themes, and checks that a second start reuses the window.
# Output goes to /out.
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
# Theme presets in Settings → Appearance (System is selected first; Xvfb reports no system
# theme, which resolves to Dark).
xdotool mousemove 537 168 click 1
sleep 1
import -window root /out/gui-settings-light.png
xdotool mousemove 824 111 click 1
sleep 1
import -window root /out/gui-settings-closed.png
xdotool mousemove 118 253 click 1
sleep 1
import -window root /out/gui-overview-light.png
xdotool mousemove 118 696 click 1
sleep 1
xdotool mousemove 650 168 click 1
sleep 1
xdotool mousemove 824 111 click 1
sleep 1
import -window root /out/gui-overview-sand.png

# On a small screen the Overview must scroll to its end (the minimum window size).
win=$(xdotool search --name "Claude Science Launcher" | head -1)
xdotool windowsize "$win" 960 480
sleep 1
import -window root /out/gui-small-top.png
xdotool mousemove 600 400
for _ in $(seq 15); do xdotool click 5; sleep 0.1; done
sleep 1
import -window root /out/gui-small-scrolled.png
cmp -s /out/gui-small-top.png /out/gui-small-scrolled.png \
    && { echo "the Overview did not scroll in a small window"; exit 1; }

# A second start must not open another window: it asks the running one to show itself and
# exits successfully.
timeout 10 "${BIN:-/target/release/claude-science-launcher}" gui \
    --config "${CONFIG:-/src/config.example.toml}" >/out/gui-second.log 2>&1 \
    || { echo "second start did not exit cleanly:"; cat /out/gui-second.log; exit 1; }
sleep 1
[ "$(xdotool search --name "Claude Science Launcher" | wc -l)" -eq 1 ] \
    || { echo "a second launcher window appeared"; exit 1; }

kill -0 "$app" || { echo "launcher crashed during interaction:"; cat /out/gui.log; exit 1; }
echo "screenshots: gui-overview.png gui-logs.png gui-settings.png gui-settings-light.png gui-settings-closed.png gui-overview-light.png gui-overview-sand.png gui-small-top.png gui-small-scrolled.png"
