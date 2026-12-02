#!/usr/bin/env bash
# Builds claude-science-launcher_<version>_amd64.deb from a Linux binary.
# Runs on Debian/Ubuntu (dpkg-deb); used by .github/workflows/release.yml and ci/local-ci.sh.
#
#   packaging/linux/build-deb.sh <version> <binary> <output-dir>
#
# The binary must be built on Debian 12 (glibc 2.36) or older so the package installs on
# Debian 12/13 and Ubuntu 22.04 and later.
set -euo pipefail

version="$1" binary="$2" out="$3"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
name=claude-science-launcher
# Debian versions sort "~" before anything, so 0.7.0~alpha.1 < 0.7.0 like SemVer prereleases.
deb_version="${version/-/\~}"
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT

install -Dm755 "$binary" "$stage/usr/bin/$name"
strip --strip-unneeded "$stage/usr/bin/$name" 2>/dev/null || true
install -Dm644 "$root/packaging/linux/$name.desktop" "$stage/usr/share/applications/$name.desktop"
install -Dm644 "$root/resources/$name.svg" "$stage/usr/share/icons/hicolor/scalable/apps/$name.svg"
install -Dm644 "$root/README.md" "$stage/usr/share/doc/$name/README.md"
install -Dm644 "$root/CHANGELOG.md" "$stage/usr/share/doc/$name/CHANGELOG.md"
{
    echo "Format: https://www.debian.org/doc/packaging-manuals/copyright-format/1.0/"
    echo "Upstream-Name: $name"
    echo "Source: https://github.com/corvinux/$name"
    echo
    echo "Files: *"
    echo "Copyright: corvinux"
    echo "License: MIT or Apache-2.0"
    echo " See https://github.com/corvinux/$name for the full license texts."
} >"$stage/usr/share/doc/$name/copyright"

# Linked: GTK 3 and GLib (file dialog), glibc. Loaded at runtime by winit/wgpu: Wayland,
# xkbcommon, X11, Vulkan and EGL (the same set the Nix flake puts on LD_LIBRARY_PATH).
# Ubuntu 24.04 and Debian 13 renamed some libraries with a t64 suffix, hence the alternatives.
depends=(
    "libc6 (>= 2.35)"
    "libgcc-s1"
    "libgtk-3-0t64 | libgtk-3-0"
    "libglib2.0-0t64 | libglib2.0-0"
    "libwayland-client0"
    "libwayland-cursor0"
    "libwayland-egl1"
    "libxkbcommon0"
    "libxkbcommon-x11-0"
    "libx11-6"
    "libx11-xcb1"
    "libxcursor1"
    "libxi6"
    "libxrandr2"
    "libvulkan1"
    "libegl1"
)
size_kb="$(du -sk "$stage/usr" | cut -f1)"
mkdir -p "$stage/DEBIAN"
cat >"$stage/DEBIAN/control" <<CONTROL
Package: $name
Version: $deb_version
Architecture: amd64
Maintainer: corvinux <5354129+corvinux@users.noreply.github.com>
Installed-Size: $size_kb
Depends: $(IFS=,; echo "${depends[*]}" | sed 's/,/, /g')
Recommends: mesa-vulkan-drivers | libgl1-mesa-dri, xdg-utils
Suggests: gnome-shell-extension-appindicator
Section: net
Priority: optional
Homepage: https://github.com/corvinux/$name
Description: Launcher for remote Claude Science instances over SSH
 Connects to Claude Science running on a server reachable over SSH: opens
 the SSH tunnel, gets the sign-in URL and opens Claude Science in the
 browser. Desktop GUI and command-line interface in one program.
 .
 On GNOME the tray icon needs the AppIndicator extension.
CONTROL

mkdir -p "$out"
deb="$out/${name}_${deb_version}_amd64.deb"
dpkg-deb --root-owner-group -Zxz --build "$stage" "$deb" >/dev/null
echo "built $deb"
