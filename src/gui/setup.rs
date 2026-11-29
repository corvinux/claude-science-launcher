//! First-run setup: shown instead of the Overview when there is no usable configuration.
//! It writes a one-server `config.toml` and connects, which also walks the user through
//! trusting the server and unlocking the key.

use super::GuiApp;
use super::theme::ACCENT_MUTED;
use super::widgets::card;
use crate::config::{Config, SimpleSetup, resolve_identity_file};
use eframe::egui::{self, Color32, CornerRadius, Frame, Margin, RichText, Stroke};
use std::path::PathBuf;

/// The setup form's text fields (strings, so half-typed input survives).
#[derive(Debug)]
pub(super) struct SetupForm {
    host: String,
    ssh_port: String,
    user: String,
    key: String,
    remote_app_port: String,
    remote_sandbox_port: String,
    claude_science: String,
    data_dir: String,
    error: Option<String>,
}

impl Default for SetupForm {
    fn default() -> Self {
        let defaults = SimpleSetup::new("", "");
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default();
        Self {
            host: String::new(),
            ssh_port: defaults.ssh_port.to_string(),
            user,
            key: resolve_identity_file(None)
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            remote_app_port: defaults.remote_app_port.to_string(),
            remote_sandbox_port: defaults.remote_sandbox_port.to_string(),
            claude_science: defaults.claude_science,
            data_dir: defaults.data_dir,
            error: None,
        }
    }
}

impl SetupForm {
    fn to_setup(&self) -> Result<SimpleSetup, String> {
        let port = |text: &str, what: &str| {
            text.trim()
                .parse::<u16>()
                .ok()
                .filter(|port| *port != 0)
                .ok_or_else(|| format!("{what} must be a number from 1 to 65535"))
        };
        if self.host.trim().is_empty() {
            return Err("Enter the server address".to_owned());
        }
        if self.user.trim().is_empty() {
            return Err("Enter your user name on the server".to_owned());
        }
        let key = self.key.trim();
        Ok(SimpleSetup {
            ssh_port: port(&self.ssh_port, "SSH port")?,
            identity_file: (!key.is_empty()).then(|| PathBuf::from(key)),
            remote_app_port: port(&self.remote_app_port, "App port")?,
            remote_sandbox_port: port(&self.remote_sandbox_port, "Preview port")?,
            claude_science: self.claude_science.clone(),
            data_dir: self.data_dir.clone(),
            ..SimpleSetup::new(&self.host, &self.user)
        })
    }
}

impl GuiApp {
    /// What the main area shows when no target is configured.
    pub(super) fn no_target_view(&mut self, ui: &mut egui::Ui) {
        if self.config_path.exists()
            && let Some(error) = self.config_error.clone()
        {
            self.config_error_card(ui, &error);
            ui.add_space(14.0);
            ui.label(
                RichText::new("Or replace it with a new configuration (the old file is kept as config.toml.bak):")
                    .weak(),
            );
            ui.add_space(6.0);
        } else {
            ui.heading("Welcome to Claude Science Launcher");
            ui.label("Connect to Claude Science running on a server you can reach over SSH.");
            ui.add_space(14.0);
        }
        self.setup_card(ui);
    }

