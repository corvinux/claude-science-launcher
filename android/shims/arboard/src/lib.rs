//! Android stand-in for `arboard`: the clipboard is not available.
use std::fmt;

/// Why the clipboard cannot be used.
#[derive(Debug)]
pub struct Error;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the clipboard is not available on Android in this preview")
    }
}

impl std::error::Error for Error {}

/// A clipboard that can never be opened.
#[derive(Debug)]
pub struct Clipboard;

impl Clipboard {
    /// Always fails.
    ///
    /// # Errors
    /// Always: there is no clipboard on Android here.
    pub fn new() -> Result<Self, Error> {
        Err(Error)
    }
    /// Never reached, because [`Clipboard::new`] always fails.
    ///
    /// # Errors
    /// Always.
    pub fn set_text(&mut self, _text: impl Into<String>) -> Result<(), Error> {
        Err(Error)
    }
}
