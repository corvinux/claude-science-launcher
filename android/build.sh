#!/usr/bin/env bash
# Builds the Android preview APK in the csl-ci-android container (ci/Containerfile.android).
#
#   android/build.sh          # → target/local-ci/claude-science-launcher-<version>-android-arm64.apk
#   CSL_SETUP_DEFAULTS=org.toml android/build.sh   # → …-android-arm64-org.apk
#
# CSL_SETUP_DEFAULTS builds setup defaults (the format of setup-defaults.toml) into the APK:
# an Android app has no folder the user can put that file in.
#
# 1. The GUI library (libclaude_science_launcher.so, loaded by LauncherActivity) and the worker:
#    this program as an aarch64 Android executable, shipped as lib/arm64-v8a/libcslworker.so
#    (Android runs executables only from the native library folder).
# 2. The Java part (java/: the activity and the foreground service that keeps the tunnel open
#    in the background) compiled to classes.dex.
# 3. The APK: aapt2 links AndroidManifest.xml, then the dex and the libraries are added, aligned
#    and signed with the preview key.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ENGINE="${CONTAINER_ENGINE:-podman}"
mkdir -p "$ROOT/target/local-ci"
"$ENGINE" build -q -t csl-ci-android -f "$ROOT/ci/Containerfile.android" "$ROOT/ci" >/dev/null

defaults_env=()
suffix=""
if [ -n "${CSL_SETUP_DEFAULTS:-}" ]; then
    CSL_SETUP_DEFAULTS_TOML="$(cat "$CSL_SETUP_DEFAULTS")"
    export CSL_SETUP_DEFAULTS_TOML
    defaults_env=(-e CSL_SETUP_DEFAULTS_TOML)
    suffix="-$(basename "$CSL_SETUP_DEFAULTS" .toml)"
fi

"$ENGINE" run --rm \
    "${defaults_env[@]}" -e CSL_APK_SUFFIX="$suffix" \
    -v "$ROOT:/src" \
    -v csl-ci-android-cargo-registry:/usr/local/cargo/registry \
    -v csl-ci-android-keystore:/root/.android \
    -w /src/android csl-ci-android bash -euo pipefail -c '
        version="$(sed -n "s/^version = \"\(.*\)\"/\1/p" Cargo.toml | head -1)"
        ndk_bin="$ANDROID_NDK_ROOT/toolchains/llvm/prebuilt/linux-x86_64/bin"
        export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ndk_bin/aarch64-linux-android28-clang"
        export CC_aarch64_linux_android="$ndk_bin/aarch64-linux-android28-clang"
        export AR_aarch64_linux_android="$ndk_bin/llvm-ar"
        cargo build --release --target aarch64-linux-android --lib --bin claude-science-launcher
        release=target/aarch64-linux-android/release

        bt="$ANDROID_HOME/build-tools/36.0.0"
        jar="$ANDROID_HOME/platforms/android-35/android.jar"
        work=target/apk
        rm -rf "$work" && mkdir -p "$work/classes" "$work/dex" "$work/pkg/lib/arm64-v8a"
        javac -Xlint:-options --release 11 -classpath "$jar" -d "$work/classes" \
            $(find java -name "*.java")
        "$bt/d8" --release --min-api 28 --lib "$jar" --output "$work/dex" \
            $(find "$work/classes" -name "*.class")

        # versionCode as cargo-apk computed it, so this APK installs over the earlier previews.
        IFS=. read -r major minor patch <<<"${version%%-*}"
        code=$(( (1 << 24) + (major << 16) + (minor << 8) + patch ))
        "$bt/aapt2" link -o "$work/unsigned.apk" --manifest AndroidManifest.xml -I "$jar" \
            --min-sdk-version 28 --target-sdk-version 35 \
            --version-code "$code" --version-name "$version"
        cp "$work/dex/classes.dex" "$work/pkg/"
        cp "$release/libclaude_science_launcher.so" "$work/pkg/lib/arm64-v8a/"
        cp "$release/claude-science-launcher" "$work/pkg/lib/arm64-v8a/libcslworker.so"
        (cd "$work/pkg" && "$bt/aapt" add -k ../unsigned.apk classes.dex >/dev/null \
            && "$bt/aapt" add ../unsigned.apk lib/arm64-v8a/*.so >/dev/null)
        "$bt/zipalign" -f -p 4 "$work/unsigned.apk" "$work/aligned.apk"

        # A preview key kept in the csl-ci-android-keystore volume: later previews must be signed
        # with the same key to install over the first one.
        keystore=/root/.android/csl-preview.keystore
        [ -f "$keystore" ] || keytool -genkeypair -v -keystore "$keystore" -alias csl-preview \
            -keyalg RSA -keysize 3072 -validity 3650 -storepass android -keypass android \
            -dname "CN=Claude Science Launcher preview" >/dev/null 2>&1
        out="claude-science-launcher-$version-android-arm64$CSL_APK_SUFFIX.apk"
        "$bt/apksigner" sign --ks "$keystore" --ks-pass pass:android --ks-key-alias csl-preview \
            --out "/src/target/local-ci/$out" "$work/aligned.apk"
        echo "built target/local-ci/$out"
    '