    fn config_error_card(&mut self, ui: &mut egui::Ui, error: &str) {
        Frame::NONE
            .fill(Color32::from_rgb(57, 28, 34))
            .stroke(Stroke::new(1.0, Color32::from_rgb(137, 61, 73)))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(13, 10))
            .show(ui, |ui| {
                ui.label(RichText::new("The configuration file has a problem").strong());
                ui.label(
                    RichText::new(self.config_path.display().to_string())
                        .monospace()
                        .small(),
                );
                ui.add_space(6.0);
                ui.monospace(error);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Open in editor").clicked()
                        && let Err(err) = crate::desktop::open_path(&self.config_path)
                    {
                        self.session.log(format!("{err:#}"));
                    }
                    if ui.button("Reload").clicked() {
                        self.reload_config();
                    }
                });
            });
    }

    fn setup_card(&mut self, ui: &mut egui::Ui) {
        card(ui, "Set up a connection", |ui| {
            egui::Grid::new("setup-grid")
                .num_columns(2)
                .spacing([14.0, 8.0])
                .show(ui, |ui| {
                    let form = &mut self.setup;
                    field(ui, "Server address", &mut form.host, "server.example.org");
                    field(ui, "SSH port", &mut form.ssh_port, "22");
                    field(ui, "User name", &mut form.user, "");
                    ui.label("SSH key");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut form.key)
                                .hint_text("~/.ssh/id_ed25519")
                                .desired_width(300.0),
                        );
                        if ui.button("Browse…").clicked() {
                            let mut dialog =
                                rfd::FileDialog::new().set_title("Choose your SSH key");
                            if let Some(ssh_dir) = dirs::home_dir().map(|home| home.join(".ssh"))
                                && ssh_dir.is_dir()
                            {
                                dialog = dialog.set_directory(ssh_dir);
                            }
                            if let Some(path) = dialog.pick_file() {
                                form.key = path.display().to_string();
                            }
                        }
                    });
                    ui.end_row();
                });
            ui.add_space(6.0);
            egui::CollapsingHeader::new("Advanced")
                .id_salt("setup-advanced")
                .show(ui, |ui| {
                    egui::Grid::new("setup-advanced-grid")
                        .num_columns(2)
                        .spacing([14.0, 8.0])
                        .show(ui, |ui| {
                            let form = &mut self.setup;
                            field(ui, "App port", &mut form.remote_app_port, "8100");
                            field(ui, "Preview port", &mut form.remote_sandbox_port, "8101");
                            field(
                                ui,
                                "claude-science on the server",
                                &mut form.claude_science,
                                "",
                            );
                            field(ui, "Data folder on the server", &mut form.data_dir, "");
                        });
                    ui.label(
                        RichText::new(
                            "`~/` means your home folder on the server. For a route through a \
                             jump server, edit config.toml (see config.example.toml).",
                        )
                        .small()
                        .weak(),
                    );
                });
            ui.add_space(10.0);
            if let Some(error) = &self.setup.error {
                ui.colored_label(Color32::from_rgb(225, 95, 105), error);
                ui.add_space(6.0);
            }
            if ui
                .add(
                    egui::Button::new(RichText::new("Save and connect").strong())
                        .fill(ACCENT_MUTED)
                        .min_size(egui::vec2(160.0, 32.0)),
                )
                .clicked()
            {
                self.save_setup();
            }
            ui.label(
                RichText::new(
                    "On the first connection you confirm the server's identity, and enter your \
                     key's passphrase if it has one.",
                )
                .small()
                .weak(),
            );
        });
    }

    fn save_setup(&mut self) {
        let result = self
            .setup
            .to_setup()
            .and_then(|setup| Config::simple(&setup).map_err(|err| err.to_string()))
            .and_then(|config| {
                config
                    .save(&self.config_path)
                    .map_err(|err| format!("{:#}", anyhow::Error::new(err)))
            });
        match result {
            Ok(()) => {
                self.setup.error = None;
                self.session
                    .log(format!("Saved {}", self.config_path.display()));
                self.reload_config();
                if self.config_error.is_none() {
                    self.start_connection();
                }
            }
            Err(error) => self.setup.error = Some(error),
        }
    }
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(label);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(300.0),
    );
    ui.end_row();
}

#[cfg(test)]
mod tests {
    use super::SetupForm;

    #[test]
    fn form_checks_required_fields_and_ports() {
        let mut form = SetupForm {
            user: "alice".to_owned(),
            ..SetupForm::default()
        };
        assert!(form.to_setup().is_err(), "no host");
        form.host = "server".to_owned();
        form.ssh_port = "70000".to_owned();
        assert!(form.to_setup().is_err(), "port out of range");
        form.ssh_port = "2222".to_owned();
        form.key = String::new();
        let setup = form.to_setup().unwrap();
        assert_eq!(setup.ssh_port, 2222);
        assert_eq!(setup.identity_file, None);
    }
}
