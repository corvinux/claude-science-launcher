//! Android has no system tray: [`create`] always fails and the GUI runs without one, exactly as
//! on a desktop without a tray host (closing quits, nothing hides to the tray).
use eframe::egui;
use std::sync::mpsc::Receiver;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    Show,
    Connect,
    OpenClaudeScience,
    Disconnect,
    Settings,
    About,
    Quit,
}

/// Never constructed on Android; it only keeps the GUI code shared with the desktop.
pub struct TrayHandle {
    pub events: Receiver<TrayCommand>,
}

pub fn create(_ctx: &egui::Context, _target: &str) -> anyhow::Result<TrayHandle> {
    anyhow::bail!("Android has no system tray")
}

impl TrayHandle {
    pub fn update_state(&self, _connected: bool, _connecting: bool, _target: &str) {}
}
