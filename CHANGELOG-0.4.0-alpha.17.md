# Claude Science Launcher 0.4.0-alpha.17

- Fixed alpha.16 compile error caused by matching the wrong result variable.
- Enabled Tokio `io-std` for the connection worker control pipe.
- Imported `std::io::Write` for worker refresh commands.
- No behavioral changes beyond making the alpha.16 refresh implementation buildable.
