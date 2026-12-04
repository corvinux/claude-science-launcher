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
use super::{ConnectionState, GuiApp, Tab};
use crate::config::{
    Auth, Config, JumpHost, RouteType, SimpleSetup, Target, resolve_identity_file,
};
use crate::error::ErrorKind;
use crate::setup::{SetupDefaults, SetupReport, SignIn, expand_user};
use eframe::egui::{self, CornerRadius, Frame, Margin, RichText, Stroke};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::mpsc;

/// What the setup form on the Config page does with its result.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ConfigForm {
    /// "Set up again": the result replaces the configuration.
    Replace,
    /// "Add a server": the result joins the targets already configured.
    Add,
}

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
    /// Optional jump server, `user@host[:port]`.
    jump: String,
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

    /// The form for setting `target` up again: its current values, signing in with its key (or
    /// its password), so only what should change needs typing.
    pub(super) fn from_target(config: &Config, target: &Target) -> Self {
        let mut form = Self::default();
        let server = config.server_for(target).ok();
        if let Some(server) = server {
            form.host.clone_from(&server.host);
            form.ssh_port = server.ssh_port.to_string();
        }
        form.user.clone_from(&target.user);
        form.remote_app_port = target.remote_app_port.to_string();
        form.remote_sandbox_port = target.remote_sandbox_port.to_string();
        form.claude_science.clone_from(&target.claude_science);
        form.data_dir.clone_from(&target.data_dir);
        form.jump = config
            .route_for(&target.route)
            .ok()
            .filter(|route| route.kind == RouteType::Jump)
            .and_then(|route| route.jump_server.as_deref())
            .and_then(|name| config.server_named(name))
            .map(|jump| {
                JumpHost {
                    user: jump.user.clone().unwrap_or_else(|| target.user.clone()),
                    host: jump.host.clone(),
                    ssh_port: jump.ssh_port,
                }
                .to_string()
            })
            .unwrap_or_default();
        form.sign_in = match target.auth {
            Auth::Password => SignIn::Password,
            Auth::Key => SignIn::Key,
        };
        if let Some(key) = target
            .identity_file
            .as_ref()
            .or(server.and_then(|server| server.identity_file.as_ref()))
        {
            form.key = key.display().to_string();
        }
        form
    }

    fn with_defaults(org: &SetupDefaults) -> Self {
        let defaults = SimpleSetup::new("", "");
        let user = org.user.clone().unwrap_or_else(|| {
            std::env::var("USER")
                .or_else(|_| std::env::var("USERNAME"))
                .unwrap_or_default()
        });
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
            jump: org.jump_server.clone().unwrap_or_default(),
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
        let jump = match self.jump.trim() {
            "" => None,
            text => Some(text.parse::<JumpHost>().map_err(|err| err.to_string())?),
        };
        if jump.is_some() && self.sign_in == SignIn::Password {
            return Err(
                "A jump server needs a key: choose \"Password, once\" or \"My SSH key\"".to_owned(),
            );
        }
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
            jump,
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
    if let Some(jump) = &setup.jump {
        args.extend(["--jump".into(), jump.to_string().into()]);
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

    pub(super) fn setup_card(&mut self, ui: &mut egui::Ui) {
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
                                // Leave room for the Browse button on a narrow (phone) screen.
                                let reserve = if HAS_FILE_DIALOG { 90.0 } else { 0.0 };
                                ui.add(
                                    egui::TextEdit::singleline(&mut form.key)
                                        .hint_text("~/.ssh/id_ed25519")
                                        .desired_width(
                                            (ui.available_width() - reserve).clamp(120.0, 300.0),
                                        ),
                                );
                                if HAS_FILE_DIALOG && ui.button("Browse…").clicked() {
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
                                field(
                                    ui,
                                    "Jump server (optional)",
                                    &mut form.jump,
                                    "user@host or user@host:port",
                                );
                            });
                        ui.label(
                            RichText::new(
                                "The setup finds Claude Science and its port on the server by \
                                 itself when it runs; these values are the fallback. `~/` is \
                                 your home folder on the server, {user} your user name. A jump \
                                 server is signed in to like the server: with \"Password, \
                                 once\" the launcher key is added there too.",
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
        let exe = match crate::worker_executable() {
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
        let adding = self.config_form == Some(ConfigForm::Add);
        let result = Config::simple(&setup)
            .and_then(|config| {
                if !adding {
                    return Ok((config.default_target.clone().unwrap_or_default(), config));
                }
                let mut merged = self.config.clone();
                let name = merged.merge(config)?;
                Ok((name, merged))
            })
            .map_err(|err| err.to_string())
            .and_then(|(name, config)| {
                config
                    .save(&self.config_path)
                    .map(|()| name)
                    .map_err(|err| format!("{:#}", anyhow::Error::new(err)))
            });
        match result {
            Ok(name) => {
                self.session
                    .log(format!("Saved {}", self.config_path.display()));
                self.reload_config();
                self.config_form = None;
                // Connect to the server just set up, also when it was added next to others.
                if let Some(index) = self.config.targets.iter().position(|t| t.name == name) {
                    self.selected_target = index;
                }
                self.tab = Tab::Overview;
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

/// Android has no file dialog (the `rfd` stand-in in android/shims never picks a file).
const HAS_FILE_DIALOG: bool = !cfg!(target_os = "android");

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(label);
    ui.add(
        egui::TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(ui.available_width().min(300.0)),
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
    fn a_jump_server_needs_a_key_and_reaches_the_worker() {
        let mut form = SetupForm {
            host: "lab".to_owned(),
            user: "alice".to_owned(),
            jump: "gate@bastion".to_owned(),
            sign_in: SignIn::Password,
            ..SetupForm::default()
        };
        assert!(form.to_setup().is_err(), "password every time");
        form.jump = "bastion".to_owned();
        form.sign_in = SignIn::PasswordThenKey;
        assert!(form.to_setup().is_err(), "no user");
        form.jump = " gate@bastion:2222 ".to_owned();
        let setup = form.to_setup().unwrap();
        let args = setup_args(&setup, SignIn::PasswordThenKey, false);
        assert!(
            args.windows(2)
                .any(|w| w[0] == "--jump" && w[1] == "gate@bastion:2222")
        );
    }

    #[test]
    fn setting_up_again_starts_from_the_current_configuration() {
        let mut setup = SimpleSetup::new("lab", "alice");
        setup.identity_file = Some(PathBuf::from("/home/alice/.ssh/id_ed25519_claude_science"));
        setup.jump = Some("gate@bastion:2222".parse().unwrap());
        setup.remote_app_port = 8110;
        let config = Config::simple(&setup).unwrap();
        let target = &config.targets[0];
        let mut form = SetupForm::from_target(&config, target);
        assert_eq!(form.host, "lab");
        assert_eq!(form.user, "alice");
        assert_eq!(form.jump, "gate@bastion:2222");
        assert_eq!(form.sign_in, SignIn::Key);
        assert_eq!(form.key, "/home/alice/.ssh/id_ed25519_claude_science");
        assert_eq!(form.remote_app_port, "8110");
        // Another jump server is the one field to change.
        form.jump = "alice@other-gate".to_owned();
        let again = form.to_setup().unwrap();
        assert_eq!(again.jump.unwrap().host, "other-gate");
        assert_eq!(again.remote_app_port, 8110);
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
