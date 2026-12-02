#!/usr/bin/env bash
# Run the CI checks locally in rootless podman containers.
#
#   ci/local-ci.sh            # linux + windows
#   ci/local-ci.sh linux      # only the Linux job
#   ci/local-ci.sh windows    # only the Windows (MinGW) cross build
#   ci/local-ci.sh gui        # GUI smoke test on a virtual display (screenshots in target/local-ci/)
#   ci/local-ci.sh deb        # .deb package; install, start and remove on Debian 12/13, Ubuntu 22.04/24.04
#
# The source tree is mounted read-only; build output and the cargo registry live in podman
# volumes, so the host's target/ is never touched. Windows artifacts are copied to
# target/local-ci/ for inspection. macOS cannot be checked locally (Apple SDK licence).
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENGINE="${CONTAINER_ENGINE:-podman}"
PREFIX="csl-ci"
JOBS=("${@:-linux windows}")
read -r -a JOBS <<<"${JOBS[*]}"

log() { printf '\n\033[1;34m==> %s\033[0m\n' "$*"; }

run_in() {
    local job="$1"; shift
    "$ENGINE" run --rm \
        -v "$ROOT:/src:ro" \
        -v "$PREFIX-target-$job:/target" \
        -v "$PREFIX-cargo-registry:/usr/local/cargo/registry" \
        -v "$PREFIX-cargo-git:/usr/local/cargo/git" \
        -e CARGO_TARGET_DIR=/target \
        -e CARGO_TERM_COLOR=always \
        "$PREFIX-$job" bash -euo pipefail -c "$*"
}

build_image() {
    local job="$1"
    log "[$job] building image $PREFIX-$job"
    "$ENGINE" build -q -t "$PREFIX-$job" -f "$ROOT/ci/Containerfile.$job" "$ROOT/ci" >/dev/null
}

job_linux() {
    build_image linux
    log "[linux] fmt, clippy (pedantic via Cargo.toml), test, release build"
    run_in linux '
        cargo fmt --all -- --check
        cargo clippy --locked --all-targets -- -D warnings
        cargo test --locked
        cargo build --locked --release
    '
}

job_windows() {
    local target=x86_64-pc-windows-gnu
    build_image windows
    log "[windows] clippy, test build (not run), release build for $target"
    run_in windows "
        cargo clippy --locked --all-targets --target $target -- -D warnings
        cargo test --locked --target $target --no-run
        cargo build --locked --release --target $target
    "
    mkdir -p "$ROOT/target/local-ci"
    local version
    version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
    log "[windows] installer (NSIS, unsigned)"
    "$ENGINE" run --rm -v "$ROOT:/src:ro" -v "$PREFIX-target-windows:/target:ro" \
        -v "$ROOT/target/local-ci:/out" "$PREFIX-windows" bash -euo pipefail -c "
            cp /target/$target/release/claude-science-launcher.exe /out/
            cd /src/packaging/windows
            makensis -V2 -DVERSION=$version -DEXE=/out/claude-science-launcher.exe \
                -DOUT=/out/claude-science-launcher-$version-windows-x86_64-setup.exe installer.nsi
        "
    log "[windows] artifacts: target/local-ci/claude-science-launcher.exe, …-setup.exe"
}

job_gui() {
    build_image linux
    log "[gui] building image $PREFIX-gui"
    "$ENGINE" build -q -t "$PREFIX-gui" -f "$ROOT/ci/Containerfile.gui" "$ROOT/ci" >/dev/null
    run_in linux 'cargo build --locked --release'
    mkdir -p "$ROOT/target/local-ci"
    log "[gui] launch on Xvfb, screenshot Overview, Logs and Settings"
    timeout 180 "$ENGINE" run --rm \
        -v "$ROOT:/src:ro" -v "$PREFIX-target-linux:/target:ro" -v "$ROOT/target/local-ci:/out" \
        "$PREFIX-gui" /src/ci/gui-smoke.sh
    log "[gui] screenshots: target/local-ci/gui-*.png"
}

job_deb() {
    build_image linux
    log "[deb] release build on Debian 12 and .deb package"
    mkdir -p "$ROOT/target/local-ci"
    local version
    version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
    run_in linux 'cargo build --locked --release'
    rm -f "$ROOT"/target/local-ci/claude-science-launcher_*_amd64.deb
    "$ENGINE" run --rm -v "$ROOT:/src:ro" -v "$PREFIX-target-linux:/target:ro" \
        -v "$ROOT/target/local-ci:/out" "$PREFIX-linux" \
        /src/packaging/linux/build-deb.sh "$version" /target/release/claude-science-launcher /out
    local deb
    deb="$(ls "$ROOT"/target/local-ci/claude-science-launcher_*_amd64.deb | tail -1)"
    local image
    for image in debian:12 debian:13 ubuntu:22.04 ubuntu:24.04; do
        log "[deb] install and start on $image"
        "$ENGINE" run --rm -v "$deb:/pkg.deb:ro" "docker.io/library/$image" bash -euo pipefail -c '
            export DEBIAN_FRONTEND=noninteractive
            apt-get update -qq
            apt-get install -y -qq /pkg.deb xvfb xauth >/dev/null
            ! ldd /usr/bin/claude-science-launcher | grep "not found"
            claude-science-launcher --version
            test -f /usr/share/applications/claude-science-launcher.desktop
            # The GUI must start and stay up on a virtual display (software rendering).
            export HOME=/tmp/home XDG_CONFIG_HOME=/tmp/home/.config && mkdir -p $HOME
            xvfb-run -a -s "-screen 0 1280x800x24" timeout 8 claude-science-launcher >/tmp/gui.log 2>&1 \
                && status=0 || status=$?
            [ "$status" = 124 ] || { cat /tmp/gui.log; echo "GUI exited early ($status)"; exit 1; }
            apt-get remove -y -qq claude-science-launcher >/dev/null
            ! test -e /usr/bin/claude-science-launcher
            echo ok
        '
    done
    log "[deb] artifact: ${deb#"$ROOT/"}"
}

failed=()
for job in "${JOBS[@]}"; do
    case "$job" in
        # Run each job in a subshell *outside* any `||`/`if`: bash ignores `set -e` inside a
        # function called from a conditional, which would hide a failing cargo step.
        linux | windows | gui | deb)
            set +e
            (set -e; "job_$job")
            status=$?
            set -e
            ((status == 0)) || failed+=("$job")
            ;;
        *) echo "unknown job: $job (use linux, windows, gui or deb)" >&2; exit 2 ;;
    esac
done

if ((${#failed[@]})); then
    log "FAILED: ${failed[*]}"
    exit 1
fi
log "all local CI jobs passed: ${JOBS[*]}"
