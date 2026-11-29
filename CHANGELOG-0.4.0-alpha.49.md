# 0.4.0-alpha.49

- Release workflow: the Windows installer step passes absolute Windows paths to `makensis` (the native Windows NSIS could not find the binary from a relative Unix path); GitHub actions updated to their Node 24 versions.
- CI: clippy (pedantic) and the tests now pass on macOS and Windows as well, so they no longer run with `continue-on-error`; one doc-comment lint on macOS fixed.
