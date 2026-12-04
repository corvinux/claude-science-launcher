//! Log views: filtering, redaction, copy/export and the log feed widget.

use super::theme::{Palette, palette};
use super::{GuiApp, is_compact};
use anyhow::Context;
use eframe::egui::{self, Align, Color32, CornerRadius, Frame, Layout, Margin, RichText, Stroke};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum LogView {
    Launcher,
    Ssh,
    Browser,
    ClaudeScience,
}

impl LogView {
    fn label(self) -> &'static str {
        match self {
            Self::Launcher => "Launcher log",
            Self::Ssh => "SSH log",
            Self::Browser => "Browser log",
            Self::ClaudeScience => "Claude Science log",
        }
    }

    fn all() -> [Self; 4] {
        [
            Self::Launcher,
            Self::Ssh,
            Self::Browser,
            Self::ClaudeScience,
        ]
    }
}

impl GuiApp {
    pub(super) fn visible_log_lines(&self) -> Vec<String> {
        let query = self.log_filter.trim().to_ascii_lowercase();
        self.session
            .logs
            .iter()
            .filter(|line| log_view_matches(self.log_view, line))
            .filter(|line| query.is_empty() || line.to_ascii_lowercase().contains(&query))
            .cloned()
            .collect()
    }

    pub(super) fn copy_logs(&mut self) {
        let text = self.visible_log_lines().join("\n");
        self.copy_to_clipboard(text, "current log view");
    }

    /// Puts `text` on the clipboard and logs the outcome; `what` names it in the log line.
    pub(super) fn copy_to_clipboard(&mut self, text: String, what: &str) {
        let clipboard = match self.clipboard.take() {
            Some(clipboard) => clipboard,
            None => match arboard::Clipboard::new() {
                Ok(clipboard) => clipboard,
                Err(err) => {
                    self.session
                        .log(format!("Failed to initialize clipboard: {err}"));
                    return;
                }
            },
        };
        let clipboard = self.clipboard.insert(clipboard);
        match clipboard.set_text(text) {
            Ok(()) => self.session.log(format!("Copied {what} to clipboard")),
            Err(err) => self.session.log(format!("Failed to copy {what}: {err}")),
        }
    }

    pub(super) fn export_logs(&mut self) {
        let lines = self.visible_log_lines();
        if lines.is_empty() {
            self.session
                .logs
                .push("Nothing to export in the current log view".to_owned());
            return;
        }

        let text = lines.join("\n");
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or_else(
            |_| "export".to_owned(),
            |d| format!("{}-{:09}", d.as_secs(), d.subsec_nanos()),
        );
        let default_name = format!("claude-science-launcher-log-{stamp}.txt");

        let mut dialog = rfd::FileDialog::new()
            .set_title("Export Claude Science Launcher log")
            .set_file_name(&default_name)
            .add_filter("Text files", &["txt"])
            .add_filter("All files", &["*"]);

        if let Some(dir) = dirs::download_dir()
            .filter(|dir| dir.is_dir())
            .or_else(|| dirs::home_dir().filter(|dir| dir.is_dir()))
        {
            dialog = dialog.set_directory(dir);
        }

        let Some(path) = dialog.save_file() else {
            self.session.log("Log export cancelled".to_owned());
            return;
        };

        let bytes = text.as_bytes();
        let result = (|| -> anyhow::Result<u64> {
            use std::io::Write as _;

            let mut file = std::fs::File::create(&path)
                .with_context(|| format!("cannot create {}", path.display()))?;
            file.write_all(bytes)
                .with_context(|| format!("cannot write {}", path.display()))?;
            file.sync_all()
                .with_context(|| format!("cannot flush {}", path.display()))?;

            let size = file
                .metadata()
                .with_context(|| format!("cannot stat {}", path.display()))?
                .len();
            if size != bytes.len() as u64 {
                anyhow::bail!(
                    "export verification failed: wrote {} bytes, expected {}",
                    size,
                    bytes.len()
                );
            }

            Ok(size)
        })();

        match result {
            Ok(size) => self.session.log(format!(
                "Log export verified: {} ({} bytes)",
                path.display(),
                size
            )),
            Err(err) => self.session.log(format!(
                "Failed to export log to {}: {err:#}",
                path.display()
            )),
        }
    }

