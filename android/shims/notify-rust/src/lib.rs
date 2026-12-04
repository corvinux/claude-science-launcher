//! Android stand-in for `notify-rust`: desktop notifications are not shown.
use std::fmt;

/// Why the notification was not shown.
#[derive(Debug)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("notifications are not available on Android in this preview")
    }
}

impl std::error::Error for Error {}

/// A notification that is never shown.
#[derive(Debug, Default)]
pub struct Notification;

impl Notification {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
    pub fn appname(&mut self, _name: &str) -> &mut Self {
        self
    }
    pub fn summary(&mut self, _summary: &str) -> &mut Self {
        self
    }
    pub fn body(&mut self, _body: &str) -> &mut Self {
        self
    }
    pub fn icon(&mut self, _icon: &str) -> &mut Self {
        self
    }
    /// Always fails.
    ///
    /// # Errors
    /// Always.
    pub fn show(&self) -> Result<(), Error> {
        Err(Error)
    }
}
