# 0.4.0-alpha.48

- **Packages (unsigned for now):** a per-user Windows installer (NSIS: Start menu entry, uninstaller, no administrator rights; built in `ci/local-ci.sh windows`), a macOS `.app` in a `.dmg` (universal, ad-hoc signed), and a Linux tarball. `.github/workflows/release.yml` builds all three and publishes a GitHub Release when a `v*` tag is pushed.
- The Nix flake also builds on Apple silicon macOS (`aarch64-darwin`), where a Nix-installed launcher is not blocked by Gatekeeper.
- CI: the retired Intel macOS runner is replaced by cross-building `x86_64-apple-darwin` on Apple silicon.
- App icons for Windows (`.ico`) and macOS (`.icns`); `docs/distribution.md` explains first start without signatures.