    pub(super) fn logs_tab(&mut self, ui: &mut egui::Ui) {
        let frame_fill = ui.visuals().extreme_bg_color;
        let border = ui.visuals().window_stroke().color;
        let weak = ui.visuals().weak_text_color();
        let strong = ui.visuals().text_color();
        let visible_count = self.visible_log_lines().len();

        Frame::NONE
            .fill(frame_fill)
            .stroke(Stroke::new(1.0, border))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(Margin::same(12))
            .show(ui, |ui| {
                // A phone has no room for one row: views first, then search and actions.
                if is_compact(ui.ctx()) {
                    ui.horizontal(|ui| self.log_view_tabs(ui, strong, weak));
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        self.log_search(ui, ui.available_width().min(160.0));
                        self.log_actions(ui);
                    });
                } else {
                    ui.horizontal(|ui| {
                        self.log_view_tabs(ui, strong, weak);
                        ui.add_space(8.0);
                        let search_width = (ui.available_width() * 0.28).clamp(180.0, 300.0);
                        self.log_search(ui, search_width);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            self.log_actions(ui);
                        });
                    });
                }

                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                if visible_count == 0 {
                    Frame::NONE
                        .fill(ui.visuals().faint_bg_color)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(18))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                let message = if self.session.logs.is_empty() {
                                    "No launcher activity yet."
                                } else {
                                    "No log entries match the current filter."
                                };
                                ui.label(RichText::new(message).strong());
                                ui.label(
                                    RichText::new(
                                        "Connection and browser events will appear here.",
                                    )
                                    .small()
                                    .weak(),
                                );
                            });
                        });
                } else {
                    let visible_lines = self.visible_log_lines();
                    let log_height = ui.available_height();
                    log_feed(ui, &visible_lines, self.auto_scroll_logs, log_height);
                }
            });
    }
    fn log_view_tabs(&mut self, ui: &mut egui::Ui, strong: Color32, weak: Color32) {
        for view in LogView::all() {
            let selected = self.log_view == view;
            let count = self
                .session
                .logs
                .iter()
                .filter(|line| log_view_matches(view, line))
                .count();
            let title = format!("{}  {}", view.label(), count);
            let button =
                egui::Button::new(RichText::new(title).size(10.5).strong().color(if selected {
                    strong
                } else {
                    weak
                }))
                .fill(if selected {
                    palette(ui.ctx()).accent_fill
                } else {
                    Color32::TRANSPARENT
                })
                .stroke(if selected {
                    Stroke::new(1.0, palette(ui.ctx()).accent_stroke)
                } else {
                    Stroke::NONE
                })
                .corner_radius(CornerRadius::same(7));
            if ui.add(button).clicked() {
                self.log_view = view;
            }
        }
    }

    fn log_search(&mut self, ui: &mut egui::Ui, width: f32) {
        ui.add_sized(
            [width, 28.0],
            egui::TextEdit::singleline(&mut self.log_filter)
                .hint_text("Search logs…")
                .desired_width(width),
        );
    }

    /// Export, Copy, Clear and Auto-scroll (in this order, for a right-to-left layout).
    fn log_actions(&mut self, ui: &mut egui::Ui) {
        // Android has no clipboard or file dialog in the preview (see android/shims).
        if HAS_CLIPBOARD_AND_FILES {
            let export = ui
                .add(
                    egui::Button::new(RichText::new("⇩ Export").size(10.5))
                        .min_size(egui::vec2(70.0, 28.0)),
                )
                .on_hover_text("Choose where to save the current log view");
            if export.clicked() {
                self.export_logs();
            }

            let copy = ui
                .add(
                    egui::Button::new(RichText::new("▣ Copy").size(10.5))
                        .min_size(egui::vec2(64.0, 28.0)),
                )
                .on_hover_text("Copy the current log view to the clipboard");
            if copy.clicked() {
                self.copy_logs();
            }
        }

        let clear = ui
            .add(
                egui::Button::new(RichText::new("⌫ Clear").size(10.5))
                    .min_size(egui::vec2(64.0, 28.0)),
            )
            .on_hover_text("Clear all launcher activity");
        if clear.clicked() {
            self.session.logs.clear();
        }

        let auto = ui.add(
            egui::Button::new(
                RichText::new(if self.auto_scroll_logs {
                    "● Auto-scroll"
                } else {
                    "○ Auto-scroll"
                })
                .size(10.5),
            )
            .min_size(egui::vec2(96.0, 28.0))
            .fill(if self.auto_scroll_logs {
                palette(ui.ctx()).accent_fill
            } else {
                Color32::TRANSPARENT
            })
            .stroke(Stroke::NONE),
        );
        if auto.clicked() {
            self.auto_scroll_logs = !self.auto_scroll_logs;
        }
    }
}

/// Copy and Export need the clipboard and a file dialog, which the Android preview lacks.
const HAS_CLIPBOARD_AND_FILES: bool = !cfg!(target_os = "android");

pub(super) fn redact_sensitive_log(line: &str) -> String {
    if line.contains("Target ") && line.contains("jump via ") {
        return "Indirect SSH route selected".to_owned();
    }
    if line.contains("Connecting to ") && line.contains(" via ") {
        return "Opening SSH connection through configured route".to_owned();
    }
    line.replace("127.0.0.1:8100", "localhost:8100")
        .replace("127.0.0.1:8101", "localhost:8101")
}

