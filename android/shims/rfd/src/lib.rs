//! Android stand-in for `rfd`: there is no native file dialog, so every dialog is cancelled.
use std::path::{Path, PathBuf};

/// A file dialog that never opens.
#[derive(Debug, Default)]
pub struct FileDialog;

impl FileDialog {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
    #[must_use]
    pub fn set_title(self, _title: impl Into<String>) -> Self {
        self
    }
    #[must_use]
    pub fn set_file_name(self, _name: impl Into<String>) -> Self {
        self
    }
    #[must_use]
    pub fn add_filter(self, _name: impl Into<String>, _extensions: &[impl ToString]) -> Self {
        self
    }
    #[must_use]
    pub fn set_directory(self, _path: impl AsRef<Path>) -> Self {
        self
    }
    #[must_use]
    pub fn pick_file(self) -> Option<PathBuf> {
        None
    }
    #[must_use]
    pub fn save_file(self) -> Option<PathBuf> {
        None
    }
}
