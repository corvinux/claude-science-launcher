#!/usr/bin/env bash
# Run the CI checks locally in rootless podman containers.
#
#   ci/local-ci.sh            # linux + windows
#   ci/local-ci.sh linux      # only the Linux job
#   ci/local-ci.sh windows    # only the Windows (MinGW) cross build
#   ci/local-ci.sh gui        # GUI smoke test on a virtual display (screenshots in target/local-ci/)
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
    log "[gui] screenshots: target/local-ci/gui-{overview,logs,settings,settings-closed}.png"
}

failed=()
for job in "${JOBS[@]}"; do
    case "$job" in
        # Run each job in a subshell *outside* any `||`/`if`: bash ignores `set -e` inside a
        # function called from a conditional, which would hide a failing cargo step.
        linux | windows | gui)
            set +e
            (set -e; "job_$job")
            status=$?
            set -e
            ((status == 0)) || failed+=("$job")
            ;;
        *) echo "unknown job: $job (use linux, windows or gui)" >&2; exit 2 ;;
    esac
done

if ((${#failed[@]})); then
    log "FAILED: ${failed[*]}"
    exit 1
fi
log "all local CI jobs passed: ${JOBS[*]}"
