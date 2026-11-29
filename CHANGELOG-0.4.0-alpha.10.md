# Claude Science Launcher 0.4.0-alpha.10

- Fixed a compile error in `src/browser.rs` caused by an invalid `self.url = None` inside the free `terminate_process_tree` function.
- Kept URL state cleanup inside `BrowserSession::close`, where `self` is available.