pub(super) fn log_view_matches(view: LogView, line: &str) -> bool {
    if view == LogView::Launcher {
        return true;
    }
    let lower = line.to_ascii_lowercase();
    match view {
        LogView::Launcher => true,
        LogView::Ssh => [
            "ssh",
            "tunnel",
            "forward",
            "route",
            "transport",
            "jump",
            "port forwarding",
            "remote port",
        ]
        .iter()
        .any(|needle| lower.contains(needle)),
        LogView::Browser => ["browser", "firefox", "focus", "login link", "nonce"]
            .iter()
            .any(|needle| lower.contains(needle)),
        LogView::ClaudeScience => {
            // The launcher's own name and config path contain "Claude Science" too.
            let lower = lower
                .replace("claude science launcher", "")
                .replace("claude-science-launcher", "");
            [
                "claude science",
                "claude-science",
                "sandbox",
                "data directory",
                "ready",
            ]
            .iter()
            .any(|needle| lower.contains(needle))
        }
    }
}

pub(super) fn log_feed(ui: &mut egui::Ui, logs: &[String], auto_scroll: bool, max_height: f32) {
    egui::ScrollArea::vertical()
        .id_salt("launcher-log-feed")
        .stick_to_bottom(auto_scroll)
        .auto_shrink([false, false])
        .max_height(max_height)
        .show(ui, |ui| {
            for (index, line) in logs.iter().enumerate() {
                let (badge_fill, badge_text) = log_badge(line, palette(ui.ctx()));
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [44.0, 20.0],
                        egui::Label::new(
                            RichText::new(format!("{:04}", index + 1))
                                .monospace()
                                .size(9.5)
                                .weak(),
                        ),
                    );
                    Frame::NONE
                        .fill(badge_fill)
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(badge_text).size(8.5).strong());
                        });
                    ui.add_space(6.0);
                    // One line per entry: long lines end in "…" and show in full on hover
                    // (Copy/Export always take the full text).
                    ui.add(egui::Label::new(RichText::new(line).monospace().size(10.5)).truncate())
                        .on_hover_text(line);
                });
                ui.add_space(2.0);
            }
        });
}

pub(super) fn log_badge(line: &str, palette: Palette) -> (Color32, &'static str) {
    let lower = line.to_ascii_lowercase();
    if lower.contains("error") || lower.contains("failed") || lower.contains("cannot") {
        (palette.badge_error, "ERROR")
    } else if lower.contains("warning") || lower.contains("warn") {
        (palette.badge_warn, "WARN")
    } else if lower.contains("connected")
        || lower.contains("established")
        || lower.contains("active")
        || lower.contains("ready")
    {
        (palette.badge_success, "SUCCESS")
    } else {
        (palette.badge_info, "INFO")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_jump_route_selection() {
        // Format of `run` in main.rs: "Target {name} → {format_resolved_route}".
        let line = "Target lab/alice → jump via gateway";
        assert_eq!(redact_sensitive_log(line), "Indirect SSH route selected");
    }

    #[test]
    fn redacts_jump_connection_line() {
        // Format of `ssh::connect_via_jump`.
        let line = "Connecting to alice@203.0.113.10:22 via root@198.51.100.10:22 ...";
        let redacted = redact_sensitive_log(line);
        assert_eq!(redacted, "Opening SSH connection through configured route");
        assert!(!redacted.contains("198.51.100.10"));
    }

    #[test]
    fn keeps_direct_lines_and_normalises_loopback() {
        assert_eq!(
            redact_sensitive_log("Connecting directly to alice@lab:22 ..."),
            "Connecting directly to alice@lab:22 ..."
        );
        assert_eq!(
            redact_sensitive_log("Forwarding 127.0.0.1:8100 and 127.0.0.1:8101"),
            "Forwarding localhost:8100 and localhost:8101"
        );
    }

    #[test]
    fn launcher_view_shows_everything_other_views_filter() {
        let line = "SSH tunnel established";
        assert!(log_view_matches(LogView::Launcher, "anything"));
        assert!(!log_view_matches(
            LogView::ClaudeScience,
            "Claude Science Launcher 0.4.0-alpha.41"
        ));
        assert!(!log_view_matches(
            LogView::ClaudeScience,
            "Config: /home/u/.config/claude-science-launcher/config.toml"
        ));
        assert!(log_view_matches(
            LogView::ClaudeScience,
            "Claude Science is reachable again on remote port 8100"
        ));
        assert!(log_view_matches(LogView::Ssh, line));
        assert!(!log_view_matches(LogView::Browser, line));
    }
}
