//! First-run setup: shown instead of the Overview when there is no usable configuration.
//! It runs the setup worker (`setup …`), which verifies the server, signs in (and with
//! "password once" installs a launcher key) and finds Claude Science, installing and starting
//! it in the user's account when they ticked that; then it writes a one-server `config.toml`
//! and connects.
//!
//! An organisation can preset the form with `setup-defaults.toml` next to `config.toml`
//! (see [`crate::setup::SetupDefaults`]).

use super::session::WorkerLink;
use super::theme::palette;
use super::widgets::card;
use super::worker::{WorkerJob, worker_process};
use super::{ConnectionState, GuiApp};
use crate::config::{Auth, Config, SimpleSetup, resolve_identity_file};
use crate::error::ErrorKind;
use crate::setup::{SetupDefaults, SetupReport, SignIn, expand_user};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// The setup form's text fields (strings, so half-typed input survives).
#[derive(Debug)]
pub(super) struct SetupForm {
    host: String,
    ssh_port: String,
    user: String,
    sign_in: SignIn,
    key: String,
    remote_app_port: String,
    remote_sandbox_port: String,
    /// Remote paths; `{user}` stands for the user name, a leading `~/` for the remote home.
    claude_science: String,
    data_dir: String,
    /// Install and start Claude Science on the server if it is missing or not running.
    install: bool,
    error: Option<String>,
    /// What the running setup worker will be finished with.
    pending: Option<(SimpleSetup, SignIn)>,
}

impl Default for SetupForm {
    fn default() -> Self {
        Self::with_defaults(&SetupDefaults::default())
    }
}

impl SetupForm {
    /// The form for `config_path`, preset from the organisation's `setup-defaults.toml`.
    pub(super) fn load(config_path: &Path) -> (Self, Option<String>) {
        match SetupDefaults::load(config_path) {
            Ok(defaults) => (Self::with_defaults(&defaults.unwrap_or_default()), None),
            Err(err) => (
                Self::default(),
                Some(format!("{:#}", anyhow::Error::new(err))),
            ),
        }
    }

    fn with_defaults(org: &SetupDefaults) -> Self {
        let defaults = SimpleSetup::new("", "");
        let user = std::env::var("USER")
            .or_else(|_| std::env::var("USERNAME"))
            .unwrap_or_default();
        Self {
            host: org.host.clone().unwrap_or_default(),
            ssh_port: org.ssh_port.unwrap_or(defaults.ssh_port).to_string(),
            user,
            sign_in: org.sign_in.unwrap_or_default(),
            key: resolve_identity_file(None)
                .map(|path| path.display().to_string())
                .unwrap_or_default(),
            remote_app_port: org
                .remote_app_port
                .unwrap_or(defaults.remote_app_port)
                .to_string(),
            remote_sandbox_port: org
                .remote_sandbox_port
                .unwrap_or(defaults.remote_sandbox_port)
                .to_string(),
            claude_science: org
                .claude_science
                .clone()
                .unwrap_or(defaults.claude_science),
            data_dir: org.data_dir.clone().unwrap_or(defaults.data_dir),
            install: org.install_claude_science.unwrap_or(false),
            error: None,
            pending: None,
        }
    }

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
        let user = self.user.trim();
        if user.is_empty() {
            return Err("Enter your user name on the server".to_owned());
        }
        let key = self.key.trim();
        Ok(SimpleSetup {
            ssh_port: port(&self.ssh_port, "SSH port")?,
            identity_file: (self.sign_in == SignIn::Key && !key.is_empty())
                .then(|| PathBuf::from(key)),
            auth: match self.sign_in {
                SignIn::Password => Auth::Password,
                SignIn::Key | SignIn::PasswordThenKey => Auth::Key,
            },
            remote_app_port: port(&self.remote_app_port, "App port")?,
            remote_sandbox_port: port(&self.remote_sandbox_port, "Preview port")?,
            claude_science: expand_user(self.claude_science.trim(), user),
            data_dir: expand_user(self.data_dir.trim(), user),
            ..SimpleSetup::new(self.host.trim(), user)
        })
    }
}

/// The setup worker's arguments: the form's paths first, then the standard ones.
fn setup_args(setup: &SimpleSetup, sign_in: SignIn, install: bool) -> Vec<OsString> {
    let standard = SimpleSetup::new("", "");
    let mut args: Vec<OsString> = vec![
        "--host".into(),
        setup.host.clone().into(),
        "--ssh-port".into(),
        setup.ssh_port.to_string().into(),
        "--user".into(),
        setup.user.clone().into(),
        "--sign-in".into(),
        match sign_in {
            SignIn::Key => "key",
            SignIn::PasswordThenKey => "password-then-key",
            SignIn::Password => "password",
        }
        .into(),
    ];
    if let Some(key) = &setup.identity_file {
        args.extend(["--identity-file".into(), key.clone().into_os_string()]);
    }
    if install {
        args.push("--install".into());
    }
    for (flag, first, fallback) in [
        (
            "--claude-science",
            &setup.claude_science,
            &standard.claude_science,
        ),
        ("--data-dir", &setup.data_dir, &standard.data_dir),
    ] {
        args.extend([flag.into(), first.clone().into()]);
        if first != fallback {
            args.extend([flag.into(), fallback.clone().into()]);
        }
    }
    args
}

/// Applies what the setup found on the server to the form's choices.
fn apply_report(mut setup: SimpleSetup, report: SetupReport) -> SimpleSetup {
    if let Some(key) = report.identity_file {
        setup.identity_file = Some(key);
    }
    if let Some(program) = report.claude_science {
        setup.claude_science = program;
    }
    if let Some(data_dir) = report.data_dir {
        setup.data_dir = data_dir;
    }
    if let Some(port) = report.app_port {
        // Claude Science's preview port is the next one, unless the form says otherwise.
        if setup.remote_sandbox_port == setup.remote_app_port.wrapping_add(1) {
            setup.remote_sandbox_port = port.wrapping_add(1);
        }
        setup.remote_app_port = port;
    }
    setup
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
            .fill(palette(ui.ctx()).error_bg)
            .stroke(Stroke::new(1.0, palette(ui.ctx()).danger_stroke))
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
        let busy = self.session.is_active();
        card(ui, "Set up a connection", |ui| {
            ui.add_enabled_ui(!busy, |ui| {
                egui::Grid::new("setup-grid")
                    .num_columns(2)
                    .spacing([14.0, 8.0])
                    .show(ui, |ui| {
                        let form = &mut self.setup;
                        field(ui, "Server address", &mut form.host, "server.example.org");
                        field(ui, "SSH port", &mut form.ssh_port, "22");
                        field(ui, "User name", &mut form.user, "");
                        ui.label("Sign in with");
                        ui.vertical(|ui| {
                            for (choice, label, detail) in [
                                (
                                    SignIn::PasswordThenKey,
                                    "Password, once",
                                    "The launcher creates its own SSH key and adds it to the \
                                     server; after that no password is needed.",
                                ),
                                (
                                    SignIn::Key,
                                    "My SSH key",
                                    "A key the server already accepts.",
                                ),
                                (
                                    SignIn::Password,
                                    "Password, every time",
                                    "Asked on every connection (kept in memory only while \
                                     connected).",
                                ),
                            ] {
                                ui.radio_value(&mut form.sign_in, choice, label);
                                if form.sign_in == choice {
                                    ui.label(RichText::new(detail).small().weak());
                                }
                            }
                        });
                        ui.end_row();
                        if form.sign_in == SignIn::Key {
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
                                    if let Some(ssh_dir) =
                                        dirs::home_dir().map(|home| home.join(".ssh"))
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
                        }
                    });
                ui.add_space(6.0);
                ui.checkbox(
                    &mut self.setup.install,
                    "Install Claude Science on the server if it is missing",
                );
                if self.setup.install {
                    ui.label(
                        RichText::new(
                            "In your own account, with Anthropic's official installer \
                             (claude.ai/install-claude-science.sh), and kept running as your \
                             own service on ports reserved for your account. Nothing is installed \
                             if Claude Science is already there; if it is there but not \
                             running, it is started as such a service. No administrator rights \
                             are used.",
                        )
                        .small()
                        .weak(),
                    );
                }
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
                                "The setup finds Claude Science and its port on the server by \
                                 itself when it runs; these values are the fallback. `~/` is \
                                 your home folder on the server, {user} your user name. For a \
                                 route through a jump server, edit config.toml (see \
                                 config.example.toml).",
                            )
                            .small()
                            .weak(),
                        );
                    });
            });
            ui.add_space(10.0);
            if let Some(error) = &self.setup.error {
                ui.colored_label(palette(ui.ctx()).critical, error);
                ui.add_space(6.0);
            } else if self.session.state == ConnectionState::Error
                && let Some(notice) = &self.session.error_notice
            {
                ui.colored_label(palette(ui.ctx()).critical, &notice.title);
                ui.label(RichText::new(&notice.detail).small());
                if let Some(action) = &notice.action {
                    ui.label(RichText::new(action).small().weak());
                }
                ui.add_space(6.0);
            } else if busy {
                ui.label(RichText::new(&self.session.status_detail).weak());
                ui.add_space(6.0);
            }
            let p = palette(ui.ctx());
            let label = if busy {
                "Setting up…"
            } else {
                "Sign in and set up"
            };
            if ui
                .add_enabled(
                    !busy,
                    egui::Button::new(RichText::new(label).strong().color(p.on_accent))
                        .fill(p.accent)
                        .min_size(egui::vec2(170.0, 32.0)),
                )
                .clicked()
            {
                self.start_setup();
            }
            ui.label(
                RichText::new(
                    "On the first connection you confirm the server's identity; the password \
                     is only sent after that.",
                )
                .small()
                .weak(),
            );
        });
    }

    /// Validates the form and starts the setup worker.
    fn start_setup(&mut self) {
        let setup = match self.setup.to_setup() {
            Ok(setup) => setup,
            Err(error) => {
                self.setup.error = Some(error);
                return;
            }
        };
        let exe = match std::env::current_exe() {
            Ok(path) => path,
            Err(err) => {
                self.setup.error = Some(format!("Cannot locate the launcher executable: {err}"));
                return;
            }
        };
        self.setup.error = None;
        let sign_in = self.setup.sign_in;
        let job = WorkerJob::Setup(setup_args(&setup, sign_in, self.setup.install));
        let account = format!("{}@{}", setup.user, setup.host);
        self.setup.pending = Some((setup, sign_in));
        let (commands, cmd_rx) = mpsc::channel();
        let (event_tx, events) = mpsc::channel();
        std::thread::spawn(move || worker_process(&exe, &job, &event_tx, &cmd_rx));
        self.session
            .begin_setup(WorkerLink { commands, events }, &account);
    }

    /// Writes the configuration from the finished setup and connects.
    pub(super) fn finish_setup(&mut self, report: SetupReport) {
        let Some((setup, _)) = self.setup.pending.take() else {
            return;
        };
        let port_detected = report.app_port.is_some();
        let setup = apply_report(setup, report);
        if !port_detected {
            self.session.log(format!(
                "Port not detected; using {}/{} from the setup form (change them under Advanced \
                 if Claude Science runs on other ports)",
                setup.remote_app_port, setup.remote_sandbox_port
            ));
        }
        let result = Config::simple(&setup)
            .map_err(|err| err.to_string())
            .and_then(|config| {
                config
                    .save(&self.config_path)
                    .map_err(|err| format!("{:#}", anyhow::Error::new(err)))
            });
        match result {
            Ok(()) => {
                self.session
                    .log(format!("Saved {}", self.config_path.display()));
                self.reload_config();
                if self.config_error.is_none() {
                    self.start_connection();
                }
            }
            Err(error) => {
                self.session.fail(ErrorKind::Config, error.clone());
                self.setup.error = Some(error);
            }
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
    use super::*;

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

    #[test]
    fn organisation_defaults_preset_the_form_and_expand_the_user() {
        let org = SetupDefaults {
            host: Some("lab.example".to_owned()),
            sign_in: Some(SignIn::Password),
            data_dir: Some("/srv/users/{user}/.claude-science".to_owned()),
            ..SetupDefaults::default()
        };
        let mut form = SetupForm::with_defaults(&org);
        form.user = "alice".to_owned();
        let setup = form.to_setup().unwrap();
        assert_eq!(setup.host, "lab.example");
        assert_eq!(setup.auth, Auth::Password);
        assert_eq!(setup.data_dir, "/srv/users/alice/.claude-science");
        let args = setup_args(&setup, SignIn::Password, true);
        let args: Vec<_> = args
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(
            args.windows(2)
                .any(|w| w == ["--data-dir", "/srv/users/alice/.claude-science"])
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["--data-dir", "~/.claude-science"])
        );
        assert!(args.iter().any(|a| a == "--install"));
    }

    #[test]
    fn the_report_overrides_paths_and_ports() {
        let mut setup = SimpleSetup::new("lab", "alice");
        setup.identity_file = None;
        let report = SetupReport {
            identity_file: Some(PathBuf::from("/home/alice/.ssh/id_ed25519_claude_science")),
            claude_science: Some("~/bin/cs".to_owned()),
            data_dir: None,
            app_port: Some(8110),
        };
        let setup = apply_report(setup, report);
        assert_eq!(
            (setup.remote_app_port, setup.remote_sandbox_port),
            (8110, 8111)
        );
        assert_eq!(setup.claude_science, "~/bin/cs");
        assert_eq!(setup.data_dir, "~/.claude-science");
        assert!(setup.identity_file.is_some());
    }
}
